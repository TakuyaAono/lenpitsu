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
    /// Accents above and below characters (\hat, \overline and so on).
    Accent { accent: Accent, body: Box<Node> },
}

/// Kind of error. The caller can make the text shown on screen from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// Unsupported command (without the `\\`).
    UnknownCommand(String),
    /// Unsupported environment (`\begin{...}`).
    UnknownEnvironment(String),
    /// There is no command name after `\\`.
    MissingCommandName,
    MissingOpenBrace,
    MissingCloseBrace,
    ExtraCloseBrace,
    /// The `]` that closes `[` is missing (`\sqrt[3` and so on).
    MissingCloseSquare,
    /// An argument of a command is missing.
    MissingArgument,
    /// The denominator is missing (`a/` in the simple notation).
    MissingDenominator,
    /// There is nothing before `/`, `^` or `_` (simple notation).
    MissingBase(char),
    /// The script is missing (`x^` in the simple notation).
    MissingScript(char),
    DoubleScript,
    /// Not usable as a delimiter.
    BadDelimiter,
    MissingRight,
    ExtraRight,
    /// `\end{...}` is missing.
    MissingEnd(String),
    /// `&` and `\\` outside a matrix.
    OutsideMatrix,
    /// An unclosed bracket (simple notation).
    UnclosedBracket(String),
    /// A bracket closed without being opened (simple notation).
    ExtraBracket(String),
    /// `"` is not closed (simple notation).
    UnclosedQuote,
    /// The nesting is too deep.
    TooDeep,
    Unexpected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub kind: ErrorKind,
    /// Byte position in the input.
    pub at: usize,
}

impl ParseError {
    pub(crate) fn new(kind: ErrorKind, at: usize) -> Self {
        Self { kind, at }
    }

    /// The reason (in Japanese).
    pub fn message(&self) -> String {
        use ErrorKind::*;
        match &self.kind {
            UnknownCommand(c) => format!("未対応の命令: \\{c}"),
            UnknownEnvironment(e) => format!("未対応の環境: {e}"),
            MissingCommandName => "\\ の後に命令名がない".into(),
            MissingOpenBrace => "{ が必要".into(),
            MissingCloseBrace => "} が足りない".into(),
            ExtraCloseBrace => "} が多い".into(),
            MissingCloseSquare => "] が足りない".into(),
            MissingArgument => "引数がない".into(),
            MissingDenominator => "分母がない".into(),
            MissingBase(c) => format!("{c} の前に何もない"),
            MissingScript(c) => format!("{c} の後に何もない"),
            DoubleScript => "添字が二重になっている".into(),
            BadDelimiter => "区切りに使えない字".into(),
            MissingRight => "\\right が足りない".into(),
            ExtraRight => "\\left のない \\right".into(),
            MissingEnd(e) => format!("\\end{{{e}}} が足りない"),
            OutsideMatrix => "& や \\\\ は行列の中でだけ使える".into(),
            UnclosedBracket(b) => format!("{b} が閉じていない"),
            ExtraBracket(b) => format!("{b} に対応する開きかっこがない"),
            UnclosedQuote => "\" が閉じていない".into(),
            TooDeep => "入れ子が深すぎる".into(),
            Unexpected => "ここには書けない記号".into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}（{} バイト目）", self.message(), self.at)
    }
}

/// Limit of the nesting depth (so that calls do not get too deep with formulas from outside).
pub(crate) const MAX_DEPTH: usize = 64;

/// What is put above or below a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    Hat,
    Tilde,
    Bar,
    Vec,
    Dot,
    Ddot,
    /// A line above, over the full width.
    Overline,
    /// A line below, over the full width.
    Underline,
}

