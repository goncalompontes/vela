//! Error-recovering, arena-backed Shrubbery group tree parser powered by `chumsky`.

use std::cell::RefCell;

use chumsky::prelude::*;
use vela_base::scheme::FunctorRef;
use vela_base::{Arena, Diag, DiagSink, FileId, Span, define_idx};
use vela_lexer::{Token, TokenKind};

define_idx!(ShrubId);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Paren,       // ( ... )
    Bracket,     // [ ... ]
    Brace,       // { ... }
    RecordBrace, // .{ ... }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<A> {
    pub items: Vec<A>,
    pub span: Span,
}

/// One-layer functor for Shrubbery syntax trees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShrubF<A> {
    Atom(Token),
    Delimited {
        delim: Delimiter,
        groups: Vec<Group<A>>,
        span: Span,
    },
    Error(Span),
}

impl<A> FunctorRef<A> for ShrubF<A> {
    type Mapped<B> = ShrubF<B>;

    fn fmap_ref<B>(&self, mut f: impl FnMut(&A) -> B) -> Self::Mapped<B> {
        match self {
            Self::Atom(tok) => ShrubF::Atom(*tok),
            Self::Delimited {
                delim,
                groups,
                span,
            } => ShrubF::Delimited {
                delim: *delim,
                groups: groups
                    .iter()
                    .map(|g| Group {
                        items: g.items.iter().map(&mut f).collect(),
                        span: g.span,
                    })
                    .collect(),
                span: *span,
            },
            Self::Error(span) => ShrubF::Error(*span),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShrubberyTree {
    pub arena: Arena<ShrubId, ShrubF<ShrubId>>,
    pub top_groups: Vec<Group<ShrubId>>,
}

/// Parse a pull-based `Result<Token, Diag>` stream into an arena-backed `ShrubberyTree`.
pub fn parse<I>(tokens: I, diags: &mut DiagSink) -> ShrubberyTree
where
    I: Iterator<Item = Result<Token, Diag>>,
{
    let mut file = FileId(0);
    let mut spanned_tokens: Vec<(Token, std::ops::Range<usize>)> = Vec::new();
    for item in tokens {
        match item {
            Ok(tok) => {
                file = tok.span.file;
                if tok.kind == TokenKind::Eof {
                    continue;
                }
                let range = tok.span.start as usize..tok.span.end as usize;
                spanned_tokens.push((tok, range));
            }
            Err(diag) => {
                file = diag.primary.file;
                diags.push(diag);
            }
        }
    }

    let eoi = spanned_tokens
        .last()
        .map(|(_, r)| r.end..r.end)
        .unwrap_or(0..0);

    let arena = RefCell::new(Arena::new());
    let stream = chumsky::Stream::from_iter(eoi, spanned_tokens.into_iter());
    let (parsed, errs) = {
        let parser = shrubbery_parser(file, &arena);
        parser.parse_recovery(stream)
    };

    for err in errs {
        let span = Span::new(file, err.span().start as u32, err.span().end as u32);
        diags.error(span, format_parse_error(&err));
    }

    ShrubberyTree {
        arena: arena.into_inner(),
        top_groups: parsed.unwrap_or_default(),
    }
}

fn to_span(file: FileId, range: std::ops::Range<usize>) -> Span {
    Span::new(file, range.start as u32, range.end as u32)
}

fn format_parse_error(err: &chumsky::error::Simple<Token>) -> String {
    use chumsky::error::SimpleReason;

    match err.reason() {
        SimpleReason::Custom(message) => format!("syntax error: {message}"),
        SimpleReason::Unclosed { span, .. } => format!(
            "syntax error: unclosed delimiter opened at bytes {}..{}",
            span.start, span.end
        ),
        SimpleReason::Unexpected => {
            let found = err.found().map_or_else(
                || "end of input".to_owned(),
                |token| format!("`{}`", token_label(token.kind)),
            );
            let mut expected = err
                .expected()
                .filter_map(|expected| {
                    expected
                        .as_ref()
                        .map(|token| token_label(token.kind).to_owned())
                })
                .collect::<Vec<_>>();
            expected.sort_unstable();
            expected.dedup();
            if expected.is_empty() {
                format!("syntax error: unexpected {found}")
            } else {
                let expected = expected
                    .iter()
                    .map(|label| format!("`{label}`"))
                    .collect::<Vec<_>>()
                    .join(" or ");
                format!("syntax error: unexpected {found}, expected {expected}")
            }
        }
    }
}

fn token_label(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::LParen => "(",
        TokenKind::RParen => ")",
        TokenKind::LBracket => "[",
        TokenKind::RBracket => "]",
        TokenKind::LBrace => "{",
        TokenKind::RBrace => "}",
        TokenKind::Comma => ",",
        TokenKind::Semicolon => ";",
        TokenKind::Newline => "newline",
        TokenKind::Colon => ":",
        TokenKind::Dot => ".",
        TokenKind::Eq => "=",
        TokenKind::Pipe => "|",
        TokenKind::Plus => "+",
        TokenKind::Minus => "-",
        TokenKind::Star => "*",
        TokenKind::Slash => "/",
        TokenKind::Lt => "<",
        TokenKind::Gt => ">",
        TokenKind::Bang => "!",
        TokenKind::Amp => "&",
        TokenKind::At => "@",
        TokenKind::Dollar => "$",
        TokenKind::DotLBrace => ".{",
        TokenKind::ColonColon => "::",
        TokenKind::ColonEq => ":=",
        TokenKind::DotDot => "..",
        TokenKind::Arrow => "->",
        TokenKind::FatArrow => "=>",
        TokenKind::EqEq => "==",
        TokenKind::BangEq => "!=",
        TokenKind::LtEq => "<=",
        TokenKind::GtEq => ">=",
        TokenKind::AndAnd => "&&",
        TokenKind::OrOr => "||",
        TokenKind::PipeGt => "|>",
        TokenKind::PlusEq => "+=",
        TokenKind::MinusEq => "-=",
        TokenKind::StarEq => "*=",
        TokenKind::SlashEq => "/=",
        TokenKind::Ident(_) => "identifier",
        TokenKind::Int(_) => "integer",
        TokenKind::Float(_) => "float",
        TokenKind::String(_) => "string",
        TokenKind::Char(_) => "char",
        TokenKind::Error => "invalid token",
        TokenKind::Eof => "end of input",
    }
}

#[derive(Clone, Copy)]
struct ParserCtx<'a> {
    file: FileId,
    arena: &'a RefCell<Arena<ShrubId, ShrubF<ShrubId>>>,
}

impl<'a> ParserCtx<'a> {
    fn is_sep(
        self,
        allow_newline: bool,
    ) -> impl Parser<Token, (), Error = Simple<Token>> + Clone + 'a {
        filter(move |tok: &Token| match tok.kind {
            TokenKind::Comma | TokenKind::Semicolon => true,
            TokenKind::Newline => allow_newline,
            _ => false,
        })
        .ignored()
    }

