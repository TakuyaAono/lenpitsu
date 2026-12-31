//! Sends tool calls to the UI thread, which holds the documents and the like, and waits for the reply.
//!
//! Only the UI thread holds the data (so that what the user does and what the AI does are handled in order,
//! in one place). MCP connections run on other threads, and [`Desk::process`] handles the calls one by one.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler, ServiceExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};

/// The name of an AI app that did not give one.
pub const UNNAMED: &str = "unknown client";

/// Tells the UI thread that a call arrived, or that an AI app connected or disconnected (such as asking for a
/// redraw).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// With HTTP it may not be known that a connection was cut, so it is taken as not connected when this much
/// time has passed since the last call.
pub const HTTP_IDLE: Duration = Duration::from_secs(600);

/// A call that arrived at the UI thread.
#[derive(Debug)]
pub struct Call<R> {
    /// The name of the AI app that called, and the number of the connection (`claude-ai#3`).
    pub client: String,
    /// The contents of the call, decided by the app.
    pub request: R,
}

struct Sent<R, A> {
    call: Call<R>,
    reply: oneshot::Sender<A>,
}

/// Why a call could not be answered. Displayed in English, and may be shown to the AI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// The app has ended (the name of the app).
    Exited(String),
    /// It was dropped without an answer (the name of the app).
    NoAnswer(String),
    /// The AI app cancelled it.
    Cancelled,
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited(title) => write!(f, "{title} has exited"),
            Self::NoAnswer(title) => write!(f, "{title} did not respond"),
            Self::Cancelled => f.write_str("the call was cancelled"),
        }
    }
}

impl std::error::Error for CallError {}

/// A connected AI app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    /// The name the other end gave.
    pub name: String,
    /// When a tool was last used (`None` if not used yet).
    pub used: Option<Instant>,
    /// After this time, it is taken as not connected (HTTP only).
    pub until: Option<Instant>,
}

/// List of the current connections. Per connection for the pipe, and per given name for HTTP.
#[derive(Default)]
struct Links(Mutex<Vec<Link>>);

/// The connection number of the pipe (`None` for HTTP), the connected AI app, and whether it has given its
/// name (it may give an empty name).
type Link = (Option<u64>, Client, bool);

impl Links {
    fn with<R>(&self, f: impl FnOnce(&mut Vec<Link>) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// It connected (if `used`, it used a tool). `pipe` is the connection number of the pipe (`None` for
    /// HTTP).
    fn seen(&self, pipe: Option<u64>, name: &str, used: bool, now: Instant) {
        self.with(|v| {
            let until = pipe.is_none().then(|| now + HTTP_IDLE);
            let same = |l: &&mut Link| l.0 == pipe && (pipe.is_some() || l.1.name == name);
            match v.iter_mut().find(same) {
                Some((_, c, named)) => {
                    *named = true;
                    c.name = name.to_string();
                    c.until = until;
                    if used {
                        c.used = Some(now);
                    }
                }
                // The pipe connection is already cut
                None if pipe.is_some() => {}
                None => v.push((pipe, Client { name: name.to_string(), used: used.then_some(now), until }, true)),
            }
        });
    }

    /// A pipe connection began (the name goes in when the other end gives it).
    fn open(&self, id: u64) {
        self.with(|v| v.push((Some(id), Client { name: String::new(), used: None, until: None }, false)));
    }
}

struct Shared {
    title: String,
    wake: Wake,
    count: AtomicU64,
    links: Links,
}

/// The side that receives calls (held by the UI thread). `R` is the contents of a call, and `A` is the
/// answer.
pub struct Desk<R, A> {
    rx: mpsc::UnboundedReceiver<Sent<R, A>>,
    tx: mpsc::UnboundedSender<Sent<R, A>>,
    shared: Arc<Shared>,
}

impl<R: Send + 'static, A: Send + 'static> Desk<R, A> {
    /// `title` is the name of the app (it appears in the failure messages shown to the AI).
    pub fn new(title: impl Into<String>, wake: Wake) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let shared = Shared { title: title.into(), wake, count: AtomicU64::new(0), links: Links::default() };
        Self { rx, tx, shared: Arc::new(shared) }
    }

