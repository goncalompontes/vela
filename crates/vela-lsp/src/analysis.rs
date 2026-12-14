//! Lexing, Shrubbery parsing, diagnostics, and semantic-token classification.

use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, SemanticToken, SemanticTokenType};
use vela_base::{DiagSink, FileId, Interner, Severity, Symbol};
use vela_lexer::{Lexer, Token, TokenKind};

use crate::line_index::LineIndex;

pub(crate) const LEGEND_TYPES: &[SemanticTokenType] = &[
    SemanticTokenType::KEYWORD,
    SemanticTokenType::TYPE,
    SemanticTokenType::NUMBER,
    SemanticTokenType::STRING,
    SemanticTokenType::OPERATOR,
    SemanticTokenType::VARIABLE,
    SemanticTokenType::COMMENT,
];

pub(crate) const TOKEN_KEYWORD: u32 = 0;
pub(crate) const TOKEN_TYPE: u32 = 1;
pub(crate) const TOKEN_NUMBER: u32 = 2;
pub(crate) const TOKEN_STRING: u32 = 3;
pub(crate) const TOKEN_OPERATOR: u32 = 4;
pub(crate) const TOKEN_VARIABLE: u32 = 5;
pub(crate) const TOKEN_COMMENT: u32 = 6;

const KEYWORDS: &[&str] = &[
    "fn", "data", "alias", "trait", "impl", "macro", "comptime", "mod", "pub", "use", "mut", "ref",
    "if", "else", "match", "return", "while", "for", "in", "let", "quote", "splice", "where",
    "Self", "true", "false", "break", "continue", "loop", "as",
];

const BUILTIN_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize", "f32", "f64", "bool",
    "char", "str", "String",
];

pub(crate) fn analyze_document(src: &str) -> (Vec<Diagnostic>, Vec<SemanticToken>) {
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let lines = LineIndex::new(src);
    let lexer_items: Vec<_> = Lexer::new(FileId(0), src, &interner).collect();
    let spans = collect_spans(src, &lexer_items, &interner);
    let tree = vela_shrubbery::parse(lexer_items.into_iter(), &mut diags);
    let _ast = vela_macro::enforest(tree, &interner, &mut diags);
    let diagnostics = diagnostics_from_sink(src, &lines, &diags);
    let tokens = semantic_tokens_from_spans(src, &lines, spans);
    (diagnostics, tokens)
}

