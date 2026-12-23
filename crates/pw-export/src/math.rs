//! Export of math: MathML (EPUB; math-core) and OMML (docx; our own code, from the tree of `suushiki`).

use std::fmt::Write as _;
use std::sync::OnceLock;

use epub_multi::escape;
use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};
use suushiki::{Accent, Atom, Node, Variant};

/// Type of the annotation that keeps the original LaTeX. Reading uses this.
pub const TEX: &str = "application/x-tex";

/// `<math>` for a formula. The original LaTeX is kept in an annotation. A formula that cannot become MathML
/// is inserted as LaTeX text.
pub fn mathml(latex: &str, display: bool) -> String {
    static CONVERTER: OnceLock<Option<LatexToMathML>> = OnceLock::new();
    let converter = CONVERTER.get_or_init(|| {
        let config = MathCoreConfig { xml_namespace: true, annotation: true, ..Default::default() };
        LatexToMathML::new(config, vec![]).ok()
    });
    let mode = if display { MathDisplay::Block } else { MathDisplay::Inline };
    // A bare `%` is a character in Lenpitsu. The converter reads it as the start of a comment, so pass `\\%`
    // and restore the original notation afterwards
    let safe = escape_percent(latex);
    let made = converter.as_ref().and_then(|c| c.convert_with_local_state(&safe, mode).ok()).map(|r| r.mathml);
    let made = made.map(|m| if safe == latex { m } else { m.replace(&*escape(&safe), &escape(latex)) });
    let made = made.filter(|m| well_formed(m, latex)).unwrap_or_else(|| {
        let block = if display { " display=\"block\"" } else { "" };
        let t = escape(latex);
        format!(
            "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"{block}><semantics><mtext>{t}</mtext>\
<annotation encoding=\"{TEX}\">{t}</annotation></semantics></math>"
        )
    });
    // Put the LaTeX into the alternative text too, so that screen readers can tell what the formula is
    made.replacen("<math", &format!("<math alttext=\"{}\"", escape(latex)), 1)
}

fn escape_percent(latex: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in latex.chars() {
        if c == '%' && !escaped {
            out.push('\\');
        }
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}

/// Whether the LaTeX comes back unchanged when the output is read as XML.
fn well_formed(m: &str, latex: &str) -> bool {
    let wrapped = format!("<html><body><p>{m}</p></body></html>");
    let mut out = Vec::new();
    let mut ids = pw_model::IdGen::fixed(1);
    crate::flow::read_chapter(&wrapped, &mut out, &mut ids, &mut Default::default(), true).is_ok()
        && out.len() == 1
        && out[0].math_at(0).is_some_and(|x| x.0 == latex)
}

/// Math for docx (`m:oMath`, or `m:oMathPara` for display math). A formula that cannot be read is inserted as
/// LaTeX text.
pub fn omml(latex: &str, display: bool) -> String {
    let body = match suushiki::parse(latex) {
        Ok(nodes) => list(&nodes),
        Err(_) => text(latex),
    };
    if display { format!("<m:oMathPara><m:oMath>{body}</m:oMath></m:oMathPara>") } else { format!("<m:oMath>{body}</m:oMath>") }
}

fn run(props: &str, t: &str) -> String {
    let props = if props.is_empty() { String::new() } else { format!("<m:rPr>{props}</m:rPr>") };
    format!("<m:r>{props}<w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/></w:rPr><m:t xml:space=\"preserve\">{}</m:t></m:r>", escape(t))
}

fn text(t: &str) -> String {
    run("<m:nor/>", t)
}

fn list(nodes: &[Node]) -> String {
    list_in(nodes, 0)
}

/// `inside` is the number of large operators currently nested. When there are too many, put things after
/// instead of inside (so that nesting does not get too deep).
fn list_in(nodes: &[Node], inside: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while i < nodes.len() {
        let n = &nodes[i];
        i += 1;
        if let Some((ch, limits, sub, sup)) = nary(n) {
            // Large operators in Word hold the expression they apply to. Include everything up to the next
            // relation symbol (= and so on)
            let rest = &nodes[i..];
            let end = rest.iter().position(|n| matches!(n, Node::Char { atom: Atom::Rel | Atom::Punct, .. })).unwrap_or(rest.len());
            let end = if inside < 8 { end } else { 0 };
            let _ = write!(
                s,
                "<m:nary><m:naryPr><m:chr m:val=\"{}\"/><m:limLoc m:val=\"{}\"/>{}{}</m:naryPr><m:sub>{}</m:sub><m:sup>{}</m:sup><m:e>{}</m:e></m:nary>",
                escape(&ch.to_string()),
                if limits { "undOvr" } else { "subSup" },
                if sub.is_none() { "<m:subHide m:val=\"1\"/>" } else { "" },
                if sup.is_none() { "<m:supHide m:val=\"1\"/>" } else { "" },
                sub.map(node).unwrap_or_default(),
                sup.map(node).unwrap_or_default(),
                list_in(&rest[..end], inside + 1)
            );
            i += end;
            continue;
        }
        s.push_str(&node(n));
    }
    s
}

type Nary<'a> = (char, bool, Option<&'a Node>, Option<&'a Node>);

fn nary(n: &Node) -> Option<Nary<'_>> {
    match n {
        Node::LargeOp { ch, limits } => Some((*ch, *limits, None, None)),
        Node::Scripts { base, sub, sup } => match **base {
            Node::LargeOp { ch, limits } => Some((ch, limits, sub.as_deref(), sup.as_deref())),
            _ => None,
        },
        _ => None,
    }
}

