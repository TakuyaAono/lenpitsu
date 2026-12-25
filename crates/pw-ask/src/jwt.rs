//! Checks the ID token that shows who logged in: the signature (RS256), the issuer, the audience, the expiry
//! and the one-time value.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

/// What is used from the ID token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Person {
    pub sub: String,
    pub email: String,
}

pub(crate) struct Expect<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
    pub nonce: &'a str,
    pub now: u64,
}

/// The difference between clocks that is allowed, in seconds.
const SKEW: u64 = 120;

fn part(s: &str) -> Option<Value> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(s).ok()?).ok()
}

/// Checks it. If it is not good, returns what is different (without the contents). `keys` is the list of keys
/// that the issuer publishes (JWKS).
pub(crate) fn check(token: &str, keys: &Value, want: &Expect<'_>) -> Result<Person, &'static str> {
    let (signed, sig) = token.rsplit_once('.').ok_or("shape")?;
    let (head, body) = signed.split_once('.').ok_or("shape")?;
    let head = part(head).ok_or("header")?;
    if head["alg"] != "RS256" {
        return Err("algorithm");
    }
    let mut rsa = keys["keys"].as_array().ok_or("keys")?.iter().filter(|k| k["kty"] == "RSA" && (head["kid"].is_null() || k["kid"] == head["kid"]));
    let number = |k: &Value, name: &str| URL_SAFE_NO_PAD.decode(k[name].as_str()?).ok();
    let sig = URL_SAFE_NO_PAD.decode(sig).map_err(|_| "signature")?;
    if !rsa.any(|k| matches!((number(k, "n"), number(k, "e")), (Some(n), Some(e)) if verify(&n, &e, signed.as_bytes(), &sig))) {
        return Err("signature");
    }
    let c = part(body).ok_or("claims")?;
    let aud = &c["aud"];
    if c["iss"] != want.issuer {
        Err("issuer")
    } else if aud != want.audience && !aud.as_array().is_some_and(|a| a.iter().any(|x| x == want.audience)) {
        Err("audience")
    } else if c["exp"].as_f64().is_none_or(|e| e + SKEW as f64 <= want.now as f64) {
        Err("expiry")
    } else if c["nonce"] != want.nonce {
        Err("nonce")
    } else {
        let sub = c["sub"].as_str().filter(|s| !s.is_empty()).ok_or("subject")?;
        Ok(Person { sub: sub.into(), email: c["email"].as_str().unwrap_or("").into() })
    }
}

#[cfg(windows)]
fn verify(n: &[u8], e: &[u8], text: &[u8], sig: &[u8]) -> bool {
    use sha2::Digest as _;
    use windows::Win32::Security::Cryptography::*;
    let start = n.iter().position(|b| *b != 0).unwrap_or(n.len());
    let n = &n[start..];
    // Keys shorter than 2048 bits are not used
    if n.len() < 256 || n.len() > 1024 || e.is_empty() || e.len() > 8 {
        return false;
    }
    // BCRYPT_RSAKEY_BLOB: the kind, the number of bits, the lengths of e and n, the lengths of the primes (0
    // for a public key), and then e and n
    let head = [BCRYPT_RSAPUBLIC_MAGIC.0, n.len() as u32 * 8, e.len() as u32, n.len() as u32, 0, 0];
    let blob: Vec<u8> = head.iter().flat_map(|v| v.to_ne_bytes()).chain(e.iter().copied()).chain(n.iter().copied()).collect();
    let hash = sha2::Sha256::digest(text);
    // SAFETY: everything passed lives during the calls. The handle of the key is discarded only once
    unsafe {
        let mut key = BCRYPT_KEY_HANDLE::default();
        if BCryptImportKeyPair(BCRYPT_RSA_ALG_HANDLE, None, BCRYPT_RSAPUBLIC_BLOB, &mut key, &blob, 0).is_err() {
            return false;
        }
        let pad = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
        let ok = BCryptVerifySignature(key, Some((&raw const pad).cast()), &hash, sig, BCRYPT_PAD_PKCS1).is_ok();
        let _ = BCryptDestroyKey(key);
        ok
    }
}

#[cfg(not(windows))]
fn verify(_: &[u8], _: &[u8], _: &[u8], _: &[u8]) -> bool {
    false
}
