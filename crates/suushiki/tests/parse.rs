use suushiki::{Atom, ErrorKind, Node, Variant, parse};

fn ch(c: char, atom: Atom) -> Node {
    Node::Char { ch: c, atom, variant: Variant::Normal }
}

#[test]
fn simple_expression() {
    let n = parse("E = mc^2").unwrap();
    assert_eq!(n.len(), 4);
    assert_eq!(n[0], ch('E', Atom::Ord));
    assert_eq!(n[1], ch('=', Atom::Rel));
    match &n[3] {
        Node::Scripts { base, sub: None, sup: Some(s) } => {
            assert_eq!(**base, ch('c', Atom::Ord));
            assert_eq!(**s, ch('2', Atom::Ord));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn minus_becomes_unicode_minus() {
    assert_eq!(parse("-").unwrap()[0], ch('−', Atom::Bin));
}

#[test]
fn sub_and_sup_in_any_order() {
    let a = parse(r"\sum_{k=1}^{n}").unwrap();
    let b = parse(r"\sum^{n}_{k=1}").unwrap();
    assert_eq!(a, b);
    assert!(matches!(&a[0], Node::Scripts { base, sub: Some(_), sup: Some(_) } if matches!(**base, Node::LargeOp { ch: '∑', limits: true })));
}

#[test]
fn frac_sqrt_and_matrix() {
    let n = parse(r"\frac{\sqrt[3]{x}}{2}").unwrap();
    assert!(matches!(&n[0], Node::Frac { num, .. } if matches!(&**num, Node::Group(g) if matches!(g[0], Node::Sqrt { index: Some(_), .. }))));
    let m = parse(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}").unwrap();
    match &m[0] {
        Node::Delimited { open: Some('('), close: Some(')'), body } => match &body[0] {
            Node::Matrix { rows } => {
                assert_eq!(rows.len(), 2);
                assert!(rows.iter().all(|r| r.len() == 2));
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn text_keeps_spaces_and_styles() {
    assert_eq!(parse(r"\text{if  x}").unwrap()[0], Node::Text("if  x".into()));
    assert_eq!(parse(r"\mathbf{A}").unwrap()[0], Node::Char { ch: 'A', atom: Atom::Ord, variant: Variant::Bold });
    assert_eq!(parse(r"\det").unwrap()[0], Node::OpName { name: "det".into(), limits: true });
    assert_eq!(parse(r"\operatorname{tr}").unwrap()[0], Node::OpName { name: "tr".into(), limits: false });
}

#[test]
fn errors_have_positions() {
    let e = parse(r"\frac{a}").unwrap_err();
    assert!(e.kind == ErrorKind::MissingArgument, "{e}");
    let e = parse(r"a + \unknown").unwrap_err();
    assert_eq!((e.kind, e.at), (ErrorKind::UnknownCommand("unknown".into()), 4));
    assert!(parse("{a").is_err());
    assert!(parse("a}").is_err());
    assert!(parse(r"\left( a").is_err());
    assert!(parse("a & b").is_err());
}