    fn skip_newlines(self) -> impl Parser<Token, (), Error = Simple<Token>> + Clone + 'a {
        filter(|tok: &Token| tok.kind == TokenKind::Newline)
            .repeated()
            .ignored()
    }

    fn tok_kind(
        self,
        kind: TokenKind,
    ) -> impl Parser<Token, (), Error = Simple<Token>> + Clone + 'a {
        filter(move |tok: &Token| tok.kind == kind).ignored()
    }

    fn atom(self) -> impl Parser<Token, ShrubId, Error = Simple<Token>> + 'a {
        filter(|tok: &Token| {
            !matches!(
                tok.kind,
                TokenKind::LParen
                    | TokenKind::RParen
                    | TokenKind::LBracket
                    | TokenKind::RBracket
                    | TokenKind::LBrace
                    | TokenKind::RBrace
                    | TokenKind::DotLBrace
                    | TokenKind::Comma
                    | TokenKind::Semicolon
                    | TokenKind::Newline
                    | TokenKind::Eof
            )
        })
        .map(move |tok: Token| {
            let node = if tok.kind == TokenKind::Error {
                ShrubF::Error(tok.span)
            } else {
                ShrubF::Atom(tok)
            };
            self.arena.borrow_mut().push(node)
        })
    }

    fn group_list<P>(
        self,
        shrub: P,
        allow_newline: bool,
    ) -> impl Parser<Token, Vec<Group<ShrubId>>, Error = Simple<Token>> + 'a
    where
        P: Parser<Token, ShrubId, Error = Simple<Token>> + Clone + 'a,
    {
        let leading = if allow_newline {
            self.is_sep(true).repeated().ignored().boxed()
        } else {
            self.skip_newlines().boxed()
        };
        let item = if allow_newline {
            shrub.clone().boxed()
        } else {
            shrub.clone().padded_by(self.skip_newlines()).boxed()
        };
        let single_group = item
            .repeated()
            .at_least(1)
            .map_with_span(move |items, r| Group {
                items,
                span: to_span(self.file, r),
            });
        let trailing = if allow_newline {
            empty().boxed()
        } else {
            self.skip_newlines().boxed()
        };
        leading
            .ignore_then(
                single_group
                    .separated_by(self.is_sep(allow_newline).repeated().at_least(1))
                    .allow_trailing(),
            )
            .then_ignore(trailing)
            .or_not()
            .map(Option::unwrap_or_default)
    }

    fn delimited<P>(
        self,
        open: TokenKind,
        close: TokenKind,
        delim: Delimiter,
        allow_newline: bool,
        shrub: P,
    ) -> impl Parser<Token, ShrubId, Error = Simple<Token>> + 'a
    where
        P: Parser<Token, ShrubId, Error = Simple<Token>> + Clone + 'a,
    {
        self.tok_kind(open)
            .ignore_then(self.group_list(shrub, allow_newline))
            .then_ignore(self.tok_kind(close))
            .map_with_span(move |groups, r| {
                self.arena.borrow_mut().push(ShrubF::Delimited {
                    delim,
                    groups,
                    span: to_span(self.file, r),
                })
            })
    }
}

