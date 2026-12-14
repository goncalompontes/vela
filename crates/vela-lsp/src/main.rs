//! Language Server Protocol server for Vela (`vela-lsp`).

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};
use vela_base::{DiagSink, FileId, Interner, Severity, Span};
use vela_lexer::{Lexer, TokenKind};

const LEGEND_TYPES: &[SemanticTokenType] = &[
    SemanticTokenType::KEYWORD,  // 0
    SemanticTokenType::TYPE,     // 1
    SemanticTokenType::NUMBER,   // 2
    SemanticTokenType::STRING,   // 3
    SemanticTokenType::OPERATOR, // 4
    SemanticTokenType::VARIABLE, // 5
    SemanticTokenType::COMMENT,  // 6
];

const TOKEN_KEYWORD: u32 = 0;
const TOKEN_TYPE: u32 = 1;
const TOKEN_NUMBER: u32 = 2;
const TOKEN_STRING: u32 = 3;
const TOKEN_OPERATOR: u32 = 4;
const TOKEN_VARIABLE: u32 = 5;
const TOKEN_COMMENT: u32 = 6;

const KEYWORDS: &[&str] = &[
    "fn", "data", "alias", "trait", "impl", "macro", "comptime", "mod", "pub", "use", "mut", "ref",
    "if", "else", "match", "return", "while", "for", "in", "let", "quote", "splice", "where",
    "Self", "true", "false", "break", "continue", "loop", "as",
];

const BUILTIN_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize", "f32", "f64", "bool",
    "char", "str", "String",
];

struct LineIndex {
    line_starts: Vec<u32>,
}

impl LineIndex {
    fn new(src: &str) -> Self {
        let mut line_starts = vec![0];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push((i + 1) as u32);
            }
        }
        Self { line_starts }
    }

    fn position(&self, src: &str, offset: u32) -> Position {
        let offset = (offset as usize).min(src.len());
        let line = self
            .line_starts
            .partition_point(|&start| (start as usize) <= offset)
            .saturating_sub(1);
        let line_start = self.line_starts[line] as usize;
        let col = src
            .get(line_start..offset)
            .map(|s| s.encode_utf16().count())
            .unwrap_or(0);
        Position::new(line as u32, col as u32)
    }

    fn range(&self, src: &str, span: Span) -> Range {
        Range::new(self.position(src, span.start), self.position(src, span.end))
    }
}

/// Scans comments directly from source (the lexer skips them).
fn scan_comments(src: &str) -> Vec<(u32, u32)> {
    let bytes = src.as_bytes();
    let mut comments = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'\'' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'\'' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                let start = i;
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                comments.push((start as u32, i as u32));
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                let start = i;
                i += 2;
                let mut depth = 1usize;
                while i < bytes.len() && depth > 0 {
                    if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                comments.push((start as u32, i as u32));
            }
            _ => i += 1,
        }
    }
    comments
}

/// Splits a byte range into single-line segments (semantic tokens may not span lines).
fn push_segments(
    src: &str,
    start: u32,
    end: u32,
    token_type: u32,
    out: &mut Vec<(u32, u32, u32)>,
) {
    let end = (end as usize).min(src.len());
    let mut seg_start = (start as usize).min(end);
    while seg_start < end {
        let seg_end = match src[seg_start..end].find('\n') {
            Some(rel) => seg_start + rel,
            None => end,
        };
        let trimmed_end = src[seg_start..seg_end]
            .trim_end_matches('\r')
            .len()
            + seg_start;
        if trimmed_end > seg_start {
            out.push((seg_start as u32, trimmed_end as u32, token_type));
        }
        if seg_end >= end {
            break;
        }
        seg_start = seg_end + 1;
    }
}

fn classify_ident(text: &str) -> u32 {
    if KEYWORDS.contains(&text) {
        TOKEN_KEYWORD
    } else if BUILTIN_TYPES.contains(&text)
        || text.chars().next().is_some_and(|c| c.is_uppercase())
    {
        TOKEN_TYPE
    } else {
        TOKEN_VARIABLE
    }
}

