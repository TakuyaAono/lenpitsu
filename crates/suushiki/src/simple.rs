//! Reading and writing the simple notation (based on [AsciiMath](https://asciimath.org/)).
//!
//! Only the following is added to AsciiMath.
//!
//! - A run of Japanese is read as one word (the same as writing `"速さ"`)
//! - Full-width alphanumerics and symbols are read the same as half-width ones. Symbols such as `×` and `≤`
//!   are read as they are too
//! - Unclosed brackets, and formulas without a denominator or script, are errors (AsciiMath turns them into
//!   something)
//!
//! The output is the same syntax tree ([`Node`]) as when reading LaTeX.

use crate::parse::{Accent, Atom, ErrorKind, LARGE_OPS, MAX_DEPTH, Node, ParseError, SYMBOLS, Variant, char_node, op_name, restyle};
use crate::write::{has_holes, normalize, to_latex};

/// Symbol names and LaTeX commands. When a symbol has two names, the first one is used for writing back.
#[rustfmt::skip]
const NAMES: &[(&str, &str)] = &[
    ("alpha", "alpha"), ("beta", "beta"), ("gamma", "gamma"), ("delta", "delta"), ("epsilon", "epsilon"),
    ("varepsilon", "varepsilon"), ("zeta", "zeta"), ("eta", "eta"), ("theta", "theta"), ("vartheta", "vartheta"),
    ("iota", "iota"), ("kappa", "kappa"), ("lambda", "lambda"), ("mu", "mu"), ("nu", "nu"), ("xi", "xi"), ("pi", "pi"),
    ("rho", "rho"), ("sigma", "sigma"), ("tau", "tau"), ("upsilon", "upsilon"), ("phi", "phi"), ("varphi", "varphi"),
    ("chi", "chi"), ("psi", "psi"), ("omega", "omega"), ("Gamma", "Gamma"), ("Delta", "Delta"), ("Theta", "Theta"),
    ("Lambda", "Lambda"), ("Xi", "Xi"), ("Pi", "Pi"), ("Sigma", "Sigma"), ("Upsilon", "Upsilon"), ("Phi", "Phi"),
    ("Psi", "Psi"), ("Omega", "Omega"),
    ("+-", "pm"), ("-+", "mp"), ("*", "cdot"), ("cdot", "cdot"), ("**", "ast"), ("ast", "ast"), ("***", "star"), ("star", "star"),
    ("xx", "times"), ("times", "times"), ("-:", "div"), ("div", "div"), ("@", "circ"), ("circ", "circ"), ("o+", "oplus"),
    ("oplus", "oplus"), ("ox", "otimes"), ("otimes", "otimes"), ("o.", "odot"), ("odot", "odot"), ("^^", "wedge"),
    ("wedge", "wedge"), ("vv", "vee"), ("vee", "vee"), ("nn", "cap"), ("cap", "cap"), ("uu", "cup"), ("cup", "cup"),
    ("\\\\", "setminus"), ("setminus", "setminus"),
    ("sum", "sum"), ("prod", "prod"), ("int", "int"), ("oint", "oint"), ("^^^", "bigwedge"), ("nnn", "bigcap"), ("uuu", "bigcup"),
    ("bigcap", "bigcap"), ("bigcup", "bigcup"), ("iint", "iint"), ("iiint", "iiint"),
    ("!=", "neq"), ("ne", "neq"), ("<=", "leq"), ("le", "leq"), (">=", "geq"), ("ge", "geq"), ("lt=", "leq"), ("gt=", "geq"),
    ("-<", "prec"), (">-", "succ"), ("in", "in"), ("!in", "notin"), ("notin", "notin"), ("sub", "subset"), ("subset", "subset"),
    ("sup", "supset"), ("supset", "supset"), ("sube", "subseteq"), ("subseteq", "subseteq"), ("supe", "supseteq"),
    ("supseteq", "supseteq"), ("-=", "equiv"), ("equiv", "equiv"), ("~=", "cong"), ("cong", "cong"), ("~~", "approx"),
    ("approx", "approx"), ("~", "sim"), ("sim", "sim"), ("prop", "propto"), ("propto", "propto"), ("mlt", "ll"), ("mgt", "gg"),
    ("not", "neg"), ("neg", "neg"), ("=>", "Rightarrow"), ("implies", "Rightarrow"), ("<=>", "Leftrightarrow"),
    ("iff", "Leftrightarrow"), ("AA", "forall"), ("forall", "forall"), ("EE", "exists"), ("exists", "exists"),
    ("_|_", "bot"), ("bot", "bot"), ("TT", "top"), ("top", "top"), ("|--", "vdash"), ("|==", "models"),
    ("...", "ldots"), ("ldots", "ldots"), ("cdots", "cdots"), ("vdots", "vdots"), ("ddots", "ddots"),
    ("del", "partial"), ("partial", "partial"), ("grad", "nabla"), ("nabla", "nabla"), ("oo", "infty"), ("infty", "infty"),
    ("O/", "emptyset"), ("emptyset", "emptyset"), ("aleph", "aleph"), (":.", "therefore"), ("therefore", "therefore"),
    (":'", "because"), ("because", "because"), ("/_", "angle"), ("angle", "angle"), ("square", "square"), ("hbar", "hbar"),
    ("ell", "ell"), ("perp", "perp"), ("parallel", "parallel"), ("ni", "ni"),
    ("uarr", "uparrow"), ("darr", "downarrow"), ("->", "to"), ("to", "to"), ("rarr", "to"), ("larr", "leftarrow"),
    ("harr", "leftrightarrow"), ("|->", "mapsto"), ("mapsto", "mapsto"), ("rArr", "Rightarrow"), ("lArr", "Leftarrow"),
    ("hArr", "Leftrightarrow"),
    ("CC", "\\C"), ("NN", "\\N"), ("QQ", "\\Q"), ("RR", "\\R"), ("ZZ", "\\Z"),
];

