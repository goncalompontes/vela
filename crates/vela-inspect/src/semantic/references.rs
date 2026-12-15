//! Cross-file definitions and same-project references.

use std::collections::BTreeSet;

use vela_ast::{ExprKind, PatKind, Path, TypeExprKind};
use vela_base::{Span, Symbol};
use vela_lexer::TokenKind;
use vela_types::{CheckedProgram, DefId, DefKind, TypePath, ValuePath};

use super::nav;
use super::typed::typed_root;
use crate::pipeline::Analysis;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub path: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct DefinitionLocation {
    pub path: Option<String>,
    pub span: Span,
}

pub fn definition_location(analysis: &Analysis, offset: u32) -> Option<DefinitionLocation> {
    if let Some(span) = nav::definition(analysis, offset) {
        return Some(DefinitionLocation { path: None, span });
    }
    let (checked, _) = typed_root(analysis)?;
    let token = nav::token_at(analysis, offset)?;
    let TokenKind::Ident(symbol) = token.kind else {
        return None;
    };
    let path = path_at_offset(analysis, offset, symbol)?;
    resolve_definition(checked, &path)
}

pub fn references(analysis: &Analysis, offset: u32) -> Vec<Reference> {
    let Some(token) = nav::token_at(analysis, offset) else {
        return Vec::new();
    };
    let TokenKind::Ident(symbol) = token.kind else {
        return Vec::new();
    };
    if let Some(binding) =
        nav::binder_at(analysis, token.span).or_else(|| nav::resolved_binding(analysis, token.span))
    {
        return binding_references(analysis, binding);
    }
    let Some((checked, _)) = typed_root(analysis) else {
        return Vec::new();
    };
    let mut refs = BTreeSet::new();
    collect_def_references(checked, symbol, &mut refs);
    for unit in &checked.program.units {
        collect_unit_references(checked, unit, symbol, &mut refs);
    }
    refs.into_iter().collect()
}

fn binding_references(analysis: &Analysis, binding: &vela_macro::BindingInfo) -> Vec<Reference> {
    let mut refs = BTreeSet::new();
    refs.insert(Reference {
        path: None,
        span: binding.span,
    });
    for (id, expr) in analysis.enforest.unit.exprs.iter() {
        if let ExprKind::Ident { span, .. } = &expr.kind
            && analysis
                .enforest
                .resolutions
                .get(&id)
                .copied()
                .flatten()
                .is_some_and(|found| found == binding.id)
        {
            refs.insert(Reference {
                path: None,
                span: *span,
            });
        }
    }
    refs.into_iter().collect()
}

fn collect_def_references(
    checked: &CheckedProgram,
    symbol: Symbol,
    refs: &mut BTreeSet<Reference>,
) {
    let kinds = [
        DefKind::Function,
        DefKind::Data,
        DefKind::Alias,
        DefKind::Trait,
        DefKind::Field,
        DefKind::Variant,
    ];
    for def in &checked.program.defs {
        if def.name == symbol
            && kinds.contains(&def.kind)
            && let Some(location) = def_location(checked, def.id)
        {
            refs.insert(Reference {
                path: location.path,
                span: location.span,
            });
        }
    }
}

fn collect_unit_references(
    checked: &CheckedProgram,
    unit: &vela_types::program::Unit,
    symbol: Symbol,
    refs: &mut BTreeSet<Reference>,
) {
    let path = unit.path.clone();
    let mut add = |span: Span| {
        refs.insert(Reference {
            path: path.clone(),
            span,
        });
    };
    for (_, expr) in unit.unit.exprs.iter() {
        match &expr.kind {
            ExprKind::Ident { name, span } if *name == symbol => add(*span),
            ExprKind::Path {
                path: expr_path, ..
            } if expr_path.last() == Some(symbol) => {
                if let Some(span) =
                    last_segment_span(&unit.source, expr_path, &checked.program.interner)
                {
                    add(span);
                }
            }
            ExprKind::Field { field, span, .. } if *field == symbol => {
                if let Some(found) =
                    find_in_span(&unit.source, *span, symbol, &checked.program.interner)
                {
                    add(found);
                }
            }
            _ => {}
        }
    }
    for (_, ty) in unit.unit.types.iter() {
        if let TypeExprKind::Named { path: ty_path, .. } = &ty.kind
            && ty_path.last() == Some(symbol)
            && let Some(span) = last_segment_span(&unit.source, ty_path, &checked.program.interner)
        {
            add(span);
        }
    }
    for (_, pat) in unit.unit.pats.iter() {
        if let PatKind::Variant { path: pat_path, .. } = &pat.kind
            && pat_path.last() == Some(symbol)
            && let Some(span) = last_segment_span(&unit.source, pat_path, &checked.program.interner)
        {
            add(span);
        }
    }
}

