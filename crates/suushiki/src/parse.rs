//! Turns the LaTeX math notation (the commonly used part) into a syntax tree.

use std::fmt;

/// Kind of atom (the classification of TeX; decides the spacing between atoms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Atom {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

/// Alphabet of a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Default (Latin letters and lowercase Greek are italic, everything else upright).
    Normal,
    Upright,
    Bold,
    BoldItalic,
    Blackboard,
    Calligraphic,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// One character.
    Char { ch: char, atom: Atom, variant: Variant },
    /// Operator name (\sin, \det and so on; set upright). `limits` tells whether scripts go above and below
    /// in display style (\lim and so on).
    OpName { name: String, limits: bool },
    /// Large operator (∑, ∫ and so on).
    LargeOp { ch: char, limits: bool },
    Group(Vec<Node>),
    Scripts { base: Box<Node>, sub: Option<Box<Node>>, sup: Option<Box<Node>> },
    Frac { num: Box<Node>, den: Box<Node> },
    Sqrt { index: Option<Box<Node>>, body: Box<Node> },
    /// \left ... \right (`None` is ".", meaning no delimiter).
    Delimited { open: Option<char>, close: Option<char>, body: Vec<Node> },
    /// Matrix (pmatrix and so on are wrapped in Delimited).
    Matrix { rows: Vec<Vec<Node>> },
    /// \text{...}
    Text(String),
    /// Explicit space (em).
    Space(f32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    /// Byte position in the input.
    pub at: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}（{} バイト目）", self.message, self.at)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Cmd(String),
    Char(char),
    Open,
    Close,
    Sup,
    Sub,
    Amp,
    Newline,
    /// Contents of \text{...} (as they are, including spaces).
    Text(String),
}

fn tokenize(s: &str) -> Result<Vec<(Tok, usize)>, ParseError> {
    let mut out = Vec::new();
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let t = match c {
            '\\' => {
                let mut name = String::new();
                match it.peek() {
                    Some(&(_, n)) if n.is_ascii_alphabetic() => {
                        while let Some(&(_, n)) = it.peek() {
                            if !n.is_ascii_alphabetic() {
                                break;
                            }
                            name.push(n);
                            it.next();
                        }
                    }
                    Some(&(_, n)) => {
                        name.push(n);
                        it.next();
                    }
                    None => return Err(ParseError { message: "\\ の後に命令名がない".into(), at: i }),
                }
                if name == "\\" {
                    Tok::Newline
                } else if matches!(name.as_str(), "text" | "textrm" | "mbox") {
                    while it.peek().is_some_and(|&(_, n)| n.is_whitespace()) {
                        it.next();
                    }
                    if it.next().map(|x| x.1) != Some('{') {
                        return Err(ParseError { message: format!("\\{name} の後に {{ が必要"), at: i });
                    }
                    let mut depth = 0;
                    let mut text = String::new();
                    loop {
                        match it.next() {
                            Some((_, '{')) => {
                                depth += 1;
                                text.push('{');
                            }
                            Some((_, '}')) if depth == 0 => break,
                            Some((_, '}')) => {
                                depth -= 1;
                                text.push('}');
                            }
                            Some((_, c)) => text.push(c),
                            None => return Err(ParseError { message: "} が足りない".into(), at: i }),
                        }
                    }
                    Tok::Text(text)
                } else {
                    Tok::Cmd(name)
                }
            }
            '{' => Tok::Open,
            '}' => Tok::Close,
            '^' => Tok::Sup,
            '_' => Tok::Sub,
            '&' => Tok::Amp,
            c if c.is_whitespace() => continue,
            c => Tok::Char(c),
        };
        out.push((t, i));
    }
    Ok(out)
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    len: usize,
}

/// Marker for passing matrix separators (& and \\) found while parsing to the level above.
enum Stop {
    End,
    Close,
    Amp,
    Newline,
    Right,
    EndEnv,
}

