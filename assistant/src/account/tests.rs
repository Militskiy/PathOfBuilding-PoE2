//! Synthetic consent and transport responses only.
use super::transport::{CHARACTERS, Response, TOKEN};
use super::*;
use oauth2::{AuthorizationCode, PkceCodeVerifier};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

fn reg() -> Registration {
    Registration {
        client_id: "sample-client".into(),
        ..Registration::fork()
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../fixtures/complete.json")).unwrap()
}
fn roster() -> Value {
    json!({"characters":[fixture()]})
}
fn token(value: &str, subject: &str) -> Value {
    json!({"access_token":value,"expires_in":60,"token_type":"bearer",
       "scope":SCOPE,"username":"never-save","sub":subject,"refresh_token":format!("{value}-rotation")})
}
fn mock(code: u16, value: Value) -> Result<Response> {
    Ok(Response {
        code,
        headers: BTreeMap::new(),
        body: Zeroizing::new(serde_json::to_vec(&value).unwrap()),
    })
}
fn ok(value: Value) -> Result<Response> {
    mock(200, value)
}
struct Fake {
    queue: Mutex<VecDeque<Result<Response>>>,
    calls: Mutex<Vec<String>>,
}
impl Transport for Fake {
    fn send(&self, agent: &str, request: Request<'_>) -> Result<Response> {
        assert!(agent.starts_with("OAuth sample-client/") && agent.contains("(contact: "));
        let url = request.url();
        let kind = match request {
            Request::Token(form) => {
                assert_eq!(url, TOKEN);
                let params = url::form_urlencoded::parse(form).collect::<BTreeMap<_, _>>();
                assert_eq!(params["client_id"], "sample-client");
                assert!(!params.contains_key("client_secret"));
                assert_eq!(params["scope"], SCOPE);
                match params["grant_type"].as_ref() {
                    "authorization_code" => {
                        assert_eq!(params["code"], "fixture-code");
                        assert_eq!(params["redirect_uri"], "http://localhost:49082");
                        assert_eq!(params["code_verifier"], "v".repeat(64));
                        "grant".to_owned()
                    }
                    "refresh_token" => {
                        assert_eq!(params["refresh_token"], "first-rotation");
                        "refresh".to_owned()
                    }
                    _ => panic!("unexpected grant"),
                }
            }
            Request::Characters { bearer, character } => {
                let expected = if self.calls.lock().unwrap().iter().any(|c| c == "refresh") {
                    "second"
                } else {
                    "first"
                };
                assert_eq!(bearer, expected);
                if character.is_none() {
                    assert_eq!(url, CHARACTERS)
                } else {
                    assert!(url.starts_with(&format!("{CHARACTERS}/")))
                }
                url
            }
        };
        self.calls.lock().unwrap().push(kind);
        self.queue
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected request")
    }
}
fn setup(queue: Vec<Result<Response>>) -> (Arc<Account>, Arc<Fake>) {
    let api = Arc::new(Fake {
        queue: Mutex::new(queue.into()),
        calls: Mutex::new(vec![]),
    });
    (Arc::new(Account::new(Some(reg()), api.clone())), api)
}
fn grant(acc: &Account) -> Result<()> {
    acc.grant(
        Grant {
            code: AuthorizationCode::new("fixture-code".into()),
            redirect: "http://localhost:49082".into(),
            verifier: PkceCodeVerifier::new("v".repeat(64)),
        },
        0,
        &Cancel::default(),
        100,
    )
}
pub(crate) fn desktop_fixture() -> Arc<Account> {
    let (api, _) = setup(vec![ok(token("first", "preview"))]);
    grant(&api).unwrap();
    api
}
#[test]
fn registration_is_explicit_and_never_uses_saved_logins() {
    let home = tempfile::tempdir().unwrap();
    let reg = Registration::load(home.path()).unwrap();
    assert_eq!(reg.client_id, "pob");
    assert_eq!(reg.ports, vec![49082, 49083, 49084]);
    assert!(
        Registration {
            host: "external.example".into(),
            ..reg
        }
        .check()
        .is_err()
    );
    for text in ["null", "{}", r#"{"client_secret":"wrong"}"#] {
        std::fs::write(home.path().join("registration.json"), text).unwrap();
        let account = Account::local(home.path());
        assert!(!account.available());
        assert_eq!(account.link(&Cancel::default()), Err(Failure::Registration));
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 1);
    }
}
#[test]
fn scoped_exchange_roster_and_concurrent_refresh_rotation_and_signout() {
    let (a, t) = setup(vec![
        ok(token("first", "account-A")),
        ok(roster()),
        ok(token("second", "account-A")),
        ok(roster()),
        ok(roster()),
    ]);
    grant(&a).unwrap();
    let data = a.roster_at(101).unwrap();
    assert_eq!(data.members.len(), 1);
    let public = serde_json::to_string(&data).unwrap();
    for secret in [
        "first",
        "rotation",
        "account-A",
        "never-save",
        "fixture-code",
    ] {
        assert!(!public.contains(secret))
    }
    let jobs = (0..2)
        .map(|_| {
            let a = a.clone();
            std::thread::spawn(move || a.roster_at(170).unwrap())
        })
        .collect::<Vec<_>>();
    for j in jobs {
        assert_eq!(data, j.join().unwrap())
    }
    assert_eq!(
        t.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|k| k.as_str() == "refresh")
            .count(),
        1
    );
    assert_eq!(
        a.session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .refresh
            .as_deref()
            .unwrap()
            .as_str(),
        "second-rotation"
    );
    a.sign_out().unwrap();
    assert_eq!(a.roster_at(180), Err(Failure::Unlinked));
    assert!(a.session.lock().unwrap().is_none());
}
#[test]
fn bad_grant_scope_refresh_and_identity_cannot_restore_old_session() {
    let (a, _) = setup(vec![
        ok(token("first", "A")),
        mock(400, json!({"error":"invalid_grant"})),
    ]);
    grant(&a).unwrap();
    assert_eq!(a.roster_at(160), Err(Failure::Expired));
    assert_eq!(a.roster_at(161), Err(Failure::Unlinked));
    let (a, _) = setup(vec![ok(token("first", "A")), ok(token("second", "B"))]);
    grant(&a).unwrap();
    assert_eq!(a.roster_at(160), Err(Failure::Identity));
    for bad in ["account:stashes", "", "account:characters account:profile"] {
        let mut v = token("first", "A");
        v["scope"] = json!(bad);
        let (a, _) = setup(vec![ok(v)]);
        assert!(matches!(grant(&a), Err(Failure::Scope | Failure::Invalid)));
    }
    let (a, _) = setup(vec![ok(
        json!({"access_token":"sensitive-marker","sub":"id"}),
    )]);
    let e = grant(&a).err().unwrap();
    assert!(!format!("{e:?} {e}").contains("sensitive-marker"));
    let (a, t) = setup(vec![]);
    a.sign_out().unwrap();
    assert_eq!(grant(&a), Err(Failure::Cancelled));
    assert!(t.calls.lock().unwrap().is_empty())
}
#[test]
fn status_size_and_window_guards_prevent_automatic_retries() {
    for (status, expected) in [
        (401, Failure::Expired),
        (403, Failure::Forbidden),
        (404, Failure::Missing),
        (302, Failure::Invalid),
        (500, Failure::Network),
    ] {
        let (a, t) = setup(vec![
            ok(token("first", "A")),
            mock(status, json!("secret-marker")),
        ]);
        grant(&a).unwrap();
        assert_eq!(a.roster_at(101), Err(expected));
        assert_eq!(t.calls.lock().unwrap().len(), 2)
    }
    let mut limited = mock(429, json!(null)).unwrap();
    limited.headers.insert("retry-after".into(), "17".into());
    let (a, t) = setup(vec![
        ok(token("first", "A")),
        Ok(limited),
        Err(Failure::Network),
        ok(roster()),
    ]);
    grant(&a).unwrap();
    assert_eq!(a.roster_at(101), Err(Failure::Throttled(17)));
    assert_eq!(a.roster_at(104), Err(Failure::Throttled(14)));
    assert_eq!(t.calls.lock().unwrap().len(), 2);
    assert_eq!(a.roster_at(118), Err(Failure::Network));
    assert!(a.roster_at(120).is_ok());
    let headers = BTreeMap::from([
        (
            "X-Rate-Limit-Account".to_owned(),
            "5:10:30,30:250:60".to_owned(),
        ),
        (
            "X-Rate-Limit-Account-State".to_owned(),
            "5:10:0,26:250:3".to_owned(),
        ),
    ]);
    assert_eq!(delay(&headers, 100), 10);
    let (a, _) = setup(vec![ok(json!("x".repeat(32769)))]);
    assert_eq!(grant(&a), Err(Failure::Invalid));
    let mut r = ok(roster()).unwrap();
    r.body = Zeroizing::new(vec![b' '; transport::BODY_LIMIT + 1]);
    let (a, _) = setup(vec![ok(token("first", "A")), Ok(r)]);
    grant(&a).unwrap();
    assert_eq!(a.roster_at(102), Err(Failure::Invalid));
}
#[test]
fn complete_response_only_to_matching_subject_and_character() {
    let mut other = fixture();
    other["league"] = json!("Permanent");
    other["id"] = json!("0".repeat(64));
    let account = hash("synthetic");
    let list = Roster::parse(
        &account,
        &json!({"characters":[fixture(),other,{"deleted":true}]}),
    )
    .unwrap();
    assert_eq!((list.members.len(), list.excluded), (2, 1));
    let selected = list.members.last().unwrap();
    assert_eq!(selected.league, "Practice");
    let parse = |raw: Value| Character::parse(&account, selected, json!({"character":raw}));
    let original = parse(fixture()).unwrap();
    assert_eq!(original.counts(), [3, 1, 0, 13, 2]);
    assert!(Character::parse(&hash("B"), selected, json!({"character":fixture()})).is_err());
    for (k, v) in [
        ("id", json!("f".repeat(64))),
        ("realm", json!("xbox")),
        ("class", json!("Warrior")),
        ("name", json!("Different")),
        ("league", json!("Permanent")),
        ("level", json!(46)),
        ("equipment", json!({})),
        ("jewels", json!([null])),
        ("skills", json!(1)),
        ("passives", json!({})),
        ("deleted", json!(true)),
        ("inventory", json!([])),
        ("squire", json!([{}])),
        ("squire", json!({})),
    ] {
        let mut raw = fixture();
        raw[k] = v;
        assert!(parse(raw).is_err(), "{k}");
    }
    for k in ["equipment", "jewels", "skills"] {
        let mut raw = fixture();
        raw.as_object_mut().unwrap().remove(k);
        assert!(parse(raw.clone()).is_err());
        raw[k] = json!([]);
        assert!(parse(raw).is_ok());
    }
    let mut current = fixture();
    current["equipment"][0]
        .as_object_mut()
        .unwrap()
        .remove("frameType");
    current["equipment"][0]["frameTypeId"] = json!("Rare");
    let modern = parse(current.clone()).unwrap();
    assert_eq!(modern.inner["equipment"][0]["frameType"], 2);
    assert_eq!(modern.counts(), original.counts());
    current["equipment"][0]["rarity"] = json!("Magic");
    assert!(parse(current.clone()).is_err());
    current["equipment"][0]
        .as_object_mut()
        .unwrap()
        .remove("frameTypeId");
    assert_eq!(
        parse(current.clone()).unwrap().inner["equipment"][0]["frameType"],
        1
    );
    current["equipment"][0]["rarity"] = json!("never-print-this");
    let message = parse(current).err().unwrap().to_string();
    assert!(
        message.contains("equipment[1]") && message.contains("rarity"),
        "{message}"
    );
    assert!(!message.contains("never-print-this"));
    let mut raw = fixture();
    raw["squire"] = json!([]);
    assert_eq!(parse(raw.clone()).unwrap().digest(), original.digest());
    raw["equipment"][0]["access_token"] = json!("marker");
    assert!(parse(raw).is_err());
    let mut raw = fixture();
    raw["equipment"][0]["note"] = json!("never-import");
    raw["username"] = json!("never-import");
    assert_eq!(parse(raw).unwrap().digest(), original.digest());
    let url = Request::Characters {
        bearer: "marker",
        character: Some("A% Б#"),
    }
    .url();
    assert_eq!(url, format!("{CHARACTERS}/A%25%20%D0%91%23"))
}

