//! Typed facts for LSP hover and inlay hints.

use vela_ast::PatKind;
use vela_base::{Idx, Span, Symbol};
use vela_types::CheckedProgram;
use vela_types::types::{Row, RowTail, TypeId, TypeKind};

use crate::pipeline::Analysis;

#[derive(Debug, Clone)]
pub struct TypeHint {
    pub span: Span,
    pub label: String,
}

pub fn hover_type(analysis: &Analysis, offset: u32) -> Option<String> {
    let (checked, unit) = typed_root(analysis)?;
    if let Some(ty) = type_at_offset(checked, analysis, unit, offset) {
        return Some(display_type(checked, ty));
    }
    binding_type_at_offset(checked, analysis, unit, offset).map(|ty| display_type(checked, ty))
}

pub fn type_at_offset(
    checked: &CheckedProgram,
    analysis: &Analysis,
    unit: usize,
    offset: u32,
) -> Option<TypeId> {
    let (id, _) = smallest_expr(analysis, offset)?;
    checked.expr_types.get(&(unit, id)).copied()
}

pub fn binding_type_at_offset(
    checked: &CheckedProgram,
    analysis: &Analysis,
    unit: usize,
    offset: u32,
) -> Option<TypeId> {
    for (id, pat) in analysis.enforest.unit.pats.iter() {
        let (name, span) = match &pat.kind {
            PatKind::Binding { name, span, .. } | PatKind::Rest { name, span } => (*name, *span),
            _ => continue,
        };
        if !contains(span, offset) {
            continue;
        }
        let info = checked.patterns.get(&(unit, id))?;
        return info
            .bindings
            .iter()
            .find(|(symbol, _)| *symbol == name)
            .map(|(_, ty)| *ty);
    }
    None
}

pub fn inlay_hints(analysis: &Analysis) -> Vec<TypeHint> {
    let Some((checked, unit)) = typed_root(analysis) else {
        return Vec::new();
    };
    let mut hints = Vec::new();
    for (id, pat) in analysis.enforest.unit.pats.iter() {
        let (name, span) = match &pat.kind {
            PatKind::Binding { name, span, .. } | PatKind::Rest { name, span } => (*name, *span),
            _ => continue,
        };
        if has_explicit_type(&analysis.source, span) {
            continue;
        }
        let Some(info) = checked.patterns.get(&(unit, id)) else {
            continue;
        };
        let Some((_, ty)) = info.bindings.iter().find(|(symbol, _)| *symbol == name) else {
            continue;
        };
        hints.push(TypeHint {
            span,
            label: format!(": {}", display_type(checked, *ty)),
        });
    }
    hints.sort_by_key(|hint| hint.span.start);
    hints
}

pub fn display_type(checked: &CheckedProgram, ty: TypeId) -> String {
    display_inner(checked, ty, 0)
}

pub(super) fn typed_root(analysis: &Analysis) -> Option<(&CheckedProgram, usize)> {
    let mir = analysis.mir.as_ref()?;
    let checked = &mir.checked;
    let root = checked.program.root;
    let unit = checked.program.module(root).unit;
    Some((checked, unit))
}

fn has_explicit_type(source: &str, span: Span) -> bool {
    let mut rest = &source[(span.end as usize).min(source.len())..];
    rest = rest.trim_start();
    rest.starts_with(':') && !rest.starts_with(":=")
}

pub(super) fn contains(span: Span, offset: u32) -> bool {
    span.start <= offset && offset <= span.end
}

pub(super) fn smallest_expr(analysis: &Analysis, offset: u32) -> Option<(vela_ast::ExprId, Span)> {
    analysis
        .enforest
        .unit
        .exprs
        .iter()
        .filter(|(_, expr)| contains(expr.span(), offset))
        .min_by_key(|(_, expr)| expr.span().end - expr.span().start)
        .map(|(id, expr)| (id, expr.span()))
}