fn shrubbery_parser<'a>(
    file: FileId,
    arena: &'a RefCell<Arena<ShrubId, ShrubF<ShrubId>>>,
) -> impl Parser<Token, Vec<Group<ShrubId>>, Error = Simple<Token>> + 'a {
    let ctx = ParserCtx { file, arena };
    let shrub = recursive(|shrub| {
        let atom = ctx.atom();
        let paren = ctx.delimited(
            TokenKind::LParen,
            TokenKind::RParen,
            Delimiter::Paren,
            false,
            shrub.clone(),
        );
        let bracket = ctx.delimited(
            TokenKind::LBracket,
            TokenKind::RBracket,
            Delimiter::Bracket,
            false,
            shrub.clone(),
        );
        let brace = ctx.delimited(
            TokenKind::LBrace,
            TokenKind::RBrace,
            Delimiter::Brace,
            true,
            shrub.clone(),
        );
        let record_brace = ctx.delimited(
            TokenKind::DotLBrace,
            TokenKind::RBrace,
            Delimiter::RecordBrace,
            false,
            shrub.clone(),
        );
        choice((paren, bracket, brace, record_brace, atom))
    });
    let top_group = shrub
        .repeated()
        .at_least(1)
        .map_with_span(move |items, r| Group {
            items,
            span: to_span(file, r),
        });
    ctx.is_sep(true)
        .repeated()
        .ignore_then(
            top_group
                .separated_by(ctx.is_sep(true).repeated().at_least(1))
                .allow_trailing(),
        )
        .then_ignore(end())
}

#[cfg(test)]
mod tests;
