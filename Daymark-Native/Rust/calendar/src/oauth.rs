//! Desktop authorization-code flow. The UI opens the system browser. Only
//! refresh tokens leave the request lifetime, for user-scoped OS protection.
use crate::sync::{Problem, Provider, Request, Result, Transport};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use form_urlencoded::{Serializer, parse};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Registration {
    pub client_id: String,
    pub client_secret: String,
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.client_secret.zeroize();
    }
}
impl Registration {
    pub fn google_file(bytes: &[u8]) -> Result<Self> {
        #[derive(Deserialize)]
        struct Download {
            installed: Registration,
        }
        if bytes.len() > 64 * 1024 {
            return Err(Problem::Registration);
        }
        let data: Download = serde_json::from_slice(bytes).map_err(|_| Problem::Registration)?;
        data.installed.check(Provider::Google)?;
        Ok(data.installed)
    }
    pub fn check(&self, provider: Provider) -> Result<()> {
        let valid = |s: &str| {
            !s.is_empty()
                && s.len() <= 500
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        match provider {
            Provider::Google
                if valid(&self.client_id)
                    && valid(&self.client_secret)
                    && self.client_id.ends_with(".apps.googleusercontent.com")
                    && !self.client_id.starts_with('.') =>
            {
                Ok(())
            }
            Provider::Microsoft
                if self.client_secret.is_empty()
                    && self.client_id.len() == 36
                    && Uuid::parse_str(&self.client_id).is_ok_and(|id| !id.is_nil()) =>
            {
                Ok(())
            }
            _ => Err(Problem::Registration),
        }
    }
}

const GOOGLE_SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";
const GRAPH_SCOPE: &str = "offline_access https://graph.microsoft.com/Calendars.Read";
fn random() -> Result<String> {
    let mut random = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *random).map_err(|_| Problem::Browser)?;
    Ok(URL_SAFE_NO_PAD.encode(random.as_slice()))
}
fn form(pairs: &[(&str, &str)]) -> String {
    Serializer::new(String::new())
        .extend_pairs(pairs.iter().copied())
        .finish()
}
struct Session {
    state: String,
    verifier: Zeroizing<String>,
    host: String,
}
impl Session {
    fn new(provider: Provider, port: u16) -> Result<Self> {
        let loopback = match provider {
            Provider::Google => "127.0.0.1",
            Provider::Microsoft => "localhost",
        };
        Ok(Self {
            state: random()?,
            verifier: Zeroizing::new(random()?),
            host: format!("{loopback}:{port}"),
        })
    }
    fn redirect(&self) -> String {
        format!("http://{}/", self.host)
    }
    fn url(&self, provider: Provider, client_id: &str, hint: Option<&str>) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
        let redirect = self.redirect();
        let mut params = vec![
            ("client_id", client_id),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("state", &self.state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ];
        let hint = hint.filter(|h| {
            h.len() <= 254
                && h.contains('@')
                && !h.chars().any(|c| c.is_whitespace() || c.is_control())
        });
        if let Some(email) = hint {
            params.push(("login_hint", email));
        }
        let base = match provider {
            Provider::Google => {
                params.extend([
                    ("scope", GOOGLE_SCOPE),
                    ("access_type", "offline"),
                    (
                        "prompt",
                        if hint.is_some() {
                            "consent"
                        } else {
                            "select_account consent"
                        },
                    ),
                ]);
                "https://accounts.google.com/o/oauth2/v2/auth"
            }
            Provider::Microsoft => {
                params.extend([("scope", GRAPH_SCOPE), ("response_mode", "query")]);
                if hint.is_none() {
                    params.push(("prompt", "select_account"));
                }
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
            }
        };
        format!("{base}?{}", form(&params))
    }
    fn callback(&self, headers: &str) -> Option<Result<Zeroizing<String>>> {
        let mut lines = headers.split("\r\n");
        let mut first = lines.next()?.split_whitespace();
        if first.next()? != "GET" {
            return None;
        }
        let query = first.next()?.strip_prefix("/?")?;
        if !matches!(first.next()?, "HTTP/1.1" | "HTTP/1.0") || first.next().is_some() {
            return None;
        }
        let mut hosts = lines
            .filter_map(|l| l.split_once(':'))
            .filter(|(name, _)| name.eq_ignore_ascii_case("Host"));
        if !hosts.next()?.1.trim().eq_ignore_ascii_case(&self.host) || hosts.next().is_some() {
            return None;
        }
        let mut state = None;
        let mut code = None;
        let mut error = None;
        for (k, v) in parse(query.as_bytes()) {
            let field = match &*k {
                "state" => &mut state,
                "code" => &mut code,
                "error" => &mut error,
                _ => continue,
            };
            if field.replace(v).is_some() {
                return None;
            }
        }
        if state.as_deref() != Some(self.state.as_str()) {
            return None;
        }
        if let Some(error) = error {
            return Some(Err(if error == "access_denied" {
                Problem::Declined
            } else {
                Problem::Registration
            }));
        }
        code.filter(|s| !s.is_empty())
            .map(|value| Ok(Zeroizing::new(value.into_owned())))
    }
    fn receive(&self, mut stream: TcpStream) -> Option<Result<Zeroizing<String>>> {
        if !stream.peer_addr().ok()?.ip().is_loopback() {
            return None;
        }
        stream
            .set_read_timeout(Some(Duration::from_millis(750)))
            .ok()?;
        stream
            .set_write_timeout(Some(Duration::from_millis(750)))
            .ok()?;
        let mut buf = Zeroizing::new([0_u8; 16 * 1024]);
        let mut size = 0;
        let started = Instant::now();
        while !buf[..size].windows(4).any(|w| w == b"\r\n\r\n") {
            if size == buf.len() || started.elapsed() > Duration::from_secs(2) {
                return None;
            }
            let n = stream.read(&mut buf[size..]).ok()?;
            if n == 0 {
                return None;
            }
            size += n;
        }
        let result = self.callback(std::str::from_utf8(&buf[..size]).ok()?);
        let (status, msg) = match &result {
            Some(Ok(_)) => (
                "200 OK",
                "Return to Daymark to finish connecting. You may close this tab.",
            ),
            Some(Err(_)) => ("200 OK", "Sign-in stopped. Return to Daymark to try again."),
            None => (
                "400 Bad Request",
                "This request did not match a pending Daymark sign-in.",
            ),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{msg}",
            msg.len()
        );
        result
    }
}