#[test]
fn retry_after_starts_at_receipt_not_dispatch() {
    struct Slow;
    impl Transport for Slow {
        fn received(&self, start: i64) -> i64 {
            start + 8
        }
        fn send(&self, _: &str, _: Request<'_>) -> Result<Response> {
            let mut r = mock(429, json!(null))?;
            r.headers.insert("retry-after".into(), "10".into());
            Ok(r)
        }
    }
    let a = Account::new(Some(reg()), Arc::new(Slow));
    assert_eq!(
        a.send(Request::Token(&[]), 100).err(),
        Some(Failure::Throttled(10))
    );
    assert_eq!(
        a.send(Request::Token(&[]), 110).err(),
        Some(Failure::Throttled(8))
    )
}
#[test]
fn optional_quests_and_required_gem_levels_are_distinct() {
    let account = hash("synthetic-profile");
    let selected = Member::parse(&account, &fixture()).unwrap();
    let parse = |raw: Value| Character::parse(&account, &selected, json!({"character":raw}));
    // Whether an omitted level belongs to a default attack is tested
    // with the signed worker. An explicitly malformed level is never valid.
    for bad in [json!([]), json!([["0", 0]]), json!([["?", 0]])] {
        let mut malformed = fixture();
        malformed["skills"][0]["properties"][0]["values"] = bad;
        let error = parse(malformed).err().unwrap().to_string();
        assert!(error.contains("skills[1].properties.values"), "{error}");
    }
    let mut no_quests = fixture();
    no_quests["passives"]
        .as_object_mut()
        .unwrap()
        .remove("quest_stats");
    let omitted = parse(no_quests.clone()).unwrap();
    assert!(omitted.inner["passives"].get("quest_stats").is_none());
    for invalid in [json!(null), json!({}), json!([false])] {
        no_quests["passives"]["quest_stats"] = invalid;
        let error = parse(no_quests.clone()).err().unwrap().to_string();
        assert!(error.contains("passives.quest_stats"), "{error}");
    }
    no_quests["passives"]["quest_stats"] = json!([]);
    assert_ne!(parse(no_quests).unwrap().digest(), omitted.digest());
}
#[test]
fn selected_character_uses_a_single_encoded_path_segment_and_same_account() {
    let mut raw = fixture();
    raw["name"] = json!("A% Б#");
    let (a, t) = setup(vec![
        ok(token("first", "account-A")),
        ok(json!({"characters":[raw]})),
        ok(json!({"character":raw})),
    ]);
    grant(&a).unwrap();
    let member = a.roster_at(101).unwrap().members.remove(0);
    let (_, response) = a
        .read(Some(&member.account), Some(&member.name), 102)
        .unwrap();
    let selected = Character::parse(&member.account, &member, response).unwrap();
    assert_eq!(member, selected.member);
    assert_eq!(
        t.calls.lock().unwrap().last().unwrap(),
        &format!("{CHARACTERS}/A%25%20%D0%91%23")
    );
    assert!(a.for_current(0, &member.account, || Ok(())).is_ok());
    a.sign_out().unwrap();
    assert!(a.for_current(0, &member.account, || Ok(())).is_err());
}

