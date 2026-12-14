//! Pull-based DFA lexer for Vela powered by `logos`.

use logos::Logos;
use vela_base::{Diag, FileId, Interner, Span, Symbol};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    // Single-char tokens keep their ASCII byte as discriminant (0..=127)
    LParen = b'(',
    RParen = b')',
    LBracket = b'[',
    RBracket = b']',
    LBrace = b'{',
    RBrace = b'}',
    Comma = b',',
    Semicolon = b';',
    Newline = b'\n',
    Colon = b':',
    Dot = b'.',
    Eq = b'=',
    Pipe = b'|',
    Plus = b'+',
    Minus = b'-',
    Star = b'*',
    Slash = b'/',
    Lt = b'<',
    Gt = b'>',
    Bang = b'!',
    Amp = b'&',
    At = b'@',
    Dollar = b'$',

    // Multi-char & payload variants start at 128
    DotLBrace = 128, // `.{`
    ColonColon,      // `::`
    ColonEq,         // `:=`
    DotDot,          // `..`
    Arrow,           // `->`
    FatArrow,        // `=>`
    EqEq,            // `==`
    BangEq,          // `!=`
    LtEq,            // `<=`
    GtEq,            // `>=`
    AndAnd,          // `&&`
    OrOr,            // `||`
    PipeGt,          // `|>`
    PlusEq,          // `+=`
    MinusEq,         // `-=`
    StarEq,          // `*=`
    SlashEq,         // `/=`

    Ident(Symbol),
    Int(i64),
    Float(Symbol),
    String(Symbol),
    Char(char),

    Error,
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\r]+")]
#[logos(skip r"//[^\n]*")]
enum RawToken {
    #[token("/*", skip_block_comment)]
    BlockCommentError,

    #[regex(r"[a-zA-Z_][a-zA-Z0-9_]*")]
    Ident,

    #[regex(r"[0-9][0-9_]*\.[0-9][0-9_]*")]
    Float,

    #[regex(r"[0-9][0-9_]*")]
    Int,

    #[regex(r#""([^"\\]|\\.)*""#)]
    String,

    #[regex(r"'([^'\\]|\\.)'")]
    Char,

    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token(".{")]
    DotLBrace,

    #[token(",")]
    Comma,
    #[token(";")]
    Semicolon,
    #[token("\n")]
    Newline,

    #[token("::")]
    ColonColon,
    #[token(":=")]
    ColonEq,
    #[token(":")]
    Colon,
    #[token("..")]
    DotDot,
    #[token(".")]
    Dot,
    #[token("->")]
    Arrow,
    #[token("=>")]
    FatArrow,
    #[token("==")]
    EqEq,
    #[token("=")]
    Eq,
    #[token("!=")]
    BangEq,
    #[token("!")]
    Bang,
    #[token("<=")]
    LtEq,
    #[token("<")]
    Lt,
    #[token(">=")]
    GtEq,
    #[token(">")]
    Gt,
    #[token("&&")]
    AndAnd,
    #[token("&")]
    Amp,
    #[token("||")]
    OrOr,
    #[token("|>")]
    PipeGt,
    #[token("|")]
    Pipe,
    #[token("+=")]
    PlusEq,
    #[token("+")]
    Plus,
    #[token("-=")]
    MinusEq,
    #[token("-")]
    Minus,
    #[token("*=")]
    StarEq,
    #[token("*")]
    Star,
    #[token("/=")]
    SlashEq,
    #[token("/")]
    Slash,
    #[token("@")]
    At,
    #[token("$")]
    Dollar,
}

fn skip_block_comment(lex: &mut logos::Lexer<RawToken>) -> logos::FilterResult<(), ()> {
    let rem = lex.remainder();
    let bytes = rem.as_bytes();
    let mut i = 0usize;
    let mut depth = 1usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                lex.bump(i);
                return logos::FilterResult::Skip;
            }
        } else {
            i += 1;
        }
    }
    lex.bump(rem.len());
    logos::FilterResult::Emit(())
}

/// Pull-based streaming lexer yielding `Result<Token, Diag>`.
pub struct Lexer<'src, 'ctx> {
    file: FileId,
    inner: logos::SpannedIter<'src, RawToken>,
    src: &'src str,
    interner: &'ctx Interner<Symbol>,
    eof_emitted: bool,
}

impl<'src, 'ctx> Lexer<'src, 'ctx> {
    pub fn new(file: FileId, src: &'src str, interner: &'ctx Interner<Symbol>) -> Self {
        Self {
            file,
            inner: RawToken::lexer(src).spanned(),
            src,
            interner,
            eof_emitted: false,
        }
    }
}