// The scope member may be omitted when it matches the request (RFC 6749
// section 5.1). If supplied, verify the grant before fetching a calendar or
// replacing a stored key. Do not accept a broader calendar permission.
fn check_scope(provider: Provider, scope: &str) -> Result<()> {
    let mut calendar = false;
    for word in scope.split_ascii_whitespace() {
        let value = if provider == Provider::Microsoft {
            word.strip_prefix("https://graph.microsoft.com/")
                .unwrap_or(word)
        } else {
            word
        };
        match (provider, value) {
            (Provider::Google, GOOGLE_SCOPE) | (Provider::Microsoft, "Calendars.Read") => {
                calendar = true
            }
            (_, "openid" | "profile" | "email" | "offline_access") => {}
            (
                Provider::Google,
                "https://www.googleapis.com/auth/userinfo.email"
                | "https://www.googleapis.com/auth/userinfo.profile",
            ) => {}
            (Provider::Microsoft, "User.Read") => {}
            _ => return Err(Problem::Permission),
        }
    }
    if calendar {
        Ok(())
    } else {
        Err(Problem::Permission)
    }
}

// Reject malformed values such as JSON null instead of treating them as
// the omitted (unchanged) scope case.
fn provided_scope<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub struct Grant {
    pub access: Zeroizing<String>,
    pub refresh: Zeroizing<String>,
}

