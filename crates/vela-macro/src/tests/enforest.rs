use vela_ast::{BinOp, ExprKind, Item, Stmt};

use super::{expr_kind, lower, top_bind_value};

#[test]
fn enforests_spec_sample_into_ast() {
    let src = "\
Point :: data { x: f64, y: f64 }
add :: fn(a: i32, b: i32) -> i32 {
    return a + b
}
double :: fn(a: i32) -> i32 => a * 2
p := Point.{ x: 1.0, y: 2.0 }
total := add(1, double(2))
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    assert_eq!(out.unit.items.len(), 5);

    assert!(matches!(out.unit.items[0], Item::Data(_)));
    match &out.unit.items[1] {
        Item::Fn(f) => {
            assert_eq!(interner.resolve(f.name), "add");
            assert_eq!(f.params.len(), 2);
            assert!(f.body.is_some());
        }
        other => panic!("expected fn, got {other:?}"),
    }
    match &out.unit.items[2] {
        Item::Fn(f) => {
            assert_eq!(interner.resolve(f.name), "double");
            assert!(f.body.is_some());
        }
        other => panic!("expected fn, got {other:?}"),
    }
    let p_val = top_bind_value(&out.unit, "p", &interner).unwrap();
    match expr_kind(&out.unit, p_val) {
        ExprKind::RecordLit { path, fields, .. } => {
            assert_eq!(
                path.as_ref()
                    .and_then(vela_ast::Path::last)
                    .map(|s| interner.resolve(s)),
                Some("Point")
            );
            assert_eq!(fields.len(), 2);
        }
        other => panic!("expected record literal, got {other:?}"),
    }
    let total = top_bind_value(&out.unit, "total", &interner).unwrap();
    match expr_kind(&out.unit, total) {
        ExprKind::Call { args, .. } => assert_eq!(args.len(), 2),
        other => panic!("expected call, got {other:?}"),
    }
}

#[test]
fn pratt_precedence_and_assignment() {
    let src = "x := 1 + 2 * 3 == 7\ny := x\ny += 2\n";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    let x_val = top_bind_value(&out.unit, "x", &interner).unwrap();
    match expr_kind(&out.unit, x_val) {
        ExprKind::Binary {
            op: BinOp::Eq, lhs, ..
        } => match expr_kind(&out.unit, *lhs) {
            ExprKind::Binary {
                op: BinOp::Add,
                rhs,
                ..
            } => match expr_kind(&out.unit, *rhs) {
                ExprKind::Binary { op: BinOp::Mul, .. } => {}
                other => panic!("expected mul, got {other:?}"),
            },
            other => panic!("expected add, got {other:?}"),
        },
        other => panic!("expected eq, got {other:?}"),
    }
    match &out.unit.items[2] {
        Item::Stmt(Stmt::Expr { expr: id, .. }) => {
            assert!(matches!(expr_kind(&out.unit, *id), ExprKind::Assign { .. }));
        }
        other => panic!("expected assignment statement, got {other:?}"),
    }
}

#[test]
fn parses_function_types_rows_and_parens() {
    let src = "\
take_name :: fn<R>(user: { name: String, ..R }) -> (String, { ..R }) {
    { name, ..rest } := user
    return (name, rest)
}
Clone :: trait {
    clone: fn(ref Self) -> Self
}
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    assert_eq!(out.unit.items.len(), 2);
    let Item::Fn(f) = &out.unit.items[0] else {
        panic!("expected fn");
    };
    assert_eq!(f.type_params.len(), 1);
    assert_eq!(interner.resolve(f.type_params[0]), "R");
    let Item::Trait(t) = &out.unit.items[1] else {
        panic!("expected trait");
    };
    assert_eq!(t.members.len(), 1);
    assert_eq!(interner.resolve(t.members[0].name), "clone");
}
