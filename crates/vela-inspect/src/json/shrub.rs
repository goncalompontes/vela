use serde_json::Value;
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::node;
use crate::layout::SourceLayout;
use crate::pipeline::Analysis;
use crate::tokens::{token_kind_name, token_text};

const MAX_DEPTH: u32 = 128;

pub fn shrub_tree(analysis: &Analysis, layout: &SourceLayout) -> Value {
    let children = analysis
        .shrub
        .top_groups
        .iter()
        .enumerate()
        .map(|(index, group)| group_node(analysis, layout, index, group, 0))
        .collect::<Vec<_>>();
    let label = format!("{} top-level groups", children.len());
    node("Shrubbery", label, None, children, layout)
}

fn group_node(
    analysis: &Analysis,
    layout: &SourceLayout,
    index: usize,
    group: &Group<ShrubId>,
    depth: u32,
) -> Value {
    let children = group
        .items
        .iter()
        .map(|&id| shrub_node(analysis, layout, id, depth + 1))
        .collect();
    node(
        "Group",
        format!("group {index}"),
        Some(group.span),
        children,
        layout,
    )
}

fn shrub_node(analysis: &Analysis, layout: &SourceLayout, id: ShrubId, depth: u32) -> Value {
    let shrub = &analysis.shrub.arena[id];
    let span = match shrub {
        ShrubF::Atom(token) => token.span,
        ShrubF::Delimited { span, .. } | ShrubF::Error(span) => *span,
    };
    if depth >= MAX_DEPTH {
        return node("…", "nested group limit", Some(span), Vec::new(), layout);
    }
    match shrub {
        ShrubF::Atom(token) => {
            let text = token_text(token, &analysis.source);
            let label = format!("{} {:?}", token_kind_name(token.kind), text);
            node("Atom", label, Some(token.span), Vec::new(), layout)
        }
        ShrubF::Error(span) => node("Error", "parse error", Some(*span), Vec::new(), layout),
        ShrubF::Delimited {
            delim,
            groups,
            span,
        } => {
            let kind = delimiter_name(*delim);
            let children = groups
                .iter()
                .enumerate()
                .map(|(index, group)| group_node(analysis, layout, index, group, depth + 1))
                .collect::<Vec<_>>();
            let label = format!("{} groups", children.len());
            node(kind, label, Some(*span), children, layout)
        }
    }
}

fn delimiter_name(delim: Delimiter) -> &'static str {
    match delim {
        Delimiter::Paren => "Paren",
        Delimiter::Bracket => "Bracket",
        Delimiter::Brace => "Brace",
        Delimiter::RecordBrace => "RecordBrace",
    }
}
