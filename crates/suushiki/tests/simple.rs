use suushiki::{ErrorKind, has_holes, latex_to_simple, normalize, parse, parse_simple, simple_to_latex};

fn tex(s: &str) -> String {
    simple_to_latex(s).unwrap_or_else(|e| panic!("{s}: {e}"))
}

#[test]
fn examples_from_the_design() {
    for (s, latex) in [
        ("a/b", r"\frac{a}{b}"),
        ("x^10", "x^{10}"),
        ("x^10+1", "x^{10}+1"),
        ("a+b/c", r"a+\frac{b}{c}"),
        ("(a+b)/(c+d)", r"\frac{a+b}{c+d}"),
        ("1/2x", r"\frac{1}{2}x"),
        ("x_i^2", "x_{i}^{2}"),
        ("x_(ij)", "x_{ij}"),
        ("e^(-x)", "e^{-x}"),
        ("e^-x", "e^{-x}"),
        ("sqrt(b^2-4ac)", r"\sqrt{b^{2}-4ac}"),
        ("root(3)(x)", r"\sqrt[3]{x}"),
        ("sum_(i=1)^n i^2", r"\sum_{i=1}^{n}i^{2}"),
        ("int_0^1 f(x) dx", r"\int_{0}^{1}f(x)dx"),
        ("lim_(x->0)", r"\lim_{x\to 0}"),
        ("[[a,b],[c,d]]", r"\begin{bmatrix} a & b \\ c & d \end{bmatrix}"),
        ("{(x, if x>=0),(-x, if x<0):}", r"\begin{cases} x & \text{ if }x\geq 0 \\ -x & \text{ if }x<0 \end{cases}"),
        ("速さ = 距離/時間", r"\text{速さ}=\frac{\text{距離}}{\text{時間}}"),
        ("x <= y", r"x\leq y"),
        ("x != y", r"x\neq y"),
        ("+-", r"\pm"),
        ("xx", r"\times"),
        ("oo", r"\infty"),
        ("x-1", "x-1"),
        ("[0,1)", "[0,1)"),
        ("(a/b)", r"\left(\frac{a}{b}\right)"),
        ("|x|", r"\left|x\right|"),
        ("sin x/2", r"\frac{\sin x}{2}"),
        ("sin^2 x + cos^2 x", r"\sin^{2}x+\cos^{2}x"),
        ("（ａ＋ｂ）／２", r"\frac{a+b}{2}"),
        ("a × b ÷ c ≤ π", r"a\times b\div c\leq \pi"),
        ("√2", r"\sqrt{2}"),
        ("vec(a)", r"\vec{a}"),
        ("{(1,2),(3,4)}", r"\{(1,2),(3,4)\}"),
        ("\"speed\" = v", r"\text{speed}=v"),
        ("NN sub RR", r"\mathbb{N}\subset \mathbb{R}"),
    ] {
        assert_eq!(tex(s), latex, "{s}");
        parse(latex).unwrap_or_else(|e| panic!("{latex}: {e}"));
    }
}

#[test]
fn errors_point_at_what_was_typed() {
    let err = |s: &str| parse_simple(s).unwrap_err();
    for (s, kind, at) in [
        ("a/", ErrorKind::MissingDenominator, 1),
        ("x^", ErrorKind::MissingScript('^'), 1),
        ("x_+1^2^3", ErrorKind::DoubleScript, 6),
        ("(a+b", ErrorKind::UnclosedBracket("(".into()), 0),
        ("速さ)", ErrorKind::ExtraBracket(")".into()), 6),
        ("/2", ErrorKind::MissingBase('/'), 0),
        ("\"abc", ErrorKind::UnclosedQuote, 0),
        ("sqrt", ErrorKind::MissingArgument, 0),
        ("(a/)", ErrorKind::MissingDenominator, 2),
    ] {
        let e = err(s);
        assert_eq!((e.kind, e.at), (kind, at), "{s}");
    }
}

#[test]
fn long_words_are_noticed() {
    let l = |s: &str| parse_simple(s).unwrap().letters;
    assert_eq!(l("speed = 1"), ["speed"]);
    assert_eq!(l("force"), ["force"]);
    assert!(l("sinx + alpha + 4ac + theta").is_empty());
    assert!(l("\"speed\"").is_empty());
}