/// Operator names. The argument right after is handled together with them (`sin x/2` is `(sin x)/2`).
const FUNCS: &[&str] = &[
    "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "coth", "sin", "cos", "tan", "cot", "sec", "csc", "exp", "log", "ln",
    "det", "gcd",
];
/// Operator names that take no argument after them.
const OPS: &[&str] = &["lim", "max", "min", "dim", "sup", "inf", "deg", "ker", "arg", "limsup", "liminf"];
/// Those that take one argument.
const UNARY: &[&str] = &[
    "sqrt", "abs", "norm", "floor", "ceil", "hat", "tilde", "bar", "vec", "ddot", "dot", "overline", "underline", "ul", "bbb", "bb", "cc",
    "rm",
];
const OPEN: &[(&str, Option<char>)] =
    &[("|__", Some('⌊')), ("|~", Some('⌈')), ("(:", Some('⟨')), ("{:", None), ("<<", Some('⟨')), ("(", Some('(')), ("[", Some('[')), ("{", Some('{')), ("⟨", Some('⟨')), ("⌊", Some('⌊')), ("⌈", Some('⌈'))];
const CLOSE: &[(&str, Option<char>)] =
    &[("__|", Some('⌋')), ("~|", Some('⌉')), (":)", Some('⟩')), (":}", None), (">>", Some('⟩')), (")", Some(')')), ("]", Some(']')), ("}", Some('}')), ("⟩", Some('⟩')), ("⌋", Some('⌋')), ("⌉", Some('⌉'))];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Node(Node),
    Number(String),
    Func(&'static str),
    Unary(&'static str),
    Frac,
    Root,
    Open(Option<char>),
    Close(Option<char>),
    Bar,
    Comma,
    Slash,
    Sub,
    Sup,
}

struct T {
    tok: Tok,
    at: usize,
    end: usize,
}

/// Characters read as words (kana, kanji and so on).
fn is_word(c: char) -> bool {
    matches!(c, '\u{3005}'..='\u{3007}' | '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FF9F}' | '\u{20000}'..='\u{3FFFF}')
}

/// Turns full-width alphanumerics and symbols into half-width ones.
fn half(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        '、' => ',',
        c => c,
    }
}

fn double_struck(ch: char) -> Node {
    Node::Char { ch, atom: Atom::Ord, variant: Variant::Blackboard }
}

fn named(latex: &str) -> Option<Node> {
    if let Some(c) = latex.strip_prefix('\\') {
        return c.chars().next().map(double_struck);
    }
    if let Some(&(_, ch, atom)) = SYMBOLS.iter().find(|x| x.0 == latex) {
        return Some(Node::Char { ch, atom, variant: Variant::Normal });
    }
    LARGE_OPS.iter().find(|x| x.0 == latex).map(|&(_, ch, limits)| Node::LargeOp { ch, limits })
}

