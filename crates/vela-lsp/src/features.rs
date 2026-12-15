//! Mapping for advanced LSP features.

use std::collections::HashMap;

use tower_lsp::lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    Diagnostic, DiagnosticSeverity, DocumentFormattingParams, Location, ParameterInformation,
    ParameterLabel, Position, PrepareRenameResponse, Range, ReferenceParams, RenameParams,
    SignatureHelp, SignatureHelpParams, SignatureInformation, TextEdit, Url, WorkspaceEdit,
};
use vela_base::{Severity, Span};
use vela_inspect::{Analysis, SourceLayout, semantic};

use crate::analysis::to_range;

pub(crate) fn signature_help(
    analysis: &Analysis,
    params: &SignatureHelpParams,
) -> Option<SignatureHelp> {
    let layout = SourceLayout::new(&analysis.source);
    let position = params.text_document_position_params.position;
    let offset = layout.offset_utf16(position.line, position.character);
    let info = semantic::signature_at_offset(analysis, offset)?;
    let parameters = info
        .parameters
        .iter()
        .map(|param| ParameterInformation {
            label: ParameterLabel::Simple(param.clone()),
            documentation: None,
        })
        .collect::<Vec<_>>();
    Some(SignatureHelp {
        signatures: vec![SignatureInformation {
            label: info.label,
            documentation: None,
            parameters: Some(parameters),
            active_parameter: Some(info.active_parameter),
        }],
        active_signature: Some(0),
        active_parameter: Some(info.active_parameter),
    })
}

pub(crate) fn definition_location(
    analysis: &Analysis,
    params: &tower_lsp::lsp_types::GotoDefinitionParams,
    root_uri: &Url,
) -> Option<Location> {
    let position = params.text_document_position_params.position;
    let layout = SourceLayout::new(&analysis.source);
    let offset = layout.offset_utf16(position.line, position.character);
    let location = semantic::definition_location(analysis, offset)?;
    let uri = uri_for(root_uri, location.path.as_deref());
    Some(Location {
        uri,
        range: range_for(analysis, location.path.as_deref(), location.span),
    })
}

pub(crate) fn references(
    analysis: &Analysis,
    params: &ReferenceParams,
    root_uri: &Url,
) -> Option<Vec<Location>> {
    let position = params.text_document_position.position;
    let layout = SourceLayout::new(&analysis.source);
    let offset = layout.offset_utf16(position.line, position.character);
    let definition = semantic::definition_location(analysis, offset);
    let mut locations = semantic::references(analysis, offset)
        .into_iter()
        .filter(|reference| {
            params.context.include_declaration
                || definition.as_ref().is_none_or(|definition| {
                    definition.path != reference.path || definition.span != reference.span
                })
        })
        .map(|reference| Location {
            uri: uri_for(root_uri, reference.path.as_deref()),
            range: range_for(analysis, reference.path.as_deref(), reference.span),
        })
        .collect::<Vec<_>>();
    locations.sort_by(|left, right| {
        left.uri
            .as_str()
            .cmp(right.uri.as_str())
            .then(left.range.start.line.cmp(&right.range.start.line))
            .then(left.range.start.character.cmp(&right.range.start.character))
    });
    locations.dedup();
    Some(locations)
}

pub(crate) fn prepare_rename(
    analysis: &Analysis,
    position: Position,
) -> Option<PrepareRenameResponse> {
    let layout = SourceLayout::new(&analysis.source);
    let offset = layout.offset_utf16(position.line, position.character);
    let (span, placeholder) = semantic::prepare_rename(analysis, offset)?;
    Some(PrepareRenameResponse::RangeWithPlaceholder {
        range: to_range(&layout, span),
        placeholder,
    })
}

pub(crate) fn rename(
    analysis: &Analysis,
    params: &RenameParams,
    root_uri: &Url,
) -> Option<WorkspaceEdit> {
    if !valid_identifier(&params.new_name) {
        return None;
    }
    let layout = SourceLayout::new(&analysis.source);
    let position = params.text_document_position.position;
    let offset = layout.offset_utf16(position.line, position.character);
    let refs = semantic::references(analysis, offset);
    if refs.is_empty() {
        return None;
    }
    let mut changes: HashMap<Url, Vec<TextEdit>> = HashMap::new();
    for reference in refs {
        let uri = uri_for(root_uri, reference.path.as_deref());
        let range = range_for(analysis, reference.path.as_deref(), reference.span);
        changes.entry(uri).or_default().push(TextEdit {
            range,
            new_text: params.new_name.clone(),
        });
    }
    Some(WorkspaceEdit {
        changes: Some(changes),
        document_changes: None,
        change_annotations: None,
    })
}