impl Parser {
    fn at(&self) -> usize {
        self.toks.get(self.pos).map(|t| t.1).unwrap_or(self.len)
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, ParseError> {
        Err(ParseError { message: msg.into(), at: self.at() })
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.0)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).map(|t| t.0.clone());
        self.pos += 1;
        t
    }

    /// Reads a sequence. Also returns why it ended.
    fn list(&mut self) -> Result<(Vec<Node>, Stop), ParseError> {
        let mut out: Vec<Node> = Vec::new();
        loop {
            let Some(t) = self.peek().cloned() else { return Ok((out, Stop::End)) };
            match t {
                Tok::Close => {
                    self.pos += 1;
                    return Ok((out, Stop::Close));
                }
                Tok::Amp => {
                    self.pos += 1;
                    return Ok((out, Stop::Amp));
                }
                Tok::Newline => {
                    self.pos += 1;
                    return Ok((out, Stop::Newline));
                }
                Tok::Cmd(ref c) if c == "right" => return Ok((out, Stop::Right)),
                Tok::Cmd(ref c) if c == "end" => {
                    self.pos += 1;
                    self.braced_word()?;
                    return Ok((out, Stop::EndEnv));
                }
                Tok::Sup | Tok::Sub => {
                    self.pos += 1;
                    let arg = self.argument()?;
                    let base = out.pop().unwrap_or(Node::Group(Vec::new()));
                    let (base, mut sub, mut sup) = match base {
                        Node::Scripts { base, sub, sup } => (base, sub, sup),
                        b => (Box::new(b), None, None),
                    };
                    let slot = if t == Tok::Sup { &mut sup } else { &mut sub };
                    if slot.is_some() {
                        return self.err("添字が二重になっている");
                    }
                    *slot = Some(Box::new(arg));
                    out.push(Node::Scripts { base, sub, sup });
                }
                _ => {
                    let n = self.atom()?;
                    out.push(n);
                }
            }
        }
    }

    fn braced_word(&mut self) -> Result<String, ParseError> {
        if self.next() != Some(Tok::Open) {
            return self.err("{ が必要");
        }
        let mut s = String::new();
        loop {
            match self.next() {
                Some(Tok::Char(c)) => s.push(c),
                Some(Tok::Close) => return Ok(s),
                _ => return self.err("名前の書き方が正しくない"),
            }
        }
    }

    /// One argument ({...}, or one character or command).
    fn argument(&mut self) -> Result<Node, ParseError> {
        match self.peek() {
            Some(Tok::Open) => {
                self.pos += 1;
                let (l, stop) = self.list()?;
                if !matches!(stop, Stop::Close) {
                    return self.err("} が足りない");
                }
                Ok(Node::Group(l))
            }
            Some(_) => self.atom(),
            None => self.err("引数がない"),
        }
    }

    fn delimiter(&mut self) -> Result<Option<char>, ParseError> {
        match self.next() {
            Some(Tok::Char('.')) => Ok(None),
            Some(Tok::Char(c)) => Ok(Some(c)),
            Some(Tok::Cmd(c)) => match c.as_str() {
                "{" | "lbrace" => Ok(Some('{')),
                "}" | "rbrace" => Ok(Some('}')),
                "langle" => Ok(Some('⟨')),
                "rangle" => Ok(Some('⟩')),
                "|" | "Vert" => Ok(Some('‖')),
                "vert" => Ok(Some('|')),
                "lfloor" => Ok(Some('⌊')),
                "rfloor" => Ok(Some('⌋')),
                "lceil" => Ok(Some('⌈')),
                "rceil" => Ok(Some('⌉')),
                _ => self.err(format!("区切りに使えない命令: \\{c}")),
            },
            _ => self.err("区切りの字が必要"),
        }
    }

    fn atom(&mut self) -> Result<Node, ParseError> {
        let Some(t) = self.next() else { return self.err("式が途中で終わっている") };
        match t {
            Tok::Open => {
                let (l, stop) = self.list()?;
                if !matches!(stop, Stop::Close) {
                    return self.err("} が足りない");
                }
                Ok(Node::Group(l))
            }
            Tok::Char(c) => Ok(char_node(c)),
            Tok::Text(t) => Ok(Node::Text(t)),
            Tok::Cmd(name) => self.command(&name),
            _ => self.err("ここには書けない記号"),
        }
    }

    fn styled(&mut self, v: Variant) -> Result<Node, ParseError> {
        let arg = match self.argument()? {
            // Unwrap a single character (so that the italic correction works when it becomes the base of a
            // script)
            Node::Group(mut l) if l.len() == 1 => l.pop().unwrap_or(Node::Group(Vec::new())),
            a => a,
        };
        Ok(restyle(arg, v))
    }

    fn command(&mut self, name: &str) -> Result<Node, ParseError> {
        let sp = |em: f32| Ok(Node::Space(em));
        match name {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.argument()?;
                let den = self.argument()?;
                Ok(Node::Frac { num: Box::new(num), den: Box::new(den) })
            }
            "sqrt" => {
                let index = if self.peek() == Some(&Tok::Char('[')) {
                    self.pos += 1;
                    let mut idx = Vec::new();
                    while self.peek() != Some(&Tok::Char(']')) {
                        if self.peek().is_none() {
                            return self.err("] が足りない");
                        }
                        idx.push(self.atom()?);
                    }
                    self.pos += 1;
                    Some(Box::new(Node::Group(idx)))
                } else {
                    None
                };
                let body = self.argument()?;
                Ok(Node::Sqrt { index, body: Box::new(body) })
            }
            "left" => {
                let open = self.delimiter()?;
                let (body, stop) = self.list()?;
                if !matches!(stop, Stop::Right) {
                    return self.err("\\right が足りない");
                }
                self.pos += 1;
                let close = self.delimiter()?;
                Ok(Node::Delimited { open, close, body })
            }
            "begin" => {
                let env = self.braced_word()?;
                let (open, close) = match env.as_str() {
                    "matrix" => (None, None),
                    "pmatrix" => (Some('('), Some(')')),
                    "bmatrix" => (Some('['), Some(']')),
                    "Bmatrix" => (Some('{'), Some('}')),
                    "vmatrix" => (Some('|'), Some('|')),
                    "Vmatrix" => (Some('‖'), Some('‖')),
                    "cases" => (Some('{'), None),
                    _ => return self.err(format!("未対応の環境: {env}")),
                };
                let mut rows = vec![Vec::new()];
                loop {
                    let (cell, stop) = self.list()?;
                    rows.last_mut().expect("row").push(Node::Group(cell));
                    match stop {
                        Stop::Amp => {}
                        Stop::Newline => rows.push(Vec::new()),
                        Stop::EndEnv => break,
                        _ => return self.err(format!("\\end{{{env}}} が足りない")),
                    }
                }
                if rows.len() > 1 && rows.last().is_some_and(|r| r.len() == 1 && r[0] == Node::Group(vec![])) {
                    rows.pop();
                }
                let m = Node::Matrix { rows };
                Ok(if open.is_none() && close.is_none() { m } else { Node::Delimited { open, close, body: vec![m] } })
            }
            "mathbf" | "bm" | "boldsymbol" => self.styled(if name == "mathbf" { Variant::Bold } else { Variant::BoldItalic }),
            "mathrm" | "operatorname" => {
                let arg = self.argument()?;
                if name == "operatorname" {
                    let s = plain_text(&arg);
                    return Ok(Node::OpName { name: s, limits: false });
                }
                Ok(restyle(arg, Variant::Upright))
            }
            "mathbb" => self.styled(Variant::Blackboard),
            "mathcal" => self.styled(Variant::Calligraphic),
            "mathit" => self.styled(Variant::Normal),
            "," => sp(3.0 / 18.0),
            ":" | ">" => sp(4.0 / 18.0),
            ";" => sp(5.0 / 18.0),
            "!" => sp(-3.0 / 18.0),
            " " => sp(0.25),
            "quad" => sp(1.0),
            "qquad" => sp(2.0),
            "{" | "lbrace" => Ok(Node::Char { ch: '{', atom: Atom::Open, variant: Variant::Normal }),
            "}" | "rbrace" => Ok(Node::Char { ch: '}', atom: Atom::Close, variant: Variant::Normal }),
            "%" | "$" | "#" | "_" | "&" => Ok(Node::Char { ch: name.chars().next().unwrap_or('?'), atom: Atom::Ord, variant: Variant::Upright }),
            _ => {
                if let Some((ch, atom)) = symbol(name) {
                    return Ok(Node::Char { ch, atom, variant: Variant::Normal });
                }
                if let Some((ch, limits)) = large_op(name) {
                    return Ok(Node::LargeOp { ch, limits });
                }
                if let Some(limits) = op_name(name) {
                    return Ok(Node::OpName { name: name.to_string(), limits });
                }
                self.err(format!("未対応の命令: \\{name}"))
            }
        }
    }
}