/// Command names, and what they put.
pub(crate) const ACCENTS: &[(&str, Accent)] = &[
    ("hat", Accent::Hat),
    ("tilde", Accent::Tilde),
    ("bar", Accent::Bar),
    ("vec", Accent::Vec),
    ("dot", Accent::Dot),
    ("ddot", Accent::Ddot),
    ("overline", Accent::Overline),
    ("underline", Accent::Underline),
];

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
                    None => return Err(ParseError::new(ErrorKind::MissingCommandName, i)),
                }
                if name == "\\" {
                    Tok::Newline
                } else if matches!(name.as_str(), "text" | "textrm" | "mbox") {
                    while it.peek().is_some_and(|&(_, n)| n.is_whitespace()) {
                        it.next();
                    }
                    if it.next().map(|x| x.1) != Some('{') {
                        return Err(ParseError::new(ErrorKind::MissingOpenBrace, i));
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
                            None => return Err(ParseError::new(ErrorKind::MissingCloseBrace, i)),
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
    depth: usize,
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

    fn err<T>(&self, kind: ErrorKind) -> Result<T, ParseError> {
        Err(ParseError::new(kind, self.at()))
    }

    /// An error at the position of what was just read.
    fn err_prev<T>(&self, kind: ErrorKind) -> Result<T, ParseError> {
        Err(ParseError::new(kind, self.toks.get(self.pos.saturating_sub(1)).map_or(self.len, |t| t.1)))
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
        if self.depth >= MAX_DEPTH {
            return self.err(ErrorKind::TooDeep);
        }
        self.depth += 1;
        let r = self.list_inner();
        self.depth -= 1;
        r
    }

    fn list_inner(&mut self) -> Result<(Vec<Node>, Stop), ParseError> {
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
                        return self.err(ErrorKind::DoubleScript);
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
            return self.err(ErrorKind::MissingOpenBrace);
        }
        let mut s = String::new();
        loop {
            match self.next() {
                Some(Tok::Char(c)) => s.push(c),
                Some(Tok::Close) => return Ok(s),
                _ => return self.err(ErrorKind::MissingCloseBrace),
            }
        }
    }

    /// One argument ({...}, or one character or command).
    fn argument(&mut self) -> Result<Node, ParseError> {
        match self.peek() {
            Some(Tok::Close | Tok::Amp | Tok::Newline) => self.err(ErrorKind::MissingArgument),
            Some(Tok::Open) => {
                self.pos += 1;
                let (l, stop) = self.list()?;
                if !matches!(stop, Stop::Close) {
                    return self.err(ErrorKind::MissingCloseBrace);
                }
                Ok(Node::Group(l))
            }
            Some(_) => self.atom(),
            None => self.err(ErrorKind::MissingArgument),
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
                _ => self.err_prev(ErrorKind::BadDelimiter),
            },
            _ => self.err(ErrorKind::BadDelimiter),
        }
    }

    fn atom(&mut self) -> Result<Node, ParseError> {
        // Count continuations such as `\sqrt\sqrt…` as nesting too
        if self.depth >= MAX_DEPTH {
            return self.err(ErrorKind::TooDeep);
        }
        self.depth += 1;
        let r = self.atom_inner();
        self.depth -= 1;
        r
    }

    fn atom_inner(&mut self) -> Result<Node, ParseError> {
        let Some(t) = self.next() else { return self.err(ErrorKind::MissingArgument) };
        match t {
            Tok::Open => {
                let (l, stop) = self.list()?;
                if !matches!(stop, Stop::Close) {
                    return self.err(ErrorKind::MissingCloseBrace);
                }
                Ok(Node::Group(l))
            }
            Tok::Char(c) => Ok(char_node(c)),
            Tok::Text(t) => Ok(Node::Text(t)),
            Tok::Cmd(name) => self.command(&name),
            _ => self.err_prev(ErrorKind::Unexpected),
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
                            return self.err(ErrorKind::MissingCloseSquare);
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
                    return self.err(ErrorKind::MissingRight);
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
                    _ => return self.err_prev(ErrorKind::UnknownEnvironment(env)),
                };
                let mut rows = vec![Vec::new()];
                loop {
                    let (cell, stop) = self.list()?;
                    rows.last_mut().expect("row").push(Node::Group(cell));
                    match stop {
                        Stop::Amp => {}
                        Stop::Newline => rows.push(Vec::new()),
                        Stop::EndEnv => break,
                        _ => return self.err(ErrorKind::MissingEnd(env)),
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
                if let Some((_, accent)) = ACCENTS.iter().find(|(n, _)| *n == name) {
                    return Ok(Node::Accent { accent: *accent, body: Box::new(self.argument()?) });
                }
                if let Some((ch, atom)) = symbol(name) {
                    return Ok(Node::Char { ch, atom, variant: Variant::Normal });
                }
                if let Some((ch, limits)) = large_op(name) {
                    return Ok(Node::LargeOp { ch, limits });
                }
                if let Some(limits) = op_name(name) {
                    return Ok(Node::OpName { name: name.to_string(), limits });
                }
                self.err_prev(ErrorKind::UnknownCommand(name.to_string()))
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

pub(crate) fn restyle(n: Node, v: Variant) -> Node {
    match n {
        Node::Char { ch, atom, .. } => Node::Char { ch, atom, variant: v },
        Node::Group(l) => Node::Group(l.into_iter().map(|x| restyle(x, v)).collect()),
        Node::Scripts { base, sub, sup } => Node::Scripts { base: Box::new(restyle(*base, v)), sub, sup },
        other => other,
    }
}

pub(crate) fn char_node(c: char) -> Node {
    if let Some((_, _, limits)) = LARGE_OPS.iter().find(|x| x.1 == c) {
        return Node::LargeOp { ch: c, limits: *limits };
    }
    let ch = match c {
        '-' => '−',
        '*' => '∗',
        '\'' => '′',
        '·' => '⋅',
        c => c,
    };
    let atom = match ch {
        '+' | '−' => Atom::Bin,
        '=' | '<' | '>' | ':' => Atom::Rel,
        '(' | '[' | '{' => Atom::Open,
        ')' | ']' | '}' | '!' | '?' => Atom::Close,
        ',' | ';' => Atom::Punct,
        c => SYMBOLS.iter().find(|x| x.1 == c).map_or(Atom::Ord, |x| x.2),
    };
    Node::Char { ch, atom, variant: Variant::Normal }
}

/// Symbol commands (name, character, kind).
#[rustfmt::skip]
pub(crate) const SYMBOLS: &[(&str, char, Atom)] = &[
        ("alpha", 'α', Atom::Ord), ("beta", 'β', Atom::Ord), ("gamma", 'γ', Atom::Ord), ("delta", 'δ', Atom::Ord), ("epsilon", 'ϵ', Atom::Ord), ("varepsilon", 'ε', Atom::Ord),
        ("zeta", 'ζ', Atom::Ord), ("eta", 'η', Atom::Ord), ("theta", 'θ', Atom::Ord), ("vartheta", 'ϑ', Atom::Ord), ("iota", 'ι', Atom::Ord), ("kappa", 'κ', Atom::Ord),
        ("lambda", 'λ', Atom::Ord), ("mu", 'μ', Atom::Ord), ("nu", 'ν', Atom::Ord), ("xi", 'ξ', Atom::Ord), ("pi", 'π', Atom::Ord), ("varpi", 'ϖ', Atom::Ord), ("rho", 'ρ', Atom::Ord),
        ("varrho", 'ϱ', Atom::Ord), ("sigma", 'σ', Atom::Ord), ("varsigma", 'ς', Atom::Ord), ("tau", 'τ', Atom::Ord), ("upsilon", 'υ', Atom::Ord), ("phi", 'ϕ', Atom::Ord),
        ("varphi", 'φ', Atom::Ord), ("chi", 'χ', Atom::Ord), ("psi", 'ψ', Atom::Ord), ("omega", 'ω', Atom::Ord), ("Gamma", 'Γ', Atom::Ord), ("Delta", 'Δ', Atom::Ord),
        ("Theta", 'Θ', Atom::Ord), ("Lambda", 'Λ', Atom::Ord), ("Xi", 'Ξ', Atom::Ord), ("Pi", 'Π', Atom::Ord), ("Sigma", 'Σ', Atom::Ord), ("Upsilon", 'Υ', Atom::Ord),
        ("Phi", 'Φ', Atom::Ord), ("Psi", 'Ψ', Atom::Ord), ("Omega", 'Ω', Atom::Ord),
        ("infty", '∞', Atom::Ord), ("partial", '∂', Atom::Ord), ("nabla", '∇', Atom::Ord), ("hbar", 'ℏ', Atom::Ord), ("ell", 'ℓ', Atom::Ord),
        ("forall", '∀', Atom::Ord), ("exists", '∃', Atom::Ord), ("emptyset", '∅', Atom::Ord), ("prime", '′', Atom::Ord), ("cdots", '⋯', Atom::Inner),
        ("ldots", '…', Atom::Inner), ("dots", '…', Atom::Inner), ("vdots", '⋮', Atom::Ord), ("ddots", '⋱', Atom::Inner),
        ("pm", '±', Atom::Bin), ("mp", '∓', Atom::Bin), ("times", '×', Atom::Bin), ("div", '÷', Atom::Bin), ("cdot", '⋅', Atom::Bin),
        ("ast", '∗', Atom::Bin), ("circ", '∘', Atom::Bin), ("cup", '∪', Atom::Bin), ("cap", '∩', Atom::Bin), ("wedge", '∧', Atom::Bin),
        ("vee", '∨', Atom::Bin), ("oplus", '⊕', Atom::Bin), ("otimes", '⊗', Atom::Bin), ("setminus", '∖', Atom::Bin),
        ("leq", '≤', Atom::Rel), ("le", '≤', Atom::Rel), ("geq", '≥', Atom::Rel), ("ge", '≥', Atom::Rel), ("neq", '≠', Atom::Rel), ("ne", '≠', Atom::Rel),
        ("approx", '≈', Atom::Rel), ("equiv", '≡', Atom::Rel), ("sim", '∼', Atom::Rel), ("simeq", '≃', Atom::Rel), ("propto", '∝', Atom::Rel),
        ("to", '→', Atom::Rel), ("rightarrow", '→', Atom::Rel), ("leftarrow", '←', Atom::Rel), ("Rightarrow", '⇒', Atom::Rel),
        ("Leftarrow", '⇐', Atom::Rel), ("Leftrightarrow", '⇔', Atom::Rel), ("iff", '⟺', Atom::Rel), ("mapsto", '↦', Atom::Rel),
        ("in", '∈', Atom::Rel), ("notin", '∉', Atom::Rel), ("ni", '∋', Atom::Rel), ("subset", '⊂', Atom::Rel), ("subseteq", '⊆', Atom::Rel),
        ("supset", '⊃', Atom::Rel), ("supseteq", '⊇', Atom::Rel), ("mid", '∣', Atom::Rel), ("parallel", '∥', Atom::Rel), ("perp", '⟂', Atom::Rel),
        ("ll", '≪', Atom::Rel), ("gg", '≫', Atom::Rel),
        ("langle", '⟨', Atom::Open), ("rangle", '⟩', Atom::Close), ("lfloor", '⌊', Atom::Open), ("rfloor", '⌋', Atom::Close),
        ("lceil", '⌈', Atom::Open), ("rceil", '⌉', Atom::Close), ("vert", '|', Atom::Ord), ("|", '‖', Atom::Ord),
        ("aleph", 'ℵ', Atom::Ord), ("angle", '∠', Atom::Ord), ("triangle", '△', Atom::Ord), ("therefore", '∴', Atom::Rel),
        ("because", '∵', Atom::Rel), ("neg", '¬', Atom::Ord), ("lnot", '¬', Atom::Ord), ("cong", '≅', Atom::Rel),
        ("prec", '≺', Atom::Rel), ("succ", '≻', Atom::Rel), ("uparrow", '↑', Atom::Rel), ("downarrow", '↓', Atom::Rel),
        ("leftrightarrow", '↔', Atom::Rel), ("bullet", '∙', Atom::Bin), ("star", '⋆', Atom::Bin), ("odot", '⊙', Atom::Bin),
        ("vdash", '⊢', Atom::Rel), ("models", '⊨', Atom::Rel), ("bot", '⊥', Atom::Ord), ("top", '⊤', Atom::Ord),
        ("square", '□', Atom::Ord),
];

fn symbol(name: &str) -> Option<(char, Atom)> {
    SYMBOLS.iter().find(|(n, ..)| *n == name).map(|&(_, c, a)| (c, a))
}

/// Large operator commands (name, character, whether scripts go above and below in display style).
#[rustfmt::skip]
pub(crate) const LARGE_OPS: &[(&str, char, bool)] = &[
        ("sum", '∑', true), ("prod", '∏', true), ("coprod", '∐', true), ("bigcup", '⋃', true), ("bigcap", '⋂', true),
        ("bigoplus", '⨁', true), ("bigotimes", '⨂', true), ("int", '∫', false), ("iint", '∬', false),
        ("iiint", '∭', false), ("oint", '∮', false),
];

fn large_op(name: &str) -> Option<(char, bool)> {
    LARGE_OPS.iter().find(|(n, ..)| *n == name).map(|&(_, c, l)| (c, l))
}

pub(crate) fn op_name(name: &str) -> Option<bool> {
    const NOLIMITS: &[&str] = &[
        "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "log", "ln",
        "lg", "exp", "deg", "dim", "ker", "arg", "hom", "coth",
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
    let mut p = Parser { toks, pos: 0, len: src.len(), depth: 0 };
    let (list, stop) = p.list()?;
    match stop {
        Stop::End => Ok(list),
        Stop::Close => p.err_prev(ErrorKind::ExtraCloseBrace),
        Stop::Right => p.err(ErrorKind::ExtraRight),
        _ => p.err_prev(ErrorKind::OutsideMatrix),
    }
}