#[test]
fn latex_goes_back_only_when_it_is_the_same_formula() {
    for s in [
        "a/b", "x^10+1", "1/2x", "x_i^2", "sqrt(b^2-4ac)", "root(3)(x)", "sum_(i=1)^n i^2", "int_0^1 f(x)dx", "[[a,b],[c,d]]",
        "{(x, if x>=0),(-x, if x<0):}", "速さ = 距離/時間", "x != y", "|x|", "(a/b)", "(-b+-sqrt(b^2-4ac))/(2a)", "norm(x)", "hat(x) + ul(y)",
        "bb(A) + bbb(R)", "alpha beta", "|__ x/2 __|", "((1,2),(3,4))",
    ] {
        let latex = tex(s);
        let back = latex_to_simple(&latex).unwrap_or_else(|| panic!("{s} → {latex} が戻らない"));
        let (a, b) = (parse(&latex).unwrap(), parse(&tex(&back)).unwrap());
        assert_eq!(normalize(&a), normalize(&b), "{s} → {back}");
    }
    assert_eq!(latex_to_simple(r"\frac{-b\pm\sqrt{b^2-4ac}}{2a}").as_deref(), Some("(- b +- sqrt(b^2 - 4ac))/(2a)"));
    // What the simple notation cannot express
    assert_eq!(latex_to_simple(r"\bm{x}"), None);
    assert_eq!(latex_to_simple(r"a\,b"), None);
    assert_eq!(latex_to_simple(r"\left(x\right)"), None);
}

#[test]
fn holes() {
    assert!(has_holes(&parse_simple("()/()").unwrap().nodes));
    assert!(has_holes(&parse_simple("[[a,],[b,c]]").unwrap().nodes));
    // A matrix with cells left empty on purpose is not converted to the simple notation
    assert_eq!(latex_to_simple(r"\begin{bmatrix} a & \\ b & c \end{bmatrix}"), None);
    assert!(has_holes(&parse(r"\frac{a}{}").unwrap()));
    assert!(has_holes(&parse(r"\begin{pmatrix} {} & a \end{pmatrix}").unwrap()));
    assert!(!has_holes(&parse(r"\frac{a}{b} + {}_1 x").unwrap()));
}

/// Writing something that ends with a space command gives the same result when it is read back.
#[test]
fn a_space_command_at_the_end_is_kept() {
    for s in [r"\frac{a\ }{b}\ ", r"\ ", r"\ ^2", r"\sqrt[\ ]{x\ }", r"{\ }_i", r"\hat{\ }"] {
        let n = parse(s).unwrap();
        let back = suushiki::to_latex(&n);
        assert_eq!(normalize(&parse(&back).unwrap_or_else(|e| panic!("{s} → {back}: {e}"))), normalize(&n), "{s} → {back}");
    }
}

/// No sequence of characters makes it crash or never finish.
#[test]
fn odd_input_does_not_panic() {
    let parts = ["(", ")", "[", "]", "{:", ":}", "|", "/", "^", "_", ",", "sqrt", "sin", "a", "12", "速さ", "\"", "root", "\\frac", "{", "}", "&", "\\\\", "\\left", "\\right", "\\begin{matrix}", " "];
    let mut seed = 7u32;
    for _ in 0..20000 {
        let mut s = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            s.push_str(parts[(seed >> 16) as usize % parts.len()]);
        }
        let _ = parse(&s);
        if let Ok(m) = parse_simple(&s) {
            let latex = suushiki::to_latex(&m.nodes);
            parse(&latex).unwrap_or_else(|e| panic!("{s} → {latex}: {e}"));
        }
        let _ = latex_to_simple(&s);
    }
    assert!(parse_simple(&"(".repeat(5000)).is_err());
    assert!(parse_simple(&format!("{}a{}", "(".repeat(5000), ")".repeat(5000))).is_err());
    assert!(parse_simple(&"sqrt ".repeat(5000)).is_err());
    assert!(parse(&"{".repeat(5000)).is_err());
    assert!(parse(&"\\sqrt".repeat(5000)).is_err());
}
