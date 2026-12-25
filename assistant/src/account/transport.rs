//! Only the official token endpoint and authenticated PoE2 character reads.
//! Transport errors never return response text, URLs, headers or form bodies.
use super::{Failure, Result};
use reqwest::{blocking::Client, redirect::Policy};
use std::{
    collections::BTreeMap,
    io::Read,
    time::{Duration, UNIX_EPOCH},
};
use zeroize::Zeroizing;

pub(super) const AUTH: &str = "https://www.pathofexile.com/oauth/authorize";
pub(super) const TOKEN: &str = "https://www.pathofexile.com/oauth/token";
pub(super) const CHARACTERS: &str = "https://api.pathofexile.com/character/poe2";
pub(super) const BODY_LIMIT: usize = 4 * 1024 * 1024;
pub(super) enum Request<'a> {
    Token(&'a [u8]),
    Characters {
        bearer: &'a str,
        character: Option<&'a str>,
    },
}
impl Request<'_> {
    pub(super) fn url(&self) -> String {
        match self {
            Self::Token(_) => TOKEN.into(),
            Self::Characters {
                character: None, ..
            } => CHARACTERS.into(),
            Self::Characters {
                character: Some(name),
                ..
            } => format!("{CHARACTERS}/{}", crate::trade::segment(name)),
        }
    }
    fn limit(&self) -> usize {
        if matches!(self, Self::Token(_)) {
            32 * 1024
        } else {
            BODY_LIMIT
        }
    }
}
pub(super) struct Response {
    pub code: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Zeroizing<Vec<u8>>,
}
pub(super) trait Transport: Send + Sync {
    fn send(&self, user_agent: &str, request: Request<'_>) -> Result<Response>;
    fn received(&self, started: i64) -> i64 {
        started
    }
}
pub(super) struct Https;
impl Transport for Https {
    fn received(&self, started: i64) -> i64 {
        started.max(crate::storage::now() + 1)
    }
    fn send(&self, user_agent: &str, request: Request<'_>) -> Result<Response> {
        let client = Client::builder()
            .https_only(true)
            .user_agent(user_agent)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .build()
            .map_err(|_| Failure::Network)?;
        let url = request.url();
        let limit = request.limit();
        let builder = match request {
            Request::Token(form) => client
                .post(url)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(form.to_owned()),
            Request::Characters { bearer, .. } => client.get(url).bearer_auth(bearer),
        };
        let response = builder
            .header("Accept", "application/json")
            .send()
            .map_err(|_| Failure::Network)?;
        let code = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(k, v)| {
                let k = k.as_str();
                (k.starts_with("x-rate-limit-") || k == "retry-after")
                    .then(|| Some((k.to_owned(), v.to_str().ok()?.to_owned())))?
            })
            .collect();
        let mut body = Zeroizing::new(Vec::new());
        if code == 200 {
            response
                .take(limit as u64 + 1)
                .read_to_end(&mut body)
                .map_err(|_| Failure::Network)?;
            if body.len() > limit {
                return Err(Failure::Invalid);
            }
        }
        Ok(Response {
            code,
            headers,
            body,
        })
    }
}
/// Honor both explicit penalties and exhausted request windows. Do not retry in a loop.
pub fn delay(headers: &BTreeMap<String, String>, at: i64) -> u64 {
    let mut seconds = 0;
    for (name, value) in headers {
        let key = name.to_ascii_lowercase();
        if key == "retry-after" {
            if let Some(wait) = value.trim().parse::<u64>().ok().or_else(|| {
                let date = httpdate::parse_http_date(value)
                    .ok()?
                    .duration_since(UNIX_EPOCH)
                    .ok()?
                    .as_secs();
                Some(date.saturating_sub(at.max(0) as u64))
            }) {
                seconds = seconds.max(wait)
            }
        } else if key.starts_with("x-rate-limit-") && key.ends_with("-state") {
            let rule = key.trim_end_matches("-state");
            let limits = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(rule))
                .map(|(_, v)| v.as_str())
                .unwrap_or_default();
            for state in value.split(',') {
                let Some([used, window, penalty]) = triple(state) else {
                    continue;
                };
                seconds = seconds.max(penalty);
                if limits
                    .split(',')
                    .filter_map(triple)
                    .any(|[max, span, _]| span == window && used >= max)
                {
                    seconds = seconds.max(window)
                }
            }
        }
    }
    seconds
}
fn triple(s: &str) -> Option<[u64; 3]> {
    let mut fields = s.trim().split(':');
    Some([
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    ])
}
pub(super) fn receive(
    api: &dyn Transport,
    agent: &str,
    req: Request<'_>,
    at: i64,
    blocked_until: &mut i64,
) -> Result<Zeroizing<Vec<u8>>> {
    if *blocked_until > at {
        return Err(Failure::Throttled((*blocked_until - at) as u64));
    }
    let max = req.limit();
    let token = matches!(req, Request::Token(_));
    let response = api.send(agent, req)?;
    let received = api.received(at);
    let seconds = delay(&response.headers, received);
    let seconds = if response.code == 429 && seconds == 0 {
        60
    } else {
        seconds
    };
    if seconds > 0 {
        *blocked_until = received.saturating_add(seconds.min(i64::MAX as u64) as i64);
    }
    match response.code {
        200 if response.body.len() <= max => Ok(response.body),
        429 => Err(Failure::Throttled(seconds)),
        401 => Err(Failure::Expired),
        403 => Err(Failure::Forbidden),
        404 => Err(Failure::Missing),
        400 if token => Err(Failure::Expired),
        500..=599 => Err(Failure::Network),
        _ => Err(Failure::Invalid),
    }
}