/// Splits a string into tokens. `warn` receives long words that were read as single-letter variables.
fn tokenize(src: &str, warn: &mut Vec<String>) -> Result<Vec<T>, ParseError> {
    let cs: Vec<(usize, char)> = src.char_indices().map(|(i, c)| (i, half(c))).collect();
    let at = |i: usize| cs.get(i).map_or(src.len(), |c| c.0);
    let starts = |i: usize, w: &str| w.chars().enumerate().all(|(k, c)| cs.get(i + k).is_some_and(|x| x.1 == c));
    let mut out: Vec<T> = Vec::new();
    let mut i = 0;
    // End of the current run of letters, and how many in it were read one by one
    let mut run = (0usize, 0usize, 0usize);
    let mut close_run = |run: &mut (usize, usize, usize), i: usize| {
        if i >= run.1 && run.1 - run.0 >= 4 && run.2 >= 3 {
            let w: String = cs[run.0..run.1].iter().map(|c| c.1).collect();
            if !warn.contains(&w) {
                warn.push(w);
            }
        }
        if i >= run.1 {
            *run = (0, 0, 0);
        }
    };
    while i < cs.len() {
        close_run(&mut run, i);
        let c = cs[i].1;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() && run.1 == 0 {
            let n = cs[i..].iter().take_while(|x| x.1.is_ascii_alphabetic()).count();
            run = (i, i + n, 0);
        }
        let (tok, n) = if is_word(c) {
            let n = cs[i..].iter().take_while(|x| is_word(x.1)).count();
            (Tok::Node(Node::Text(cs[i..i + n].iter().map(|x| x.1).collect())), n)
        } else if c == '"' || c == '“' || c == '”' {
            let Some(n) = cs[i + 1..].iter().position(|x| matches!(x.1, '"' | '“' | '”')) else {
                return Err(ParseError::new(ErrorKind::UnclosedQuote, at(i)));
            };
            // Characters in words stay as typed (not made half-width)
            (Tok::Node(Node::Text(src[at(i + 1)..at(i + 1 + n)].to_string())), n + 2)
        } else if starts(i, "text(") {
            let mut depth = 0;
            let n = cs[i + 5..].iter().position(|x| {
                depth += i32::from(x.1 == '(') - i32::from(x.1 == ')');
                depth < 0
            });
            let Some(n) = n else { return Err(ParseError::new(ErrorKind::UnclosedBracket("(".into()), at(i + 4))) };
            (Tok::Node(Node::Text(src[at(i + 5)..at(i + 5 + n)].to_string())), n + 6)
        } else if c.is_ascii_digit() {
            let digits = |i: usize| cs[i..].iter().take_while(|x| x.1.is_ascii_digit()).count();
            let mut n = digits(i);
            if cs.get(i + n).is_some_and(|x| x.1 == '.') && i + n + 1 < cs.len() {
                let d = digits(i + n + 1);
                if d > 0 {
                    n += 1 + d;
                }
            }
            (Tok::Number(cs[i..i + n].iter().map(|x| x.1).collect()), n)
        } else if c == '\\' && !starts(i, "\\\\") {
            // Commands are LaTeX notation
            return Err(ParseError::new(ErrorKind::Unexpected, at(i)));
        } else {
            word(&starts, i).unwrap_or_else(|| {
                if c.is_ascii_alphabetic() {
                    run.2 += 1;
                }
                let t = match c {
                    ',' => Tok::Comma,
                    '/' => Tok::Slash,
                    '_' => Tok::Sub,
                    '^' => Tok::Sup,
                    '|' => Tok::Bar,
                    '√' => Tok::Unary("sqrt"),
                    '%' | '$' | '#' | '&' => Tok::Node(Node::Char { ch: c, atom: Atom::Ord, variant: Variant::Upright }),
                    c => Tok::Node(char_node(c)),
                };
                (t, 1)
            })
        };
        out.push(T { tok, at: at(i), end: at(i + n) });
        i += n;
    }
    close_run(&mut run, i);
    Ok(out)
}

/// The longest name starting at position `i`.
fn word(starts: &dyn Fn(usize, &str) -> bool, i: usize) -> Option<(Tok, usize)> {
    let mut best: Option<(Tok, usize)> = None;
    let mut put = |w: &str, t: &dyn Fn() -> Option<Tok>| {
        let n = w.chars().count();
        if best.as_ref().is_none_or(|b| b.1 < n)
            && starts(i, w)
            && let Some(t) = t()
        {
            best = Some((t, n));
        }
    };
    for (w, latex) in NAMES {
        put(w, &|| named(latex).map(Tok::Node));
    }
    for w in FUNCS {
        put(w, &|| Some(Tok::Func(w)));
    }
    for w in UNARY {
        put(w, &|| Some(Tok::Unary(w)));
    }
    for w in OPS {
        put(w, &|| op_name(w).map(|limits| Tok::Node(Node::OpName { name: w.to_string(), limits })));
    }
    for (w, d) in OPEN {
        put(w, &|| Some(Tok::Open(*d)));
    }
    for (w, d) in CLOSE {
        put(w, &|| Some(Tok::Close(*d)));
    }
    put("//", &|| Some(Tok::Node(char_node('/'))));
    put("frac", &|| Some(Tok::Frac));
    put("root", &|| Some(Tok::Root));
    put("quad", &|| Some(Tok::Node(Node::Space(1.0))));
    put("qquad", &|| Some(Tok::Node(Node::Space(2.0))));
    for w in ["if", "and", "or"] {
        put(w, &|| Some(Tok::Node(Node::Text(format!(" {w} ")))));
    }
    best
}

