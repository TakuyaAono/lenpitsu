//! ChatGPT. Uses the user's own ChatGPT plan, through a login in the browser (Sign in with ChatGPT).
//!
//! The rules follow the public documents of OpenAI (developers.openai.com/siwc/token-sharing-open-source).
//! The development kit is neither used nor copied. The login information is kept only in an encrypted file,
//! and is not put into error messages or records.

use std::fs::File;
use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;

use crate::http::{Cancel, HttpError, Request, fetch, send};
use crate::login::{self, Page, Waiting};
use crate::{AskError, Asker, Model, Question, SendsTo, SignIn, form, jwt, now, secret};

/// The page that shows the usage.
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";

/// The name used only for the first registration.
const NEW_CLIENT: &str = "dynamic_agent_client";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Permission to use the plan.
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const PORT: u16 = 1455;
/// Renew this long before the expiry (seconds).
const EARLY: u64 = 300;
/// The limit of the length of a reply (bytes).
const MAX_ANSWER: usize = 4 * 1024 * 1024;
const MAX_REPLY: usize = 1024 * 1024;

/// Where to connect. Tests replace it with a mock server on this PC.
#[derive(Clone, Debug)]
pub struct Servers {
    /// Where to log in.
    pub issuer: String,
    /// Where to ask.
    pub api: String,
}

impl Default for Servers {
    fn default() -> Self {
        Self { issuer: "https://auth.openai.com".into(), api: "https://api.openai.com/v1".into() }
    }
}

/// What is kept on the PC. It has no `Debug` (so that it does not get into logs).
#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// The name of this PC (never changed once decided; not a secret).
    host: String,
    #[serde(default)]
    client: Option<String>,
    #[serde(default)]
    tokens: Option<Tokens>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    /// When it expires (seconds since 1970).
    until: u64,
    sub: String,
    email: String,
}

/// The reply with the tokens.
#[derive(Deserialize)]
struct Issued {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Clone)]
struct Inner {
    /// The name of the app that asks.
    app: String,
    servers: Servers,
    file: PathBuf,
}

/// The way to ask ChatGPT.
pub struct ChatGpt {
    inner: Inner,
    /// The person who is logged in, and the models that person can use.
    models: Mutex<Option<(String, Vec<Model>)>>,
}

fn net(e: HttpError) -> AskError {
    match e {
        HttpError::Cancelled => AskError::Cancelled,
        HttpError::Network(s) => AskError::Offline(s),
    }
}

fn disk(e: io::Error) -> AskError {
    AskError::Other(e.to_string())
}

/// Decides the reason from the number and the name of the error.
fn refused(status: u32, code: &str) -> AskError {
    match code {
        "subscription_sharing_usage_limit_exceeded" => AskError::Limit,
        "subscription_sharing_user_not_eligible" => AskError::Plan,
        "subscription_sharing_invalid_user" => AskError::Session,
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" | "server_is_overloaded" | "rate_limit_exceeded" => AskError::Busy,
        "chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context" => AskError::Scope,
        "context_length_exceeded" => AskError::TooLong,
        "model_not_found" => AskError::NoModel,
        _ => match status {
            401 => AskError::Session,
            429 | 500..=599 => AskError::Busy,
            0 if code.is_empty() => AskError::Other("unknown error".into()),
            0 => AskError::Other(code.into()),
            _ if code.is_empty() => AskError::Other(format!("HTTP {status}")),
            _ => AskError::Other(format!("HTTP {status} {code}")),
        },
    }
}

/// The name of the error. The message is not used (there is no knowing what the other side puts in it).
fn code_of(v: &Value) -> String {
    let e = &v["error"];
    let code = [&e["code"], &v["code"], &e["type"], e].into_iter().find_map(|c| c.as_str()).unwrap_or("");
    plain(code)
}

/// Leaves only the letters used in names.
fn plain(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).take(80).collect()
}

fn failed(status: u32, body: &[u8]) -> AskError {
    refused(status, &serde_json::from_slice::<Value>(body).map(|v| code_of(&v)).unwrap_or_default())
}

