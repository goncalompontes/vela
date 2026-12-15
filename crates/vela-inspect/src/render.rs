//! Shared inline rendering for symbols, literals, patterns, and types.

use vela_ast::{AssignOp, BinOp, Literal, PatId, PatKind, Path, TypeExprId, TypeExprKind, UnOp};
use vela_base::Symbol;

use crate::pipeline::Analysis;

const MAX_DEPTH: usize = 64;

pub(crate) fn sym(analysis: &Analysis, symbol: Symbol) -> &str {
    analysis.interner.resolve(symbol)
}

pub(crate) fn path(analysis: &Analysis, path: &Path) -> String {
    path.segments
        .iter()
        .map(|&symbol| sym(analysis, symbol))
        .collect::<Vec<_>>()
        .join("::")
}

pub(crate) fn literal(analysis: &Analysis, value: Literal) -> String {
    match value {
        Literal::Int(number) => number.to_string(),
        Literal::Float(symbol) => sym(analysis, symbol).to_owned(),
        Literal::String(symbol) => format!("{:?}", sym(analysis, symbol)),
        Literal::Char(ch) => format!("{ch:?}"),
        Literal::Bool(flag) => flag.to_string(),
    }
}

pub(crate) fn pat(analysis: &Analysis, id: PatId, depth: usize) -> String {
    if depth >= MAX_DEPTH {
        return "…".to_owned();
    }
    match &analysis.enforest.unit.pat(id).kind {
        PatKind::Error { .. } => "<error>".to_owned(),
        PatKind::Wildcard { .. } => "_".to_owned(),
        PatKind::Binding { name, mutable, .. } if *mutable => {
            format!("mut {}", sym(analysis, *name))
        }
        PatKind::Binding { name, .. } => sym(analysis, *name).to_owned(),
        PatKind::Literal { value, .. } => literal(analysis, *value),
        PatKind::Tuple { elems, .. } => {
            let parts = elems
                .iter()
                .map(|&elem| pat(analysis, elem, depth + 1))
                .collect::<Vec<_>>();
            format!("({})", parts.join(", "))
        }
        PatKind::Record { fields, rest, .. } => record_pat(analysis, fields, *rest, depth),
        PatKind::Variant { path, payload, .. } => variant_pat(analysis, path, payload, depth),
        PatKind::Rest { name, .. } => format!("..{}", sym(analysis, *name)),
    }
}

fn record_pat(
    analysis: &Analysis,
    fields: &[vela_ast::RecordPatField<PatId>],
    rest: Option<Symbol>,
    depth: usize,
) -> String {
    let mut parts = fields
        .iter()
        .map(|field| {
            format!(
                "{}: {}",
                sym(analysis, field.name),
                pat(analysis, field.pat, depth + 1)
            )
        })
        .collect::<Vec<_>>();
    if let Some(rest) = rest {
        parts.push(format!("..{}", sym(analysis, rest)));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn variant_pat(
    analysis: &Analysis,
    variant_path: &Path,
    payload: &[PatId],
    depth: usize,
) -> String {
    let name = path(analysis, variant_path);
    if payload.is_empty() {
        return name;
    }
    let args = payload
        .iter()
        .map(|&arg| pat(analysis, arg, depth + 1))
        .collect::<Vec<_>>();
    format!("{name}({})", args.join(", "))
}

pub(crate) fn ty(analysis: &Analysis, id: TypeExprId, depth: usize) -> String {
    if depth >= MAX_DEPTH {
        return "…".to_owned();
    }
    match &analysis.enforest.unit.ty(id).kind {
        TypeExprKind::Error { .. } => "<error>".to_owned(),
        TypeExprKind::Unit { .. } => "()".to_owned(),
        TypeExprKind::Named { path, args, .. } => named_ty(analysis, path, args, depth),
        TypeExprKind::Tuple { elems, .. } => {
            let parts = elems
                .iter()
                .map(|&elem| ty(analysis, elem, depth + 1))
                .collect::<Vec<_>>();
            format!("({})", parts.join(", "))
        }
        TypeExprKind::Array { elem, .. } => format!("[{}]", ty(analysis, *elem, depth + 1)),
        TypeExprKind::Fn { params, ret, .. } => {
            let params = params
                .iter()
                .map(|&param| ty(analysis, param, depth + 1))
                .collect::<Vec<_>>();
            match ret {
                Some(ret) => format!(
                    "fn({}) -> {}",
                    params.join(", "),
                    ty(analysis, *ret, depth + 1)
                ),
                None => format!("fn({})", params.join(", ")),
            }
        }
        TypeExprKind::Ref {
            kind,
            origin,
            inner,
            ..
        } => {
            let keyword = kind.keyword();
            let origin =
                origin.map_or_else(String::new, |origin| format!("({})", sym(analysis, origin)));
            format!("{keyword}{origin} {}", ty(analysis, *inner, depth + 1))
        }
        TypeExprKind::Record { fields, rest, .. } => {
            let mut parts = fields
                .iter()
                .map(|field| {
                    format!(
                        "{}: {}",
                        sym(analysis, field.name),
                        ty(analysis, field.ty, depth + 1)
                    )
                })
                .collect::<Vec<_>>();
            if let Some(rest) = rest {
                parts.push(format!("..{}", sym(analysis, *rest)));
            }
            format!("{{ {} }}", parts.join(", "))
        }
        TypeExprKind::Variant { variants, rest, .. } => {
            let mut parts = variants
                .iter()
                .map(|variant| variant_ty(analysis, variant, depth))
                .collect::<Vec<_>>();
            if let Some(rest) = rest {
                parts.push(format!("..{}", sym(analysis, *rest)));
            }
            format!("[ {} ]", parts.join(" | "))
        }
    }
}

fn named_ty(analysis: &Analysis, path_node: &Path, args: &[TypeExprId], depth: usize) -> String {
    let name = path(analysis, path_node);
    if args.is_empty() {
        return name;
    }
    let args = args
        .iter()
        .map(|&arg| ty(analysis, arg, depth + 1))
        .collect::<Vec<_>>();
    format!("{name}<{}>", args.join(", "))
}

fn variant_ty(
    analysis: &Analysis,
    variant: &vela_ast::VariantField<TypeExprId>,
    depth: usize,
) -> String {
    let name = sym(analysis, variant.name);
    if variant.payload.is_empty() {
        return name.to_owned();
    }
    let payload = variant
        .payload
        .iter()
        .map(|&arg| ty(analysis, arg, depth + 1))
        .collect::<Vec<_>>();
    format!("{name}({})", payload.join(", "))
}

pub(crate) fn bin_op(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Pipe => "|>",
    }
}

pub(crate) fn un_op(op: UnOp) -> &'static str {
    match op {
        UnOp::Neg => "-",
        UnOp::Not => "!",
        UnOp::Deref => "*",
    }
}

pub(crate) fn assign_op(op: AssignOp) -> &'static str {
    match op {
        AssignOp::Assign => "=",
        AssignOp::AddAssign => "+=",
        AssignOp::SubAssign => "-=",
        AssignOp::MulAssign => "*=",
        AssignOp::DivAssign => "/=",
        AssignOp::RemAssign => "%=",
    }
}
