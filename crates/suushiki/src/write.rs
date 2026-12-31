//! Writes the syntax tree as LaTeX. Reading back what was written gives the same tree (when compared with
//! [`normalize`](crate::normalize)).

use crate::parse::{ACCENTS, Atom, LARGE_OPS, Node, SYMBOLS, Variant, char_node, op_name};

/// Turns it into LaTeX.
pub fn to_latex(nodes: &[Node]) -> String {
    let mut s = String::new();
    list(&mut s, nodes);
    trim(&mut s);
    s
}

/// Drops the spaces at the end. The space of a space command (`\ `) is kept.
fn trim(s: &mut String) {
    let end = s.trim_end().len();
    let slashes = s[..end].bytes().rev().take_while(|b| *b == b'\\').count();
    let keep = usize::from(slashes % 2 == 1 && end < s.len());
    s.truncate(end + keep);
}

/// Writes a command. Adds a space so that the name does not run on when a letter follows.
fn cmd(s: &mut String, name: &str) {
    s.push('\\');
    s.push_str(name);
    if name.ends_with(|c: char| c.is_ascii_alphabetic()) {
        s.push(' ');
    }
}

fn list(s: &mut String, nodes: &[Node]) {
    for n in nodes {
        node(s, n);
    }
}

/// `{...}`. Something already grouped into one is not wrapped again.
fn braced(s: &mut String, n: &Node) {
    s.push('{');
    match n {
        Node::Group(l) => list(s, l),
        n => node(s, n),
    }
    trim(s);
    s.push('}');
}

fn command_with(s: &mut String, name: &str, arg: &Node) {
    s.push('\\');
    s.push_str(name);
    braced(s, arg);
}

/// How a character is written in LaTeX (without alphabets).
fn char_latex(s: &mut String, ch: char, atom: Atom) {
    match ch {
        '{' => return s.push_str("\\{"),
        '}' => return s.push_str("\\}"),
        '−' => return s.push('-'),
        '∗' => return s.push('*'),
        '′' => return s.push('\''),
        _ => {}
    }
    if let Some((name, ..)) = SYMBOLS.iter().find(|(_, c, a)| *c == ch && *a == atom) {
        return cmd(s, name);
    }
    s.push(ch);
}

fn delimiter(s: &mut String, d: Option<char>) {
    match d {
        None => s.push('.'),
        Some('{') => s.push_str("\\{"),
        Some('}') => s.push_str("\\}"),
        Some('‖') => s.push_str("\\|"),
        Some('⟨') => s.push_str("\\langle "),
        Some('⟩') => s.push_str("\\rangle "),
        Some('⌊') => s.push_str("\\lfloor "),
        Some('⌋') => s.push_str("\\rfloor "),
        Some('⌈') => s.push_str("\\lceil "),
        Some('⌉') => s.push_str("\\rceil "),
        Some(c) => s.push(c),
    }
}

fn matrix(s: &mut String, env: &str, rows: &[Vec<Node>]) {
    s.push_str(&format!("\\begin{{{env}}} "));
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            s.push_str(" \\\\ ");
        }
        for (k, c) in r.iter().enumerate() {
            if k > 0 {
                s.push_str(" & ");
            }
            match c {
                Node::Group(l) => list(s, l),
                n => node(s, n),
            }
        }
    }
    // If the last row is empty, write one more row separator (on reading, an empty row after the last
    // separator is dropped)
    if rows.len() > 1 && rows.last().is_some_and(|r| r.len() == 1 && r[0] == Node::Group(vec![])) {
        s.push_str(" \\\\");
    }
    s.push_str(&format!(" \\end{{{env}}}"));
}

