//! Logging in to ChatGPT and asking it. The other side is a mock server on this PC. It does not connect to
//! OpenAI.
#![cfg(windows)]

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ask_assistant::chatgpt::{ChatGpt, Servers};
use ask_assistant::{AskError, Asker, Cancel, Page, Question, SignIn};
use serde_json::{Value, json};
use sha2::Digest as _;
use windows::Win32::Security::Cryptography::*;

/// The key for signing.
struct Key(BCRYPT_KEY_HANDLE);
// SAFETY: the handle of the key can be used from any thread
unsafe impl Send for Key {}

impl Key {
    fn new() -> Self {
        let mut k = BCRYPT_KEY_HANDLE::default();
        unsafe {
            BCryptGenerateKeyPair(BCRYPT_RSA_ALG_HANDLE, &mut k, 2048, 0).ok().unwrap();
            BCryptFinalizeKeyPair(k, 0).ok().unwrap();
        }
        Self(k)
    }

    fn jwks(&self) -> Value {
        let (mut b, mut n) = (vec![0u8; 1024], 0u32);
        unsafe { BCryptExportKey(self.0, None, BCRYPT_RSAPUBLIC_BLOB, Some(&mut b), &mut n, 0).ok().unwrap() };
        let size = |i: usize| u32::from_ne_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
        let (e, m) = (size(2), size(3));
        json!({ "keys": [{ "kty": "RSA", "kid": "k1", "alg": "RS256", "e": B64.encode(&b[24..24 + e]), "n": B64.encode(&b[24 + e..24 + e + m]) }] })
    }

