use vela_ast::{BinOp, ExprKind, Item, Literal, PatKind, Stmt, TypeExprKind};

use super::{expr_kind, literal_value, lower, top_bind_value};
use crate::enforest::BindingInfo;

#[test]
fn unless_macro_expands_hygienically_from_shrubbery_template() {
    let src = "\
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}
x := 0
unless x == 0 {
    println(\"non-zero\")
}
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    assert!(matches!(out.unit.items[0], Item::Macro(_)));
    let stmt = &out.unit.items[2];
    let Item::Stmt(Stmt::Expr { expr: call_id, .. }) = stmt else {
        panic!("expected expanded statement, got {stmt:?}");
    };
    let ExprKind::If {
        cond,
        then_branch,
        span,
        ..
    } = expr_kind(&out.unit, *call_id)
    else {
        panic!(
            "expected if after macro expansion, got {:?}",
            expr_kind(&out.unit, *call_id)
        );
    };
    // `!($cond)` => Unary Not(Binary Eq(x, 0))
    match expr_kind(&out.unit, *cond) {
        ExprKind::Unary {
            op: vela_ast::UnOp::Not,
            operand,
            ..
        } => match expr_kind(&out.unit, *operand) {
            ExprKind::Binary {
                op: BinOp::Eq, lhs, ..
            } => {
                assert!(
                    matches!(expr_kind(&out.unit, *lhs), ExprKind::Ident { name, .. } if interner.resolve(*name) == "x")
                );
            }
            other => panic!("expected eq inside !, got {other:?}"),
        },
        other => panic!("expected unary not, got {other:?}"),
    }
    match expr_kind(&out.unit, *then_branch) {
        ExprKind::Block { stmts, tail, .. } => {
            // Call-site `$body` block with println(...) is preserved.
            let has_call = tail.is_some()
                || stmts.iter().any(|s| matches!(s, Stmt::Expr { expr, .. } if matches!(expr_kind(&out.unit, *expr), ExprKind::Call { .. })));
            assert!(has_call, "expected call in macro body block");
        }
        other => panic!("expected block, got {other:?}"),
    }
    // Macro-introduced tokens carry an expansion trace span.
    assert!(span.expansion.is_some());
}

#[test]
fn macros_are_namespaced_by_binding_space() {
    let src = "\
to_int :: macro type () { i32 }
lit :: macro expr () { 42 }
x: to_int = 1
y := lit
z: lit = 1
w := to_int
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );

    // `to_int` expands in type position.
    let Item::Stmt(Stmt::Bind { ty: Some(ty), .. }) = &out.unit.items[2] else {
        panic!("expected typed binding");
    };
    assert!(matches!(
        &out.unit.types[*ty].kind,
        TypeExprKind::Named { path, .. }
            if path.last().is_some_and(|name| interner.resolve(name) == "i32")
    ));

    // `lit` expands in expression position.
    let y = top_bind_value(&out.unit, "y", &interner).unwrap();
    assert_eq!(literal_value(&out.unit, y), Some(Literal::Int(42)));

    // `lit` does NOT expand in type position: it is still a named type.
    let Item::Stmt(Stmt::Bind { ty: Some(ty), .. }) = &out.unit.items[4] else {
        panic!("expected typed binding");
    };
    assert!(matches!(
        &out.unit.types[*ty].kind,
        TypeExprKind::Named { path, .. }
            if path.last().is_some_and(|name| interner.resolve(name) == "lit")
    ));

    // `to_int` does NOT expand in expression position: it is a plain identifier.
    let w = top_bind_value(&out.unit, "w", &interner).unwrap();
    assert!(matches!(
        expr_kind(&out.unit, w),
        ExprKind::Ident { name, .. } if interner.resolve(*name) == "to_int"
    ));
}

#[test]
fn macro_resolution_respects_lexical_scopes_and_shadowing() {
    let src = "\
which :: macro expr () { 1 }
a := which
b := {
    which :: macro expr () { 2 }
    which
}
c := which
d := {
    local_m :: macro expr () { 3 }
    local_m
}
e := local_m
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );

    let a = top_bind_value(&out.unit, "a", &interner).unwrap();
    assert_eq!(literal_value(&out.unit, a), Some(Literal::Int(1)));

    let b = top_bind_value(&out.unit, "b", &interner).unwrap();
    let ExprKind::Block {
        tail: Some(tail), ..
    } = expr_kind(&out.unit, b)
    else {
        panic!("expected block with tail for b");
    };
    assert_eq!(literal_value(&out.unit, *tail), Some(Literal::Int(2)));

    let c = top_bind_value(&out.unit, "c", &interner).unwrap();
    assert_eq!(literal_value(&out.unit, c), Some(Literal::Int(1)));

    let d = top_bind_value(&out.unit, "d", &interner).unwrap();
    let ExprKind::Block {
        tail: Some(tail), ..
    } = expr_kind(&out.unit, d)
    else {
        panic!("expected block with tail for d");
    };
    assert_eq!(literal_value(&out.unit, *tail), Some(Literal::Int(3)));

    // Block-local macro is not visible outside its lexical scope.
    let e = top_bind_value(&out.unit, "e", &interner).unwrap();
    assert!(matches!(
        expr_kind(&out.unit, e),
        ExprKind::Ident { name, .. } if interner.resolve(*name) == "local_m"
    ));
}