/// Restore a disposable sign-in. Only an interactive import requests a roster
/// and preview before the first sync. No browser, listener or Windows login.
pub(crate) fn linked_run(
    home: &Path,
    import: bool,
) -> (Arc<Account>, impl Fn() -> Vec<String> + use<>) {
    recorded_session(home, import, "synthetic-subject-17")
}

pub(crate) fn recorded_session(
    home: &Path,
    import: bool,
    subject: &str,
) -> (Arc<Account>, impl Fn() -> Vec<String> + use<>) {
    let mut profile = fixture();
    profile["realm"] = json!("pc");
    profile["class"] = json!("Ranger1");
    profile["passives"]
        .as_object_mut()
        .unwrap()
        .remove("quest_stats");
    profile["equipment"][0]
        .as_object_mut()
        .unwrap()
        .remove("frameType");
    profile["equipment"][0]["frameTypeId"] = json!("Rare");
    let mut row = profile.clone();
    for field in ["equipment", "jewels", "skills", "passives"] {
        row.as_object_mut().unwrap().remove(field);
    }
    let mut rotated = token("second", subject);
    rotated["expires_in"] = json!(36000);
    let mut changed = profile.clone();
    changed["equipment"][0]["explicitMods"] = json!(["+60 to maximum Life"]);
    let mut unsupported = changed.clone();
    unsupported["squire"] = json!([{"id":"unsupported"}]);
    let mut replies = vec![ok(token("first", subject)), ok(rotated)];
    if import {
        replies.extend([
            ok(json!({"characters":[row]})),
            ok(json!({"character":profile})),
        ]);
    }
    replies.extend([
        ok(json!({"character":changed})),
        ok(json!({"character":unsupported})),
        ok(json!({"character":changed})),
        ok(json!({"character":profile})),
    ]);
    let (_, fake) = setup(replies);
    let credentials = Arc::new(TestCredentials::default());
    let open = || {
        Account::new(Some(reg()), fake.clone())
            .with_vault(vault::Vault::new(home, credentials.clone()))
    };
    let initial = open();
    grant(&initial).unwrap();
    assert!(initial.remembered());
    drop(initial);
    let restored = Arc::new(open());
    assert!(restored.remembered());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    (restored, move || fake.calls.lock().unwrap().clone())
}

