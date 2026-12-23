//! The list of symbols. Contains only those `suushiki` can typeset and both notations can write.

/// Mark of a slot in a template.
pub(super) const HOLE: char = '¦';

/// One entry of the list.
pub(super) struct Symbol {
    /// Name (key in the language files).
    pub name: &'static str,
    /// Picture on the button (LaTeX. `{}` and `\square` are drawn in the slot color).
    pub icon: &'static str,
    /// Template in the simple notation.
    pub simple: &'static str,
    /// Template in LaTeX.
    pub latex: &'static str,
    /// How to type it, as shown in the description.
    pub simple_eg: &'static str,
    pub latex_eg: &'static str,
}

pub(super) struct Group {
    pub name: &'static str,
    pub columns: usize,
    pub symbols: &'static [Symbol],
}

const fn s(
    name: &'static str,
    icon: &'static str,
    simple: &'static str,
    latex: &'static str,
    simple_eg: &'static str,
    latex_eg: &'static str,
) -> Symbol {
    Symbol { name, icon, simple, latex, simple_eg, latex_eg }
}

pub(super) const GROUPS: &[Group] = &[
    Group { name: "math-group-common", columns: 9, symbols: COMMON },
    // Fits 34 characters in 2 rows
    Group { name: "math-group-greek", columns: 17, symbols: GREEK },
    Group { name: "math-group-relations", columns: 9, symbols: RELATIONS },
    Group { name: "math-group-arrows", columns: 9, symbols: ARROWS },
    Group { name: "math-group-brackets", columns: 9, symbols: BRACKETS },
];

#[rustfmt::skip]
const COMMON: &[Symbol] = &[
    s("math-sym-frac", r"\frac{}{}", "(¦)/(¦)", r"\frac{¦}{¦}", "a/b", r"\frac{a}{b}"),
    s("math-sym-sup", "x^{}", "^(¦)", "^{¦}", "x^2", "x^2"),
    s("math-sym-sub", "x_{}", "_(¦)", "_{¦}", "x_1", "x_1"),
    s("math-sym-sqrt", r"\sqrt{}", "sqrt(¦)", r"\sqrt{¦}", "sqrt(x)", r"\sqrt{x}"),
    s("math-sym-root", r"\sqrt[n]{}", "root(¦)(¦)", r"\sqrt[¦]{¦}", "root(3)(x)", r"\sqrt[3]{x}"),
    s("math-sym-sum", r"\sum", "sum_(¦)^(¦) ", r"\sum_{¦}^{¦} ", "sum_(i=1)^n", r"\sum_{i=1}^n"),
    s("math-sym-prod", r"\prod", "prod_(¦)^(¦) ", r"\prod_{¦}^{¦} ", "prod_(i=1)^n", r"\prod_{i=1}^n"),
    s("math-sym-int", r"\int", "int_(¦)^(¦) ", r"\int_{¦}^{¦} ", "int_0^1", r"\int_0^1"),
    s("math-sym-lim", r"\lim", "lim_(¦) ", r"\lim_{¦} ", "lim_(x->0)", r"\lim_{x \to 0}"),
    s("math-sym-paren", r"(\square)", "(¦)", "(¦)", "(x)", "(x)"),
    s("math-sym-matrix", r"\begin{bmatrix}{}&{}\\{}&{}\end{bmatrix}", "[[¦,¦],[¦,¦]]", r"\begin{bmatrix} {¦} & {¦} \\ {¦} & {¦} \end{bmatrix}", "[[a,b],[c,d]]", r"\begin{bmatrix} a & b \\ c & d \end{bmatrix}"),
    s("math-sym-cases", r"\begin{cases}{}\\{}\end{cases}", "{(¦,¦),(¦,¦):}", r"\begin{cases} {¦} & {¦} \\ {¦} & {¦} \end{cases}", "{(x, if x>=0),(-x, if x<0):}", r"\begin{cases} x & y \\ z & w \end{cases}"),
    s("math-sym-pm", r"\pm", "+-", r"\pm", "+-", r"\pm"),
    s("math-sym-times", r"\times", "xx", r"\times", "xx", r"\times"),
    s("math-sym-leq", r"\leq", "<=", r"\leq", "<=", r"\leq"),
    s("math-sym-geq", r"\geq", ">=", r"\geq", ">=", r"\geq"),
    s("math-sym-neq", r"\neq", "!=", r"\neq", "!=", r"\neq"),
    s("math-sym-infty", r"\infty", "oo", r"\infty", "oo", r"\infty"),
];

