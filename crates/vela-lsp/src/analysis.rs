//! Mapping between the shared `vela-inspect` analysis and LSP types.

use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, Diagnostic, DiagnosticSeverity, DocumentSymbol, Hover,
    HoverContents, Location, MarkupContent, MarkupKind, Position, Range, SemanticToken,
    SemanticTokenType, SymbolKind, Url,
};
use vela_base::{Severity, Span};
use vela_inspect::{
    Analysis, CompletionKind, HighlightKind, SourceLayout, SymbolCategory, SymbolInfo,
};

pub(crate) const LEGEND_TYPES: &[SemanticTokenType] = &[
    SemanticTokenType::KEYWORD,
    SemanticTokenType::TYPE,
    SemanticTokenType::FUNCTION,
    SemanticTokenType::MACRO,
    SemanticTokenType::VARIABLE,
    SemanticTokenType::PROPERTY,
    SemanticTokenType::ENUM_MEMBER,
    SemanticTokenType::NUMBER,
    SemanticTokenType::STRING,
    SemanticTokenType::OPERATOR,
    SemanticTokenType::COMMENT,
];

pub(crate) fn diagnostics(analysis: &Analysis) -> Vec<Diagnostic> {
    let layout = SourceLayout::new(&analysis.source);
    analysis
        .diagnostics
        .iter()
        .filter(|diag| diag.primary.file == vela_base::FileId(0))
        .map(|diag| Diagnostic {
            range: to_range(&layout, diag.primary),
            severity: Some(match diag.severity {
                Severity::Error => DiagnosticSeverity::ERROR,
                Severity::Warning => DiagnosticSeverity::WARNING,
                Severity::Note => DiagnosticSeverity::INFORMATION,
            }),
            source: Some("vela".into()),
            message: diag.message.clone(),
            ..Diagnostic::default()
        })
        .collect()
}

pub(crate) fn semantic_tokens(analysis: &Analysis) -> Vec<SemanticToken> {
    let layout = SourceLayout::new(&analysis.source);
    let mut encoder = TokenEncoder::new();
    for highlight in analysis.highlights() {
        let token_type = highlight_token_type(highlight.kind);
        let (start_line, start_char) = layout.line_utf16(highlight.start);
        let (end_line, end_char) = layout.line_utf16(highlight.end);
        if start_line == end_line {
            encoder.push(
                start_line,
                start_char,
                end_char.saturating_sub(start_char),
                token_type,
            );
            continue;
        }
        push_multiline(
            &mut encoder,
            analysis,
            highlight.start,
            highlight.end,
            token_type,
        );
    }
    encoder.tokens
}

fn push_multiline(
    encoder: &mut TokenEncoder,
    analysis: &Analysis,
    start: u32,
    end: u32,
    token_type: u32,
) {
    let layout = SourceLayout::new(&analysis.source);
    let (start_line, start_char) = layout.line_utf16(start);
    let source = &analysis.source;
    let mut byte = start as usize;
    let end_byte = (end as usize).min(source.len());
    let mut line = start_line;
    let mut first = true;
    while byte < end_byte {
        let rest = &source[byte..end_byte];
        let segment_len = rest.find('\n').unwrap_or(end_byte - byte);
        let trimmed = rest[..segment_len].trim_end_matches('\r');
        let length = trimmed.encode_utf16().count() as u32;
        let column = if first { start_char } else { 0 };
        encoder.push(line, column, length, token_type);
        byte += segment_len;
        if byte < end_byte && source.as_bytes()[byte] == b'\n' {
            byte += 1;
        }
        line += 1;
        first = false;
    }
}

struct TokenEncoder {
    tokens: Vec<SemanticToken>,
    prev_line: u32,
    prev_start: u32,
}

impl TokenEncoder {
    fn new() -> Self {
        Self {
            tokens: Vec::new(),
            prev_line: 0,
            prev_start: 0,
        }
    }

    fn push(&mut self, line: u32, start: u32, length: u32, token_type: u32) {
        if length == 0 {
            return;
        }
        let delta_line = line.saturating_sub(self.prev_line);
        let delta_start = if delta_line == 0 {
            start.saturating_sub(self.prev_start)
        } else {
            start
        };
        self.tokens.push(SemanticToken {
            delta_line,
            delta_start,
            length,
            token_type,
            token_modifiers_bitset: 0,
        });
        self.prev_line = line;
        self.prev_start = start;
    }
}