fn node(n: &Node) -> String {
    match n {
        Node::Char { ch, variant, .. } => {
            let props = match variant {
                Variant::Normal => "",
                Variant::Upright => "<m:sty m:val=\"p\"/>",
                Variant::Bold => "<m:sty m:val=\"b\"/>",
                Variant::BoldItalic => "<m:sty m:val=\"bi\"/>",
                Variant::Blackboard => "<m:scr m:val=\"double-struck\"/><m:sty m:val=\"p\"/>",
                Variant::Calligraphic => "<m:scr m:val=\"script\"/>",
            };
            run(props, &ch.to_string())
        }
        Node::OpName { name, .. } => run("<m:sty m:val=\"p\"/>", name),
        Node::LargeOp { .. } => list(std::slice::from_ref(n)),
        Node::Group(g) => list(g),
        Node::Scripts { base, .. } if matches!(**base, Node::LargeOp { .. }) => list(std::slice::from_ref(n)),
        Node::Scripts { base, sub, sup } => {
            let limits = matches!(**base, Node::OpName { limits: true, .. });
            let mut b = node(base);
            let (sub, sup) = (sub.as_deref().map(node), sup.as_deref().map(node));
            if limits {
                if let Some(x) = sub {
                    b = format!("<m:limLow><m:e>{b}</m:e><m:lim>{x}</m:lim></m:limLow>");
                }
                if let Some(x) = sup {
                    b = format!("<m:limUpp><m:e>{b}</m:e><m:lim>{x}</m:lim></m:limUpp>");
                }
                return b;
            }
            match (sub, sup) {
                (Some(d), Some(u)) => format!("<m:sSubSup><m:e>{b}</m:e><m:sub>{d}</m:sub><m:sup>{u}</m:sup></m:sSubSup>"),
                (Some(d), None) => format!("<m:sSub><m:e>{b}</m:e><m:sub>{d}</m:sub></m:sSub>"),
                (None, Some(u)) => format!("<m:sSup><m:e>{b}</m:e><m:sup>{u}</m:sup></m:sSup>"),
                (None, None) => b,
            }
        }
        Node::Frac { num, den } => format!("<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>", node(num), node(den)),
        Node::Sqrt { index, body } => format!(
            "<m:rad>{}<m:deg>{}</m:deg><m:e>{}</m:e></m:rad>",
            if index.is_none() { "<m:radPr><m:degHide m:val=\"1\"/></m:radPr>" } else { "" },
            index.as_deref().map(node).unwrap_or_default(),
            node(body)
        ),
        Node::Delimited { open, close, body } => {
            let c = |c: &Option<char>| c.map(|c| escape(&c.to_string())).unwrap_or_default();
            format!(
                "<m:d><m:dPr><m:begChr m:val=\"{}\"/><m:endChr m:val=\"{}\"/></m:dPr><m:e>{}</m:e></m:d>",
                c(open),
                c(close),
                list(body)
            )
        }
        Node::Matrix { rows } => {
            let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let mut s = format!("<m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val=\"{cols}\"/><m:mcJc m:val=\"center\"/></m:mcPr></m:mc></m:mcs></m:mPr>");
            for r in rows {
                s.push_str("<m:mr>");
                for i in 0..cols {
                    let _ = write!(s, "<m:e>{}</m:e>", r.get(i).map(node).unwrap_or_default());
                }
                s.push_str("</m:mr>");
            }
            s.push_str("</m:m>");
            s
        }
        Node::Text(t) => text(t),
        // Express only wide spaces as space characters (Word adds narrow ones itself)
        Node::Space(em) if *em >= 0.9 => text("\u{2003}"),
        Node::Space(_) => String::new(),
        Node::Accent { accent, body } => {
            let e = node(body);
            let bar = |pos| format!("<m:bar><m:barPr><m:pos m:val=\"{pos}\"/></m:barPr><m:e>{e}</m:e></m:bar>");
            let chr = match accent {
                Accent::Overline => return bar("top"),
                Accent::Underline => return bar("bot"),
                Accent::Hat => '\u{302}',
                Accent::Tilde => '\u{303}',
                Accent::Bar => '\u{305}',
                Accent::Vec => '\u{20D7}',
                Accent::Dot => '\u{307}',
                Accent::Ddot => '\u{308}',
            };
            format!("<m:acc><m:accPr><m:chr m:val=\"{chr}\"/></m:accPr><m:e>{e}</m:e></m:acc>")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_become_well_formed_xml() {
        for l in [
            r"\frac{a}{b}", r"x_i^2", r"\sum_{i=1}^n i^2 = 3", r"\int_0^1 f(x)\,dx", r"\lim_{x \to 0} x", r"\sqrt[3]{x}", r"a < b \& c",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}", r"\text{速さ} = \frac{\text{距離}}{\text{時間}}", r"\hat{x} + \overline{ab}",
            r"\left\{ x \right.", r"\mathbb{R}", r"\nosuchcommand{x}", "\u{3042}<",
        ] {
            for d in [false, true] {
                let m = mathml(l, d);
                assert!(well_formed(&m, l), "{l}: {m}");
                assert_eq!(m.contains("display=\"block\""), d, "{m}");
                let o = format!("<x xmlns:m=\"m\" xmlns:w=\"w\">{}</x>", omml(l, d));
                let mut r = quick_xml::Reader::from_str(&o);
                while !matches!(r.read_event().unwrap(), quick_xml::events::Event::Eof) {}
            }
        }
        // What follows a bare `%` is not lost either
        let m = mathml(r"50% + x \% y", false);
        assert!(m.contains("<mi>x</mi>") && m.contains("<mi>y</mi>") && well_formed(&m, r"50% + x \% y"), "{m}");
        // Deep nesting does not crash it either
        omml(&r"\sum ".repeat(20_000), true);
        // Ordinary formulas do not take the fallback to plain text
        assert!(mathml(r"\frac{a}{b}", true).contains("<mfrac>"));
        assert!(omml(r"\sum_{i=1}^n i^2 = 3", true).contains("</m:e></m:nary><m:r>"));
    }
}