#[test]
fn macro_introduced_bindings_do_not_capture_call_site_syntax() {
    let src = "\
wrap :: macro ($e: expr) {
    tmp := $e
    tmp
}
tmp := 10
out := wrap(tmp)
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );

    let out_val = top_bind_value(&out.unit, "out", &interner).unwrap();
    let ExprKind::Block {
        stmts,
        tail: Some(tail),
        ..
    } = expr_kind(&out.unit, out_val)
    else {
        panic!("expected block expansion for out");
    };
    let Stmt::Bind {
        value: captured_tmp,
        ..
    } = &stmts[0]
    else {
        panic!("expected binding in generated block");
    };

    let tmp_bindings: Vec<&BindingInfo> = out
        .bindings
        .iter()
        .filter(|b| interner.resolve(b.name) == "tmp")
        .collect();
    assert_eq!(
        tmp_bindings.len(),
        2,
        "expected outer and macro-introduced tmp"
    );
    let outer = tmp_bindings
        .iter()
        .find(|b| b.scopes.len() == 1)
        .expect("outer binding");
    let introduced = tmp_bindings
        .iter()
        .find(|b| b.scopes.len() > 1)
        .expect("macro-introduced binding");

    // Captured call-site `tmp` resolves to the outer binding, not the macro's.
    assert_eq!(
        out.resolutions.get(captured_tmp).copied().flatten(),
        Some(outer.id)
    );
    // The macro template's `tmp` tail resolves to its own hygienic binding.
    assert_eq!(
        out.resolutions.get(tail).copied().flatten(),
        Some(introduced.id)
    );
}

#[test]
fn nested_macro_expansion_and_pattern_macro() {
    let src = "\
inc :: macro ($e: expr) {
    $e + 1
}
two_plus :: macro ($e: expr) {
    inc $e + 1
}
some_pat :: macro pat ($x: ident) {
    Some($x)
}
y := two_plus 3
some_pat value := 0
";
    let (out, diags, interner) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    let y = top_bind_value(&out.unit, "y", &interner).unwrap();
    // `inc $e + 1` captures `$e + 1` as the expression argument, so the
    // expansion is `($e + 1) + 1`.
    match expr_kind(&out.unit, y) {
        ExprKind::Binary { op: BinOp::Add, .. } => {}
        other => panic!("expected nested macro binary add, got {other:?}"),
    }
    // Pattern macro expands in pattern position.
    let Item::Stmt(Stmt::Bind { pat, .. }) = &out.unit.items[4] else {
        panic!(
            "expected destructuring binding, got {:?}",
            out.unit.items[4]
        );
    };
    assert!(matches!(
        &out.unit.pats[*pat].kind,
        PatKind::Variant { path, payload, .. }
            if path.last().is_some_and(|name| interner.resolve(name) == "Some")
                && payload.len() == 1
    ));
}

#[test]
fn malformed_macro_invocation_recovers_with_diagnostic() {
    let src = "\
m :: macro ($x: brace) { $x }
m 123
";
    let (out, diags, _) = lower(src);
    assert!(diags.has_errors());
    assert!(matches!(out.unit.items[1], Item::Stmt(Stmt::Expr { .. })));
}

#[test]
fn macro_expanded_nodes_span_the_call_site() {
    let src = "\
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}
x := 0
unless x == 0 {
    println(\"non-zero\")
}
";
    let (out, diags, _) = lower(src);
    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    let call_start = src.find("unless x == 0").expect("call site") as u32;
    let call_end = src.rfind('}').expect("closing brace") as u32 + 1;
    let Item::Stmt(Stmt::Expr { expr, .. }) = &out.unit.items[2] else {
        panic!("expected expanded statement, got {:?}", out.unit.items[2]);
    };
    let ExprKind::If {
        span,
        cond,
        then_branch,
        ..
    } = expr_kind(&out.unit, *expr)
    else {
        panic!("expected if, got {:?}", expr_kind(&out.unit, *expr));
    };
    assert_eq!((span.start, span.end), (call_start, call_end));
    assert!(span.expansion.is_some());

    let ExprKind::Unary {
        operand,
        span: unary_span,
        ..
    } = expr_kind(&out.unit, *cond)
    else {
        panic!("expected unary, got {:?}", expr_kind(&out.unit, *cond));
    };
    assert_eq!((unary_span.start, unary_span.end), (call_start, call_end));

    let arg_start = src.find("x == 0").expect("argument") as u32;
    let ExprKind::Binary {
        span: binary_span, ..
    } = expr_kind(&out.unit, *operand)
    else {
        panic!("expected binary, got {:?}", expr_kind(&out.unit, *operand));
    };
    assert_eq!(
        (binary_span.start, binary_span.end),
        (arg_start, arg_start + 6)
    );

    let ExprKind::Block {
        span: block_span, ..
    } = expr_kind(&out.unit, *then_branch)
    else {
        panic!(
            "expected block, got {:?}",
            expr_kind(&out.unit, *then_branch)
        );
    };
    assert!(block_span.start >= call_start && block_span.end <= call_end);
    assert!(block_span.expansion.is_none());
}