pub(crate) fn highlight_token_type(kind: HighlightKind) -> u32 {
    match kind {
        HighlightKind::Keyword => 0,
        HighlightKind::Type => 1,
        HighlightKind::Function => 2,
        HighlightKind::Macro => 3,
        HighlightKind::Variable => 4,
        HighlightKind::Property => 5,
        HighlightKind::EnumMember => 6,
        HighlightKind::Number => 7,
        HighlightKind::String => 8,
        HighlightKind::Operator => 9,
        HighlightKind::Comment => 10,
    }
}

pub(crate) fn hover(analysis: &Analysis, position: Position) -> Option<Hover> {
    let layout = SourceLayout::new(&analysis.source);
    let offset = layout.offset_utf16(position.line, position.character);
    let info = vela_inspect::semantic::hover(analysis, offset)?;
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: info.markdown,
        }),
        range: Some(to_range(&layout, info.span)),
    })
}

pub(crate) fn definition(analysis: &Analysis, position: Position, uri: &Url) -> Option<Location> {
    let layout = SourceLayout::new(&analysis.source);
    let offset = layout.offset_utf16(position.line, position.character);
    let span = vela_inspect::semantic::definition(analysis, offset)?;
    Some(Location {
        uri: uri.clone(),
        range: to_range(&layout, span),
    })
}

pub(crate) fn document_symbols(analysis: &Analysis) -> Vec<DocumentSymbol> {
    let layout = SourceLayout::new(&analysis.source);
    vela_inspect::semantic::symbols(analysis)
        .iter()
        .map(|symbol| symbol_to_lsp(symbol, &layout))
        .collect()
}

#[allow(deprecated)]
fn symbol_to_lsp(info: &SymbolInfo, layout: &SourceLayout) -> DocumentSymbol {
    DocumentSymbol {
        name: info.name.clone(),
        detail: (!info.detail.is_empty()).then(|| info.detail.clone()),
        kind: symbol_kind(info.kind),
        tags: None,
        deprecated: None,
        range: to_range(layout, info.span),
        selection_range: to_range(layout, info.selection_span),
        children: (!info.children.is_empty()).then(|| {
            info.children
                .iter()
                .map(|child| symbol_to_lsp(child, layout))
                .collect()
        }),
    }
}

fn symbol_kind(kind: SymbolCategory) -> SymbolKind {
    match kind {
        SymbolCategory::Function | SymbolCategory::Comptime | SymbolCategory::Macro => {
            SymbolKind::FUNCTION
        }
        SymbolCategory::Data => SymbolKind::STRUCT,
        SymbolCategory::Alias => SymbolKind::CLASS,
        SymbolCategory::Trait => SymbolKind::INTERFACE,
        SymbolCategory::Field => SymbolKind::FIELD,
        SymbolCategory::Method => SymbolKind::METHOD,
        SymbolCategory::Variant => SymbolKind::ENUM_MEMBER,
    }
}

pub(crate) fn completion_items(analysis: &Analysis, position: Position) -> Vec<CompletionItem> {
    let layout = SourceLayout::new(&analysis.source);
    let offset = layout.offset_utf16(position.line, position.character);
    vela_inspect::semantic::completions(analysis, offset)
        .into_iter()
        .map(|candidate| CompletionItem {
            label: candidate.label,
            kind: Some(completion_kind(candidate.kind)),
            detail: candidate.detail,
            ..CompletionItem::default()
        })
        .collect()
}

fn completion_kind(kind: CompletionKind) -> CompletionItemKind {
    match kind {
        CompletionKind::Keyword => CompletionItemKind::KEYWORD,
        CompletionKind::Type => CompletionItemKind::CLASS,
        CompletionKind::Function | CompletionKind::Macro => CompletionItemKind::FUNCTION,
        CompletionKind::Variable => CompletionItemKind::VARIABLE,
        CompletionKind::Field => CompletionItemKind::FIELD,
        CompletionKind::Method => CompletionItemKind::METHOD,
    }
}

pub(crate) fn to_range(layout: &SourceLayout, span: Span) -> Range {
    let (start_line, start_character) = layout.line_utf16(span.start);
    let (end_line, end_character) = layout.line_utf16(span.end);
    Range {
        start: Position {
            line: start_line,
            character: start_character,
        },
        end: Position {
            line: end_line,
            character: end_character,
        },
    }
}