fn plain_text(n: &Node) -> String {
    match n {
        Node::Char { ch, .. } => ch.to_string(),
        Node::Group(v) => v.iter().map(plain_text).collect(),
        _ => String::new(),
    }
}

fn restyle(n: Node, v: Variant) -> Node {
    match n {
        Node::Char { ch, atom, .. } => Node::Char { ch, atom, variant: v },
        Node::Group(l) => Node::Group(l.into_iter().map(|x| restyle(x, v)).collect()),
        Node::Scripts { base, sub, sup } => Node::Scripts { base: Box::new(restyle(*base, v)), sub, sup },
        other => other,
    }
}

fn char_node(c: char) -> Node {
    let atom = match c {
        '+' | '-' | '*' | '±' | '×' | '÷' | '·' | '∗' | '∘' | '∪' | '∩' | '∧' | '∨' | '⊕' | '⊗' | '−' => Atom::Bin,
        '=' | '<' | '>' | ':' | '≤' | '≥' | '≠' | '≈' | '≡' | '→' | '←' | '⇒' | '⇔' | '∈' | '∉' | '⊂' | '⊆' | '∼' | '≃' | '∝' => Atom::Rel,
        '(' | '[' | '⟨' => Atom::Open,
        ')' | ']' | '⟩' => Atom::Close,
        ',' | ';' => Atom::Punct,
        '!' | '?' => Atom::Close,
        _ => Atom::Ord,
    };
    let ch = match c {
        '-' => '−',
        '*' => '∗',
        '\'' => '′',
        c => c,
    };
    Node::Char { ch, atom, variant: Variant::Normal }
}