fn exchange<'a>(
    transport: &impl Transport,
    provider: Provider,
    registration: &'a Registration,
    mut params: Vec<(&'a str, &'a str)>,
    previous: Option<&str>,
) -> Result<Grant> {
    registration.check(provider)?;
    transport.check()?;
    params.push(("client_id", &registration.client_id));
    match provider {
        Provider::Google => params.push(("client_secret", &registration.client_secret)),
        Provider::Microsoft => params.push(("scope", GRAPH_SCOPE)),
    }
    let payload = Zeroizing::new(form(&params));
    let response = transport.send(Request::Token {
        provider,
        form: &payload,
    })?;
    #[derive(Deserialize)]
    struct TokenReply {
        access_token: Option<String>,
        refresh_token: Option<String>,
        token_type: Option<String>,
        error: Option<String>,
        #[serde(default, deserialize_with = "provided_scope")]
        scope: Option<String>,
    }
    impl Drop for TokenReply {
        fn drop(&mut self) {
            if let Some(s) = &mut self.access_token {
                s.zeroize();
            }
            if let Some(s) = &mut self.refresh_token {
                s.zeroize();
            }
        }
    }
    if response.body.len() > 256 * 1024 {
        return Err(Problem::Response);
    }
    if !matches!(response.status, 400 | 401) {
        response.ensure_success()?;
    }
    let mut data: TokenReply = serde_json::from_slice(&response.body).map_err(|_| {
        if response.status == 401 {
            Problem::Registration
        } else {
            Problem::Response
        }
    })?;
    if response.status != 200 || data.error.is_some() {
        return Err(match data.error.as_deref() {
            Some("invalid_grant" | "interaction_required" | "consent_required") => Problem::SignIn,
            Some("access_denied") if previous.is_some() => Problem::Permission,
            Some("access_denied") => Problem::Declined,
            Some("invalid_scope" | "insufficient_scope") => Problem::Permission,
            Some("temporarily_unavailable" | "server_error") => Problem::Service(503),
            _ => Problem::Registration,
        });
    }
    if !data
        .token_type
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("Bearer"))
    {
        return Err(Problem::Response);
    }
    if let Some(scope) = data.scope.as_deref() {
        check_scope(provider, scope)?;
    }
    let usable = |s: &String| {
        !s.is_empty() && s.len() <= 64 * 1024 && s.bytes().all(|b| b.is_ascii_graphic())
    };
    if !data.access_token.as_ref().is_some_and(usable) {
        return Err(Problem::Response);
    }
    let access = Zeroizing::new(data.access_token.take().ok_or(Problem::Response)?);
    if data.refresh_token.is_none() {
        data.refresh_token = previous.map(str::to_owned);
    }
    if !data.refresh_token.as_ref().is_some_and(usable) {
        return Err(Problem::SignIn);
    }
    let refresh = Zeroizing::new(data.refresh_token.take().ok_or(Problem::SignIn)?);
    Ok(Grant { access, refresh })
}
pub fn refresh(
    transport: &impl Transport,
    provider: Provider,
    registration: &Registration,
    token: &str,
) -> Result<Grant> {
    if token.is_empty() {
        return Err(Problem::SignIn);
    }
    exchange(
        transport,
        provider,
        registration,
        vec![("grant_type", "refresh_token"), ("refresh_token", token)],
        Some(token),
    )
}
pub fn connect(
    transport: &impl Transport,
    provider: Provider,
    registration: &Registration,
    open: impl FnOnce(&str) -> Result<()>,
) -> Result<Grant> {
    connect_with_hint(transport, provider, registration, None, open)
}

pub fn connect_with_hint(
    transport: &impl Transport,
    provider: Provider,
    registration: &Registration,
    hint: Option<&str>,
    open: impl FnOnce(&str) -> Result<()>,
) -> Result<Grant> {
    registration.check(provider)?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| Problem::Browser)?;
    listener
        .set_nonblocking(true)
        .map_err(|_| Problem::Browser)?;
    let session = Session::new(
        provider,
        listener.local_addr().map_err(|_| Problem::Browser)?.port(),
    )?;
    transport.check()?;
    open(&session.url(provider, &registration.client_id, hint))?;
    let start = Instant::now();
    let code = loop {
        transport.check()?;
        if start.elapsed() >= Duration::from_secs(300) {
            return Err(Problem::Timeout);
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(result) = session.receive(stream) {
                    break result?;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(_) => return Err(Problem::Browser),
        }
    };
    drop(listener);
    exchange(
        transport,
        provider,
        registration,
        vec![
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &session.redirect()),
            ("code_verifier", &session.verifier),
        ],
        None,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hints_are_encoded_without_changing_redirect_or_scopes() {
        for provider in [Provider::Google, Provider::Microsoft] {
            let session = Session::new(provider, 41912).unwrap();
            let url = session.url(provider, "id", Some("day+week@example.test"));
            let params: std::collections::HashMap<_, _> =
                parse(url.split_once('?').unwrap().1.as_bytes()).collect();
            assert_eq!(params["login_hint"], "day+week@example.test");
            assert_eq!(params["redirect_uri"], session.redirect());
            assert_eq!(
                params["scope"],
                if provider == Provider::Google {
                    GOOGLE_SCOPE
                } else {
                    GRAPH_SCOPE
                }
            );
            assert!(!url.contains("select_account"));
            for bad in ["", "not-an-address", "bad\n@example.test"] {
                let url = session.url(provider, "id", Some(bad));
                assert!(!url.contains("login_hint"));
                assert!(url.contains("select_account"));
            }
        }
    }
}