pub(crate) fn formatting(
    analysis: &Analysis,
    params: &DocumentFormattingParams,
) -> Option<Vec<TextEdit>> {
    let formatted = semantic::format_source(&analysis.source)?;
    let layout = SourceLayout::new(&analysis.source);
    let (end_line, end_character) = layout.line_utf16(analysis.source.len() as u32);
    let _ = params;
    Some(vec![TextEdit {
        range: Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: end_line,
                character: end_character,
            },
        },
        new_text: formatted,
    }])
}

pub(crate) fn code_actions(
    analysis: &Analysis,
    uri: &Url,
    params: &CodeActionParams,
) -> CodeActionResponse {
    let layout = SourceLayout::new(&analysis.source);
    let mut actions = Vec::new();
    if let Some(formatted) = semantic::format_source(&analysis.source) {
        let (end_line, end_character) = layout.line_utf16(analysis.source.len() as u32);
        let edit = TextEdit {
            range: Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end: Position {
                    line: end_line,
                    character: end_character,
                },
            },
            new_text: formatted,
        };
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Format document".to_owned(),
            kind: Some(CodeActionKind::SOURCE),
            edit: Some(single_edit(uri, edit)),
            ..CodeAction::default()
        }));
    }
    for diagnostic in &analysis.diagnostics {
        if !diagnostic.message.contains("non-exhaustive match") {
            continue;
        }
        let range = to_range(&layout, diagnostic.primary);
        if !ranges_overlap(range, params.range) {
            continue;
        }
        let Some(replacement) = semantic::non_exhaustive_match_fix(analysis, diagnostic.primary)
        else {
            continue;
        };
        let edit = TextEdit {
            range: to_range(&layout, replacement.span),
            new_text: replacement.text,
        };
        let diagnostic = Diagnostic {
            range,
            severity: Some(severity(diagnostic.severity)),
            source: Some("vela".to_owned()),
            message: diagnostic.message.clone(),
            ..Diagnostic::default()
        };
        let action = CodeAction {
            title: replacement.title,
            kind: Some(CodeActionKind::QUICKFIX),
            diagnostics: Some(vec![diagnostic]),
            edit: Some(single_edit(uri, edit)),
            is_preferred: Some(true),
            ..CodeAction::default()
        };
        actions.push(CodeActionOrCommand::CodeAction(action));
    }
    actions
}

fn single_edit(uri: &Url, edit: TextEdit) -> WorkspaceEdit {
    let mut changes = HashMap::new();
    changes.insert(uri.clone(), vec![edit]);
    WorkspaceEdit {
        changes: Some(changes),
        document_changes: None,
        change_annotations: None,
    }
}

fn ranges_overlap(left: Range, right: Range) -> bool {
    (left.start.line, left.start.character) <= (right.end.line, right.end.character)
        && (right.start.line, right.start.character) <= (left.end.line, left.end.character)
}

fn severity(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
        Severity::Note => DiagnosticSeverity::INFORMATION,
    }
}

fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch.is_alphabetic() || ch == '_')
        && chars.all(|ch| ch.is_alphanumeric() || ch == '_')
}

pub(crate) fn uri_for(root: &Url, path: Option<&str>) -> Url {
    let Some(path) = path else {
        return root.clone();
    };
    let Ok(root_path) = root.to_file_path() else {
        return root.clone();
    };
    let Some(parent) = root_path.parent() else {
        return root.clone();
    };
    Url::from_file_path(parent.join(path)).unwrap_or_else(|_| root.clone())
}

pub(crate) fn range_for(analysis: &Analysis, path: Option<&str>, span: Span) -> Range {
    let source = path
        .and_then(|path| analysis.files.get(path))
        .map_or(analysis.source.as_str(), String::as_str);
    let layout = SourceLayout::new(source);
    to_range(&layout, span)
}