fn symbol(name: &str) -> Option<(char, Atom)> {
    use Atom::*;
    let greek = [
        ("alpha", 'α'), ("beta", 'β'), ("gamma", 'γ'), ("delta", 'δ'), ("epsilon", 'ϵ'), ("varepsilon", 'ε'),
        ("zeta", 'ζ'), ("eta", 'η'), ("theta", 'θ'), ("vartheta", 'ϑ'), ("iota", 'ι'), ("kappa", 'κ'),
        ("lambda", 'λ'), ("mu", 'μ'), ("nu", 'ν'), ("xi", 'ξ'), ("pi", 'π'), ("varpi", 'ϖ'), ("rho", 'ρ'),
        ("varrho", 'ϱ'), ("sigma", 'σ'), ("varsigma", 'ς'), ("tau", 'τ'), ("upsilon", 'υ'), ("phi", 'ϕ'),
        ("varphi", 'φ'), ("chi", 'χ'), ("psi", 'ψ'), ("omega", 'ω'), ("Gamma", 'Γ'), ("Delta", 'Δ'),
        ("Theta", 'Θ'), ("Lambda", 'Λ'), ("Xi", 'Ξ'), ("Pi", 'Π'), ("Sigma", 'Σ'), ("Upsilon", 'Υ'),
        ("Phi", 'Φ'), ("Psi", 'Ψ'), ("Omega", 'Ω'),
    ];
    if let Some(&(_, c)) = greek.iter().find(|(n, _)| *n == name) {
        return Some((c, Ord));
    }
    let t: &[(&str, char, Atom)] = &[
        ("infty", '∞', Ord), ("partial", '∂', Ord), ("nabla", '∇', Ord), ("hbar", 'ℏ', Ord), ("ell", 'ℓ', Ord),
        ("forall", '∀', Ord), ("exists", '∃', Ord), ("emptyset", '∅', Ord), ("prime", '′', Ord), ("cdots", '⋯', Inner),
        ("ldots", '…', Inner), ("dots", '…', Inner), ("vdots", '⋮', Ord), ("ddots", '⋱', Inner),
        ("pm", '±', Bin), ("mp", '∓', Bin), ("times", '×', Bin), ("div", '÷', Bin), ("cdot", '⋅', Bin),
        ("ast", '∗', Bin), ("circ", '∘', Bin), ("cup", '∪', Bin), ("cap", '∩', Bin), ("wedge", '∧', Bin),
        ("vee", '∨', Bin), ("oplus", '⊕', Bin), ("otimes", '⊗', Bin), ("setminus", '∖', Bin),
        ("leq", '≤', Rel), ("le", '≤', Rel), ("geq", '≥', Rel), ("ge", '≥', Rel), ("neq", '≠', Rel), ("ne", '≠', Rel),
        ("approx", '≈', Rel), ("equiv", '≡', Rel), ("sim", '∼', Rel), ("simeq", '≃', Rel), ("propto", '∝', Rel),
        ("to", '→', Rel), ("rightarrow", '→', Rel), ("leftarrow", '←', Rel), ("Rightarrow", '⇒', Rel),
        ("Leftarrow", '⇐', Rel), ("Leftrightarrow", '⇔', Rel), ("iff", '⟺', Rel), ("mapsto", '↦', Rel),
        ("in", '∈', Rel), ("notin", '∉', Rel), ("ni", '∋', Rel), ("subset", '⊂', Rel), ("subseteq", '⊆', Rel),
        ("supset", '⊃', Rel), ("supseteq", '⊇', Rel), ("mid", '∣', Rel), ("parallel", '∥', Rel), ("perp", '⟂', Rel),
        ("ll", '≪', Rel), ("gg", '≫', Rel),
        ("langle", '⟨', Open), ("rangle", '⟩', Close), ("lfloor", '⌊', Open), ("rfloor", '⌋', Close),
        ("lceil", '⌈', Open), ("rceil", '⌉', Close), ("vert", '|', Ord), ("|", '‖', Ord),
    ];
    t.iter().find(|(n, ..)| *n == name).map(|&(_, c, a)| (c, a))
}

