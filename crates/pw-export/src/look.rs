//! How the look ([`Look`]) is recorded, and how it is written in CSS and docx.

use pw_model::{Colors, Document, Head, Look, Tone};
use serde_json::{Value, json};

/// The form for recording the look. Not only the name of the theme but all the values are written.
pub(crate) fn record(l: &Look) -> Value {
    let c = |c: [u8; 3]| format!("#{}", hex(c));
    let head = |h: &Head| {
        let color = match h.color {
            Tone::Black => "black",
            Tone::Dark => "dark",
            Tone::Light => "light",
        };
        json!({ "size": h.size, "bold": h.bold, "color": color, "before": h.before, "after": h.after, "center": h.center })
    };
    json!({
        "theme": l.theme,
        "colors": { "name": l.colors.name, "dark": c(l.colors.dark), "light": c(l.colors.light), "line": c(l.colors.line), "ground": c(l.colors.ground) },
        "body_heading": l.body_heading,
        "gap": l.gap,
        "heads": l.heads.iter().map(head).collect::<Vec<_>>(),
    })
}

/// Restores it from the record. A value that cannot be read becomes that of the theme (standard if the name
/// is unknown), and values out of range are brought into range. It is never an error, so that the document
/// opens whatever the record is.
pub(crate) fn read(v: &Value) -> Option<Look> {
    let v = v.as_object()?;
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(|s| s.chars().filter(|c| !c.is_control()).take(40).collect::<String>());
    let theme = text(v.get("theme")).unwrap_or_default();
    let mut l = Look::themed(&theme).unwrap_or_default();
    if !theme.is_empty() {
        l.theme = theme;
    }
    let number = |v: Option<&Value>, to: &mut u16| {
        if let Some(n) = v.and_then(Value::as_f64) {
            *to = n.round().clamp(0.0, 60000.0) as u16;
        }
    };
    let yes = |v: Option<&Value>, to: &mut bool| {
        if let Some(b) = v.and_then(Value::as_bool) {
            *to = b;
        }
    };
    if let Some(c) = v.get("colors").and_then(Value::as_object) {
        let name = text(c.get("name")).unwrap_or_default();
        if let Some(known) = Colors::named(&name) {
            l.colors = known;
        }
        if !name.is_empty() {
            l.colors.name = name;
        }
        for (key, to) in [("dark", &mut l.colors.dark), ("light", &mut l.colors.light), ("line", &mut l.colors.line), ("ground", &mut l.colors.ground)] {
            if let Some(v) = c.get(key).and_then(Value::as_str).and_then(from_hex) {
                *to = v;
            }
        }
    }
    yes(v.get("body_heading"), &mut l.body_heading);
    number(v.get("gap"), &mut l.gap);
    for (h, v) in l.heads.iter_mut().zip(v.get("heads").and_then(Value::as_array).into_iter().flatten()) {
        number(v.get("size"), &mut h.size);
        yes(v.get("bold"), &mut h.bold);
        number(v.get("before"), &mut h.before);
        number(v.get("after"), &mut h.after);
        yes(v.get("center"), &mut h.center);
        match v.get("color").and_then(Value::as_str) {
            Some("black") => h.color = Tone::Black,
            Some("dark") => h.color = Tone::Dark,
            Some("light") => h.color = Tone::Light,
            _ => {}
        }
    }
    l.normalized()
}

/// `RRGGBB`.
pub(crate) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("{r:02x}{g:02x}{b:02x}")
}

fn from_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#').filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// The look of the reflowable version. The reader decides the size and color of the text, so they are not
/// written. On manuscript paper only the colors apply.
pub(crate) fn css(doc: &Document) -> String {
    use std::fmt::Write;
    let Some(l) = &doc.look else { return String::new() };
    let mut s = String::new();
    let mut colored = Vec::new();
    let names = ["h1", "h2", "h3, h4, h5, h6"];
    for (i, (name, h)) in names.iter().zip(&l.heads).enumerate() {
        let mut rules = String::new();
        if doc.mode == pw_model::Mode::Yokogaki {
            // The spaces are written as a ratio to the size of the heading's text
            let em = |v: u16| (f32::from(v) * 1000.0 / f32::from(h.size)).round() / 100.0;
            let _ = write!(
                rules,
                " font-size: {}em; font-weight: {}; text-align: {}; margin: {}em 0 {}em;",
                f32::from(h.size) / 100.0,
                if h.bold { "bold" } else { "normal" },
                if h.center { "center" } else { "start" },
                em(h.before),
                em(h.after)
            );
        }
        let c = l.color(i as u8 + 1);
        if c != [0; 3] {
            let _ = write!(rules, " color: #{};", hex(c));
            colored.push(*name);
        }
        if !rules.is_empty() {
            let _ = writeln!(s, "{name} {{{rules} }}");
        }
    }
    if doc.mode == pw_model::Mode::Yokogaki {
        let _ = writeln!(s, "body > p {{ margin: 0 0 {}em; }}", f32::from(l.gap) / 10.0);
    }
    let table = l.colors.line != Colors::default().line || l.colors.ground != Colors::default().ground;
    if table {
        let _ = writeln!(s, "th, td {{ border-color: #{}; }}\nth {{ background: #{}; }}", hex(l.colors.line), hex(l.colors.ground));
    }
    // On a dark screen, it is left to the reader's text color
    if table || !colored.is_empty() {
        s.push_str("@media (prefers-color-scheme: dark) {\n");
        if !colored.is_empty() {
            let _ = writeln!(s, "{} {{ color: inherit; }}", colored.join(", "));
        }
        if table {
            s.push_str("th { background: transparent; }\n");
        }
        s.push_str("}\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_and_read() {
        for t in Look::THEMES {
            let l = Look::themed(t).unwrap();
            assert_eq!(read(&record(&l)), l.normalized(), "{t}");
        }
        let l = Look::themed("novel").unwrap().with_colors(Colors::named("crimson").unwrap());
        assert_eq!(read(&record(&l)), Some(l.clone()));
        // Themes and colors added in a later version are still shown by their values
        let mut new = l;
        new.theme = "spring".into();
        new.colors.name = "pink".into();
        new.colors.dark = [1, 2, 3];
        assert_eq!(read(&record(&new)), Some(new));
    }

    #[test]
    fn broken_values_never_stop_reading() {
        for v in ["null", "3", "\"x\"", "[]", "{}", r#"{"theme":5,"colors":7,"gap":"a","heads":{}}"#, r##"{"colors":{"dark":"#12345","light":"zz"},"heads":[1,null,"a",{},{}]}"##] {
            assert_eq!(read(&serde_json::from_str(v).unwrap()), None, "{v}");
        }
        let v = r##"{"theme":"report\u0000","gap":-5,"heads":[{"size":1e9,"before":-1,"color":"red"},{"after":99999}]}"##;
        let l = read(&serde_json::from_str(v).unwrap()).unwrap();
        assert_eq!((l.theme.as_str(), l.gap, l.heads[0].size, l.heads[0].before, l.heads[1].after), ("report", 0, 300, 0, 60));
    }
}