struct Parser<'a> {
    src: &'a str,
    toks: Vec<T>,
    pos: usize,
    /// Number of the opening bracket → number of the closing bracket.
    pairs: Vec<Option<usize>>,
    depth: usize,
    /// Vertical bars that were tried as a pair and did not close.
    lone_bars: Vec<usize>,
}

/// One unit that was read. `inner` is the contents without the outer brackets (only if it was enclosed in
/// brackets).
struct Simple {
    nodes: Vec<Node>,
    inner: Option<Vec<Node>>,
}

impl From<Node> for Simple {
    fn from(n: Node) -> Self {
        Self { nodes: vec![n], inner: None }
    }
}

impl Simple {
    /// For use as an argument, numerator or denominator (the outer brackets disappear).
    fn arg(self) -> Node {
        Node::Group(self.inner.unwrap_or(self.nodes))
    }
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.tok)
    }

    fn at(&self, i: usize) -> usize {
        self.toks.get(i).map_or(self.src.len(), |t| t.at)
    }

    fn text(&self, i: usize) -> String {
        self.src[self.toks[i].at..self.toks[i].end].to_string()
    }

    fn err<T>(&self, kind: ErrorKind, tok: usize) -> Result<T, ParseError> {
        Err(ParseError::new(kind, self.at(tok)))
    }

    /// Reads a sequence. Stops before a closing bracket or the end of the formula (or a vertical bar, with
    /// `bar`). With `comma`, stops at commas too.
    fn list(&mut self, bar: bool, comma: bool) -> Result<Vec<Node>, ParseError> {
        if self.depth >= MAX_DEPTH {
            return self.err(ErrorKind::TooDeep, self.pos);
        }
        self.depth += 1;
        let r = self.list_inner(bar, comma);
        self.depth -= 1;
        r
    }

    fn list_inner(&mut self, bar: bool, comma: bool) -> Result<Vec<Node>, ParseError> {
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None | Some(Tok::Close(_)) => return Ok(out),
                Some(Tok::Bar) if bar => return Ok(out),
                Some(Tok::Comma) if comma => return Ok(out),
                Some(Tok::Comma) => {
                    self.pos += 1;
                    out.push(char_node(','));
                    continue;
                }
                _ => {}
            }
            let mut left = self.scripted(bar)?;
            while self.peek() == Some(&Tok::Slash) {
                let slash = self.pos;
                self.pos += 1;
                if self.at_end(bar) {
                    return self.err(ErrorKind::MissingDenominator, slash);
                }
                let den = self.signed(bar)?;
                left = Node::Frac { num: Box::new(left.arg()), den: Box::new(den.arg()) }.into();
            }
            out.append(&mut left.nodes);
        }
    }

    /// Whether the formula breaks off here (no denominator or script).
    fn at_end(&self, bar: bool) -> bool {
        match self.peek() {
            None | Some(Tok::Close(_) | Tok::Comma | Tok::Slash | Tok::Sub | Tok::Sup) => true,
            Some(Tok::Bar) => bar,
            _ => false,
        }
    }

    /// A denominator or script. Something signed, such as `-1`, is taken together with its sign.
    fn signed(&mut self, bar: bool) -> Result<Simple, ParseError> {
        let sign = match self.peek() {
            Some(Tok::Node(n @ Node::Char { ch: '−' | '+' | '±' | '∓', .. })) => n.clone(),
            _ => return self.scripted(bar),
        };
        self.pos += 1;
        if self.at_end(bar) {
            return Ok(sign.into());
        }
        let mut s = self.scripted(bar)?;
        s.nodes.insert(0, sign);
        s.inner = None;
        Ok(s)
    }

    /// One unit, and its scripts.
    fn scripted(&mut self, bar: bool) -> Result<Simple, ParseError> {
        // Count continuations such as `sin sin sin …` as nesting too
        if self.depth >= MAX_DEPTH {
            return self.err(ErrorKind::TooDeep, self.pos);
        }
        self.depth += 1;
        let r = self.scripted_inner(bar);
        self.depth -= 1;
        r
    }

    fn scripted_inner(&mut self, bar: bool) -> Result<Simple, ParseError> {
        let func = match self.peek() {
            Some(Tok::Func(f)) => Some(*f),
            _ => None,
        };
        let mut s = match func {
            Some(f) => {
                self.pos += 1;
                Node::OpName { name: f.into(), limits: op_name(f).unwrap_or(false) }.into()
            }
            None => self.simple(bar)?,
        };
        let (mut sub, mut sup) = (None, None);
        while let Some(t @ (Tok::Sub | Tok::Sup)) = self.peek() {
            let is_sup = *t == Tok::Sup;
            let slot = if is_sup { &mut sup } else { &mut sub };
            if slot.is_some() {
                return Err(ParseError::new(ErrorKind::DoubleScript, self.toks[self.pos].at));
            }
            let here = self.pos;
            self.pos += 1;
            if self.at_end(bar) {
                return self.err(ErrorKind::MissingScript(if is_sup { '^' } else { '_' }), here);
            }
            let sign = match self.peek() {
                Some(Tok::Node(n @ Node::Char { ch: '−' | '+' | '±' | '∓', .. })) => Some(n.clone()),
                _ => None,
            };
            let arg = match sign {
                Some(sign) => {
                    self.pos += 1;
                    let mut l = vec![sign];
                    if !self.at_end(bar) {
                        l.append(&mut self.simple(bar)?.nodes);
                    }
                    Node::Group(l)
                }
                None => self.simple(bar)?.arg(),
            };
            *slot = Some(Box::new(arg));
        }
        if sub.is_some() || sup.is_some() {
            // The script goes on the last character (in the same form as writing `(a+b)^2` or `10^2` in
            // LaTeX)
            let base = Box::new(s.nodes.pop().unwrap_or(Node::Group(Vec::new())));
            s.nodes.push(Node::Scripts { base, sub, sup });
            s.inner = None;
        }
        if func.is_some() && !self.at_end(bar) {
            // An operator is handled as one unit with the argument right after it
            let mut a = match self.peek() {
                Some(Tok::Func(_) | Tok::Open(_) | Tok::Number(_) | Tok::Unary(_) | Tok::Bar) => self.scripted(bar)?,
                Some(Tok::Node(Node::Char { atom: Atom::Ord, .. } | Node::Text(_))) => self.scripted(bar)?,
                _ => return Ok(s),
            };
            s.nodes.append(&mut a.nodes);
        }
        Ok(s)
    }

    fn need(&mut self, bar: bool, from: usize) -> Result<Node, ParseError> {
        if self.at_end(bar) {
            return self.err(ErrorKind::MissingArgument, from);
        }
        Ok(self.simple(bar)?.arg())
    }

    fn simple(&mut self, bar: bool) -> Result<Simple, ParseError> {
        // Count continuations such as `sqrt sqrt sqrt …` as nesting too
        if self.depth >= MAX_DEPTH {
            return self.err(ErrorKind::TooDeep, self.pos);
        }
        self.depth += 1;
        let r = self.simple_inner(bar);
        self.depth -= 1;
        r
    }

    fn simple_inner(&mut self, bar: bool) -> Result<Simple, ParseError> {
        let here = self.pos;
        let Some(t) = self.toks.get(here).map(|t| t.tok.clone()) else {
            return self.err(ErrorKind::MissingArgument, here);
        };
        self.pos += 1;
        Ok(match t {
            Tok::Node(n) => n.into(),
            Tok::Number(n) => Simple { nodes: n.chars().map(char_node).collect(), inner: None },
            Tok::Func(f) => Node::OpName { name: f.into(), limits: op_name(f).unwrap_or(false) }.into(),
            Tok::Unary(u) => self.unary(u, bar, here)?,
            Tok::Frac => {
                let (num, den) = (Box::new(self.need(bar, here)?), Box::new(self.need(bar, here)?));
                Node::Frac { num, den }.into()
            }
            Tok::Root => {
                let (index, body) = (Some(Box::new(self.need(bar, here)?)), Box::new(self.need(bar, here)?));
                Node::Sqrt { index, body }.into()
            }
            Tok::Open(open) => self.bracket(open, here)?,
            Tok::Bar => {
                if !self.lone_bars.contains(&here) {
                    let l = self.list(true, false)?;
                    if self.peek() == Some(&Tok::Bar) && !l.is_empty() {
                        self.pos += 1;
                        return Ok(delimited(Some('|'), Some('|'), l).into());
                    }
                    self.lone_bars.push(here);
                    self.pos = here + 1;
                }
                char_node('|').into()
            }
            Tok::Slash => return self.err(ErrorKind::MissingBase('/'), here),
            Tok::Sub => return self.err(ErrorKind::MissingBase('_'), here),
            Tok::Sup => return self.err(ErrorKind::MissingBase('^'), here),
            Tok::Comma => char_node(',').into(),
            Tok::Close(_) => return self.err(ErrorKind::ExtraBracket(self.text(here)), here),
        })
    }

    fn unary(&mut self, u: &str, bar: bool, here: usize) -> Result<Simple, ParseError> {
        let arg = self.need(bar, here)?;
        let around = |o, c, arg: Node| match arg {
            Node::Group(l) => delimited(Some(o), Some(c), l),
            n => delimited(Some(o), Some(c), vec![n]),
        };
        let style = |v, arg: Node| match arg {
            // Unwrap a single character (the same as \mathbf in LaTeX)
            Node::Group(mut l) if l.len() == 1 => restyle(l.remove(0), v),
            a => restyle(a, v),
        };
        let accent = |accent, arg| Node::Accent { accent, body: Box::new(arg) };
        Ok(match u {
            "sqrt" => Node::Sqrt { index: None, body: Box::new(arg) },
            "abs" => around('|', '|', arg),
            "norm" => around('‖', '‖', arg),
            "floor" => around('⌊', '⌋', arg),
            "ceil" => around('⌈', '⌉', arg),
            "hat" => accent(Accent::Hat, arg),
            "tilde" => accent(Accent::Tilde, arg),
            "bar" => accent(Accent::Bar, arg),
            "vec" => accent(Accent::Vec, arg),
            "dot" => accent(Accent::Dot, arg),
            "ddot" => accent(Accent::Ddot, arg),
            "overline" => accent(Accent::Overline, arg),
            "ul" | "underline" => accent(Accent::Underline, arg),
            "bb" => style(Variant::Bold, arg),
            "bbb" => style(Variant::Blackboard, arg),
            "cc" => style(Variant::Calligraphic, arg),
            _ => style(Variant::Upright, arg),
        }
        .into())
    }

    /// The inside of brackets. A form such as `[[a,b],[c,d]]` becomes a matrix.
    fn bracket(&mut self, open: Option<char>, here: usize) -> Result<Simple, ParseError> {
        let end = self.pairs[here].expect("開きかっこには組がある");
        let Tok::Close(close) = self.toks[end].tok else { unreachable!("組は閉じかっこ") };
        if let Some(rows) = self.rows(here, end, close) {
            let mut m = Vec::new();
            for (a, z) in rows {
                self.pos = a + 1;
                let mut row = Vec::new();
                loop {
                    let mut cell = self.list(false, true)?;
                    if cell.is_empty() {
                        // A place not filled in yet, the same as `{}` in LaTeX
                        cell.push(Node::Group(Vec::new()));
                    }
                    row.push(Node::Group(cell));
                    if self.pos >= z {
                        break;
                    }
                    self.pos += 1;
                }
                m.push(row);
            }
            self.pos = end + 1;
            let m = Node::Matrix { rows: m };
            return Ok(if open.is_none() && close.is_none() { m } else { Node::Delimited { open, close, body: vec![m] } }.into());
        }
        let body = self.list(false, false)?;
        self.pos = end + 1;
        let strip = matches!(open, Some('(' | '[' | '{') | None) && matches!(close, Some(')' | ']' | '}') | None);
        let inner = strip.then(|| body.clone());
        let nodes = match (open, close) {
            (None, None) => vec![Node::Group(body)],
            (Some(o), Some(c)) if !is_tall(&body) => {
                let mut l = vec![char_node(o)];
                l.extend(body);
                l.push(char_node(c));
                l
            }
            _ => vec![Node::Delimited { open, close, body }],
        };
        Ok(Simple { nodes, inner })
    }

    /// If the inside of the brackets is bracketed rows separated by commas (a matrix or cases), the bracket
    /// numbers of the rows.
    fn rows(&self, open: usize, end: usize, close: Option<char>) -> Option<Vec<(usize, usize)>> {
        let mut rows = Vec::new();
        let mut i = open + 1;
        let mut commas = None;
        loop {
            let kind = match self.toks[i].tok {
                Tok::Open(Some(k @ ('(' | '['))) => k,
                _ => return None,
            };
            let z = self.pairs[i]?;
            let want = if kind == '(' { ')' } else { ']' };
            // `{(1,2),(3,4)}` is a set of points, not a matrix
            if self.toks[z].tok != Tok::Close(Some(want)) || (kind == '(' && close == Some('}')) {
                return None;
            }
            let mut n = 0;
            let mut j = i + 1;
            while j < z {
                match self.toks[j].tok {
                    Tok::Comma => n += 1,
                    Tok::Open(_) => j = self.pairs[j]?,
                    _ => {}
                }
                j += 1;
            }
            if *commas.get_or_insert(n) != n {
                return None;
            }
            rows.push((i, z));
            i = z + 1;
            if i == end {
                break;
            }
            if self.toks[i].tok != Tok::Comma {
                return None;
            }
            i += 1;
        }
        let single_square = self.toks[open].tok == Tok::Open(Some('[')) && commas > Some(0);
        (rows.len() > 1 || single_square).then_some(rows)
    }
}

