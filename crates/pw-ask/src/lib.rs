//! The part that asks an AI from the side of Lenpitsu. It has no screens.
//!
//! For now there is only ChatGPT ([`chatgpt`]). Every call waits until it ends, so use it on a thread other
//! than that of the screen. To stop partway, call [`Cancel::stop`] (it also cuts the connection at once).

pub mod chatgpt;
mod http;
mod jwt;
mod login;
mod secret;

use std::time::Duration;

pub use http::Cancel;
pub use login::{Page, Waiting};

/// One request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The rules, and the form of the reply.
    pub system: String,
    /// A part of the document.
    pub user: String,
}

/// A model that can be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// The name passed when asking.
    pub id: String,
    /// Name shown on screen.
    pub name: String,
}

/// Why it could not be asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskError {
    /// The user stopped it.
    Cancelled,
    /// Could not connect, or the connection was cut.
    Offline(String),
    /// Busy. It may go through after a short wait.
    Busy,
    /// The usage limit was reached.
    Limit,
    /// The current plan cannot use it.
    Plan,
    /// There is no permission to use the plan.
    Scope,
    /// Not logged in, or the login has expired.
    Session,
    /// The login was declined.
    Declined,
    /// Declined partway through the login, or the reply was wrong (where it stopped, and the name of the
    /// error given by the other side; without the login information).
    SignIn(String),
    /// Refused after the permission, and did not go through on the second try. This is known to happen with
    /// the free plan (reported by open source software; not in the documents of OpenAI).
    Refused(String),
    /// The answer was too long and ended partway.
    TooLong,
    /// There is no model that can be used.
    NoModel,
    /// Anything else (the reason given by the other side; without the document or the login information).
    Other(String),
}

/// The way to ask an AI.
pub trait Asker: Send + Sync {
    fn models(&self, cancel: &Cancel) -> Result<Vec<Model>, AskError>;

    /// Returns the text of the answer. If `model` is `None`, it is automatic.
    fn ask(&self, q: &Question, model: Option<&str>, cancel: &Cancel) -> Result<String, AskError>;
}

/// An AI that needs a login.
pub trait SignIn: Asker {
    /// The mail address of the person who is logged in (empty if unknown). `None` if not logged in.
    fn account(&self) -> Option<String>;

    /// Starts a login. Open the returned [`Waiting::url`] in the browser, and wait with [`Waiting::finish`].
    fn sign_in(&self) -> Result<Box<dyn Waiting>, AskError>;

    /// Deletes the login information from the PC. Also asks the other side in the background to make it
    /// unusable (deleted even if that does not arrive).
    fn sign_out(&self) -> std::io::Result<()>;
}

/// How long to wait when it is busy (asks again up to 3 times).
pub const WAITS: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];

/// If it is busy, asks again after each of the times in `waits`.
pub fn ask_patiently(ai: &dyn Asker, q: &Question, model: Option<&str>, cancel: &Cancel, waits: &[Duration]) -> Result<String, AskError> {
    for w in waits {
        match ai.ask(q, model, cancel) {
            Err(AskError::Busy) => {}
            done => return done,
        }
        if !cancel.sleep(*w) {
            return Err(AskError::Cancelled);
        }
    }
    ai.ask(q, model, cancel)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Puts it into the form of a value in a form or a URL.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}