    /// Number of connections received so far.
    pub fn connections(&self) -> u64 {
        self.shared.count.load(Ordering::Relaxed)
    }

    /// AI apps connected now (in the order they connected). Beginnings and ends are told with [`Wake`].
    pub fn clients(&self, now: Instant) -> Vec<Client> {
        self.shared.links.with(|v| {
            v.retain(|l| l.1.until.is_none_or(|t| now < t));
            v.iter().filter(|l| l.2).map(|l| l.1.clone()).collect()
        })
    }

    /// Listening for HTTP was stopped. Removes the AI apps connected that way from the list.
    pub fn forget_http(&self) {
        self.shared.links.with(|v| v.retain(|l| l.0.is_some()));
    }

    /// Makes the end for one connection (gives it a number). Normally [`Desk::listen`] makes it. Used in
    /// tests to connect without a pipe.
    pub fn connection(&self) -> Connection<R, A> {
        (self.connections_maker(false))()
    }

    /// A function that makes an end for each connection (to hand to the listening thread).
    pub(crate) fn connections_maker(&self, http: bool) -> impl Fn() -> Connection<R, A> + Send + Sync + 'static {
        let (tx, shared) = (self.tx.clone(), self.shared.clone());
        move || {
            let id = shared.count.fetch_add(1, Ordering::Relaxed) + 1;
            Connection { tx: tx.clone(), shared: shared.clone(), http, id }
        }
    }

    /// Answers all calls that have arrived. Returns the number answered.
    pub fn process(&mut self, mut answer: impl FnMut(Call<R>) -> A) -> usize {
        let mut n = 0;
        while let Ok(sent) = self.rx.try_recv() {
            // The caller stopped waiting, for example while a window for choosing a file was open
            if sent.reply.is_closed() {
                continue;
            }
            let _ = sent.reply.send(answer(sent.call));
            n += 1;
        }
        n
    }
}

/// The end of one connection. Keep it in the `rmcp` server, and when a tool is called, hand the call to the
/// UI thread with [`Connection::call`].
pub struct Connection<R, A> {
    tx: mpsc::UnboundedSender<Sent<R, A>>,
    shared: Arc<Shared>,
    http: bool,
    id: u64,
}

impl<R, A> Clone for Connection<R, A> {
    fn clone(&self) -> Self {
        Self { tx: self.tx.clone(), shared: self.shared.clone(), http: self.http, id: self.id }
    }
}

/// Held only while a pipe connection lasts. Dropping it removes it from the list.
struct Linked<'a>(&'a Shared, u64);

impl Drop for Linked<'_> {
    fn drop(&mut self) {
        self.0.links.with(|v| v.retain(|l| l.0 != Some(self.1)));
        (self.0.wake)();
    }
}

impl<R: Send + 'static, A: Send + 'static> Connection<R, A> {
    /// An end that is connected to nothing. The relay uses it to make a server that answers only the list of
    /// tools and the server information.
    pub fn detached(title: impl Into<String>) -> Self {
        Self { id: 0, ..Desk::new(title, Arc::new(|| {})).connection() }
    }

    /// The AI app gave its name. If called in `on_initialized` of the server, it appears in [`Desk::clients`]
    /// before any tool is used.
    pub fn greeted(&self, name: &str) {
        self.seen(name, false);
    }

    fn seen(&self, name: &str, used: bool) {
        self.shared.links.seen((!self.http).then_some(self.id), name, used, Instant::now());
        (self.shared.wake)();
    }

