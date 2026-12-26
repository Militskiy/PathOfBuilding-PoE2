//! One loopback listener per consent request. No embedded password surface.
use super::{
    Failure, Registration, Result,
    transport::{AUTH, TOKEN},
};
use oauth2::{
    AuthType, AuthUrl, AuthorizationCode, Client, ClientId, CsrfToken, EndpointNotSet, EndpointSet,
    ExtraTokenFields, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    StandardRevocableToken, StandardTokenResponse, TokenUrl,
    basic::{
        BasicErrorResponse, BasicRevocationErrorResponse, BasicTokenIntrospectionResponse,
        BasicTokenType,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
pub(super) const SCOPE: &str = "account:characters";
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Extra {
    pub sub: String,
}
impl ExtraTokenFields for Extra {}
pub(super) type Response = StandardTokenResponse<Extra, BasicTokenType>;
type Base = Client<
    BasicErrorResponse,
    Response,
    BasicTokenIntrospectionResponse,
    StandardRevocableToken,
    BasicRevocationErrorResponse,
>;
type Flow = Client<
    BasicErrorResponse,
    Response,
    BasicTokenIntrospectionResponse,
    StandardRevocableToken,
    BasicRevocationErrorResponse,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointSet,
>;
pub(super) fn client(reg: &Registration, redirect: &str) -> Result<Flow> {
    Ok(Base::new(ClientId::new(reg.client_id.clone()))
        .set_auth_uri(AuthUrl::new(AUTH.into()).map_err(|_| Failure::Registration)?)
        .set_token_uri(TokenUrl::new(TOKEN.into()).map_err(|_| Failure::Registration)?)
        .set_auth_type(AuthType::RequestBody)
        .set_redirect_uri(
            RedirectUrl::new(redirect.to_owned()).map_err(|_| Failure::Registration)?,
        ))
}
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release)
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub(super) fn check(&self) -> Result<()> {
        if self.cancelled() {
            Err(Failure::Cancelled)
        } else {
            Ok(())
        }
    }
}
pub(super) struct Grant {
    pub code: AuthorizationCode,
    pub verifier: PkceCodeVerifier,
    pub redirect: String,
}
pub(super) struct Pending {
    listener: Option<TcpListener>,
    url: url::Url,
    host: String,
    path: String,
    redirect: String,
    state: CsrfToken,
    verifier: Option<PkceCodeVerifier>,
    expires: Instant,
}
impl Pending {
    pub fn begin(reg: &Registration) -> Result<Self> {
        reg.check()?;
        let listener = reg
            .ports
            .iter()
            .find_map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).ok())
            .ok_or(Failure::Occupied)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| Failure::Occupied)?;
        let port = listener.local_addr().map_err(|_| Failure::Occupied)?.port();
        let host = format!("{}:{port}", reg.host);
        let redirect = format!("http://{host}{}", reg.path);
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state) = client(reg, &redirect)?
            .authorize_url(|| CsrfToken::new_random_len(32))
            .add_scope(Scope::new(SCOPE.into()))
            .set_pkce_challenge(challenge)
            .url();
        let path = if reg.path.is_empty() {
            "/".into()
        } else {
            reg.path.clone()
        };
        Ok(Self {
            listener: Some(listener),
            url,
            host,
            path,
            redirect,
            state,
            verifier: Some(verifier),
            expires: Instant::now() + Duration::from_secs(150),
        })
    }
    pub fn launch(&self) -> Result<()> {
        webbrowser::open(self.url.as_str()).map_err(|_| Failure::Browser)
    }
    fn callback(&mut self, request: &str, now: Instant) -> Result<Grant> {
        self.listener.take().ok_or(Failure::Consumed)?;
        let verifier = self.verifier.take().ok_or(Failure::Consumed)?;
        if now >= self.expires {
            return Err(Failure::Timeout);
        }
        let mut lines = request.split("\r\n");
        let mut first = lines.next().ok_or(Failure::Callback)?.split(' ');
        if first.next() != Some("GET") {
            return Err(Failure::Callback);
        }
        let target = first.next().ok_or(Failure::Callback)?;
        if !matches!(first.next(), Some("HTTP/1.1" | "HTTP/1.0"))
            || first.next().is_some()
            || target.contains('#')
            || !target.is_ascii()
        {
            return Err(Failure::Callback);
        }
        let mut host = None;
        for line in lines.take_while(|line| !line.is_empty()) {
            let (key, value) = line.split_once(':').ok_or(Failure::Callback)?;
            if key.eq_ignore_ascii_case("host") && host.replace(value.trim()).is_some() {
                return Err(Failure::Callback);
            }
        }
        let (path, params) = target.split_once('?').ok_or(Failure::Callback)?;
        if host != Some(&self.host) || path != self.path {
            return Err(Failure::Callback);
        }
        let mut state = None;
        let mut code = None;
        let mut error = None;
        for (k, v) in url::form_urlencoded::parse(params.as_bytes()) {
            let field = match k.as_ref() {
                "state" => &mut state,
                "code" => &mut code,
                "error" => &mut error,
                "error_description" | "error_uri" => continue,
                _ => return Err(Failure::Callback),
            };
            if field.replace(v).is_some() {
                return Err(Failure::Callback);
            }
        }
        if state.as_deref() != Some(self.state.secret().as_str()) {
            return Err(Failure::State);
        }
        if error.is_some() && code.is_some() {
            return Err(Failure::Callback);
        }
        if error.is_some() {
            return Err(Failure::Denied);
        }
        let value = code
            .filter(|s| !s.is_empty() && s.len() <= 2048 && s.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or(Failure::Callback)?;
        Ok(Grant {
            code: AuthorizationCode::new(value.into_owned()),
            verifier,
            redirect: self.redirect.clone(),
        })
    }
    pub(super) fn wait(mut self, cancel: &Cancel) -> Result<Grant> {
        loop {
            cancel.check()?;
            if Instant::now() >= self.expires {
                return Err(Failure::Timeout);
            }
            match self.listener.as_ref().ok_or(Failure::Consumed)?.accept() {
                Ok((mut stream, peer)) => {
                    if !peer.ip().is_loopback() {
                        return Err(Failure::Callback);
                    }
                    let raw = read_header(&mut stream, cancel, self.expires)?;
                    let outcome = self.callback(
                        std::str::from_utf8(&raw).map_err(|_| Failure::Callback)?,
                        Instant::now(),
                    );
                    let (status, response) = if outcome.is_ok() {
                        (
                            "200 OK",
                            "Return to PoE2 Optimizer to finish linking. You can close this tab.",
                        )
                    } else {
                        (
                            "400 Bad Request",
                            "Authorization did not complete. Return to the application.",
                        )
                    };
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n\r\n{response}",
                        response.len()
                    );
                    cancel.check()?;
                    return outcome;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(40))
                }
                Err(_) => return Err(Failure::Callback),
            }
        }
    }
}
fn read_header(
    stream: &mut TcpStream,
    cancel: &Cancel,
    expires: Instant,
) -> Result<Zeroizing<Vec<u8>>> {
    stream
        .set_nonblocking(false)
        .map_err(|_| Failure::Callback)?;
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .map_err(|_| Failure::Callback)?;
    let deadline = expires.min(Instant::now() + Duration::from_secs(3));
    let mut bytes = Zeroizing::new(Vec::new());
    let mut buffer = Zeroizing::new([0u8; 1024]);
    while bytes.len() < 8192 {
        cancel.check()?;
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        match stream.read(&mut buffer[..]) {
            Ok(0) => return Err(Failure::Callback),
            Ok(n) => {
                bytes.extend_from_slice(&buffer[..n]);
                if bytes.len() > 8192 {
                    return Err(Failure::Callback);
                }
                if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    return Ok(bytes);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return Err(Failure::Callback),
        }
    }
    Err(Failure::Callback)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    fn local() -> Registration {
        Registration {
            client_id: "synthetic".into(),
            ports: vec![0],
            ..Registration::fork()
        }
    }
    fn request(p: &Pending, params: &str) -> String {
        format!(
            "GET {}?state={}&{} HTTP/1.1\r\nHost: {}\r\n\r\n",
            p.path,
            p.state.secret(),
            params,
            p.host
        )
    }

    #[test]
    fn loopback_returns_once_to_this_process() {
        let mut p = Pending::begin(&local()).unwrap();
        let other = Pending::begin(&local()).unwrap();
        assert_ne!(other.state.secret(), p.state.secret());
        let fields = p.url.query_pairs().collect::<BTreeMap<_, _>>();
        assert_eq!(fields["scope"], SCOPE);
        assert_eq!(fields["response_type"], "code");
        assert_eq!(fields["redirect_uri"], p.redirect);
        assert_eq!(fields["code_challenge_method"], "S256");
        assert_ne!(
            fields["code_challenge"],
            other
                .url
                .query_pairs()
                .find(|(k, _)| k == "code_challenge")
                .unwrap()
                .1
        );
        assert!(!p.url.as_str().contains("verifier"));
        let challenge = fields["code_challenge"].to_string();
        let msg = request(&p, "code=synthetic%2Btest");
        let grant = p.callback(&msg, Instant::now()).unwrap();
        assert_eq!(grant.code.secret(), "synthetic+test");
        assert_eq!(
            PkceCodeChallenge::from_code_verifier_sha256(&grant.verifier).as_str(),
            challenge
        );
        assert_eq!(
            p.callback(&msg, Instant::now()).err(),
            Some(Failure::Consumed)
        );
    }
    #[test]
    fn wrong_method_host_path_state_and_repeated_parameters_fail_closed() {
        for n in 0..8 {
            let mut p = Pending::begin(&local()).unwrap();
            let base = request(&p, "code=synthetic");
            let (msg, err) = match n {
                0 => (base.replace("GET", "POST"), Failure::Callback),
                1 => (base.replace(&p.host, "localhost:9"), Failure::Callback),
                2 => (base.replace("/?", "/wrong?"), Failure::Callback),
                3 => (
                    base.replace(p.state.secret(), "not-current"),
                    Failure::State,
                ),
                4 => (request(&p, "code=one&code=two"), Failure::Callback),
                5 => (request(&p, "error=access_denied"), Failure::Denied),
                6 => (request(&p, "error=denied&code=other"), Failure::Callback),
                _ => (
                    base.replace("Host:", "Host: bad\r\nHost:"),
                    Failure::Callback,
                ),
            };
            assert_eq!(p.callback(&msg, Instant::now()).err(), Some(err));
            assert!(p.listener.is_none());
        }
    }
    #[test]
    fn short_lived_listener_handles_real_local_http_and_closes() {
        let p = Pending::begin(&local()).unwrap();
        let addr = p.listener.as_ref().unwrap().local_addr().unwrap();
        assert!(addr.ip().is_loopback());
        assert_eq!(
            Pending::begin(&Registration {
                ports: vec![addr.port()],
                ..local()
            })
            .err()
            .map(|e| e.to_string()),
            Some(Failure::Occupied.to_string())
        );
        let msg = request(&p, "code=synthetic-marker");
        let t = std::thread::spawn(move || {
            let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            s.write_all(msg.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            assert!(out.starts_with("HTTP/1.1 200 OK"));
            assert!(!out.contains("synthetic-marker") && !out.contains("state="));
        });
        let result = p.wait(&Cancel::default()).unwrap();
        assert_eq!(result.code.secret(), "synthetic-marker");
        t.join().unwrap();

        let cancelled = Cancel::default();
        cancelled.cancel();
        assert_eq!(
            Pending::begin(&local()).unwrap().wait(&cancelled).err(),
            Some(Failure::Cancelled)
        );
        let mut p = Pending::begin(&local()).unwrap();
        p.expires = Instant::now();
        assert_eq!(p.wait(&Cancel::default()).err(), Some(Failure::Timeout));
    }
}