impl Inner {
    /// Uses the saved information without overlapping with other windows of the same app.
    fn locked<T>(&self, work: impl FnOnce(&mut Saved) -> Result<T, AskError>) -> Result<T, AskError> {
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d).map_err(disk)?;
        }
        let lock = File::create(self.file.with_extension("lock")).map_err(disk)?;
        lock.lock().map_err(disk)?;
        // What cannot be read (such as a copy from another PC) is treated as not logged in
        let mut saved: Saved = self.read().unwrap_or_default();
        work(&mut saved)
    }

    fn read(&self) -> Option<Saved> {
        serde_json::from_slice(&secret::load(&self.file).ok()??).ok()
    }

    fn write(&self, s: &Saved) -> Result<(), AskError> {
        secret::save(&self.file, &serde_json::to_vec(s).map_err(|_| AskError::Other("save".into()))?).map_err(disk)
    }

    fn token_url(&self) -> String {
        format!("{}/api/accounts/oauth/token", self.servers.issuer)
    }

    fn post(&self, url: &str, pairs: &[(&str, &str)], cancel: &Cancel) -> Result<(u32, Vec<u8>), AskError> {
        let headers = [("Content-Type", "application/x-www-form-urlencoded"), ("Accept", "application/json")];
        fetch(&Request { agent: &self.app, method: "POST", url, headers: &headers, body: form(pairs).as_bytes() }, MAX_REPLY, cancel).map_err(net)
    }

    fn get(&self, url: &str, cancel: &Cancel) -> Result<Value, AskError> {
        let (status, body) = fetch(&Request { agent: &self.app, method: "GET", url, headers: &[("Accept", "application/json")], body: b"" }, MAX_REPLY, cancel).map_err(net)?;
        if status != 200 {
            return Err(failed(status, &body));
        }
        serde_json::from_slice(&body).map_err(|_| AskError::Other("the answer is not JSON".into()))
    }

    /// The directory that the issuer publishes.
    fn discovery(&self, key: &str, cancel: &Cancel) -> Result<String, AskError> {
        let v = self.get(&format!("{}/.well-known/openid-configuration", self.servers.issuer), cancel)?;
        let url = v[key].as_str().unwrap_or("");
        // Does not go to other hosts
        let own = url.strip_prefix(self.servers.issuer.as_str()).is_some_and(|r| r.starts_with('/'));
        if own { Ok(url.into()) } else { Err(AskError::Other(format!("no {key}"))) }
    }

    /// An access token that can be used. Renewed if it is close to its expiry. `old` is the token that was
    /// refused (if it is the same, it is renewed even before its expiry).
    fn access(&self, old: Option<&str>, cancel: &Cancel) -> Result<(String, String), AskError> {
        self.locked(|saved| {
            let t = saved.tokens.clone().ok_or(AskError::Session)?;
            if t.until > now() + EARLY && old != Some(t.access.as_str()) {
                return Ok((t.access, t.sub));
            }
            let client = saved.client.clone().ok_or(AskError::Session)?;
            let pairs = [("grant_type", "refresh_token"), ("client_id", &client), ("refresh_token", &t.refresh), ("resource", &self.servers.api)];
            // When a new token arrives, the old one stops working. So this is not interrupted, and what
            // arrives is always kept
            let (status, body) = self.post(&self.token_url(), &pairs, &Cancel::new())?;
            if status != 200 {
                let code = serde_json::from_slice::<Value>(&body).map(|v| code_of(&v)).unwrap_or_default();
                let over = ["invalid_grant", "invalid_refresh_token", "token_expired", "refresh_token_expired", "refresh_token_invalidated", "refresh_token_reused"];
                if over.contains(&code.as_str()) {
                    saved.tokens = None;
                    self.write(saved)?;
                    return Err(AskError::Session);
                }
                // It is not deleted unless the other side clearly says that it has expired
                return Err(match refused(status, &code) {
                    AskError::Session => AskError::Other(format!("HTTP {status} {code}")),
                    e => e,
                });
            }
            let new: Issued = serde_json::from_slice(&body).map_err(|_| AskError::Other("the answer is not a token".into()))?;
            let next = Tokens {
                access: new.access_token,
                refresh: new.refresh_token.unwrap_or(t.refresh),
                until: now() + new.expires_in.unwrap_or(3600),
                ..t
            };
            saved.tokens = Some(next.clone());
            self.write(saved)?;
            if new.scope.is_some_and(|s| !s.split(' ').any(|x| x == PLAN_SCOPE)) {
                return Err(AskError::Scope);
            }
            if cancel.stopped() { Err(AskError::Cancelled) } else { Ok((next.access, next.sub)) }
        })
    }

    /// Asks with the access token. If refused, asks once more with a new token.
    fn with_token<T>(&self, cancel: &Cancel, call: impl Fn(&str, &str) -> Result<T, AskError>) -> Result<T, AskError> {
        let (token, who) = self.access(None, cancel)?;
        match call(&token, &who) {
            Err(AskError::Session) => {
                let (token, who) = self.access(Some(&token), cancel)?;
                call(&token, &who)
            }
            done => done,
        }
    }

    /// Collects the text of the answer to its end.
    fn respond(&self, token: &str, body: &[u8], cancel: &Cancel) -> Result<String, AskError> {
        let bearer = format!("Bearer {token}");
        let headers = [("Authorization", bearer.as_str()), ("Content-Type", "application/json"), ("Accept", "text/event-stream")];
        let url = format!("{}/responses", self.servers.api);
        let (mut events, mut refusal) = (Events::default(), Vec::new());
        let status = send(&Request { agent: &self.app, method: "POST", url: &url, headers: &headers, body }, cancel, &mut |status, b| {
            if status == 200 {
                events.feed(b);
                events.end.is_none()
            } else {
                refusal.extend_from_slice(b);
                refusal.len() <= MAX_REPLY
            }
        })
        .map_err(net)?;
        if status != 200 {
            return Err(failed(status, &refusal));
        }
        match events.end {
            Some(Ok(())) => Ok(events.text),
            Some(Err(e)) => Err(e),
            None => Err(AskError::Offline("the answer was cut off".into())),
        }
    }
}