fn diagnostics_from_sink(src: &str, lines: &LineIndex, diags: &DiagSink) -> Vec<Diagnostic> {
    diags
        .iter()
        .map(|diag| Diagnostic {
            range: lines.range(src, diag.primary),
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

fn semantic_tokens_from_spans(
    src: &str,
    lines: &LineIndex,
    spans: Vec<(u32, u32, u32)>,
) -> Vec<SemanticToken> {
    let mut semantic_tokens = Vec::with_capacity(spans.len());
    let mut prev_line = 0u32;
    let mut prev_start = 0u32;
    for (start_off, end_off, token_type) in spans {
        let start = lines.position(src, start_off);
        let end = lines.position(src, end_off);
        if start.line != end.line || end.character <= start.character {
            continue;
        }
        let delta_line = start.line - prev_line;
        let delta_start = if delta_line == 0 {
            start.character - prev_start
        } else {
            start.character
        };
        semantic_tokens.push(SemanticToken {
            delta_line,
            delta_start,
            length: end.character - start.character,
            token_type,
            token_modifiers_bitset: 0,
        });
        prev_line = start.line;
        prev_start = start.character;
    }
    semantic_tokens
}

fn collect_spans(
    src: &str,
    lexer_items: &[Result<Token, vela_base::Diag>],
    interner: &Interner<Symbol>,
) -> Vec<(u32, u32, u32)> {
    let mut spans = Vec::new();
    let tokens = lexer_items
        .iter()
        .filter_map(|item| item.as_ref().ok())
        .filter_map(|tok| {
            classify_token(tok, interner).map(|ty| (tok.span.start, tok.span.end, ty))
        });
    for (start, end, ty) in tokens {
        push_segments(src, start, end, ty, &mut spans);
    }
    for (start, end) in CommentScanner::scan(src) {
        push_segments(src, start, end, TOKEN_COMMENT, &mut spans);
    }
    spans.sort_unstable_by_key(|&(start, end, _)| (start, end));
    spans
}

fn classify_token(tok: &Token, interner: &Interner<Symbol>) -> Option<u32> {
    match tok.kind {
        TokenKind::Ident(sym) => Some(classify_ident(interner.resolve(sym))),
        TokenKind::Int(_) | TokenKind::Float(_) => Some(TOKEN_NUMBER),
        TokenKind::String(_) | TokenKind::Char(_) => Some(TOKEN_STRING),
        kind if is_operator(kind) => Some(TOKEN_OPERATOR),
        _ => None,
    }
}

fn classify_ident(text: &str) -> u32 {
    if KEYWORDS.contains(&text) {
        TOKEN_KEYWORD
    } else if BUILTIN_TYPES.contains(&text) || text.chars().next().is_some_and(char::is_uppercase) {
        TOKEN_TYPE
    } else {
        TOKEN_VARIABLE
    }
}

fn is_operator(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::ColonColon
            | TokenKind::ColonEq
            | TokenKind::Arrow
            | TokenKind::FatArrow
            | TokenKind::Eq
            | TokenKind::EqEq
            | TokenKind::Bang
            | TokenKind::BangEq
            | TokenKind::Lt
            | TokenKind::LtEq
            | TokenKind::Gt
            | TokenKind::GtEq
            | TokenKind::Plus
            | TokenKind::PlusEq
            | TokenKind::Minus
            | TokenKind::MinusEq
            | TokenKind::Star
            | TokenKind::StarEq
            | TokenKind::Slash
            | TokenKind::SlashEq
            | TokenKind::Pipe
            | TokenKind::PipeGt
            | TokenKind::AndAnd
            | TokenKind::Amp
            | TokenKind::OrOr
            | TokenKind::Dot
            | TokenKind::DotDot
            | TokenKind::DotLBrace
            | TokenKind::At
            | TokenKind::Dollar
    )
}

fn push_segments(src: &str, start: u32, end: u32, token_type: u32, out: &mut Vec<(u32, u32, u32)>) {
    let end = (end as usize).min(src.len());
    let mut seg_start = (start as usize).min(end);
    while seg_start < end {
        let seg_end = src[seg_start..end]
            .find('\n')
            .map_or(end, |rel| seg_start + rel);
        let trimmed_end = src[seg_start..seg_end].trim_end_matches('\r').len() + seg_start;
        if trimmed_end > seg_start {
            out.push((seg_start as u32, trimmed_end as u32, token_type));
        }
        if seg_end >= end {
            break;
        }
        seg_start = seg_end + 1;
    }
}

struct CommentScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    comments: Vec<(u32, u32)>,
}

impl<'a> CommentScanner<'a> {
    fn scan(src: &'a str) -> Vec<(u32, u32)> {
        let mut scanner = Self {
            bytes: src.as_bytes(),
            pos: 0,
            comments: Vec::new(),
        };
        scanner.run();
        scanner.comments
    }

    fn run(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'"' | b'\'' => {
                    let quote = self.bytes[self.pos];
                    self.pos = self.skip_quoted(self.pos + 1, quote);
                }
                b'/' if self.starts_with(b"//") => self.scan_line_comment(),
                b'/' if self.starts_with(b"/*") => self.scan_block_comment(),
                _ => self.pos += 1,
            }
        }
    }

    fn skip_quoted(&self, mut pos: usize, quote: u8) -> usize {
        while pos < self.bytes.len() {
            if self.bytes[pos] == b'\\' {
                pos += 2;
            } else if self.bytes[pos] == quote {
                return pos + 1;
            } else {
                pos += 1;
            }
        }
        pos
    }

    fn scan_line_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
            self.pos += 1;
        }
        self.comments.push((start as u32, self.pos as u32));
    }

    fn scan_block_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        let mut depth = 1usize;
        while self.pos < self.bytes.len() && depth > 0 {
            if self.starts_with(b"/*") {
                depth += 1;
                self.pos += 2;
            } else if self.starts_with(b"*/") {
                depth -= 1;
                self.pos += 2;
            } else {
                self.pos += 1;
            }
        }
        self.comments.push((start as u32, self.pos as u32));
    }

    fn starts_with(&self, needle: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(needle)
    }
}