impl Iterator for Lexer<'_, '_> {
    type Item = Result<Token, Diag>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.eof_emitted {
            return None;
        }
        match self.inner.next() {
            None => {
                self.eof_emitted = true;
                let end = self.src.len() as u32;
                Some(Ok(Token {
                    kind: TokenKind::Eof,
                    span: Span::new(self.file, end, end),
                }))
            }
            Some((Err(()), range)) => {
                let span = Span::new(self.file, range.start as u32, range.end as u32);
                let bad = &self.src[range];
                Some(Err(Diag::error(span, format!("unexpected token `{bad}`"))))
            }
            Some((Ok(raw), range)) => {
                let span = Span::new(self.file, range.start as u32, range.end as u32);
                let slice = &self.src[range];
                let kind = match raw {
                    RawToken::BlockCommentError => {
                        return Some(Err(Diag::error(span, "unterminated block comment")));
                    }
                    RawToken::Ident => TokenKind::Ident(self.interner.intern(slice)),
                    RawToken::Float => {
                        let sym = if slice.contains('_') {
                            self.interner.intern(&slice.replace('_', ""))
                        } else {
                            self.interner.intern(slice)
                        };
                        TokenKind::Float(sym)
                    }
                    RawToken::Int => match slice.replace('_', "").parse::<i64>() {
                        Ok(v) => TokenKind::Int(v),
                        Err(_) => {
                            return Some(Err(Diag::error(span, "integer literal out of range")));
                        }
                    },
                    RawToken::String => {
                        let inner = &slice[1..slice.len() - 1];
                        let sym = self.interner.intern(&unescape(inner));
                        TokenKind::String(sym)
                    }
                    RawToken::Char => {
                        let inner = &slice[1..slice.len() - 1];
                        let ch = unescape(inner).chars().next().unwrap_or('\0');
                        TokenKind::Char(ch)
                    }
                    RawToken::LParen => TokenKind::LParen,
                    RawToken::RParen => TokenKind::RParen,
                    RawToken::LBracket => TokenKind::LBracket,
                    RawToken::RBracket => TokenKind::RBracket,
                    RawToken::LBrace => TokenKind::LBrace,
                    RawToken::RBrace => TokenKind::RBrace,
                    RawToken::DotLBrace => TokenKind::DotLBrace,
                    RawToken::Comma => TokenKind::Comma,
                    RawToken::Semicolon => TokenKind::Semicolon,
                    RawToken::Newline => TokenKind::Newline,
                    RawToken::ColonColon => TokenKind::ColonColon,
                    RawToken::ColonEq => TokenKind::ColonEq,
                    RawToken::Colon => TokenKind::Colon,
                    RawToken::DotDot => TokenKind::DotDot,
                    RawToken::Dot => TokenKind::Dot,
                    RawToken::Arrow => TokenKind::Arrow,
                    RawToken::FatArrow => TokenKind::FatArrow,
                    RawToken::EqEq => TokenKind::EqEq,
                    RawToken::Eq => TokenKind::Eq,
                    RawToken::BangEq => TokenKind::BangEq,
                    RawToken::Bang => TokenKind::Bang,
                    RawToken::LtEq => TokenKind::LtEq,
                    RawToken::Lt => TokenKind::Lt,
                    RawToken::GtEq => TokenKind::GtEq,
                    RawToken::Gt => TokenKind::Gt,
                    RawToken::AndAnd => TokenKind::AndAnd,
                    RawToken::Amp => TokenKind::Amp,
                    RawToken::OrOr => TokenKind::OrOr,
                    RawToken::PipeGt => TokenKind::PipeGt,
                    RawToken::Pipe => TokenKind::Pipe,
                    RawToken::PlusEq => TokenKind::PlusEq,
                    RawToken::Plus => TokenKind::Plus,
                    RawToken::MinusEq => TokenKind::MinusEq,
                    RawToken::Minus => TokenKind::Minus,
                    RawToken::StarEq => TokenKind::StarEq,
                    RawToken::Star => TokenKind::Star,
                    RawToken::SlashEq => TokenKind::SlashEq,
                    RawToken::Slash => TokenKind::Slash,
                    RawToken::At => TokenKind::At,
                    RawToken::Dollar => TokenKind::Dollar,
                };
                Some(Ok(Token { kind, span }))
            }
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('\'') => out.push('\''),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lex_unified_binding_and_record() {
        let src = "Point :: data { x: f64 }\np := Point.{ x: 1.5 }";
        let interner = Interner::new();
        let tokens: Vec<_> = Lexer::new(FileId(0), src, &interner)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(tokens[1].kind, TokenKind::ColonColon);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::DotLBrace));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::ColonEq));
        let expected_float = interner.intern("1.5");
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Float(expected_float)));
        assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
    }

    #[test]
    fn lex_recovers_from_invalid_token() {
        let src = "\"oops";
        let interner = Interner::new();
        let items: Vec<_> = Lexer::new(FileId(0), src, &interner).collect();

        assert!(items[0].is_err());
        assert_eq!(items.last().unwrap().as_ref().unwrap().kind, TokenKind::Eof);
    }
}
