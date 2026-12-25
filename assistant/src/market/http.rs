//! Public, bounded GET requests. No cookie store, authorization, proxy
//! discovery, redirects, automatic retries, equipment URLs or player data.
use super::{
    exchange::{GGG, HISTORY},
    label,
};
use crate::{account, pack, storage, trade};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{blocking::Client, redirect::Policy};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read, path::Path, time::Duration};
use url::Url;

pub const NINJA: &str = "poe.ninja";
pub const SCOUT: &str = "POE2 Scout";
pub const UNIQUES: [&str; 8] = [
    "UniqueWeapons",
    "UniqueArmours",
    "UniqueAccessories",
    "UniqueFlasks",
    "UniqueCharms",
    "UniqueJewels",
    "UniqueSanctumRelics",
    "UniqueTablets",
];
pub const EXCHANGE: [&str; 15] = [
    "Currency",
    "Fragments",
    "Abyss",
    "UncutGems",
    "LineageSupportGems",
    "Essences",
    "SoulCores",
    "Idols",
    "Runes",
    "Ritual",
    "Expedition",
    "Delirium",
    "Breach",
    "Verisium",
    "Forgemarks",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Feed {
    Hour(i64),
    Category(&'static str),
    Scout,
}
impl Feed {
    pub fn provider(self) -> &'static str {
        match self {
            Self::Hour(_) => GGG,
            Self::Category(_) => NINJA,
            Self::Scout => SCOUT,
        }
    }
    pub fn category(self) -> &'static str {
        match self {
            Self::Hour(_) => HISTORY,
            Self::Category(v) => v,
            Self::Scout => SCOUT,
        }
    }
    fn limit(self) -> usize {
        match self {
            Self::Hour(_) => 32 << 20,
            Self::Category(_) => 8 << 20,
            Self::Scout => 64 << 10,
        }
    }
    fn target(self, relay: Option<&Relay>, league: &str) -> Result<String> {
        valid_league(league)?;
        match self {
            Self::Hour(end) => {
                ensure!(end >= 3600 && end % 3600 == 0, "Invalid exchange hour");
                Ok(format!(
                    "https://web.poecdn.com/api/currency-exchange/poe2/{}",
                    end - 3600
                ))
            }
            Self::Scout => Ok(format!(
                "https://api.poe2scout.com/poe2/Leagues/{}/ReferenceCurrencies",
                trade::segment(league)
            )),
            Self::Category(category) => {
                let relay = relay
                    .context("Configure the operator's economy relay or import a saved snapshot")?;
                let kind = if UNIQUES.contains(&category) {
                    "stash/current/item/overview"
                } else {
                    ensure!(EXCHANGE.contains(&category), "Unsupported category");
                    "exchange/current/overview"
                };
                let id = relay.leagues.get(league).map_or(league, String::as_str);
                valid_league(id)?;
                Ok(format!(
                    "{}/poe2/api/economy/{kind}?league={}&type={category}",
                    relay.origin.trim_end_matches('/'),
                    trade::segment(id)
                ))
            }
        }
    }
}
pub fn valid_league(league: &str) -> Result<()> {
    trade::league(league)?;
    ensure!(
        !league.contains('%'),
        "Supply a league name without URL escapes"
    );
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Relay {
    origin: String,
    #[serde(default)]
    leagues: BTreeMap<String, String>,
}
impl Relay {
    fn load(home: &Path) -> Result<Option<Self>> {
        let file = home.join("market-relay.json");
        if !file.try_exists()? {
            return Ok(None);
        }
        let mut r: Self = serde_json::from_slice(&pack::read_bounded(&file, 64 * 1024)?)
            .context("Invalid market relay configuration")?;
        let url = Url::parse(&r.origin).context("Invalid market relay origin")?;
        let domain = url.domain().context("Supply an HTTPS relay domain")?;
        ensure!(
            url.scheme() == "https"
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && domain.contains('.')
                && !domain.ends_with('.')
                && ![
                    "poe.ninja",
                    "localhost",
                    "local",
                    "pathofexile.com",
                    "poecdn.com",
                    "pathofexile2.com",
                    "poe2scout.com"
                ]
                .iter()
                .any(|name| domain == *name || domain.ends_with(&format!(".{name}"))),
            "Use the operator's HTTPS origin without paths, credentials or parameters"
        );
        r.origin = url.origin().ascii_serialization();
        Ok(Some(r))
    }
}
pub(crate) struct Response {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub bytes: Vec<u8>,
}
pub(crate) trait Transport {
    fn request(&self, feed: Feed, league: &str, etag: Option<&str>) -> Result<Response>;
    fn now(&self, start: i64) -> i64 {
        start
    }
}
pub(crate) struct Public {
    client: Client,
    relay: Result<Option<Relay>>,
}
impl Public {
    pub fn new(home: &Path) -> Result<Self> {
        let client = Client::builder()
            .user_agent(account::Registration::fork().user_agent())
            .https_only(true)
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .build()?;
        Ok(Self {
            client,
            relay: Relay::load(home),
        })
    }
}
impl Transport for Public {
    fn now(&self, start: i64) -> i64 {
        storage::now().max(start)
    }
    fn request(&self, feed: Feed, league: &str, etag: Option<&str>) -> Result<Response> {
        ensure!(
            !league.eq_ignore_ascii_case("demo"),
            "Choose a trade league. Demo stays offline."
        );
        let relay = if matches!(feed, Feed::Category(_)) {
            self.relay
                .as_ref()
                .map_err(|_| anyhow::anyhow!("Check market-relay.json"))?
                .as_ref()
        } else {
            None
        };
        let url = feed.target(relay, league)?;
        let mut request = self.client.get(url).header("Accept", "application/json");
        if feed == Feed::Scout {
            request = request.timeout(Duration::from_secs(10))
        }
        if let Some(tag) = etag {
            request = request.header("If-None-Match", tag);
        }
        let response = request
            .send()
            .map_err(|_| anyhow::anyhow!("Provider unavailable"))?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, v)| {
                let key = name.as_str();
                (matches!(
                    key,
                    "cache-control" | "etag" | "age" | "expires" | "retry-after"
                ) || key.starts_with("x-rate-limit-"))
                .then(|| v.to_str().ok().map(|s| (key.to_owned(), s.to_owned())))
                .flatten()
            })
            .collect();
        let mut bytes = vec![];
        if status == 200 {
            let length = response.content_length();
            ensure!(
                length.is_none_or(|v| v <= feed.limit() as u64),
                "Provider response too large"
            );
            response
                .take(feed.limit() as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| anyhow::anyhow!("Incomplete provider data"))?;
            ensure!(
                bytes.len() <= feed.limit() && length.is_none_or(|v| v == bytes.len() as u64),
                "Incomplete or oversized provider data"
            );
        }
        Ok(Response {
            status,
            headers,
            bytes,
        })
    }
}
#[derive(Debug)]
pub(crate) struct Checked {
    pub body: Option<serde_json::Value>,
    pub etag: Option<String>,
    pub expires: i64,
    pub at: i64,
}
#[derive(Debug)]
pub(crate) struct InvalidValidator;
impl std::fmt::Display for InvalidValidator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mismatched cache validator")
    }
}
impl std::error::Error for InvalidValidator {}
fn tag(value: &str) -> bool {
    let tag = value.strip_prefix("W/").unwrap_or(value);
    value.len() <= 256
        && tag
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .is_some_and(|s| s.bytes().all(|b| b == 33 || (35..127).contains(&b)))
}
fn expiry(feed: Feed, headers: &BTreeMap<String, String>, at: i64) -> Result<i64> {
    let mut seconds = match feed {
        Feed::Category(category) if EXCHANGE.contains(&category) => 600,
        _ => 300,
    };
    if let Some(v) = headers
        .get("expires")
        .and_then(|v| httpdate::parse_http_date(v).ok())
        .and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
    {
        seconds = seconds.max((v.as_secs().min(i64::MAX as u64) as i64).saturating_sub(at));
    }
    let age = headers
        .get("age")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_default()
        .max(0);
    if let Some(directives) = headers.get("cache-control") {
        for raw in directives.split(',') {
            let token = raw.trim().to_ascii_lowercase();
            ensure!(token != "no-store", "Provider disallowed storage");
            if let Some(v) = token.strip_prefix("max-age=") {
                let n = v
                    .trim_matches('"')
                    .parse::<i64>()
                    .context("Invalid cache lifetime")?;
                seconds = seconds.max(n.saturating_sub(age))
            }
        }
    }
    Ok(at.saturating_add(seconds))
}
pub(crate) fn fetch(
    db: &Connection,
    api: &dyn Transport,
    feed: Feed,
    league: &str,
    at: i64,
    etag: Option<&str>,
) -> Result<Checked> {
    let provider = feed.provider();
    let now = api.now(at);
    let next: Option<i64> = db
        .query_row(
            "SELECT resume FROM market_pauses WHERE provider=?",
            [provider],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(next) = next.filter(|n| *n > now) {
        bail!("Rate limited. Retry in {} seconds", next - now)
    }
    let sent = etag.filter(|v| tag(v));
    let response = api.request(feed, league, sent)?;
    let checked = api.now(now);
    let mut pause = account::delay(&response.headers, checked);
    if response.status == 429 && pause == 0 {
        pause = 60
    }
    if pause > 0 {
        db.execute("INSERT INTO market_pauses VALUES(?,?) ON CONFLICT(provider) DO UPDATE SET resume=max(resume,excluded.resume)",
        params![provider,checked.saturating_add(pause.min(i64::MAX as u64)as i64)])?;
    }
    let body = match response.status {
        304 if sent.is_some() => {
            if let Some(validator) = response.headers.get("etag") {
                ensure!(
                    tag(validator)
                        && sent.is_some_and(|old| old.trim_start_matches("W/")
                            == validator.trim_start_matches("W/")),
                    InvalidValidator
                )
            }
            None
        }
        429 => bail!("HTTP 429. Retry in {pause} seconds"),
        200 => {
            ensure!(response.bytes.len() <= feed.limit(), "Response too large");
            Some(
                trade::strict_json(&response.bytes)
                    .map_err(|_| anyhow::anyhow!("Invalid provider JSON"))?,
            )
        }
        status => bail!("Provider returned HTTP {status}"),
    };
    let etag = response
        .headers
        .get("etag")
        .filter(|v| tag(v))
        .cloned()
        .or_else(|| {
            if body.is_none() {
                sent.map(str::to_owned)
            } else {
                None
            }
        });
    Ok(Checked {
        body,
        etag,
        expires: expiry(feed, &response.headers, checked)?,
        at: checked,
    })
}
pub(crate) fn dated(data: &serde_json::Value, league: &str, at: i64) -> Result<i64> {
    valid_league(league)?;
    ensure!(
        data["league"] == league,
        "Snapshot belongs to another league"
    );
    let stamp = storage::parse_time(label(&data["observed_at"])?)?;
    ensure!((0..=at).contains(&stamp), "Invalid snapshot date");
    Ok(stamp)
}
