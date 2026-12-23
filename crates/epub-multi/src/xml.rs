//! A small XML tree for reading. Namespaces are handled by local name, with the prefix dropped.

use std::collections::BTreeMap;

use quick_xml::events::Event;
use quick_xml::XmlVersion;
use quick_xml::reader::Reader;

use crate::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Element {
    /// Local name (no prefix).
    pub name: String,
    /// Attributes (names keep their prefix, for example `rendition:layout`).
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(String::as_str)
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.elements().filter(move |e| e.name == name)
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        for n in &self.children {
            match n {
                Node::Text(t) => s.push_str(t),
                Node::Element(e) => s.push_str(&e.text()),
            }
        }
        s
    }
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

fn start_element(e: &quick_xml::events::BytesStart<'_>) -> Result<Element, Error> {
    let name = e.name().as_ref().to_string();
    let mut el = Element { name: local(&name), ..Element::default() };
    for a in e.attributes() {
        let a = a.map_err(|err| Error::Xml(err.to_string()))?;
        let key = a.key.as_ref().to_string();
        let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(|err| Error::Xml(err.to_string()))?.into_owned();
        el.attrs.insert(key, value);
    }
    Ok(el)
}

/// Reads the whole document and returns the root element.
pub(crate) fn parse(src: &str) -> Result<Element, Error> {
    let mut reader = Reader::from_str(src);
    let mut stack: Vec<Element> = vec![Element::default()];
    loop {
        let ev = reader.read_event().map_err(|e| Error::Xml(e.to_string()))?;
        match ev {
            Event::Start(e) => stack.push(start_element(&e)?),
            Event::Empty(e) => {
                let el = start_element(&e)?;
                stack.last_mut().expect("stack").children.push(Node::Element(el));
            }
            Event::End(_) => {
                let el = stack.pop().expect("stack");
                let parent = stack.last_mut().ok_or_else(|| Error::Xml("終了タグが多い".into()))?;
                parent.children.push(Node::Element(el));
            }
            Event::Text(t) => {
                let s = t.xml10_content().into_owned();
                push_text(stack.last_mut().expect("stack"), &s);
            }
            Event::CData(t) => {
                let s = t.into_inner().into_owned();
                push_text(stack.last_mut().expect("stack"), &s);
            }
            Event::GeneralRef(r) => {
                let s = if let Some(c) = r.resolve_char_ref().map_err(|e| Error::Xml(e.to_string()))? {
                    c.to_string()
                } else {
                    match &*r.into_inner() {
                        "amp" => "&".into(),
                        "lt" => "<".into(),
                        "gt" => ">".into(),
                        "quot" => "\"".into(),
                        "apos" => "'".into(),
                        other => return Err(Error::Xml(format!("未定義の実体参照 &{other};"))),
                    }
                };
                push_text(stack.last_mut().expect("stack"), &s);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let doc = stack.pop().ok_or_else(|| Error::Xml("空の文書".into()))?;
    if !stack.is_empty() {
        return Err(Error::Xml("閉じていない要素がある".into()));
    }
    doc.elements().next().cloned().ok_or_else(|| Error::Xml("ルート要素がない".into()))
}

fn push_text(el: &mut Element, s: &str) {
    if let Some(Node::Text(t)) = el.children.last_mut() {
        t.push_str(s);
    } else {
        el.children.push(Node::Text(s.to_string()));
    }
}

/// Escaping for attribute values and text. Drops control characters that XML 1.0 cannot contain.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if c < ' ' && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}