/// Whether the contents are better with vertically stretching delimiters.
fn is_tall(l: &[Node]) -> bool {
    l.iter().any(|n| match n {
        Node::Frac { .. } | Node::Matrix { .. } | Node::LargeOp { .. } | Node::Sqrt { .. } => true,
        Node::Group(l) => is_tall(l),
        Node::Delimited { body, .. } => is_tall(body),
        Node::Scripts { base, .. } => is_tall(std::slice::from_ref(base)),
        Node::Accent { body, .. } => is_tall(std::slice::from_ref(body)),
        _ => false,
    })
}

fn delimited(open: Option<char>, close: Option<char>, body: Vec<Node>) -> Node {
    Node::Delimited { open, close, body }
}

/// The result of reading.
#[derive(Debug, Clone, PartialEq)]
pub struct SimpleMath {
    pub nodes: Vec<Node>,
    /// Runs of 4 or more letters read as single-letter variables (they may have been meant as words).
    pub letters: Vec<String>,
}

/// Reads a formula in the simple notation.
pub fn parse_simple(src: &str) -> Result<SimpleMath, ParseError> {
    let mut letters = Vec::new();
    let toks = tokenize(src, &mut letters)?;
    // Find the pairs of brackets first (unclosed and unopened brackets become errors here)
    let mut pairs = vec![None; toks.len()];
    let mut open: Vec<usize> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match t.tok {
            Tok::Open(_) => open.push(i),
            Tok::Close(_) => match open.pop() {
                Some(o) => pairs[o] = Some(i),
                None => return Err(ParseError::new(ErrorKind::ExtraBracket(src[t.at..t.end].into()), t.at)),
            },
            _ => {}
        }
    }
    if let Some(&o) = open.last() {
        return Err(ParseError::new(ErrorKind::UnclosedBracket(src[toks[o].at..toks[o].end].into()), toks[o].at));
    }
    let mut p = Parser { src, toks, pos: 0, pairs, depth: 0, lone_bars: Vec::new() };
    let nodes = p.list(false, false)?;
    // Put it in the form it has after being turned into LaTeX and read back (so that the formula shown and
    // the one saved are the same)
    Ok(SimpleMath { nodes, letters })
}