fn node(s: &mut String, n: &Node) {
    match n {
        Node::Char { ch, atom, variant } => {
            let name = match variant {
                Variant::Normal => return char_latex(s, *ch, *atom),
                Variant::Upright if matches!(ch, '%' | '$' | '#' | '_' | '&') => {
                    s.push('\\');
                    return s.push(*ch);
                }
                Variant::Upright => "mathrm",
                Variant::Bold => "mathbf",
                Variant::BoldItalic => "bm",
                Variant::Blackboard => "mathbb",
                Variant::Calligraphic => "mathcal",
            };
            s.push('\\');
            s.push_str(name);
            s.push('{');
            char_latex(s, *ch, *atom);
            trim(s);
            s.push('}');
        }
        Node::OpName { name, .. } if op_name(name).is_some() => cmd(s, name),
        Node::OpName { name, .. } => s.push_str(&format!("\\operatorname{{{name}}}")),
        Node::LargeOp { ch, .. } => match LARGE_OPS.iter().find(|x| x.1 == *ch) {
            Some((name, ..)) => cmd(s, name),
            None => s.push(*ch),
        },
        Node::Group(_) => braced(s, n),
        Node::Scripts { base, sub, sup } => {
            node(s, base);
            trim(s);
            for (mark, x) in [('_', sub), ('^', sup)] {
                if let Some(x) = x {
                    s.push(mark);
                    braced(s, x);
                }
            }
        }
        Node::Frac { num, den } => {
            command_with(s, "frac", num);
            braced(s, den);
        }
        Node::Sqrt { index: None, body } => command_with(s, "sqrt", body),
        Node::Sqrt { index: Some(i), body } => {
            let mut index = String::new();
            match &**i {
                Node::Group(l) => list(&mut index, l),
                n => node(&mut index, n),
            }
            // With a `]` inside, the index would be read as ending there
            let mut depth = 0;
            let bare = index.chars().any(|c| {
                depth += i32::from(c == '{') - i32::from(c == '}');
                c == ']' && depth <= 0
            });
            if bare {
                index = format!("{{{index}}}");
            }
            s.push_str(&format!("\\sqrt[{index}]"));
            braced(s, body);
        }
        Node::Delimited { open, close, body } => {
            if let [Node::Matrix { rows }] = &body[..] {
                let env = match (open, close) {
                    (Some('('), Some(')')) => Some("pmatrix"),
                    (Some('['), Some(']')) => Some("bmatrix"),
                    (Some('{'), Some('}')) => Some("Bmatrix"),
                    (Some('|'), Some('|')) => Some("vmatrix"),
                    (Some('‖'), Some('‖')) => Some("Vmatrix"),
                    (Some('{'), None) => Some("cases"),
                    _ => None,
                };
                if let Some(env) = env {
                    return matrix(s, env, rows);
                }
            }
            s.push_str("\\left");
            delimiter(s, *open);
            list(s, body);
            s.push_str("\\right");
            delimiter(s, *close);
        }
        Node::Matrix { rows } => matrix(s, "matrix", rows),
        Node::Text(t) => {
            // Unpaired braces cannot be written
            let mut depth = 0i32;
            let ok = t.chars().all(|c| {
                depth += i32::from(c == '{') - i32::from(c == '}');
                depth >= 0
            }) && depth == 0;
            let t = if ok { t.clone() } else { t.replace(['{', '}'], "") };
            s.push_str(&format!("\\text{{{t}}}"));
        }
        Node::Space(em) => {
            let near = |x: f32| (em - x).abs() < 0.01;
            let known = [("!", -3.0 / 18.0), (",", 3.0 / 18.0), (":", 4.0 / 18.0), (";", 5.0 / 18.0), (" ", 0.25), ("quad", 1.0), ("qquad", 2.0)];
            cmd(s, known.iter().find(|x| near(x.1)).map_or(",", |x| x.0));
        }
        Node::Accent { accent, body } => {
            let name = ACCENTS.iter().find(|x| x.1 == *accent).map_or("hat", |x| x.0);
            command_with(s, name, body);
        }
    }
}