    fn sign(&self, claims: &Value) -> String {
        let text = format!("{}.{}", B64.encode(r#"{"alg":"RS256","kid":"k1"}"#), B64.encode(claims.to_string()));
        let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        let (mut sig, mut n) = (vec![0u8; 256], 0u32);
        let hash = sha2::Sha256::digest(&text);
        unsafe { BCryptSignHash(self.0, Some((&raw const pad).cast()), &hash, Some(&mut sig), &mut n, BCRYPT_PAD_PKCS1).ok().unwrap() };
        format!("{text}.{}", B64.encode(&sig))
    }
}

/// The state of the other side, and what arrived.
#[derive(Default)]
struct World {
    nonce: String,
    challenge: String,
    /// The refresh token that works now.
    refresh: String,
    count: u32,
    scope: Option<String>,
    expires_in: u64,
    /// Changes the contents of the ID token.
    claims: Vec<(&'static str, Value)>,
    /// Replaces the reply to a refresh.
    /// How many more times the authorization code is refused.
    refuse_codes: u32,
    /// What is attached when it comes back for the second permission after a refusal.
    second: &'static str,
    refresh_error: Option<(u32, &'static str)>,
    /// The replies to requests (when they run out, a reply that succeeds).
    answers: Vec<(u32, String)>,
    /// The requests that arrived (path, headers, body).
    seen: Vec<(String, String, String)>,
}

struct Mock {
    base: String,
    world: Arc<Mutex<World>>,
    dir: PathBuf,
}

fn pairs(s: &str) -> HashMap<String, String> {
    let decode = |s: &str| {
        let mut out = Vec::new();
        let mut b = s.bytes();
        while let Some(c) = b.next() {
            if c == b'%' {
                let h = [b.next().unwrap(), b.next().unwrap()];
                out.push(u8::from_str_radix(std::str::from_utf8(&h).unwrap(), 16).unwrap());
            } else {
                out.push(c);
            }
        }
        String::from_utf8(out).unwrap()
    };
    s.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect()
}

fn read(s: &mut TcpStream) -> Option<(String, String, String)> {
    let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
    let at = loop {
        if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        match s.read(&mut buf).ok()? {
            0 => return None,
            n => got.extend_from_slice(&buf[..n]),
        }
    };
    let head = String::from_utf8(got[..at].to_vec()).unwrap();
    let len = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
    while got.len() < at + 4 + len {
        let n = s.read(&mut buf).ok()?;
        got.extend_from_slice(&buf[..n]);
    }
    let path = head.split(' ').nth(1).unwrap().to_string();
    Some((path, head, String::from_utf8(got[at + 4..].to_vec()).unwrap()))
}

fn good(text: &str) -> String {
    let (a, b) = text.split_at(text.char_indices().nth(1).map_or(text.len(), |c| c.0));
    let e = |v: Value| format!("event: {}\r\ndata: {v}\r\n\r\n", v["type"].as_str().unwrap());
    [
        e(json!({ "type": "response.created" })),
        ": keep-alive\n\n".into(),
        e(json!({ "type": "response.output_text.delta", "delta": a })),
        e(json!({ "type": "response.output_text.delta", "delta": b })),
        e(json!({ "type": "response.completed", "response": {} })),
    ]
    .concat()
}

impl Mock {
    fn new(name: &str) -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let world = Arc::new(Mutex::new(World { expires_in: 3600, ..World::default() }));
        let (w, b, key) = (world.clone(), base.clone(), Key::new());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let Some((path, head, body)) = read(&mut s) else { continue };
                let (status, text) = answer(&mut w.lock().unwrap(), &b, &key, &path, &head, &body);
                // Sent little by little, so that it can be read even if a letter arrives in parts
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\nLocation: http://127.0.0.1:9/\r\n\r\n", text.len());
                for c in text.as_bytes().chunks(37) {
                    let _ = s.write_all(c);
                    let _ = s.flush();
                }
            }
        });
        let dir = std::env::temp_dir().join(format!("ask-assistant-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self { base, world, dir }
    }

    fn ai(&self) -> ChatGpt {
        ChatGpt::new("Lenpitsu", Servers { issuer: self.base.clone(), api: format!("{}/v1", self.base) }, &self.dir.join("chatgpt.bin"))
    }

    fn world<T>(&self, f: impl FnOnce(&mut World) -> T) -> T {
        f(&mut self.world.lock().unwrap())
    }

    /// Plays the browser. `extra` is what is attached when it comes back.
    fn sign_in(&self, ai: &ChatGpt, extra: &str) -> (Result<(), AskError>, HashMap<String, String>, String) {
        let w = ai.sign_in().unwrap();
        let q = pairs(w.url().split_once('?').unwrap().1);
        assert!(w.url().starts_with(&format!("{}/api/accounts/authorize?", self.base)));
        self.world(|x| (x.nonce, x.challenge) = (q["nonce"].clone(), q["code_challenge"].clone()));
        let (back, state) = (q["redirect_uri"].clone(), q["state"].clone());
        let to = back.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let (addr, path) = (to.0.to_string(), format!("/{}?state={state}&{extra}", to.1));
        let world = self.world.clone();
        let browser = std::thread::spawn(move || {
            let go = |path: &str| {
                let mut s = TcpStream::connect(&addr).unwrap();
                write!(s, "GET {path} HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
                let mut out = String::new();
                s.read_to_string(&mut out).unwrap();
                out
            };
            // It does not go on with an unrelated request or with a different state value
            assert!(go("/favicon.ico").starts_with("HTTP/1.1 404"));
            assert!(go("/auth/callback?state=x&code=stolen").starts_with("HTTP/1.1 404"));
            let page = go(&path);
            let Some(url) = page.lines().find_map(|l| l.strip_prefix("Location: ")) else { return page };
            // The second permission: only the registered name is the same, and the one-time values are new
            assert!(page.starts_with("HTTP/1.1 302"));
            let q = pairs(url.split_once('?').unwrap().1);
            assert!(q["client_id"] == "oaiapp_1" && !q.contains_key("agent_name_hint") && q["redirect_uri"] == back && q["state"] != state);
            let second = {
                let mut w = world.lock().unwrap();
                assert!(q["code_challenge"] != w.challenge && q["nonce"] != w.nonce);
                (w.nonce, w.challenge) = (q["nonce"].clone(), q["code_challenge"].clone());
                w.second
            };
            assert!(go(&path).starts_with("HTTP/1.1 404"), "前のしるしで進んだ");
            go(&format!("/auth/callback?state={}&{second}", q["state"]))
        });
        let mut moved: Vec<String> = Vec::new();
        let page = Page { language: "ja".into(), done: "終わり<b>".into(), failed: "だめ".into(), plan: "プラン".into() };
        let r = w.finish(&page, &mut |url| moved.push(url.to_string()), &Cancel::new());
        assert_eq!(moved.len(), usize::from(!self.world(|w| w.second.is_empty())));
        (r, q, browser.join().unwrap())
    }

    fn signed_in(&self) -> ChatGpt {
        let ai = self.ai();
        assert_eq!(self.sign_in(&ai, "code=C&client_id=oaiapp_1").0, Ok(()));
        ai
    }

    fn asked(&self) -> Vec<String> {
        self.world(|w| w.seen.iter().map(|s| s.0.clone()).collect())
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn answer(w: &mut World, base: &str, key: &Key, path: &str, head: &str, body: &str) -> (u32, String) {
    w.seen.push((path.into(), head.into(), body.into()));
    let bearer = format!("Authorization: Bearer access-{}", w.count);
    let no = |status: u32, code: &str| (status, json!({ "error": { "code": code, "message": "secret words" } }).to_string());
    match path {
        "/.well-known/openid-configuration" => {
            (200, json!({ "jwks_uri": format!("{base}/keys"), "revocation_endpoint": format!("{base}/revoke") }).to_string())
        }
        "/keys" => (200, key.jwks().to_string()),
        "/revoke" => (200, String::new()),
        "/api/accounts/oauth/token" => {
            let q = pairs(body);
            assert_eq!(q["resource"], format!("{base}/v1"));
            assert_eq!(q["client_id"], "oaiapp_1");
            if q["grant_type"] == "refresh_token" {
                if let Some((status, code)) = w.refresh_error {
                    return (status, json!({ "error": code }).to_string());
                }
                assert_eq!(q["refresh_token"], w.refresh, "古い更新のトークンを使った");
            } else {
                assert_eq!((q["grant_type"].as_str(), q["code"].as_str()), ("authorization_code", "C"));
                assert_eq!(B64.encode(sha2::Sha256::digest(&q["code_verifier"])), w.challenge);
                if w.refuse_codes > 0 {
                    w.refuse_codes -= 1;
                    return (400, json!({ "error": "invalid_grant" }).to_string());
                }
            }
            w.count += 1;
            w.refresh = format!("refresh-{}", w.count);
            let mut c = json!({ "iss": base, "aud": "oaiapp_1", "sub": "user-1", "email": "a@example.com", "nonce": w.nonce, "exp": 4_000_000_000u64 });
            for (k, v) in &w.claims {
                c[*k] = v.clone();
            }
            let scope = w.scope.clone().unwrap_or("openid resource.invoke chatgpt.tokens.use.direct".into());
            let v = json!({ "access_token": format!("access-{}", w.count), "refresh_token": w.refresh, "id_token": key.sign(&c), "token_type": "Bearer", "expires_in": w.expires_in, "scope": scope });
            (200, v.to_string())
        }
        _ if !head.lines().any(|l| l == bearer) => no(401, "subscription_sharing_invalid_user"),
        "/v1/models" => {
            let m = |slug, v| json!({ "slug": slug, "display_name": format!("GPT {slug}"), "visibility": v });
            (200, json!({ "models": [m("old", "hide"), m("one", "list"), m("two", "list")] }).to_string())
        }
        "/v1/responses" => {
            if w.answers.is_empty() { (200, good("答え")) } else { w.answers.remove(0) }
        }
        _ => no(404, "x"),
    }
}

fn question() -> Question {
    Question { system: "決まり".into(), user: "本文".into() }
}

#[test]
fn sign_in_then_ask() {
    let m = Mock::new("ask");
    let ai = m.ai();
    assert_eq!(ai.account(), None);
    assert_eq!(ai.ask(&question(), None, &Cancel::new()), Err(AskError::Session));
    assert_eq!(m.asked(), [""; 0], "ログインの前に、何かを送った");

    let (r, q, page) = m.sign_in(&ai, "code=C&client_id=oaiapp_1");
    assert_eq!(r, Ok(()));
    assert!(page.starts_with("HTTP/1.1 200") && page.contains("終わり&lt;b>"), "{page}");
    assert_eq!((q["client_id"].as_str(), q["agent_name_hint"].as_str()), ("dynamic_agent_client", "Lenpitsu"));
    assert_eq!((q["response_type"].as_str(), q["code_challenge_method"].as_str()), ("code", "S256"));
    assert!(q["redirect_uri"].starts_with("http://127.0.0.1:") && q["redirect_uri"].ends_with("/auth/callback"));
    assert!(q["scope"].contains("offline_access") && q["scope"].contains("chatgpt.tokens.use.direct"));
    assert_eq!(ai.account().as_deref(), Some("a@example.com"));

    let names: Vec<_> = ai.models(&Cancel::new()).unwrap().into_iter().map(|m| (m.id, m.name)).collect();
    assert_eq!(names, [("one".to_string(), "GPT one".to_string()), ("two".into(), "GPT two".into())]);
    for (model, used) in [(None, "one"), (Some("two"), "two"), (Some("gone"), "one")] {
        assert_eq!(ai.ask(&question(), model, &Cancel::new()).as_deref(), Ok("答え"));
        let body: Value = m.world(|w| serde_json::from_str(&w.seen.last().unwrap().2).unwrap());
        assert_eq!((&body["model"], &body["instructions"]), (&json!(used), &json!("決まり")));
        assert_eq!((&body["store"], &body["stream"], &body["input"][0]["content"][0]["text"]), (&json!(false), &json!(true), &json!("本文")));
        assert_eq!(body.as_object().unwrap().len(), 5, "受け付けない項目を送った: {body}");
    }

    // Neither the tokens nor the name can be read from the file
    let bytes = std::fs::read(m.dir.join("chatgpt.bin")).unwrap();
    for s in ["access-1", "refresh-1", "a@example.com", "oaiapp_1"] {
        assert!(!bytes.windows(s.len()).any(|w| w == s.as_bytes()), "{s} がそのまま入っている");
    }

    // Logging out deletes it and tells the other side. The name of the PC does not change, and it registers
    // anew next time
    ai.sign_out().unwrap();
    assert_eq!(ai.account(), None);
    let end = Instant::now() + Duration::from_secs(5);
    while m.asked().last().unwrap() != "/revoke" && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    let last = m.world(|w| w.seen.last().unwrap().clone());
    assert_eq!((last.0.as_str(), pairs(&last.2)["token"].as_str()), ("/revoke", "refresh-1"));
    let (_, again, _) = m.sign_in(&ai, "code=C&client_id=oaiapp_1");
    assert_eq!(again["ext_agent_host_id"], q["ext_agent_host_id"]);
    assert_eq!(again["client_id"], "dynamic_agent_client");
    assert!(again["state"] != q["state"] && again["nonce"] != q["nonce"] && again["code_challenge"] != q["code_challenge"]);
}

/// If the authorization code is refused, starts again only once, with the registered name.
#[test]
fn a_refused_code_is_asked_for_once_more() {
    let m = Mock::new("again");
    m.world(|w| (w.refuse_codes, w.second) = (1, "code=C"));
    let ai = m.ai();
    let (r, _, page) = m.sign_in(&ai, "code=C&client_id=oaiapp_1");
    assert!(r == Ok(()) && page.contains("終わり"), "{r:?}");
    assert_eq!(ai.account().as_deref(), Some("a@example.com"));

    for (codes, second, why) in [(2, "code=C", "invalid_grant"), (1, "error=access_denied", "access_denied")] {
        let m = Mock::new(why);
        m.world(|w| (w.refuse_codes, w.second) = (codes, second));
        let ai = m.ai();
        let (r, _, page) = m.sign_in(&ai, "code=C&client_id=oaiapp_1");
        assert_eq!(r, Err(AskError::Refused(why.into())));
        assert!(page.contains(&format!("プラン ({why})")) && ai.account().is_none());
        // The next one starts from the beginning, so that another person can register too
        m.world(|w| w.second = "");
        assert_eq!(m.sign_in(&ai, "error=access_denied").1["client_id"], "dynamic_agent_client");
    }
}

#[test]
fn a_sign_in_that_is_not_right_is_refused() {
    let m = Mock::new("refuse");
    let ai = m.ai();
    let (r, _, page) = m.sign_in(&ai, "error=access_denied");
    assert_eq!(r, Err(AskError::Declined));
    assert!(page.contains("だめ"));
    // Shows where it stopped and the name of the error. The description is not shown
    let (r, _, page) = m.sign_in(&ai, "error=server_error&error_description=a%40example.com");
    assert_eq!(r, Err(AskError::SignIn("authorize: server_error".into())));
    assert!(page.contains("だめ (authorize: server_error)") && !page.contains("example.com"));
    let (r, _, page) = m.sign_in(&ai, "error=subscription_sharing_user_not_eligible");
    assert!(r == Err(AskError::Plan) && page.contains("プラン"));
    assert!(matches!(m.sign_in(&ai, "code=C").0, Err(AskError::SignIn(_))), "登録の名前がない");
    for (claim, v) in [("iss", json!("https://example.com")), ("aud", json!("oaiapp_2")), ("nonce", json!("old")), ("exp", json!(1)), ("sub", json!(""))] {
        m.world(|w| w.claims = vec![(claim, v)]);
        let r = m.sign_in(&ai, "code=C&client_id=oaiapp_1").0;
        assert!(matches!(&r, Err(AskError::SignIn(s)) if s.starts_with("ID token")), "{claim}: {r:?}");
        assert_eq!(ai.account(), None);
    }
    // Without permission to use the plan, only the registration is remembered, and next time permission is
    // asked for under that name
    m.world(|w| (w.claims, w.scope) = (vec![], Some("openid".into())));
    assert_eq!(m.sign_in(&ai, "code=C&client_id=oaiapp_1").0, Err(AskError::Scope));
    assert_eq!(ai.account(), None);
    m.world(|w| w.scope = None);
    let (r, q, _) = m.sign_in(&ai, "code=C&client_id=oaiapp_2");
    assert!(matches!(r, Err(AskError::SignIn(_))), "違う登録の名前");
    assert!(q["client_id"] == "oaiapp_1" && !q.contains_key("agent_name_hint"));
    assert_eq!(m.sign_in(&ai, "code=C").0, Ok(()));
}

#[test]
fn tokens_are_renewed_once_and_kept_on_trouble() {
    let m = Mock::new("renew");
    m.world(|w| w.expires_in = 10);
    let ai = m.signed_in();
    m.world(|w| w.expires_in = 3600);
    // Renewed because it is close to its expiry. Even if two windows ask at the same time, it is renewed once
    let all: Vec<_> = (0..4).map(|_| m.ai()).collect();
    std::thread::scope(|s| {
        for a in &all {
            s.spawn(|| assert_eq!(a.ask(&question(), None, &Cancel::new()).as_deref(), Ok("答え")));
        }
    });
    assert_eq!(m.world(|w| w.count), 2);

    // If told that it cannot be used, it is renewed once and asked again
    m.world(|w| w.answers = vec![(401, String::new())]);
    assert_eq!(ai.ask(&question(), None, &Cancel::new()).as_deref(), Ok("答え"));
    assert_eq!(m.world(|w| w.count), 3);

    // If the other side is only having trouble, the login is not deleted
    for (status, code, want) in [(503, "x", AskError::Busy), (400, "invalid_request", AskError::Other("HTTP 400 invalid_request".into()))] {
        m.world(|w| (w.answers, w.refresh_error) = (vec![(401, String::new())], Some((status, code))));
        assert_eq!(ai.ask(&question(), None, &Cancel::new()), Err(want));
        assert!(ai.account().is_some());
    }
    // Deleted when told that it has expired. The next login uses the same registration
    m.world(|w| (w.answers, w.refresh_error) = (vec![(401, String::new())], Some((400, "invalid_grant"))));
    assert_eq!(ai.ask(&question(), None, &Cancel::new()), Err(AskError::Session));
    assert_eq!(ai.account(), None);
    assert_eq!(m.sign_in(&ai, "code=C").1["client_id"], "oaiapp_1");
}

#[test]
fn each_failure_has_its_reason() {
    let m = Mock::new("fail");
    let ai = m.signed_in();
    let code = |c: &str| json!({ "error": { "code": c, "message": "secret words" } }).to_string();
    let event = |v: Value| format!("data: {v}\n\n");
    let part = event(json!({ "type": "response.output_text.delta", "delta": "半分" }));
    let cases = [
        (429, code("subscription_sharing_usage_limit_exceeded"), AskError::Limit),
        (403, code("subscription_sharing_user_not_eligible"), AskError::Plan),
        (403, code("chatpass_v2_scope_not_authorized"), AskError::Scope),
        (503, code("subscription_sharing_usage_unavailable"), AskError::Busy),
        (503, json!({ "detail": "secret words" }).to_string(), AskError::Busy),
        (400, code("subscription_sharing_unsupported_capability"), AskError::Other("HTTP 400 subscription_sharing_unsupported_capability".into())),
        (302, String::new(), AskError::Other("HTTP 302".into())),
        (200, part.clone() + &event(json!({ "type": "response.failed", "response": { "error": { "code": "subscription_sharing_usage_limit_exceeded" } } })), AskError::Limit),
        (200, event(json!({ "type": "error", "code": "subscription_sharing_usage_unavailable" })), AskError::Busy),
        (200, event(json!({ "type": "response.incomplete", "response": { "incomplete_details": { "reason": "max_output_tokens" } } })), AskError::TooLong),
        (200, part, AskError::Offline("the answer was cut off".into())),
    ];
    for (status, body, want) in cases {
        m.world(|w| w.answers = vec![(status, body.clone())]);
        let r = ai.ask(&question(), None, &Cancel::new());
        assert_eq!(r, Err(want), "{status} {body}");
        assert!(!format!("{r:?}").contains("secret"));
    }
    // When it is busy, asks again up to 3 times, with waits
    let busy = || (503, code("subscription_sharing_user_unavailable"));
    let waits = [Duration::from_millis(5); 3];
    m.world(|w| w.answers = vec![busy(), busy(), busy()]);
    assert_eq!(ask_assistant::ask_patiently(&ai, &question(), None, &Cancel::new(), &waits).as_deref(), Ok("答え"));
    m.world(|w| w.answers = vec![busy(), busy(), busy(), busy()]);
    assert_eq!(ask_assistant::ask_patiently(&ai, &question(), None, &Cancel::new(), &waits), Err(AskError::Busy));
}

#[test]
fn stopping_the_sign_in() {
    let m = Mock::new("stop");
    let ai = m.ai();
    let (w, cancel) = (ai.sign_in().unwrap(), Cancel::new());
    let c = cancel.clone();
    let start = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        c.stop();
    });
    assert_eq!(w.finish(&Page::default(), &mut |_| (), &cancel), Err(AskError::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(m.asked(), [""; 0]);
}