/// An answer that arrives little by little (SSE).
#[derive(Default)]
struct Events {
    rest: Vec<u8>,
    text: String,
    end: Option<Result<(), AskError>>,
}

impl Events {
    fn feed(&mut self, b: &[u8]) {
        self.rest.extend_from_slice(b);
        while self.end.is_none()
            && let Some(n) = self.rest.iter().position(|c| *c == b'\n')
        {
            let line: Vec<u8> = self.rest.drain(..=n).collect();
            if let Some(v) = line.strip_prefix(b"data:").and_then(|d| serde_json::from_slice::<Value>(d).ok()) {
                self.event(&v);
            }
        }
        if self.text.len() + self.rest.len() > MAX_ANSWER {
            self.end = Some(Err(AskError::TooLong));
        }
    }

    fn event(&mut self, v: &Value) {
        self.end = match v["type"].as_str().unwrap_or("") {
            "response.output_text.delta" => {
                self.text.push_str(v["delta"].as_str().unwrap_or(""));
                None
            }
            "response.completed" => Some(Ok(())),
            "response.failed" => Some(Err(refused(0, &code_of(&v["response"])))),
            "error" => Some(Err(refused(0, &code_of(v)))),
            "response.incomplete" => Some(Err(match v["response"]["incomplete_details"]["reason"].as_str() {
                Some("max_output_tokens") => AskError::TooLong,
                _ => AskError::Other("the answer is incomplete".into()),
            })),
            _ => None,
        };
    }
}

impl ChatGpt {
    /// `app` is the name of the app that asks, as shown on the permission screen of ChatGPT. `file` is the
    /// file that holds the encrypted login information.
    pub fn new(app: &str, servers: Servers, file: &Path) -> Self {
        Self { inner: Inner { app: app.into(), servers, file: file.into() }, models: Mutex::default() }
    }

