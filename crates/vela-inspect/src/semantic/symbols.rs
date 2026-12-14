//! Document-symbol conversion from declaration entries.

use super::SymbolInfo;
use super::decls;
use crate::pipeline::Analysis;

pub(super) fn document_symbols(analysis: &Analysis) -> Vec<SymbolInfo> {
    decls::collect(analysis)
        .into_iter()
        .map(|entry| SymbolInfo {
            name: entry.name,
            detail: entry.detail,
            kind: entry.kind,
            span: entry.span,
            selection_span: entry.selection_span,
            children: entry
                .members
                .into_iter()
                .map(|member| SymbolInfo {
                    name: member.name,
                    detail: member.detail,
                    kind: member.kind,
                    span: member.span,
                    selection_span: member.selection_span,
                    children: Vec::new(),
                })
                .collect(),
        })
        .collect()
}