/// Turns a formula in the simple notation into LaTeX.
pub fn simple_to_latex(src: &str) -> Result<String, ParseError> {
    parse_simple(src).map(|m| to_latex(&m.nodes))
}

/// Turns a LaTeX formula into the simple notation. Returned only if reading back what was written gives the
/// same formula.
pub fn latex_to_simple(latex: &str) -> Option<String> {
    let nodes = crate::parse(latex).ok()?;
    let mut s = String::new();
    write(&mut s, &nodes);
    let s = tidy(&s);
    let back = crate::parse(&to_latex(&parse_simple(&s).ok()?.nodes)).ok()?;
    // A matrix cell left empty on purpose would become "a place not filled in yet" in the simple notation, so
    // keep it as LaTeX
    (normalize(&back) == normalize(&nodes) && has_holes(&back) == has_holes(&nodes)).then_some(s)
}

/// Joins consecutive spaces into one and removes spaces just inside brackets (the inside of `"..."` is not
/// touched).
fn tidy(s: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    for c in s.trim().chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if !quoted {
            if c == ' ' && out.ends_with([' ', '(', '[']) {
                continue;
            }
            if matches!(c, ')' | ']' | ',') && out.ends_with(' ') {
                out.pop();
            }
        }
        out.push(c);
    }
    out
}

