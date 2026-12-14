mod enforest;
mod macros;
mod syntax;

use vela_ast::{ExprId, ExprKind, Item, Literal, PatKind, SourceUnit, Stmt, Untyped};
use vela_base::{DiagSink, FileId, Interner, Symbol};
use vela_lexer::Lexer;
use vela_shrubbery::parse as parse_shrubbery;

use crate::enforest::{EnforestOutput, enforest};

fn lower(src: &str) -> (EnforestOutput, DiagSink, Interner<Symbol>) {
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let lexer = Lexer::new(FileId(0), src, &interner);
    let tree = parse_shrubbery(lexer, &mut diags);
    let output = enforest(tree, &interner, &mut diags);
    (output, diags, interner)
}

fn expr_kind(unit: &SourceUnit<Untyped>, id: ExprId) -> &ExprKind<ExprId> {
    &unit.exprs[id].kind
}

fn top_bind_value(
    unit: &SourceUnit<Untyped>,
    name: &str,
    interner: &Interner<vela_base::Symbol>,
) -> Option<ExprId> {
    unit.items.iter().find_map(|item| {
        if let Item::Stmt(Stmt::Bind { pat, value, .. }) = item
            && let PatKind::Binding { name: sym, .. } = &unit.pats[*pat].kind
            && interner.resolve(*sym) == name
        {
            Some(*value)
        } else {
            None
        }
    })
}

fn literal_value(unit: &SourceUnit<Untyped>, id: ExprId) -> Option<Literal> {
    match expr_kind(unit, id) {
        ExprKind::Literal { value, .. } => Some(*value),
        _ => None,
    }
}
