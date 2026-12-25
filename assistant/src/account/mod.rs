//! Public-client authorization for this checkout of Path of Building 2.
//! Only scope-limited, in-memory sessions. No secrets cross the engine or storage boundary.
mod character;
mod consent;
#[cfg(test)]
pub(crate) mod tests;
mod transport;
use crate::{item::hash, storage};
pub use character::{Character, Member, Roster};
pub use consent::Cancel;
use consent::{Grant, Pending, SCOPE, client};
use oauth2::{
    HttpRequest, HttpResponse, RefreshToken, RequestTokenError, Scope, TokenResponse,
    basic::BasicTokenType,
};
use serde::Deserialize;
use std::{
    fmt,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};
pub use transport::delay;
use transport::{Request, Transport};
use zeroize::Zeroizing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Registration,
    Occupied,
    Browser,
    Denied,
    Callback,
    Consumed,
    Timeout,
    Cancelled,
    State,
    Expired,
    Forbidden,
    Missing,
    Network,
    Invalid,
    Identity,
    UnsupportedSquire,
    Throttled(u64),
    Scope,
    Unlinked,
}
pub type Result<T> = std::result::Result<T, Failure>;
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Failure::*;
        f.write_str(match self {
            Registration => {
                "Live linking is unavailable. Check the public client registration for this fork."
            }
            Occupied => {
                "The permitted loopback ports are occupied. Close the other sign-in and retry."
            }
            Browser => "Could not open the system browser. Retry when a browser is available.",
            Denied => "Consent was denied. Saved builds remain available offline.",
            Callback => "Invalid authorization callback. Begin a new sign-in.",
            Consumed => "This callback has already been used.",
            Timeout => "Consent timed out. Begin a new sign-in.",
            Cancelled => "Sign-in or sync cancelled.",
            State => "The callback did not match this sign-in. Please try again.",
            Expired => "Authorization expired. Sign in again to sync.",
            Forbidden => "GGG declined access to this resource. Check your account permissions.",
            Missing => "The selected character is unavailable. Refresh the roster.",
            Network => "GGG is unavailable. Check the connection and retry later.",
            Invalid => {
                "The server response was incomplete or unsupported. The saved build was kept."
            }
            Identity => {
                "The selected character or linked account changed. The saved build was kept."
            }
            UnsupportedSquire => {
                "This calculator cannot import Squire equipment. Your saved build was kept."
            }
            Scope => "A character-only grant is required. Sign in again.",
            Unlinked => "Sign in with Path of Exile to list or sync characters.",
            Throttled(seconds) => {
                return write!(f, "GGG rate limit reached. Retry in {seconds} seconds.");
            }
        })
    }
}
impl std::error::Error for Failure {}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub client_id: String,
    pub contact: String,
    pub host: String,
    pub ports: Vec<u16>,
    pub path: String,
}
impl Registration {
    // Public, non-secret registration metadata used by this fork's PoEAPI.lua and LaunchServer.lua.
    // Identify this interface and its own support contact explicitly in every request.
    pub fn fork() -> Self {
        Self {
            client_id: "pob".into(),
            contact: "https://github.com/Militskiy/PathOfBuilding-PoE2/issues".into(),
            host: "localhost".into(),
            ports: vec![49082, 49083, 49084],
            path: String::new(),
        }
    }
    /// An explicit null disables live linking. Invalid overrides never fall back to another client.
    pub fn load(home: &Path) -> Result<Self> {
        let path = home.join("registration.json");
        let reg = if path.try_exists().map_err(|_| Failure::Registration)? {
            let text = crate::input::read_text(&path, 4096).map_err(|_| Failure::Registration)?;
            serde_json::from_str::<Option<Self>>(&text)
                .map_err(|_| Failure::Registration)?
                .ok_or(Failure::Registration)?
        } else {
            Self::fork()
        };
        reg.check()?;
        Ok(reg)
    }
    fn check(&self) -> Result<()> {
        if self.client_id.is_empty()
            || self.client_id.len() > 128
            || !self
                .client_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
            || self.contact.is_empty()
            || self.contact.len() > 240
            || !self
                .contact
                .bytes()
                .all(|c| c.is_ascii_graphic() && !matches!(c, b'(' | b')'))
            || !matches!(self.host.as_str(), "127.0.0.1" | "localhost")
            || self.ports.is_empty()
            || self.ports.len() > 8
            || (!cfg!(test) && self.ports.contains(&0))
            || !self.path.is_empty()
                && (!self.path.starts_with('/')
                    || self.path.contains("//")
                    || self.path.len() > 128
                    || !self
                        .path
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/_-".contains(&c)))
        {
            return Err(Failure::Registration);
        }
        Ok(())
    }
    pub fn user_agent(&self) -> String {
        format!(
            "OAuth {}/{} (contact: {}) PoB2-optimizer/Windows-x64",
            self.client_id,
            env!("CARGO_PKG_VERSION"),
            self.contact
        )
    }
}
struct Session {
    account: String,
    access: Zeroizing<String>,
    refresh: Option<Zeroizing<String>>,
    expires: i64,
    redirect: String,
    epoch: u64,
}
impl Session {
    fn token(response: consent::Response, redirect: String, epoch: u64, at: i64) -> Result<Self> {
        if response.token_type() != &BasicTokenType::Bearer
            || response
                .scopes()
                .is_none_or(|scopes| scopes.len() != 1 || scopes[0].as_str() != SCOPE)
        {
            return Err(Failure::Scope);
        }
        let subject = response.extra_fields().sub.trim();
        if subject.is_empty() || subject.len() > 256 || subject.chars().any(char::is_control) {
            return Err(Failure::Identity);
        }
        let secret = |s: &str| {
            if !s.is_empty() && s.len() <= 8192 && s.bytes().all(|c| c.is_ascii_graphic()) {
                Ok(Zeroizing::new(s.to_owned()))
            } else {
                Err(Failure::Invalid)
            }
        };
        let ttl = response
            .expires_in()
            .ok_or(Failure::Expired)?
            .as_secs()
            .min(36000);
        if ttl == 0 {
            return Err(Failure::Expired);
        }
        Ok(Self {
            account: hash(&format!("ggg-account-v1/{subject}")),
            access: secret(response.access_token().secret())?,
            refresh: response
                .refresh_token()
                .map(|t| secret(t.secret()))
                .transpose()?,
            expires: at + ttl as i64,
            redirect,
            epoch,
        })
    }
}
fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    m.lock().map_err(|_| Failure::Cancelled)
}
/// One serialized grant/refresh at a time. Sign-out invalidates even an in-flight reply.
pub struct Account {
    registration: Option<Registration>,
    transport: Arc<dyn Transport>,
    session: Mutex<Option<Session>>,
    blocked_until: Mutex<i64>,
    fence: Mutex<()>,
    epoch: AtomicU64,
}
impl Account {
    pub fn local(home: &Path) -> Self {
        Self::new(Registration::load(home).ok(), Arc::new(transport::Https))
    }
    fn new(registration: Option<Registration>, transport: Arc<dyn Transport>) -> Self {
        Self {
            registration,
            transport,
            session: Mutex::new(None),
            blocked_until: Mutex::new(0),
            fence: Mutex::new(()),
            epoch: AtomicU64::new(0),
        }
    }
    pub fn available(&self) -> bool {
        self.registration.is_some()
    }
    pub fn linked(&self) -> bool {
        self.session
            .try_lock()
            .is_ok_and(|s| s.as_ref().is_some_and(|s| s.epoch == self.generation()))
    }
    pub fn generation(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
    pub(crate) fn for_current<T>(
        &self,
        epoch: u64,
        account: &str,
        commit: impl FnOnce() -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let _guard = lock(&self.fence)?;
        let session = self.session.try_lock().map_err(|_| Failure::Cancelled)?;
        if self.generation() != epoch
            || !session
                .as_ref()
                .is_some_and(|s| s.epoch == epoch && s.account == account)
        {
            return Err(Failure::Identity.into());
        }
        commit()
    }
    pub fn sign_out(&self) {
        let _guard = self.fence.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut guard) = self.session.try_lock() {
            *guard = None
        }
    }
    fn send(&self, req: Request<'_>, at: i64) -> Result<Zeroizing<Vec<u8>>> {
        let user_agent = self
            .registration
            .as_ref()
            .ok_or(Failure::Registration)?
            .user_agent();
        let mut until = lock(&self.blocked_until)?;
        transport::receive(self.transport.as_ref(), &user_agent, req, at, &mut until)
    }
    fn endpoint(&self, at: i64) -> impl Fn(HttpRequest) -> Result<HttpResponse> + '_ {
        move |request| {
            if request.uri() != transport::TOKEN || request.method().as_str() != "POST" {
                return Err(Failure::Invalid);
            }
            let body = Zeroizing::new(request.into_body());
            let mut response = self.send(Request::Token(&body), at)?;
            crate::trade::strict_json(&response).map_err(|_| Failure::Invalid)?;
            let mut out = HttpResponse::new(std::mem::take(&mut *response));
            out.headers_mut().insert(
                "content-type",
                "application/json".parse().map_err(|_| Failure::Invalid)?,
            );
            Ok(out)
        }
    }
    fn grant(&self, grant: Grant, epoch: u64, cancel: &Cancel, at: i64) -> Result<()> {
        cancel.check()?;
        if self.generation() != epoch {
            return Err(Failure::Cancelled);
        }
        let reg = self.registration.as_ref().ok_or(Failure::Registration)?;
        let result = client(reg, &grant.redirect)?
            .exchange_code(grant.code)
            .set_pkce_verifier(grant.verifier)
            .add_extra_param("scope", SCOPE)
            .request(&self.endpoint(at))
            .map_err(clean_error)?;
        let session = Session::token(result, grant.redirect, epoch, at)?;
        let mut current = lock(&self.session)?;
        cancel.check()?;
        if self.generation() != epoch {
            return Err(Failure::Cancelled);
        }
        *current = Some(session);
        Ok(())
    }
    /// Called only from the player-selected sign-in action.
    pub fn link(&self, cancel: &Cancel) -> Result<Roster> {
        let registration = self.registration.as_ref().ok_or(Failure::Registration)?;
        cancel.check()?;
        let epoch = {
            let _guard = lock(&self.fence)?;
            self.epoch.fetch_add(1, Ordering::AcqRel) + 1
        };
        *lock(&self.session)? = None;
        let pending = Pending::begin(registration)?;
        cancel.check()?;
        pending.launch()?;
        let grant = pending.wait(cancel)?;
        self.grant(grant, epoch, cancel, storage::now())?;
        let result = self.roster_at(storage::now());
        if cancel.cancelled() || self.generation() != epoch {
            if self.generation() == epoch {
                self.sign_out()
            }
            return Err(Failure::Cancelled);
        }
        result
    }
    fn refresh(&self, old: &Session, at: i64) -> Result<Session> {
        let reg = self.registration.as_ref().ok_or(Failure::Registration)?;
        let token = RefreshToken::new(old.refresh.as_ref().ok_or(Failure::Expired)?.to_string());
        let reply = client(reg, &old.redirect)?
            .exchange_refresh_token(&token)
            .add_scope(Scope::new(SCOPE.into()))
            .request(&self.endpoint(at))
            .map_err(clean_error)?;
        let fresh = Session::token(reply, old.redirect.clone(), old.epoch, at)?;
        if fresh.account != old.account {
            return Err(Failure::Identity);
        }
        Ok(fresh)
    }
    fn read(
        &self,
        expected: Option<&str>,
        name: Option<&str>,
        at: i64,
    ) -> Result<(String, serde_json::Value)> {
        let epoch = self.generation();
        let mut active = lock(&self.session)?;
        let mut current = active.take().ok_or(Failure::Unlinked)?;
        if epoch != current.epoch || self.generation() != epoch {
            return Err(Failure::Cancelled);
        }
        let result = (|| {
            if expected.is_some_and(|s| s != current.account) {
                return Err(Failure::Identity);
            }
            if at >= current.expires - 10 {
                current = self.refresh(&current, at)?;
                if self.generation() != epoch {
                    return Err(Failure::Cancelled);
                }
            }
            let raw = self.send(
                Request::Characters {
                    bearer: &current.access,
                    character: name,
                },
                at,
            )?;
            let obj = crate::trade::strict_json(&raw).map_err(|_| Failure::Invalid)?;
            Ok((current.account.clone(), obj))
        })();
        if self.generation() != epoch {
            return Err(Failure::Cancelled);
        }
        if !matches!(
            result,
            Err(Failure::Expired | Failure::Scope | Failure::Forbidden | Failure::Identity)
        ) {
            *active = Some(current);
        }
        result
    }
    fn roster_at(&self, at: i64) -> Result<Roster> {
        let (account, raw) = self.read(None, None, at)?;
        Roster::parse(&account, &raw)
    }
    pub fn roster(&self) -> Result<Roster> {
        self.roster_at(storage::now())
    }
    pub fn download(&self, member: &Member) -> Result<Character> {
        member.validate()?;
        let (account, raw) =
            self.read(Some(&member.account), Some(&member.name), storage::now())?;
        Character::parse(&account, member, raw)
    }
}
fn clean_error(e: RequestTokenError<Failure, oauth2::basic::BasicErrorResponse>) -> Failure {
    match e {
        RequestTokenError::Request(f) => f,
        _ => Failure::Invalid,
    }
}