    fn list(&self, token: &str, who: &str, cancel: &Cancel) -> Result<Vec<Model>, AskError> {
        if let Some((w, m)) = &*self.models.lock().unwrap_or_else(|e| e.into_inner())
            && w == who
        {
            return Ok(m.clone());
        }
        let bearer = format!("Bearer {token}");
        let headers = [("Authorization", bearer.as_str()), ("Accept", "application/json")];
        let url = format!("{}/models", self.inner.servers.api);
        let (status, body) = fetch(&Request { agent: &self.inner.app, method: "GET", url: &url, headers: &headers, body: b"" }, MAX_REPLY, cancel).map_err(net)?;
        if status != 200 {
            return Err(failed(status, &body));
        }
        let v: Value = serde_json::from_slice(&body).map_err(|_| AskError::Other("the answer is not JSON".into()))?;
        let model = |m: &Value| {
            let id = m["slug"].as_str().filter(|_| m["visibility"] == "list")?.to_string();
            Some(Model { name: m["display_name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_string(), id })
        };
        let all: Vec<Model> = v["models"].as_array().into_iter().flatten().filter_map(model).collect();
        if all.is_empty() {
            return Err(AskError::NoModel);
        }
        *self.models.lock().unwrap_or_else(|e| e.into_inner()) = Some((who.into(), all.clone()));
        Ok(all)
    }
}

impl Asker for ChatGpt {
    fn sends_to(&self) -> SendsTo {
        SendsTo::Service("OpenAI")
    }

    fn models(&self, cancel: &Cancel) -> Result<Vec<Model>, AskError> {
        self.inner.with_token(cancel, |t, who| self.list(t, who, cancel))
    }

    fn ask(&self, q: &Question, model: Option<&str>, cancel: &Cancel) -> Result<String, AskError> {
        self.inner.with_token(cancel, |token, who| {
            // "Automatic" is the first in the order of OpenAI. If the model chosen before can no longer be
            // used, it is automatic too
            let all = self.list(token, who, cancel)?;
            let model = all.iter().find(|m| Some(m.id.as_str()) == model).unwrap_or(&all[0]);
            let input = json!([{ "role": "user", "content": [{ "type": "input_text", "text": q.user }] }]);
            let body = json!({ "model": model.id, "instructions": q.system, "input": input, "store": false, "stream": true });
            self.inner.respond(token, body.to_string().as_bytes(), cancel)
        })
    }
}

impl SignIn for ChatGpt {
    fn account(&self) -> Option<String> {
        self.inner.read()?.tokens.map(|t| t.email)
    }

    fn sign_in(&self) -> Result<Box<dyn Waiting>, AskError> {
        let saved = self.inner.locked(|s| {
            if s.host.is_empty() {
                s.host = format!("urn:uuid:{}", uuid().map_err(disk)?);
                self.inner.write(s)?;
            }
            Ok(s.clone())
        })?;
        let listener = login::listen(PORT).map_err(disk)?;
        let port = listener.local_addr().map_err(disk)?.port();
        let back = format!("http://127.0.0.1:{port}{}", login::CALLBACK);
        let mut p = Pending { inner: self.inner.clone(), listener, host: saved.host, back, client: saved.client, url: String::new(), state: String::new(), nonce: String::new(), verifier: String::new() };
        p.renew()?;
        Ok(Box::new(p))
    }

    fn sign_out(&self) -> io::Result<()> {
        *self.models.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let out = self.inner.locked(|s| {
            let old = (s.client.take(), s.tokens.take());
            self.inner.write(s)?;
            Ok(old)
        });
        let (client, tokens) = out.map_err(|e| match e {
            AskError::Other(s) => io::Error::other(s),
            _ => io::Error::other("sign out"),
        })?;
        // Makes it unusable on the other side too. Even if this does not arrive, it is already deleted from
        // the PC
        if let (Some(client), Some(t)) = (client, tokens) {
            let inner = self.inner.clone();
            std::thread::spawn(move || {
                let cancel = Cancel::new();
                let _ = inner.discovery("revocation_endpoint", &cancel).and_then(|url| {
                    inner.post(&url, &[("token", &t.refresh), ("token_type_hint", "refresh_token"), ("client_id", &client)], &cancel)
                });
            });
        }
        Ok(())
    }
}

fn uuid() -> io::Result<String> {
    let mut b = secret::random_bytes::<16>()?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

/// Waiting for the login in the browser.
struct Pending {
    inner: Inner,
    listener: TcpListener,
    host: String,
    url: String,
    back: String,
    state: String,
    nonce: String,
    verifier: String,
    client: Option<String>,
}

/// Why it could not be exchanged for tokens.
enum Fail {
    /// The registration succeeded, but the authorization code was refused (the name of the registration).
    Code(String),
    Error(AskError),
}

impl From<AskError> for Fail {
    fn from(e: AskError) -> Self {
        Self::Error(e)
    }
}

impl Pending {
    /// Makes new one-time values, and decides the address for asking for permission.
    fn renew(&mut self) -> Result<(), AskError> {
        let fresh = || secret::random().map_err(disk);
        (self.state, self.nonce, self.verifier) = (fresh()?, fresh()?, fresh()?);
        let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(&self.verifier));
        let mut pairs = vec![
            ("client_id", self.client.as_deref().unwrap_or(NEW_CLIENT)),
            ("ext_agent_host_id", &self.host),
            ("response_type", "code"),
            ("redirect_uri", &self.back),
            ("scope", SCOPE),
            ("resource", &self.inner.servers.api),
            ("state", &self.state),
            ("nonce", &self.nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ];
        // id_token_hint is not used when logging in again (the address becomes long, and Windows sometimes
        // cannot open the browser)
        if self.client.is_none() {
            pairs.push(("agent_name_hint", &self.inner.app));
        }
        self.url = format!("{}/api/accounts/authorize?{}", self.inner.servers.issuer, form(&pairs));
        Ok(())
    }

    fn exchange(&self, back: &login::Back, cancel: &Cancel) -> Result<(), Fail> {
        if let Some(e) = back.get("error") {
            // If the remembered registration can no longer be used, register anew next time
            if ["invalid_client", "unauthorized_client"].contains(&e) {
                self.forget_client()?;
            }
            // Tells only the name of the error (there is no knowing what is in the description)
            return Err(match (e, refused(0, &plain(e))) {
                ("access_denied", _) => AskError::Declined,
                (_, AskError::Other(why)) => AskError::SignIn(format!("authorize: {why}")),
                (_, known) => known,
            }
            .into());
        }
        let code = back.get("code").ok_or_else(|| AskError::SignIn("no code".into()))?;
        let client = match (&self.client, back.get("client_id")) {
            (Some(mine), Some(theirs)) if mine != theirs => return Err(AskError::Other("another client".into()).into()),
            (Some(mine), _) => mine.as_str(),
            (None, Some(new)) if new != NEW_CLIENT => new,
            _ => return Err(AskError::Other("no client".into()).into()),
        };
        let pairs = [
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", &self.back),
            ("resource", &self.inner.servers.api),
        ];
        let (status, body) = self.inner.post(&self.inner.token_url(), &pairs, cancel)?;
        if status != 200 {
            let e = failed(status, &body);
            match serde_json::from_slice::<Value>(&body).map(|v| code_of(&v)).unwrap_or_default().as_str() {
                "invalid_client" => self.forget_client()?,
                "invalid_grant" => return Err(Fail::Code(client.into())),
                _ => {}
            }
            return Err(match e {
                AskError::Session => AskError::SignIn(format!("token: HTTP {status}")),
                AskError::Other(why) => AskError::SignIn(format!("token: {why}")),
                e => e,
            }
            .into());
        }
        let new: Issued = serde_json::from_slice(&body).map_err(|_| AskError::Other("the answer is not a token".into()))?;
        let id = new.id_token.ok_or_else(|| AskError::Other("no ID token".into()))?;
        let keys = self.inner.get(&self.inner.discovery("jwks_uri", cancel)?, cancel)?;
        let want = jwt::Expect { issuer: &self.inner.servers.issuer, audience: client, nonce: &self.nonce, now: now() };
        let who = jwt::check(&id, &keys, &want).map_err(|e| AskError::Other(format!("ID token: {e}")))?;
        let plan = new.scope.as_deref().is_some_and(|s| s.split(' ').any(|x| x == PLAN_SCOPE));
        Ok(self.inner.locked(|s| {
            s.client = Some(client.into());
            // Nothing can be asked without permission, so only the registration is remembered, and permission
            // is asked for again
            s.tokens = match (plan, new.refresh_token) {
                (true, Some(refresh)) => Some(Tokens {
                    access: new.access_token,
                    refresh,
                    until: now() + new.expires_in.unwrap_or(3600),
                    sub: who.sub,
                    email: who.email,
                }),
                _ => None,
            };
            self.inner.write(s)?;
            if s.tokens.is_some() { Ok(()) } else { Err(AskError::Scope) }
        })?)
    }

    fn forget_client(&self) -> Result<(), AskError> {
        self.inner.locked(|s| {
            s.client = None;
            s.tokens = None;
            self.inner.write(s)
        })
    }
}

impl Waiting for Pending {
    fn url(&self) -> &str {
        &self.url
    }

    fn finish(mut self: Box<Self>, page: &Page, moved: &mut dyn FnMut(&str), cancel: &Cancel) -> Result<(), AskError> {
        let (mut back, mut browser) = login::wait(&self.listener, &self.state, cancel)?;
        let mut done = self.exchange(&back, cancel);
        // If the authorization code is refused, starts again once from the permission with the registered
        // name, as the documents of OpenAI say. If the plan cannot use it, the ChatGPT screen says so at that
        // point (reported by open source software)
        let mut again = false;
        if let Err(Fail::Code(client)) = &done {
            again = true;
            self.client = Some(client.clone());
            self.renew()?;
            moved(&self.url);
            browser.go(&self.url);
            (back, browser) = login::wait(&self.listener, &self.state, cancel)?;
            done = self.exchange(&back, cancel);
        }
        let out = done.map_err(|e| match e {
            Fail::Code(_) => AskError::Refused("invalid_grant".into()),
            Fail::Error(AskError::Declined) if again => AskError::Refused("access_denied".into()),
            Fail::Error(AskError::Other(why)) => AskError::SignIn(why),
            Fail::Error(e) => e,
        });
        browser.show(&self.inner.app, page, out.as_ref().err());
        out
    }
}