#[rustfmt::skip]
const GREEK: &[Symbol] = &[
    s("math-sym-alpha", r"\alpha", "alpha", r"\alpha", "alpha", r"\alpha"),
    s("math-sym-beta", r"\beta", "beta", r"\beta", "beta", r"\beta"),
    s("math-sym-gamma", r"\gamma", "gamma", r"\gamma", "gamma", r"\gamma"),
    s("math-sym-delta", r"\delta", "delta", r"\delta", "delta", r"\delta"),
    s("math-sym-epsilon", r"\epsilon", "epsilon", r"\epsilon", "epsilon", r"\epsilon"),
    s("math-sym-zeta", r"\zeta", "zeta", r"\zeta", "zeta", r"\zeta"),
    s("math-sym-eta", r"\eta", "eta", r"\eta", "eta", r"\eta"),
    s("math-sym-theta", r"\theta", "theta", r"\theta", "theta", r"\theta"),
    s("math-sym-iota", r"\iota", "iota", r"\iota", "iota", r"\iota"),
    s("math-sym-kappa", r"\kappa", "kappa", r"\kappa", "kappa", r"\kappa"),
    s("math-sym-lambda", r"\lambda", "lambda", r"\lambda", "lambda", r"\lambda"),
    s("math-sym-mu", r"\mu", "mu", r"\mu", "mu", r"\mu"),
    s("math-sym-nu", r"\nu", "nu", r"\nu", "nu", r"\nu"),
    s("math-sym-xi", r"\xi", "xi", r"\xi", "xi", r"\xi"),
    s("math-sym-pi", r"\pi", "pi", r"\pi", "pi", r"\pi"),
    s("math-sym-rho", r"\rho", "rho", r"\rho", "rho", r"\rho"),
    s("math-sym-sigma", r"\sigma", "sigma", r"\sigma", "sigma", r"\sigma"),
    s("math-sym-tau", r"\tau", "tau", r"\tau", "tau", r"\tau"),
    s("math-sym-upsilon", r"\upsilon", "upsilon", r"\upsilon", "upsilon", r"\upsilon"),
    s("math-sym-phi", r"\phi", "phi", r"\phi", "phi", r"\phi"),
    s("math-sym-chi", r"\chi", "chi", r"\chi", "chi", r"\chi"),
    s("math-sym-psi", r"\psi", "psi", r"\psi", "psi", r"\psi"),
    s("math-sym-omega", r"\omega", "omega", r"\omega", "omega", r"\omega"),
    s("math-sym-big-gamma", r"\Gamma", "Gamma", r"\Gamma", "Gamma", r"\Gamma"),
    s("math-sym-big-delta", r"\Delta", "Delta", r"\Delta", "Delta", r"\Delta"),
    s("math-sym-big-theta", r"\Theta", "Theta", r"\Theta", "Theta", r"\Theta"),
    s("math-sym-big-lambda", r"\Lambda", "Lambda", r"\Lambda", "Lambda", r"\Lambda"),
    s("math-sym-big-xi", r"\Xi", "Xi", r"\Xi", "Xi", r"\Xi"),
    s("math-sym-big-pi", r"\Pi", "Pi", r"\Pi", "Pi", r"\Pi"),
    s("math-sym-big-sigma", r"\Sigma", "Sigma", r"\Sigma", "Sigma", r"\Sigma"),
    s("math-sym-big-upsilon", r"\Upsilon", "Upsilon", r"\Upsilon", "Upsilon", r"\Upsilon"),
    s("math-sym-big-phi", r"\Phi", "Phi", r"\Phi", "Phi", r"\Phi"),
    s("math-sym-big-psi", r"\Psi", "Psi", r"\Psi", "Psi", r"\Psi"),
    s("math-sym-big-omega", r"\Omega", "Omega", r"\Omega", "Omega", r"\Omega"),
];

#[rustfmt::skip]
const RELATIONS: &[Symbol] = &[
    s("math-sym-approx", r"\approx", "~~", r"\approx", "~~", r"\approx"),
    s("math-sym-equiv", r"\equiv", "-=", r"\equiv", "-=", r"\equiv"),
    s("math-sym-sim", r"\sim", "~", r"\sim", "~", r"\sim"),
    s("math-sym-propto", r"\propto", "prop", r"\propto", "prop", r"\propto"),
    s("math-sym-in", r"\in", "in", r"\in", "in", r"\in"),
    s("math-sym-notin", r"\notin", "!in", r"\notin", "!in", r"\notin"),
    s("math-sym-subset", r"\subset", "sub", r"\subset", "sub", r"\subset"),
    s("math-sym-subseteq", r"\subseteq", "sube", r"\subseteq", "sube", r"\subseteq"),
    s("math-sym-cup", r"\cup", "uu", r"\cup", "uu", r"\cup"),
    s("math-sym-cap", r"\cap", "nn", r"\cap", "nn", r"\cap"),
    s("math-sym-forall", r"\forall", "AA", r"\forall", "AA", r"\forall"),
    s("math-sym-exists", r"\exists", "EE", r"\exists", "EE", r"\exists"),
    s("math-sym-therefore", r"\therefore", ":.", r"\therefore", ":.", r"\therefore"),
    s("math-sym-because", r"\because", ":'", r"\because", ":'", r"\because"),
    s("math-sym-div", r"\div", "-:", r"\div", "-:", r"\div"),
    s("math-sym-cdot", r"\cdot", "*", r"\cdot", "*", r"\cdot"),
    s("math-sym-partial", r"\partial", "del", r"\partial", "del", r"\partial"),
    s("math-sym-nabla", r"\nabla", "grad", r"\nabla", "grad", r"\nabla"),
];