fn analyze_document(src: &str) -> (Vec<Diagnostic>, Vec<SemanticToken>) {
    let interner = Interner::new();
    let mut diags = DiagSink::new();
    let lines = LineIndex::new(src);

    let lexer_items: Vec<_> = Lexer::new(FileId(0), src, &interner).collect();

    let mut spans: Vec<(u32, u32, u32)> = Vec::new();
    for item in &lexer_items {
        let Ok(tok) = item else { continue };
        let token_type = match tok.kind {
            TokenKind::Ident(sym) => Some(classify_ident(interner.resolve(sym))),
            TokenKind::Int(_) | TokenKind::Float(_) => Some(TOKEN_NUMBER),
            TokenKind::String(_) | TokenKind::Char(_) => Some(TOKEN_STRING),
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
            | TokenKind::Dollar => Some(TOKEN_OPERATOR),
            _ => None,
        };
        if let Some(ty) = token_type {
            push_segments(src, tok.span.start, tok.span.end, ty, &mut spans);
        }
    }
    for (start, end) in scan_comments(src) {
        push_segments(src, start, end, TOKEN_COMMENT, &mut spans);
    }
    spans.sort_by_key(|&(start, end, _)| (start, end));

    let _tree = vela_shrubbery::parse(lexer_items.into_iter(), &mut diags);

    let lsp_diags = diags
        .iter()
        .map(|d| Diagnostic {
            range: lines.range(src, d.primary),
            severity: Some(match d.severity {
                Severity::Error => DiagnosticSeverity::ERROR,
                Severity::Warning => DiagnosticSeverity::WARNING,
                Severity::Note => DiagnosticSeverity::INFORMATION,
            }),
            source: Some("vela".into()),
            message: d.message.clone(),
            ..Default::default()
        })
        .collect();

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

    (lsp_diags, semantic_tokens)
}

struct Backend {
    client: Client,
    docs: Arc<RwLock<HashMap<Url, String>>>,
}

impl Backend {
    async fn publish(&self, uri: Url, text: String) {
        let (diags, _) = analyze_document(&text);
        self.docs.write().await.insert(uri.clone(), text);
        self.client.publish_diagnostics(uri, diags, None).await;
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            legend: SemanticTokensLegend {
                                token_types: LEGEND_TYPES.to_vec(),
                                token_modifiers: vec![],
                            },
                            full: Some(SemanticTokensFullOptions::Bool(true)),
                            ..Default::default()
                        },
                    ),
                ),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "vela-lsp".into(),
                version: Some("0.1.0".into()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "vela-lsp initialized")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        self.publish(params.text_document.uri, params.text_document.text)
            .await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        if let Some(change) = params.content_changes.into_iter().last() {
            self.publish(params.text_document.uri, change.text).await;
        }
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        let docs = self.docs.read().await;
        let Some(text) = docs.get(&params.text_document.uri) else {
            return Ok(None);
        };
        let (_, data) = analyze_document(text);
        Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
            result_id: None,
            data,
        })))
    }
}

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    let (service, socket) = LspService::new(|client| Backend {
        client,
        docs: Arc::new(RwLock::new(HashMap::new())),
    });
    Server::new(stdin, stdout, socket).serve(service).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_tokens(src: &str, tokens: &[SemanticToken]) -> Vec<(u32, u32, u32, u32)> {
        let mut line = 0u32;
        let mut start = 0u32;
        let mut out = Vec::new();
        for tok in tokens {
            line += tok.delta_line;
            start = if tok.delta_line == 0 {
                start + tok.delta_start
            } else {
                tok.delta_start
            };
            let _ = src;
            out.push((line, start, tok.length, tok.token_type));
        }
        out
    }

    #[test]
    fn analyzes_valid_and_invalid_documents() {
        let valid = "Point :: data { x: f64 }\np := Point.{ x: 1.5 }\n";
        let (diags, tokens) = analyze_document(valid);
        assert!(diags.is_empty());
        assert!(!tokens.is_empty());

        let invalid = "x := (1 + 2\n";
        let (diags, _) = analyze_document(invalid);
        assert!(!diags.is_empty());
    }

    #[test]
    fn highlights_builtin_types_comments_and_operators() {
        let src = "// top comment\nx := 1 + 2.5\n/* nested\n   /* block */ comment */\nok := true\n";
        let (diags, tokens) = analyze_document(src);
        assert!(diags.is_empty(), "unexpected diags: {:?}", diags);
        let decoded = decode_tokens(src, &tokens);
        let types: Vec<u32> = decoded.iter().map(|&(_, _, _, ty)| ty).collect();
        assert!(types.contains(&TOKEN_COMMENT));
        assert!(types.contains(&TOKEN_OPERATOR));
        assert!(types.contains(&TOKEN_KEYWORD)); // true
        assert!(types.contains(&TOKEN_NUMBER));
        // Multi-line block comment was split into one token per line.
        let comment_count = types.iter().filter(|&&ty| ty == TOKEN_COMMENT).count();
        assert!(comment_count >= 3, "expected line-split comments, got {decoded:?}");
        let prim = analyze_document("n := f64\n");
        let prim_types: Vec<u32> = prim.1.iter().map(|t| t.token_type).collect();
        assert!(prim_types.contains(&TOKEN_TYPE));
    }

    #[test]
    fn uses_utf16_columns_for_semantic_tokens() {
        let src = "s := \"héllo\"\n// ok\n";
        let (_, tokens) = analyze_document(src);
        let decoded = decode_tokens(src, &tokens);
        // String starts at UTF-16 col 5 and is 7 UTF-16 code units wide ("héllo" + quotes).
        let string_tok = decoded
            .iter()
            .find(|&&(_, _, _, ty)| ty == TOKEN_STRING)
            .expect("string token");
        assert_eq!((string_tok.1, string_tok.2), (5, 7));
    }
}
