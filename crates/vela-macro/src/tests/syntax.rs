use vela_ast::{ExprKind, Item, PatKind, RefKind, TypeExprKind, UnOp};

use super::lower;

const SAMPLE: &str = "\
pub Point :: data { x: f64, y: f64 }
Color :: data [ Red | Green | Blue ]
math :: mod {
    pub Vec2 :: data { x: f64, y: f64 }
    pub add :: fn(a: i32, b: i32) -> i32 => a + b
}
use math.{ Vec2, add }

sum_to :: fn(limit: i32) -> i32 {
    total := 0
    i := 0
    while i < limit {
        total += i
        i += 1
    }
    loop {
        break
    }
    for x in [1, 2, 3] {
        total += x
    }
    return total
}

take :: fn<R>(p: own { x: i32, ..R }, r: out i32, xs: ref [i32]) -> i32 where R: Clone => p.x

Clone :: trait {
    clone: fn(ref Self) -> Self
}

impl Clone for Color {
    clone :: fn(self: ref Self) -> Self => *self
}

pick :: fn(c: Color) -> Color::Red {
    return Color::Red
}
";

fn lower_sample() -> (
    vela_ast::SourceUnit<vela_ast::Untyped>,
    vela_base::Interner<vela_base::Symbol>,
) {
    let (out, diags, interner) = lower(SAMPLE);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    (out.unit, interner)
}

#[test]
fn parses_modules_visibility_uses_traits_and_impls() {
    let (unit, interner) = lower_sample();
    assert_eq!(unit.items.len(), 9);
    let Item::Data(point) = &unit.items[0] else {
        panic!("expected Point data");
    };
    assert_eq!(interner.resolve(point.name), "Point");
    assert!(point.is_pub);

    let Item::Mod(module) = &unit.items[2] else {
        panic!("expected inline module");
    };
    assert_eq!(interner.resolve(module.name), "math");
    assert_eq!(module.items.len(), 2);
    assert!(matches!(&module.items[0], Item::Data(decl) if decl.is_pub));

    let Item::Use(import) = &unit.items[3] else {
        panic!("expected use declaration");
    };
    assert_eq!(import.prefix.segments.len(), 1);
    assert_eq!(import.items.len(), 2);
    assert_eq!(interner.resolve(import.items[0].name), "Vec2");
    assert_eq!(interner.resolve(import.items[1].name), "add");

    let Item::Trait(clone_trait) = &unit.items[6] else {
        panic!("expected Clone trait");
    };
    assert_eq!(interner.resolve(clone_trait.name), "Clone");
    assert_eq!(clone_trait.members.len(), 1);
    let Item::Impl(impl_decl) = &unit.items[7] else {
        panic!("expected Clone impl");
    };
    assert!(impl_decl.trait_path.is_some());
    assert_eq!(impl_decl.members.len(), 1);
}

#[test]
fn parses_loops_arrays_and_variant_paths() {
    let (unit, interner) = lower_sample();
    let Item::Fn(sum_to) = &unit.items[4] else {
        panic!("expected sum_to fn");
    };
    let body = sum_to.body.expect("body");
    let ExprKind::Block { stmts, .. } = &unit.expr(body).kind else {
        panic!("expected block");
    };
    let while_expr = stmt_expr(&unit, stmts, 2);
    assert!(matches!(unit.expr(while_expr).kind, ExprKind::While { .. }));
    let loop_expr = stmt_expr(&unit, stmts, 3);
    assert!(matches!(unit.expr(loop_expr).kind, ExprKind::Loop { .. }));
    let for_expr = stmt_expr(&unit, stmts, 4);
    let ExprKind::For { pat, iter, .. } = &unit.expr(for_expr).kind else {
        panic!("expected for loop");
    };
    assert!(matches!(unit.pat(*pat).kind, PatKind::Binding { .. }));
    assert!(matches!(unit.expr(*iter).kind, ExprKind::Array { .. }));

    let Item::Fn(pick) = &unit.items[8] else {
        panic!("expected pick fn");
    };
    let ret = pick.ret.expect("ret");
    assert!(matches!(
        &unit.ty(ret).kind,
        TypeExprKind::Named { path, .. }
            if path.segments.len() == 2
                && interner.resolve(path.segments[1]) == "Red"
    ));
    let body = pick.body.expect("pick body");
    let ExprKind::Block { stmts, tail, .. } = &unit.expr(body).kind else {
        panic!("expected block");
    };
    assert!(tail.is_none());
    let ExprKind::Return {
        value: Some(value), ..
    } = &unit.expr(stmt_expr(&unit, stmts, 0)).kind
    else {
        panic!("expected return");
    };
    assert!(matches!(
        &unit.expr(*value).kind,
        ExprKind::Path { path, .. }
            if path.segments.len() == 2
                && interner.resolve(path.segments[0]) == "Color"
                && interner.resolve(path.segments[1]) == "Red"
    ));
}