    /// Hands it to the UI thread and waits for the answer.
    pub async fn call(&self, ctx: &RequestContext<RoleServer>, request: R) -> Result<A, CallError> {
        // In newer versions of MCP, client information comes with each call (in older versions, with the
        // initial greeting)
        let name = ctx.client_info().map_or_else(|| UNNAMED.into(), |i| i.name);
        self.seen(&name, true);
        let call = Call { client: format!("{name}#{}", self.id), request };
        let (reply, rx) = oneshot::channel();
        self.tx.send(Sent { call, reply }).map_err(|_| CallError::Exited(self.shared.title.clone()))?;
        (self.shared.wake)();
        tokio::select! {
            r = rx => r.map_err(|_| CallError::NoAnswer(self.shared.title.clone())),
            // Close the receiver when canceled (if not processed yet, the UI side skips it)
            _ = ctx.ct.cancelled() => Err(CallError::Cancelled),
        }
    }

    /// Runs `server` on an input and output (such as a pipe), and waits until the connection is cut.
    pub async fn serve<S, T>(&self, server: S, io: T) -> Result<(), String>
    where
        S: ServerHandler,
        T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        self.shared.links.open(self.id);
        let _linked = Linked(&self.shared, self.id);
        let running = server.serve(io).await.map_err(|e| e.to_string())?;
        running.waiting().await.map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> Desk<u32, u32> {
        Desk::new("Notes", Arc::new(|| {}))
    }

    /// The pipe is counted per connection and HTTP per name, and HTTP is taken to be cut 10 minutes after the
    /// last call.
    #[test]
    fn links_are_counted() {
        let b = desk();
        let links = &b.shared.links;
        let t = Instant::now();
        let names = |at| b.clients(at).into_iter().map(|c| (c.name, c.used.is_some())).collect::<Vec<_>>();
        links.open(1);
        links.seen(Some(9), "gone", false, t);
        assert!(names(t).is_empty(), "名乗るまでと、切れた後は出さない");
        links.seen(Some(1), "", false, t);
        assert_eq!(names(t), [("".into(), false)], "空の名前を名乗っても、つながっている");
        links.seen(Some(1), "claude", false, t);
        links.seen(None, "web", false, t);
        assert_eq!(names(t), [("claude".into(), false), ("web".into(), false)]);
        // Calls on the same connection do not add up. With HTTP, different connections with the same name
        // count as one
        let later = t + Duration::from_secs(300);
        links.seen(Some(1), "claude", true, later);
        links.seen(None, "web", true, later);
        assert_eq!(names(later), [("claude".into(), true), ("web".into(), true)]);
        assert_eq!(names(later + HTTP_IDLE - Duration::from_secs(1)).len(), 2);
        assert_eq!(names(later + HTTP_IDLE), [("claude".into(), true)], "HTTP だけが 10 分で切れる");
        links.seen(None, "web", true, later);
        b.forget_http();
        assert_eq!(names(later).len(), 1);
        // How each way of listening is counted
        b.connections_maker(true)().greeted("web");
        b.connection().greeted("名乗っただけのパイプ");
        let now = b.clients(Instant::now());
        assert_eq!(now.iter().map(|c| (c.name.as_str(), c.until.is_some())).collect::<Vec<_>>(), [("claude", false), ("web", true)]);
    }

    /// A call whose caller stopped waiting is not run later.
    #[test]
    fn abandoned_calls_are_skipped() {
        let mut b = desk();
        let send = |b: &Desk<u32, u32>, request| {
            let (reply, rx) = oneshot::channel();
            let call = Call { client: "c".into(), request };
            assert!(b.tx.send(Sent { call, reply }).is_ok());
            rx
        };
        drop(send(&b, 1));
        let mut rx = send(&b, 2);
        let mut ran = Vec::new();
        let n = b.process(|c| {
            ran.push(c.request);
            c.request * 10
        });
        assert_eq!((n, ran), (1, vec![2]));
        assert_eq!(rx.try_recv(), Ok(20));
    }
}