/// Puts trees into a form for comparison. Unwraps groups with a single item, and makes nested groups uniform.
pub fn normalize(nodes: &[Node]) -> Vec<Node> {
    nodes.iter().map(norm).collect()
}

fn norm(n: &Node) -> Node {
    let b = |n: &Node| Box::new(norm(n));
    let o = |n: &Option<Box<Node>>| n.as_ref().map(|n| b(n));
    match n {
        Node::Group(l) => {
            let mut l = normalize(l);
            if l.len() == 1 { l.remove(0) } else { Node::Group(l) }
        }
        Node::Scripts { base, sub, sup } => Node::Scripts { base: b(base), sub: o(sub), sup: o(sup) },
        Node::Frac { num, den } => Node::Frac { num: b(num), den: b(den) },
        Node::Sqrt { index, body } => Node::Sqrt { index: o(index), body: b(body) },
        Node::Delimited { open, close, body } => Node::Delimited { open: *open, close: *close, body: normalize(body) },
        Node::Matrix { rows } => Node::Matrix { rows: rows.iter().map(|r| normalize(r)).collect() },
        Node::Accent { accent, body } => Node::Accent { accent: *accent, body: b(body) },
        n => n.clone(),
    }
}

/// Whether the formula has unfilled places (an empty numerator, denominator, radicand or script, or a matrix
/// cell with only `{}`).
pub fn has_holes(nodes: &[Node]) -> bool {
    let empty = |n: &Node| is_hole(n) || has_holes(std::slice::from_ref(n));
    nodes.iter().any(|n| match n {
        Node::Group(l) => has_holes(l),
        Node::Scripts { base, sub, sup } => {
            has_holes(std::slice::from_ref(base)) || sub.as_deref().is_some_and(empty) || sup.as_deref().is_some_and(empty)
        }
        Node::Frac { num, den } => empty(num) || empty(den),
        Node::Sqrt { index, body } => index.as_deref().is_some_and(empty) || empty(body),
        Node::Accent { body, .. } => empty(body),
        Node::Delimited { body, .. } => has_holes(body),
        Node::Matrix { rows } => rows.iter().flatten().any(|c| match c {
            Node::Group(l) => matches!(&l[..], [Node::Group(x)] if x.is_empty()) || has_holes(l),
            n => has_holes(std::slice::from_ref(n)),
        }),
        _ => false,
    })
}

pub(crate) fn is_hole(n: &Node) -> bool {
    matches!(n, Node::Group(l) if l.is_empty())
}

/// How one character is written in LaTeX (used for the list of symbols and so on).
pub fn char_to_latex(ch: char) -> String {
    to_latex(&[char_node(ch)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `]` in the index of a radical does not cut the formula short.
    #[test]
    fn brackets_in_a_root_index() {
        let nodes = crate::parse_simple("root([a+b])(x)").unwrap().nodes;
        let l = to_latex(&nodes);
        assert_eq!(to_latex(&crate::parse(&l).unwrap()), l);
        assert!(l.ends_with("{x}"), "{l}");
        assert!(crate::parse_simple(&"sin ".repeat(20_000)).is_err());
    }

    /// Braces in the simple notation are of the same kind as `\\{` in LaTeX (the same spacing around them).
    #[test]
    fn braces_are_the_same_in_both_notations() {
        let nodes = crate::parse_simple("x={a}").unwrap().nodes;
        let l = to_latex(&nodes);
        assert_eq!(normalize(&crate::parse(&l).unwrap()), normalize(&nodes), "{l}");
    }

    /// An empty last row also remains after writing and reading back.
    #[test]
    fn empty_last_rows_stay() {
        for src in [r"\begin{cases}\\\\\end{cases}", r"\begin{matrix}a\\\\\end{matrix}"] {
            let nodes = crate::parse(src).unwrap();
            assert_eq!(normalize(&crate::parse(&to_latex(&nodes)).unwrap()), normalize(&nodes));
        }
    }
}