#[test]
fn parses_own_out_and_slice_reference_types_with_where_bounds() {
    let (unit, _) = lower_sample();
    let Item::Fn(take) = &unit.items[5] else {
        panic!("expected take fn");
    };
    assert_eq!(take.where_bounds.len(), 1);
    let first_ty = take.params[0].ty.expect("own param type");
    assert!(matches!(
        &unit.ty(first_ty).kind,
        TypeExprKind::Ref {
            kind: RefKind::Own,
            ..
        }
    ));
    let second_ty = take.params[1].ty.expect("out param type");
    assert!(matches!(
        &unit.ty(second_ty).kind,
        TypeExprKind::Ref {
            kind: RefKind::Out,
            ..
        }
    ));
    let slice_ty = take.params[2].ty.expect("slice param type");
    let TypeExprKind::Ref {
        kind: RefKind::Shared,
        inner,
        ..
    } = &unit.ty(slice_ty).kind
    else {
        panic!("expected ref slice type");
    };
    assert!(matches!(unit.ty(*inner).kind, TypeExprKind::Array { .. }));
}

#[test]
fn parses_deref_and_qualified_record_literals() {
    let src = "\
math :: mod { Point :: data { x: i32 } }
p := math::Point.{ x: 1 }
get :: fn(r: ref math::Point) -> i32 => (*r).x
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    let bind = &out.unit.items[1];
    let Item::Stmt(vela_ast::Stmt::Bind { value, .. }) = bind else {
        panic!("expected bind");
    };
    let ExprKind::RecordLit { path, .. } = &out.unit.expr(*value).kind else {
        panic!("expected record literal");
    };
    let path = path.as_ref().expect("nominal path");
    assert_eq!(path.segments.len(), 2);
    assert_eq!(interner.resolve(path.segments[1]), "Point");

    let Item::Fn(get) = &out.unit.items[2] else {
        panic!("expected get fn");
    };
    let body = get.body.expect("body");
    assert!(contains_deref(&out.unit, body));
}

#[test]
fn parses_data_declaration_attributes() {
    let src = "@linear Token :: data [ Open ]\n@frozen Point :: data { x: i32 }\n";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    let Item::Data(token) = &out.unit.items[0] else {
        panic!("expected Token data");
    };
    assert_eq!(token.attrs.len(), 1);
    assert_eq!(interner.resolve(token.attrs[0].name), "linear");
    let Item::Data(point) = &out.unit.items[1] else {
        panic!("expected Point data");
    };
    assert_eq!(interner.resolve(point.attrs[0].name), "frozen");
}

fn stmt_expr(
    _unit: &vela_ast::SourceUnit<vela_ast::Untyped>,
    stmts: &[vela_ast::Stmt<vela_ast::ExprId>],
    index: usize,
) -> vela_ast::ExprId {
    let vela_ast::Stmt::Expr { expr, .. } = &stmts[index] else {
        panic!("expected expression statement at {index}");
    };
    *expr
}

fn contains_deref(unit: &vela_ast::SourceUnit<vela_ast::Untyped>, id: vela_ast::ExprId) -> bool {
    match &unit.expr(id).kind {
        ExprKind::Unary {
            op: UnOp::Deref, ..
        } => true,
        ExprKind::Lambda { body, .. } => contains_deref(unit, *body),
        ExprKind::Block { tail, .. } => tail.is_some_and(|tail| contains_deref(unit, tail)),
        ExprKind::Field { target, .. }
        | ExprKind::Borrow {
            operand: target, ..
        } => contains_deref(unit, *target),
        _ => false,
    }
}