#[rustfmt::skip]
const ARROWS: &[Symbol] = &[
    s("math-sym-to", r"\to", "->", r"\to", "->", r"\to"),
    s("math-sym-leftarrow", r"\leftarrow", "larr", r"\leftarrow", "larr", r"\leftarrow"),
    s("math-sym-leftrightarrow", r"\leftrightarrow", "harr", r"\leftrightarrow", "harr", r"\leftrightarrow"),
    s("math-sym-implies", r"\Rightarrow", "=>", r"\Rightarrow", "=>", r"\Rightarrow"),
    s("math-sym-implied", r"\Leftarrow", "lArr", r"\Leftarrow", "lArr", r"\Leftarrow"),
    s("math-sym-iff", r"\Leftrightarrow", "<=>", r"\Leftrightarrow", "<=>", r"\Leftrightarrow"),
    s("math-sym-uparrow", r"\uparrow", "uarr", r"\uparrow", "uarr", r"\uparrow"),
    s("math-sym-downarrow", r"\downarrow", "darr", r"\downarrow", "darr", r"\downarrow"),
    s("math-sym-mapsto", r"\mapsto", "|->", r"\mapsto", "|->", r"\mapsto"),
];

#[rustfmt::skip]
const BRACKETS: &[Symbol] = &[
    s("math-sym-paren", r"(\square)", "(¦)", "(¦)", "(x)", "(x)"),
    s("math-sym-bracket", r"[\square]", "[¦]", "[¦]", "[x]", "[x]"),
    s("math-sym-brace", r"\{\square\}", "{¦}", r"\{¦\}", "{x}", r"\{x\}"),
    s("math-sym-abs", r"|\square|", "abs(¦)", r"\left|¦\right|", "abs(x)", r"\left|x\right|"),
    s("math-sym-norm", r"\|\square\|", "norm(¦)", r"\left\|¦\right\|", "norm(x)", r"\left\|x\right\|"),
    s("math-sym-floor", r"\lfloor\square\rfloor", "floor(¦)", r"\left\lfloor ¦\right\rfloor ", "floor(x)", r"\lfloor x \rfloor"),
    s("math-sym-ceil", r"\lceil\square\rceil", "ceil(¦)", r"\left\lceil ¦\right\rceil ", "ceil(x)", r"\lceil x \rceil"),
    s("math-sym-angle", r"\langle\square\rangle", "(:¦:)", r"\langle ¦\rangle ", "(:x:)", r"\langle x \rangle"),
    s("math-sym-pmatrix", r"\begin{pmatrix}{}&{}\\{}&{}\end{pmatrix}", "((¦,¦),(¦,¦))", r"\begin{pmatrix} {¦} & {¦} \\ {¦} & {¦} \end{pmatrix}", "((a,b),(c,d))", r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}"),
    s("math-sym-matrix", r"\begin{bmatrix}{}&{}\\{}&{}\end{bmatrix}", "[[¦,¦],[¦,¦]]", r"\begin{bmatrix} {¦} & {¦} \\ {¦} & {¦} \end{bmatrix}", "[[a,b],[c,d]]", r"\begin{bmatrix} a & b \\ c & d \end{bmatrix}"),
    s("math-sym-vector", r"\begin{pmatrix}{}\\{}\end{pmatrix}", "((¦),(¦))", r"\begin{pmatrix} {¦} \\ {¦} \end{pmatrix}", "((a),(b))", r"\begin{pmatrix} a \\ b \end{pmatrix}"),
    s("math-sym-cases", r"\begin{cases}{}\\{}\end{cases}", "{(¦,¦),(¦,¦):}", r"\begin{cases} {¦} & {¦} \\ {¦} & {¦} \end{cases}", "{(x, if x>=0),(-x, if x<0):}", r"\begin{cases} x & y \\ z & w \end{cases}"),
];