fn spaced(s: &mut String, w: &str) {
    s.push(' ');
    s.push_str(w);
    s.push(' ');
}

fn write(s: &mut String, l: &[Node]) {
    for (i, n) in l.iter().enumerate() {
        // So that a fraction and the like after a digit does not join the number before it
        if matches!(n, Node::Frac { .. }) && i > 0 {
            s.push(' ');
        }
        write_node(s, n);
        if matches!(n, Node::Frac { .. }) {
            s.push(' ');
        }
    }
}

/// Arguments, scripts, numerators and denominators. No brackets for a single character or number.
fn write_arg(s: &mut String, n: &Node) {
    let one = std::slice::from_ref(n);
    let l = match n {
        Node::Group(l) => &l[..],
        _ => one,
    };
    let digits = !l.is_empty() && l.iter().all(|n| matches!(n, Node::Char { ch: '0'..='9', variant: Variant::Normal, .. }));
    let single = matches!(l, [Node::Char { atom: Atom::Ord, variant: Variant::Normal, .. } | Node::Text(_)]);
    if digits || single {
        write(s, l);
        let end = s.trim_end().len();
        s.truncate(end);
    } else {
        s.push('(');
        write(s, l);
        s.push(')');
    }
}

fn name_of(n: &Node) -> Option<&'static str> {
    NAMES.iter().find(|(_, latex)| named(latex).as_ref() == Some(n)).map(|x| x.0)
}

