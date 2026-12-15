//! Field and method completion from checked types.

use vela_types::types::{RefMode, TypeId, TypeKind};
use vela_types::{CheckedProgram, DataKindInfo};

use super::typed::{display_type, typed_root};
use super::{CompletionCandidate, CompletionKind};
use crate::pipeline::Analysis;

pub fn member_completions(analysis: &Analysis, offset: u32) -> Option<Vec<CompletionCandidate>> {
    let (checked, unit) = typed_root(analysis)?;
    let dot = member_dot(&analysis.source, offset)?;
    let receiver = receiver_expr(analysis, dot)?;
    let ty = checked.expr_types.get(&(unit, receiver))?;
    let base = deref_type(checked, *ty);
    let prefix = identifier_prefix(&analysis.source, offset);
    let mut candidates = Vec::new();
    add_fields(checked, base, &mut candidates);
    add_methods(checked, base, &mut candidates);
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|candidate| {
        candidate.label.starts_with(&prefix) && seen.insert(candidate.label.clone())
    });
    candidates.sort_by(|left, right| left.label.cmp(&right.label));
    Some(candidates)
}

fn member_dot(source: &str, offset: u32) -> Option<u32> {
    let mut end = (offset as usize).min(source.len());
    while end > 0 {
        let ch = source[..end].chars().next_back()?;
        if ch.is_alphanumeric() || ch == '_' {
            end -= ch.len_utf8();
        } else {
            break;
        }
    }
    let before = source[..end].trim_end();
    let dot = before.len();
    before.ends_with('.').then_some(dot as u32 - 1)
}

fn receiver_expr(analysis: &Analysis, dot: u32) -> Option<vela_ast::ExprId> {
    analysis
        .enforest
        .unit
        .exprs
        .iter()
        .filter(|(_, expr)| {
            let span = expr.span();
            span.end <= dot
                && analysis.source[span.end as usize..dot as usize]
                    .trim()
                    .is_empty()
        })
        .max_by_key(|(_, expr)| expr.span().end)
        .map(|(id, _)| id)
}

fn identifier_prefix(source: &str, offset: u32) -> String {
    let mut start = (offset as usize).min(source.len());
    while start > 0 && !source.is_char_boundary(start) {
        start -= 1;
    }
    while start > 0 {
        let Some(ch) = source[..start].chars().next_back() else {
            break;
        };
        if ch.is_alphanumeric() || ch == '_' {
            start -= ch.len_utf8();
        } else {
            break;
        }
    }
    source[start..(offset as usize).min(source.len())].to_owned()
}

fn deref_type(checked: &CheckedProgram, mut ty: TypeId) -> TypeId {
    loop {
        let resolved = checked.types.resolve_var(ty);
        match checked.types.kind(resolved).clone() {
            TypeKind::Ref {
                kind: RefMode::Shared | RefMode::Mutable | RefMode::Own | RefMode::Out,
                inner,
            } => ty = inner,
            _ => return resolved,
        }
    }
}

fn add_fields(checked: &CheckedProgram, base: TypeId, candidates: &mut Vec<CompletionCandidate>) {
    match checked.types.kind(base).clone() {
        TypeKind::Named { def, .. } => {
            let Some(info) = checked.data_infos.get(&def) else {
                return;
            };
            if let DataKindInfo::Record(fields) = &info.kind {
                for (name, ty) in fields {
                    candidates.push(CompletionCandidate {
                        label: checked.program.interner.resolve(*name).to_owned(),
                        kind: CompletionKind::Field,
                        detail: Some(format!("field: {}", display_type(checked, *ty))),
                    });
                }
            }
        }
        TypeKind::Record(row) => {
            if let Ok(row) = checked.types.normalize_row(&row) {
                for (name, ty) in row.fields {
                    candidates.push(CompletionCandidate {
                        label: checked.program.interner.resolve(name).to_owned(),
                        kind: CompletionKind::Field,
                        detail: Some(format!("field: {}", display_type(checked, ty))),
                    });
                }
            }
        }
        _ => {}
    }
}

fn add_methods(checked: &CheckedProgram, base: TypeId, candidates: &mut Vec<CompletionCandidate>) {
    let receiver_def = match checked.types.kind(base).clone() {
        TypeKind::Named { def, .. } | TypeKind::Enum { def, .. } => Some(def),
        _ => None,
    };
    for info in &checked.impls {
        let method_def = match checked
            .types
            .kind(checked.types.resolve_var(info.self_ty))
            .clone()
        {
            TypeKind::Named { def, .. } | TypeKind::Enum { def, .. } => Some(def),
            _ => None,
        };
        if receiver_def.is_none() || receiver_def != method_def {
            continue;
        }
        for (decl, sig) in &info.methods {
            let params = sig
                .params
                .iter()
                .map(|&param| display_type(checked, param))
                .collect::<Vec<_>>()
                .join(", ");
            candidates.push(CompletionCandidate {
                label: checked.program.interner.resolve(decl.name).to_owned(),
                kind: CompletionKind::Method,
                detail: Some(format!(
                    "fn {}({params}) -> {}",
                    checked.program.interner.resolve(decl.name),
                    display_type(checked, sig.ret)
                )),
            });
        }
    }
}
