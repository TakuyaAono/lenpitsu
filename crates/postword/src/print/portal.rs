//! Printing on Linux: has the user choose a printer in the print dialog of the OS
//! (`org.freedesktop.portal.Print` of the XDG desktop portal), and passes a PDF to it. The portal handles the
//! communication with the printer (CUPS and so on).
//!
//! The portal is asked over D-Bus. The answer to a request arrives as a `Response` signal at the place of the
//! request.

use std::collections::HashMap;
use std::io::{Seek, Write};

use pw_page::pdf::{Paper, Placed};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::zvariant::{Fd, OwnedObjectPath, OwnedValue, Value};

use super::{Ask, Edges, Picked, Printer, Work};

const BUS: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const PRINT: &str = "org.freedesktop.portal.Print";

type Dict<'a> = HashMap<&'a str, Value<'a>>;
type Answer = HashMap<String, OwnedValue>;

/// The answer of the portal.
enum Reply {
    Done(Answer),
    Cancelled,
}

/// Makes a request and waits for the answer. `call` is given the name that decides the place of the answer.
fn ask(conn: &Connection, call: impl FnOnce(&Proxy<'_>, &str) -> zbus::Result<OwnedObjectPath>) -> zbus::Result<Reply> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let token = format!("lenpitsu_{}_{}", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
    let me = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let place = format!("{PATH}/request/{me}/{token}");
    // Starts waiting before asking (afterwards, an answer that comes at once would be missed)
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BUS)?
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(place.as_str())?
        .build();
    let mut answers = MessageIterator::for_match_rule(rule, conn, Some(4))?;
    let portal = Proxy::new(conn, BUS, PATH, PRINT)?;
    let handle = call(&portal, &token)?;
    if handle.as_str() != place {
        // A very old portal that decides the place itself
        return Err(zbus::Error::Failure("the desktop portal is too old".into()));
    }
    let message = answers.next().ok_or_else(|| zbus::Error::Failure("the desktop portal went away".into()))??;
    let (code, results): (u32, Answer) = message.body().deserialize()?;
    match code {
        0 => Ok(Reply::Done(results)),
        1 => Ok(Reply::Cancelled),
        _ => Err(zbus::Error::Failure("the desktop portal could not print".into())),
    }
}

/// There is no portal, or it does not handle printing.
fn is_missing(e: &zbus::Error) -> bool {
    match e {
        // D-Bus itself cannot be reached
        zbus::Error::InputOutput(_) | zbus::Error::Address(_) => true,
        zbus::Error::MethodError(name, ..) => matches!(
            name.as_str(),
            "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.NameHasNoOwner"
                | "org.freedesktop.DBus.Error.UnknownMethod"
                | "org.freedesktop.DBus.Error.UnknownInterface"
                | "org.freedesktop.DBus.Error.UnknownObject"
        ),
        _ => false,
    }
}

/// The name of the paper (PWG name). A size not in the list is a custom size.
fn paper_name(width: f32, height: f32) -> String {
    let tenth = |v: f32| (v * 254.0 / 72.0).round() as i32;
    let (a, b) = (tenth(width.min(height)), tenth(width.max(height)));
    let near = |w: u16, h: u16| (i32::from(w) - a).abs() <= 5 && (i32::from(h) - b).abs() <= 5;
    let known = match pw_model::PAPERS.iter().find(|p| near(p.1, p.2)).map(|p| p.0) {
        Some("A3") => Some("iso_a3"),
        Some("A4") => Some("iso_a4"),
        Some("A5") => Some("iso_a5"),
        Some("A6") => Some("iso_a6"),
        Some("B4") => Some("jis_b4"),
        Some("B5") => Some("jis_b5"),
        Some("B6") => Some("jis_b6"),
        Some("Letter") => Some("na_letter"),
        _ => None,
    };
    known.map_or_else(|| format!("custom_{a}x{b}"), str::to_string)
}

/// pt to mm.
fn mm(v: f32) -> f64 {
    f64::from(v) * 25.4 / 72.0
}

/// The paper to ask for. The size is written in portrait, and the orientation is given separately.
fn page_setup(sheet: (f32, f32)) -> Dict<'static> {
    let name = paper_name(sheet.0, sheet.1);
    HashMap::from([
        ("Name", Value::from(name.clone())),
        ("DisplayName", Value::from(name)),
        ("Width", Value::from(mm(sheet.0.min(sheet.1)))),
        ("Height", Value::from(mm(sheet.0.max(sheet.1)))),
        ("MarginTop", Value::from(0.0)),
        ("MarginBottom", Value::from(0.0)),
        ("MarginLeft", Value::from(0.0)),
        ("MarginRight", Value::from(0.0)),
        ("Orientation", Value::from(if sheet.0 > sheet.1 { "landscape" } else { "portrait" })),
    ])
}

