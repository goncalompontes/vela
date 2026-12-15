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
    Percent = b'%',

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
    PercentEq,       // `%=`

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
    #[token("%=")]
    PercentEq,
    #[token("/")]
    Slash,
    #[token("%")]
    Percent,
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

impl<'src, 'ctx> Lexer<'src, 'ctx> {
    fn eof_token(&mut self) -> Token {
        self.eof_emitted = true;
        let end = self.src.len() as u32;
        Token {
            kind: TokenKind::Eof,
            span: Span::new(self.file, end, end),
        }
    }

    fn span_for(&self, range: &std::ops::Range<usize>) -> Span {
        Span::new(self.file, range.start as u32, range.end as u32)
    }

    fn lex_ok(&self, raw: RawToken, range: std::ops::Range<usize>) -> Result<Token, Diag> {
        let span = self.span_for(&range);
        let slice = &self.src[range];
        let kind = match raw {
            RawToken::BlockCommentError => {
                return Err(Diag::error(span, "unterminated block comment"));
            }
            RawToken::Ident => TokenKind::Ident(self.interner.intern(slice)),
            RawToken::Float => self.lex_float(slice),
            RawToken::Int => self.lex_int(slice, span)?,
            RawToken::String => self.lex_string(slice),
            RawToken::Char => self.lex_char(slice),
            punct => self.punct_kind(punct),
        };
        Ok(Token { kind, span })
    }

    fn lex_float(&self, slice: &str) -> TokenKind {
        let sym = if slice.contains('_') {
            self.interner.intern(&slice.replace('_', ""))
        } else {
            self.interner.intern(slice)
        };
        TokenKind::Float(sym)
    }

    fn lex_int(&self, slice: &str, span: Span) -> Result<TokenKind, Diag> {
        slice
            .replace('_', "")
            .parse::<i64>()
            .map(TokenKind::Int)
            .map_err(|_| Diag::error(span, "integer literal out of range"))
    }

    fn lex_string(&self, slice: &str) -> TokenKind {
        let inner = &slice[1..slice.len() - 1];
        TokenKind::String(self.interner.intern(&unescape(inner)))
    }

    fn lex_char(&self, slice: &str) -> TokenKind {
        let inner = &slice[1..slice.len() - 1];
        let ch = unescape(inner).chars().next().unwrap_or('\0');
        TokenKind::Char(ch)
    }

    fn punct_kind(&self, raw: RawToken) -> TokenKind {
        match raw {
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
            RawToken::PercentEq => TokenKind::PercentEq,
            RawToken::Percent => TokenKind::Percent,
            RawToken::At => TokenKind::At,
            RawToken::Dollar => TokenKind::Dollar,
            _ => TokenKind::Error,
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
            None => Some(Ok(self.eof_token())),
            Some((Err(()), range)) => {
                let span = self.span_for(&range);
                let bad = &self.src[range];
                Some(Err(Diag::error(span, format!("unexpected token `{bad}`"))))
            }
            Some((Ok(raw), range)) => Some(self.lex_ok(raw, range)),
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
mod tests;