fn large_op(name: &str) -> Option<(char, bool)> {
    let t = [
        ("sum", '∑', true), ("prod", '∏', true), ("coprod", '∐', true), ("bigcup", '⋃', true), ("bigcap", '⋂', true),
        ("bigoplus", '⨁', true), ("bigotimes", '⨂', true), ("int", '∫', false), ("iint", '∬', false),
        ("iiint", '∭', false), ("oint", '∮', false),
    ];
    t.iter().find(|(n, ..)| *n == name).map(|&(_, c, l)| (c, l))
}

fn op_name(name: &str) -> Option<bool> {
    const NOLIMITS: &[&str] = &[
        "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "log", "ln",
        "lg", "exp", "deg", "dim", "ker", "arg", "hom",
    ];
    const LIMITS: &[&str] = &["lim", "liminf", "limsup", "max", "min", "sup", "inf", "det", "gcd", "Pr"];
    if NOLIMITS.contains(&name) {
        Some(false)
    } else if LIMITS.contains(&name) {
        Some(true)
    } else {
        None
    }
}

/// Reads LaTeX math.
pub fn parse(src: &str) -> Result<Vec<Node>, ParseError> {
    let toks = tokenize(src)?;
    let mut p = Parser { toks, pos: 0, len: src.len() };
    let (list, stop) = p.list()?;
    match stop {
        Stop::End => Ok(list),
        Stop::Close => Err(ParseError { message: "} が多い".into(), at: p.at().saturating_sub(1) }),
        Stop::Right => Err(ParseError { message: "\\left のない \\right".into(), at: p.at() }),
        _ => Err(ParseError { message: "& や \\\\ は行列の中でだけ使える".into(), at: p.at() }),
    }
}