/// Width and height of the chosen paper (with the orientation applied, in pt).
fn chosen(answer: &Answer) -> Option<(f32, f32)> {
    let setup: Answer = answer.get("page-setup")?.try_clone().ok()?.try_into().ok()?;
    let pt = |k: &str| f64::try_from(setup.get(k)?).ok().filter(|v| *v > 0.0).map(|v| (v * 72.0 / 25.4) as f32);
    let (w, h) = (pt("Width")?, pt("Height")?);
    let turned = setup.get("Orientation").and_then(|v| <&str>::try_from(v).ok()).is_some_and(|o| o.contains("landscape"));
    Some(if turned { (h, w) } else { (w, h) })
}

/// The chosen printer (the portal remembers which, and it is given with `token`).
struct PortalPrinter {
    conn: Connection,
    token: u32,
    sheet: (f32, f32),
    title: String,
}

/// Has the user choose a printer in the print dialog of the OS.
pub fn pick(what: Ask) -> Picked {
    let title = pw_i18n::t!("print-title");
    let conn = match Connection::session() {
        Ok(c) => c,
        Err(_) => return Picked::NoPrinter,
    };
    let orientation = if what.sheet.0 > what.sheet.1 { "landscape" } else { "portrait" };
    let r = ask(&conn, |portal, token| {
        let settings: Dict<'_> = HashMap::from([("orientation", Value::from(orientation))]);
        let options: Dict<'_> = HashMap::from([("handle_token", Value::from(token)), ("modal", Value::from(true))]);
        portal.call("PreparePrint", &("", title.as_str(), settings, page_setup(what.sheet), options))
    });
    match r {
        Ok(Reply::Done(a)) => {
            let Some(token) = a.get("token").and_then(|t| u32::try_from(t).ok()) else { return Picked::Failed(String::new()) };
            let sheet = chosen(&a).unwrap_or(what.sheet);
            Picked::Printer(Box::new(PortalPrinter { conn, token, sheet, title: String::new() }))
        }
        Ok(Reply::Cancelled) => Picked::Cancelled,
        Err(e) if is_missing(&e) => Picked::NoPrinter,
        Err(e) => Picked::Failed(e.to_string()),
    }
}

/// A PDF as laid out.
fn pdf(work: &Work) -> Result<Vec<u8>, String> {
    let pages: Vec<&pw_page::Page> = work.pages.iter().map(|p| &**p).collect();
    let papers: Vec<Paper> = work
        .sheets
        .iter()
        .map(|s| Paper {
            width: s.width,
            height: s.height,
            pages: s.spots.iter().map(|p| Placed { page: p.page, x: p.x, y: p.y, scale: p.scale }).collect(),
        })
        .collect();
    pw_page::pdf::write_papers(&work.head, &pages, &papers)
}

/// Writes to a file without a name (the portal is given the open file).
fn unnamed(data: &[u8]) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = std::env::temp_dir().join(format!("lenpitsu-print-{}-{:?}", std::process::id(), std::time::Instant::now()).replace([' ', '{', '}', ':'], ""));
    let mut f = std::fs::File::options().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    std::fs::remove_file(&path)?;
    f.write_all(data)?;
    f.rewind()?;
    Ok(f)
}

impl Printer for PortalPrinter {
    /// The unprintable edges cannot be known from the portal, so they are treated as none.
    fn paper(&self) -> Result<(f32, f32, Edges), String> {
        Ok((self.sheet.0, self.sheet.1, Edges { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 }))
    }

    fn start(&mut self, title: &str) -> Result<bool, String> {
        self.title = title.to_string();
        Ok(true)
    }

    fn print(&mut self, work: &Work, step: &mut dyn FnMut(usize) -> bool) -> Result<bool, String> {
        if !step(0) {
            return Ok(false);
        }
        let file = unnamed(&pdf(work)?).map_err(|e| e.to_string())?;
        // It cannot be stopped once passed on
        if !step(0) {
            return Ok(false);
        }
        let r = ask(&self.conn, |portal, token| {
            let options: Dict<'_> = HashMap::from([("handle_token", Value::from(token)), ("token", Value::from(self.token))]);
            portal.call("Print", &("", self.title.as_str(), Fd::from(&file), options))
        });
        match r {
            Ok(Reply::Done(_)) => {
                step(work.sheets.len());
                Ok(true)
            }
            Ok(Reply::Cancelled) => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_goes_to_the_portal_and_comes_back() {
        let mm = |v: f32| crate::print::dmm(v * 10.0);
        let wide = (mm(364.0), mm(257.0));
        assert_eq!(paper_name(wide.0, wide.1), "jis_b4");
        assert_eq!(paper_name(mm(100.0), mm(180.0)), "custom_1000x1800");
        let setup: HashMap<String, OwnedValue> = page_setup(wide).into_iter().map(|(k, v)| (k.to_string(), v.try_to_owned().unwrap())).collect();
        let answer = HashMap::from([("page-setup".to_string(), Value::from(setup).try_to_owned().unwrap())]);
        let (w, h) = chosen(&answer).unwrap();
        assert!((w - wide.0).abs() < 0.1 && (h - wide.1).abs() < 0.1, "{w} {h}");
        assert_eq!(chosen(&HashMap::new()), None);
    }
}