fn display_inner(checked: &CheckedProgram, ty: TypeId, depth: usize) -> String {
    if depth > 24 {
        return "…".to_owned();
    }
    let ty = checked.types.resolve_var(ty);
    match checked.types.kind(ty).clone() {
        TypeKind::Error => "<error>".to_owned(),
        TypeKind::Never => "!".to_owned(),
        TypeKind::Unit => "()".to_owned(),
        TypeKind::Bool => "bool".to_owned(),
        TypeKind::Char => "char".to_owned(),
        TypeKind::Int(int) => int_name(int).to_owned(),
        TypeKind::Float(float) => float_name(float).to_owned(),
        TypeKind::String => "String".to_owned(),
        TypeKind::Str => "str".to_owned(),
        TypeKind::Param(id) => format!("T#{}", id.0),
        TypeKind::Var(index) => format!("?{index}"),
        TypeKind::Fn { params, ret } => {
            let params = params
                .iter()
                .map(|&param| display_inner(checked, param, depth + 1))
                .collect::<Vec<_>>()
                .join(", ");
            format!("fn({params}) -> {}", display_inner(checked, ret, depth + 1))
        }
        TypeKind::Ref { kind, inner } => {
            format!(
                "{} {}",
                kind.keyword(),
                display_inner(checked, inner, depth + 1)
            )
        }
        TypeKind::Tuple(elems) => {
            let elems = elems
                .iter()
                .map(|&elem| display_inner(checked, elem, depth + 1))
                .collect::<Vec<_>>()
                .join(", ");
            format!("({elems})")
        }
        TypeKind::Array(elem) => format!("[{}]", display_inner(checked, elem, depth + 1)),
        TypeKind::Record(row) | TypeKind::Variant(row) => {
            display_row(checked, &row, depth, "record")
        }
        TypeKind::Named { def, args } => display_named(checked, def, &args, depth),
        TypeKind::Enum { def, args, tags } => {
            let name = display_named(checked, def, &args, depth);
            if tags.len() == 1 {
                let tag = tags.iter().next().copied().unwrap_or(Symbol::from_usize(0));
                format!("{name}::{}", checked.program.interner.resolve(tag))
            } else {
                name
            }
        }
    }
}

fn display_named(
    checked: &CheckedProgram,
    def: vela_types::DefId,
    args: &[TypeId],
    depth: usize,
) -> String {
    let name = checked.program.def_name(def).to_owned();
    if args.is_empty() {
        return name;
    }
    let args = args
        .iter()
        .map(|&arg| display_inner(checked, arg, depth + 1))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{name}<{args}>")
}

fn display_row(checked: &CheckedProgram, row: &Row, depth: usize, kind: &str) -> String {
    let Ok(row) = checked.types.normalize_row(row) else {
        return format!("<invalid {kind}>");
    };
    let fields = row
        .fields
        .iter()
        .map(|(label, &ty)| {
            format!(
                "{}: {}",
                checked.program.interner.resolve(*label),
                display_inner(checked, ty, depth + 1)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let tail = match row.tail {
        RowTail::Closed => String::new(),
        RowTail::Var(var) => format!("..r{}", var.0),
        RowTail::Rigid(param) => format!("..T#{}", param.0),
    };
    if kind == "record" {
        if tail.is_empty() {
            format!("{{ {fields} }}")
        } else {
            format!("{{ {fields}, {tail} }}")
        }
    } else if tail.is_empty() {
        format!("[ {fields} ]")
    } else {
        format!("[ {fields} | {tail} ]")
    }
}

fn int_name(ty: vela_types::IntTy) -> &'static str {
    match ty {
        vela_types::IntTy::I8 => "i8",
        vela_types::IntTy::I16 => "i16",
        vela_types::IntTy::I32 => "i32",
        vela_types::IntTy::I64 => "i64",
        vela_types::IntTy::Isize => "isize",
        vela_types::IntTy::U8 => "u8",
        vela_types::IntTy::U16 => "u16",
        vela_types::IntTy::U32 => "u32",
        vela_types::IntTy::U64 => "u64",
        vela_types::IntTy::Usize => "usize",
    }
}

fn float_name(ty: vela_types::FloatTy) -> &'static str {
    match ty {
        vela_types::FloatTy::F32 => "f32",
        vela_types::FloatTy::F64 => "f64",
    }
}