// The fake holds the same opaque blob as Windows, separately from any one
// Account instance. No unit test looks up a player's credential.
#[derive(Default)]
struct TestCredentials {
    data: Mutex<Option<Zeroizing<String>>>,
    unavailable: std::sync::atomic::AtomicBool,
}
impl vault::Credentials for TestCredentials {
    fn read(&self) -> Result<Option<Zeroizing<String>>> {
        if self.unavailable.load(Ordering::Acquire) {
            return Err(Failure::Credential);
        }
        Ok(self.data.lock().unwrap().clone())
    }
    fn replace(&self, value: Option<&str>) -> Result<()> {
        if self.unavailable.load(Ordering::Acquire) {
            return Err(Failure::Credential);
        }
        *self.data.lock().unwrap() = value.map(|s| Zeroizing::new(s.to_owned()));
        Ok(())
    }
}
fn reopened(
    home: &Path,
    credentials: &Arc<TestCredentials>,
    queue: Vec<Result<Response>>,
) -> (Account, Arc<Fake>) {
    let (_, api) = setup(queue);
    let account = Account::new(Some(reg()), api.clone())
        .with_vault(vault::Vault::new(home, credentials.clone()));
    (account, api)
}
#[test]
fn remembered_login_rotates_only_on_use_and_cannot_be_revived_by_an_old_window() {
    let home = tempfile::tempdir().unwrap();
    let vault = Arc::new(TestCredentials::default());
    let open = |queue| reopened(home.path(), &vault, queue);
    let (a, _) = open(vec![ok(token("first", "account-A"))]);
    grant(&a).unwrap();
    assert!(a.remembered());
    {
        let saved = vault.data.lock().unwrap();
        let data = saved.as_ref().unwrap();
        assert!(data.contains("first-rotation"));
        for field in [
            "account-A",
            "never-save",
            "fixture-code",
            "access_token",
            "code_verifier",
        ] {
            assert!(!data.contains(field));
        }
    }
    let (b, requests) = open(vec![
        Err(Failure::Network),
        ok(token("second", "account-A")),
        ok(roster()),
    ]);
    assert!(b.linked() && b.remembered());
    assert!(requests.calls.lock().unwrap().is_empty());
    assert_eq!(b.roster_at(110), Err(Failure::Network));
    assert!(b.remembered());
    assert_eq!(b.roster_at(120).unwrap().members.len(), 1);
    assert_eq!(
        &requests.calls.lock().unwrap()[..],
        &["refresh", "refresh", CHARACTERS]
    );
    assert!(
        vault
            .data
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .contains("second-rotation")
    );
    assert!(a.roster_at(130).is_err());
    assert!(a.sign_out().is_err());
    let (c, _) = open(vec![]);
    assert!(c.linked());
    c.sign_out().unwrap();
    assert!(vault.data.lock().unwrap().is_none());
    assert!(!open(vec![]).0.linked());
    assert!(b.roster_at(131).is_err());
    assert!(!b.linked());
}
#[test]
fn remembered_login_forgets_invalid_grants_and_handles_an_unavailable_vault() {
    for reply in [
        mock(400, json!({"error":"invalid_grant"})),
        ok(token("second", "other")),
    ] {
        let home = tempfile::tempdir().unwrap();
        let vault = Arc::new(TestCredentials::default());
        let open = |queue| reopened(home.path(), &vault, queue);
        let (a, _) = open(vec![ok(token("first", "account-A"))]);
        grant(&a).unwrap();
        let (b, _) = open(vec![reply]);
        assert!(b.roster_at(110).is_err());
        assert!(!open(vec![]).0.linked());
    }
    let home = tempfile::tempdir().unwrap();
    let vault = Arc::new(TestCredentials::default());
    vault.unavailable.store(true, Ordering::Release);
    let (a, _) = reopened(
        home.path(),
        &vault,
        vec![ok(token("first", "account-A")), ok(roster())],
    );
    grant(&a).unwrap();
    assert!(a.linked() && !a.remembered() && a.credential_problem().is_some());
    assert_eq!(a.roster_at(101).unwrap().members.len(), 1);
    assert!(a.sign_out().is_err());
    assert!(!a.linked());
    assert!(vault.data.lock().unwrap().is_none());
}

#[cfg(windows)]
#[test]
#[ignore = "uses a disposable Windows Credential Manager target for a synthetic client"]
fn disposable_windows_login() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let instance = |queue| {
        let (_, api) = setup(queue);
        let vault = vault::Vault::desktop(home.path(), &reg()).unwrap();
        Account::new(Some(reg()), api).with_vault(vault)
    };
    let initial = instance(vec![ok(token("first", "test-user"))]);
    assert!(!initial.linked() && initial.credential_problem().is_none());
    grant(&initial)?;
    if let Some(error) = initial.credential_problem() {
        return Err(error.into());
    }
    assert!(initial.remembered());
    drop(initial);
    let restored = instance(vec![ok(token("second", "test-user")), ok(roster())]);
    let renewed = restored.roster_at(120);
    let result = instance(vec![]);
    let active = result.remembered();
    result.sign_out()?;
    assert!(!instance(vec![]).linked());
    assert!(active && renewed?.members.len() == 1);
    for file in std::fs::read_dir(home.path())? {
        assert_eq!(file?.metadata()?.len(), 0, "a local lock contained data");
    }
    Ok(())
}
