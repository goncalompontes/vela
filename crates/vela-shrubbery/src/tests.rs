use super::*;
use vela_base::{Interner, cata};
use vela_lexer::Lexer;

#[test]
fn parse_unified_vela_and_fold_with_cata() {
    let src = "\
Point :: data { x: f64, y: f64 }
add :: fn(a: i32, b: i32) -> i32 {
    return a + b
}
p := Point.{ x: 1.0, y: 2.0 }
";
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let lexer = Lexer::new(FileId(0), src, &interner);
    let tree = parse(lexer, &mut diags);

    assert!(
        !diags.has_errors(),
        "unexpected diags: {:?}",
        diags.into_vec()
    );
    assert_eq!(tree.top_groups.len(), 3);

    let total_atoms: usize = tree
        .top_groups
        .iter()
        .flat_map(|g| g.items.iter())
        .map(|&id| {
            cata(&tree.arena, id, &mut |layer| match layer {
                ShrubF::Atom(_) => 1,
                ShrubF::Delimited { groups, .. } => {
                    groups.iter().flat_map(|cg| cg.items.iter()).sum()
                }
                ShrubF::Error(_) => 0,
            })
        })
        .sum();
    assert!(total_atoms > 20);
}

#[test]
fn recovers_from_unclosed_delimiter() {
    let src = "x := (1 + 2";
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let lexer = Lexer::new(FileId(0), src, &interner);
    let _tree = parse(lexer, &mut diags);

    assert!(diags.has_errors());
    assert!(
        diags
            .iter()
            .all(|diag| diag.message.starts_with("syntax error:")),
        "messages: {:?}",
        diags.into_vec()
    );
    assert!(
        !diags.iter().any(|diag| diag.message.contains("Simple {")),
        "raw debug formatting should not leak into diagnostics"
    );
}