fn write_rows(s: &mut String, rows: &[Vec<Node>], (o, c): (char, char)) {
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push(o);
        for (k, cell) in r.iter().enumerate() {
            if k > 0 {
                s.push_str(", ");
            }
            match cell {
                Node::Group(l) => write(s, l),
                n => write_node(s, n),
            }
        }
        s.push(c);
    }
}

fn write_node(s: &mut String, n: &Node) {
    if let Some(name) = name_of(n) {
        return spaced(s, name);
    }
    match n {
        Node::Char { ch, atom, variant } => {
            let f = match variant {
                Variant::Normal => {
                    match ch {
                        '−' => spaced(s, "-"),
                        '′' => s.push('\''),
                        '/' => spaced(s, "//"),
                        c if matches!(atom, Atom::Bin | Atom::Rel) => spaced(s, &c.to_string()),
                        c => s.push(*c),
                    }
                    return;
                }
                Variant::Bold => "bb",
                Variant::Blackboard => "bbb",
                Variant::Calligraphic => "cc",
                Variant::Upright if matches!(ch, '%' | '$' | '#' | '&') => return s.push(*ch),
                Variant::Upright => "rm",
                // Cannot be written (reading back finds the difference)
                Variant::BoldItalic => "bb",
            };
            s.push_str(&format!(" {f}({ch})"));
        }
        Node::OpName { name, .. } => spaced(s, name),
        Node::LargeOp { ch, .. } => s.push(*ch),
        Node::Group(l) => {
            s.push_str("{:");
            write(s, l);
            s.push_str(":}");
        }
        Node::Scripts { base, sub, sup } => {
            write_node(s, base);
            let end = s.trim_end().len();
            s.truncate(end);
            for (mark, x) in [('_', sub), ('^', sup)] {
                if let Some(x) = x {
                    s.push(mark);
                    write_arg(s, x);
                }
            }
            s.push(' ');
        }
        Node::Frac { num, den } => {
            write_arg(s, num);
            s.push('/');
            write_arg(s, den);
        }
        Node::Sqrt { index, body } => {
            s.push_str(if index.is_some() { " root" } else { " sqrt" });
            for x in index.iter().chain([body]) {
                s.push('(');
                match &**x {
                    Node::Group(l) => write(s, l),
                    n => write_node(s, n),
                }
                s.push(')');
            }
        }
        Node::Delimited { open, close, body } => {
            let (o, c) = (OPEN.iter().rfind(|x| x.1 == *open && x.0.is_ascii()), CLOSE.iter().rfind(|x| x.1 == *close && x.0.is_ascii()));
            let bar = |d: &Option<char>| if *d == Some('|') { "|" } else { "?" };
            s.push_str(if *open == Some('‖') { " norm(" } else { o.map_or(bar(open), |x| x.0) });
            match &body[..] {
                [Node::Matrix { rows }] => write_rows(s, rows, if *open == Some('{') || *open == Some('(') { ('(', ')') } else { ('[', ']') }),
                l => write(s, l),
            }
            s.push_str(if *open == Some('‖') { ")" } else { c.map_or(bar(close), |x| x.0) });
        }
        Node::Matrix { rows } => {
            s.push_str("{:");
            write_rows(s, rows, ('[', ']'));
            s.push_str(":}");
        }
        Node::Text(t) if matches!(&t[..], " if " | " and " | " or ") => s.push_str(t),
        Node::Text(t) if !t.is_empty() && t.chars().all(is_word) => spaced(s, t),
        Node::Text(t) => s.push_str(&format!(" \"{t}\" ")),
        Node::Space(em) => spaced(s, if *em > 1.5 { "qquad" } else { "quad" }),
        Node::Accent { accent, body } => {
            let f = match accent {
                Accent::Hat => "hat",
                Accent::Tilde => "tilde",
                Accent::Bar => "bar",
                Accent::Vec => "vec",
                Accent::Dot => "dot",
                Accent::Ddot => "ddot",
                Accent::Overline => "overline",
                Accent::Underline => "ul",
            };
            s.push(' ');
            s.push_str(f);
            s.push('(');
            match &**body {
                Node::Group(l) => write(s, l),
                n => write_node(s, n),
            }
            s.push(')');
        }
    }
}