pub fn prepare_rename(analysis: &Analysis, offset: u32) -> Option<(Span, String)> {
    let token = nav::token_at(analysis, offset)?;
    let TokenKind::Ident(symbol) = token.kind else {
        return None;
    };
    Some((token.span, analysis.interner.resolve(symbol).to_owned()))
}

fn path_at_offset(analysis: &Analysis, offset: u32, symbol: Symbol) -> Option<Path> {
    if let Some((_, expr)) = analysis
        .enforest
        .unit
        .exprs
        .iter()
        .filter(|(_, expr)| expr.span().start <= offset && offset <= expr.span().end)
        .min_by_key(|(_, expr)| expr.span().end - expr.span().start)
    {
        match &expr.kind {
            ExprKind::Path { path, .. } => return Some(path.clone()),
            ExprKind::Ident { name, span } => return Some(Path::single(*name, *span)),
            _ => {}
        }
    }
    for (_, ty) in analysis.enforest.unit.types.iter() {
        if let TypeExprKind::Named { path, .. } = &ty.kind
            && path.span.start <= offset
            && offset <= path.span.end
        {
            return Some(path.clone());
        }
    }
    for (_, pat) in analysis.enforest.unit.pats.iter() {
        if let PatKind::Variant { path, .. } = &pat.kind
            && path.span.start <= offset
            && offset <= path.span.end
        {
            return Some(path.clone());
        }
    }
    Some(Path::single(symbol, nav::token_at(analysis, offset)?.span))
}

fn resolve_definition(checked: &CheckedProgram, path: &Path) -> Option<DefinitionLocation> {
    let root = checked.program.root;
    if let Ok(ValuePath::Def(def)) = checked.program.resolve_value_path(root, path) {
        return def_location(checked, def);
    }
    if let Ok(ValuePath::Variant {
        enum_def,
        variant_index,
    }) = checked.program.resolve_value_path(root, path)
    {
        return variant_location(checked, enum_def, variant_index);
    }
    if let Ok(TypePath::Def(def)) = checked.program.resolve_type_path(root, path) {
        return def_location(checked, def);
    }
    if let Ok(TypePath::Variant {
        enum_def,
        variant_index,
    }) = checked.program.resolve_type_path(root, path)
    {
        return variant_location(checked, enum_def, variant_index);
    }
    None
}

fn def_location(checked: &CheckedProgram, def_id: DefId) -> Option<DefinitionLocation> {
    let def = checked.program.def(def_id);
    let unit_index = checked.program.module(def.module).unit;
    let unit = &checked.program.units[unit_index];
    let span = find_in_span(&unit.source, def.span, def.name, &checked.program.interner)?;
    Some(DefinitionLocation {
        path: unit.path.clone(),
        span,
    })
}

fn variant_location(
    checked: &CheckedProgram,
    enum_def: DefId,
    variant_index: usize,
) -> Option<DefinitionLocation> {
    let variant = checked
        .program
        .def(enum_def)
        .members
        .iter()
        .filter(|&&def| checked.program.def(def).kind == DefKind::Variant)
        .nth(variant_index)
        .copied()?;
    def_location(checked, variant)
}

fn last_segment_span(
    source: &str,
    path: &Path,
    interner: &vela_base::Interner<Symbol>,
) -> Option<Span> {
    let symbol = path.last()?;
    find_in_span(source, path.span, symbol, interner)
}

fn find_in_span(
    source: &str,
    span: Span,
    symbol: Symbol,
    interner: &vela_base::Interner<Symbol>,
) -> Option<Span> {
    let needle = interner.resolve(symbol);
    let text = source.get(span.start as usize..span.end as usize)?;
    let offset = text.rfind(needle)?;
    Some(Span::new(
        span.file,
        span.start + offset as u32,
        span.start + offset as u32 + needle.len() as u32,
    ))
}
