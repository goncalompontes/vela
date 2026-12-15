//! Human-readable names and source snippets for lexer tokens.

use vela_lexer::{Token, TokenKind};

/// Returns the enum variant name for a token kind.
pub fn token_kind_name(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::LParen => "LParen",
        TokenKind::RParen => "RParen",
        TokenKind::LBracket => "LBracket",
        TokenKind::RBracket => "RBracket",
        TokenKind::LBrace => "LBrace",
        TokenKind::RBrace => "RBrace",
        TokenKind::Comma => "Comma",
        TokenKind::Semicolon => "Semicolon",
        TokenKind::Newline => "Newline",
        TokenKind::Colon => "Colon",
        TokenKind::Dot => "Dot",
        TokenKind::Eq => "Eq",
        TokenKind::Pipe => "Pipe",
        TokenKind::Plus => "Plus",
        TokenKind::Minus => "Minus",
        TokenKind::Star => "Star",
        TokenKind::Slash => "Slash",
        TokenKind::Percent => "Percent",
        TokenKind::Lt => "Lt",
        TokenKind::Gt => "Gt",
        TokenKind::Bang => "Bang",
        TokenKind::Amp => "Amp",
        TokenKind::At => "At",
        TokenKind::Dollar => "Dollar",
        TokenKind::DotLBrace => "DotLBrace",
        TokenKind::ColonColon => "ColonColon",
        TokenKind::ColonEq => "ColonEq",
        TokenKind::DotDot => "DotDot",
        TokenKind::Arrow => "Arrow",
        TokenKind::FatArrow => "FatArrow",
        TokenKind::EqEq => "EqEq",
        TokenKind::BangEq => "BangEq",
        TokenKind::LtEq => "LtEq",
        TokenKind::GtEq => "GtEq",
        TokenKind::AndAnd => "AndAnd",
        TokenKind::OrOr => "OrOr",
        TokenKind::PipeGt => "PipeGt",
        TokenKind::PlusEq => "PlusEq",
        TokenKind::MinusEq => "MinusEq",
        TokenKind::StarEq => "StarEq",
        TokenKind::SlashEq => "SlashEq",
        TokenKind::PercentEq => "PercentEq",
        TokenKind::Ident(_) => "Ident",
        TokenKind::Int(_) => "Int",
        TokenKind::Float(_) => "Float",
        TokenKind::String(_) => "String",
        TokenKind::Char(_) => "Char",
        TokenKind::Error => "Error",
        TokenKind::Eof => "Eof",
    }
}

/// Returns the raw source slice covered by a token, falling back to the kind
/// name for zero-width tokens such as EOF.
pub fn token_text(token: &Token, source: &str) -> String {
    let start = token.span.start as usize;
    let end = token.span.end as usize;
    if start < end && end <= source.len() {
        source[start..end].to_owned()
    } else {
        token_kind_name(token.kind).to_owned()
    }
}
