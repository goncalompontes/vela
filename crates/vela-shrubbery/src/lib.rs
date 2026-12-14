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
            ShrubF::Atom(tok) => ShrubF::Atom(*tok),
            ShrubF::Delimited {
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
            ShrubF::Error(span) => ShrubF::Error(*span),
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
        diags.error(span, format!("syntax error: {err:?}"));
    }

    ShrubberyTree {
        arena: arena.into_inner(),
        top_groups: parsed.unwrap_or_default(),
    }
}

fn to_span(file: FileId, r: std::ops::Range<usize>) -> Span {
    Span::new(file, r.start as u32, r.end as u32)
}

fn shrubbery_parser<'a>(
    file: FileId,
    arena: &'a RefCell<Arena<ShrubId, ShrubF<ShrubId>>>,
) -> impl Parser<Token, Vec<Group<ShrubId>>, Error = Simple<Token>> + 'a {
    let is_sep = |allow_newline: bool| {
        filter(move |t: &Token| match t.kind {
            TokenKind::Comma | TokenKind::Semicolon => true,
            TokenKind::Newline => allow_newline,
            _ => false,
        })
        .ignored()
    };

    let skip_newlines = filter(|t: &Token| t.kind == TokenKind::Newline)
        .repeated()
        .ignored();

    let is_atom = filter(|t: &Token| {
        !matches!(
            t.kind,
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
    });

    let tok_kind = |kind: TokenKind| filter(move |t: &Token| t.kind == kind).ignored();

    let shrub = recursive(|shrub| {
        let group_list = |allow_newline: bool| {
            let leading = if allow_newline {
                is_sep(true).repeated().ignored().boxed()
            } else {
                skip_newlines.clone().boxed()
            };
            let item = if allow_newline {
                shrub.clone().boxed()
            } else {
                shrub.clone().padded_by(skip_newlines.clone()).boxed()
            };
            let single_group = item
                .repeated()
                .at_least(1)
                .map_with_span(move |items, r| Group {
                    items,
                    span: to_span(file, r),
                });

            leading
                .ignore_then(
                    single_group
                        .separated_by(is_sep(allow_newline).repeated().at_least(1))
                        .allow_trailing(),
                )
                .then_ignore(if allow_newline {
                    empty().boxed()
                } else {
                    skip_newlines.clone().boxed()
                })
                .or_not()
                .map(Option::unwrap_or_default)
        };

        let atom = is_atom.map(move |tok| {
            if tok.kind == TokenKind::Error {
                arena.borrow_mut().push(ShrubF::Error(tok.span))
            } else {
                arena.borrow_mut().push(ShrubF::Atom(tok))
            }
        });

        let paren = tok_kind(TokenKind::LParen)
            .ignore_then(group_list(false))
            .then_ignore(tok_kind(TokenKind::RParen))
            .map_with_span(move |groups, r| {
                arena.borrow_mut().push(ShrubF::Delimited {
                    delim: Delimiter::Paren,
                    groups,
                    span: to_span(file, r),
                })
            });

        let bracket = tok_kind(TokenKind::LBracket)
            .ignore_then(group_list(false))
            .then_ignore(tok_kind(TokenKind::RBracket))
            .map_with_span(move |groups, r| {
                arena.borrow_mut().push(ShrubF::Delimited {
                    delim: Delimiter::Bracket,
                    groups,
                    span: to_span(file, r),
                })
            });

        let brace = tok_kind(TokenKind::LBrace)
            .ignore_then(group_list(true))
            .then_ignore(tok_kind(TokenKind::RBrace))
            .map_with_span(move |groups, r| {
                arena.borrow_mut().push(ShrubF::Delimited {
                    delim: Delimiter::Brace,
                    groups,
                    span: to_span(file, r),
                })
            });

        let record_brace = tok_kind(TokenKind::DotLBrace)
            .ignore_then(group_list(false))
            .then_ignore(tok_kind(TokenKind::RBrace))
            .map_with_span(move |groups, r| {
                arena.borrow_mut().push(ShrubF::Delimited {
                    delim: Delimiter::RecordBrace,
                    groups,
                    span: to_span(file, r),
                })
            });

        choice((paren, bracket, brace, record_brace, atom))
    });

    let top_group = shrub
        .repeated()
        .at_least(1)
        .map_with_span(move |items, r| Group {
            items,
            span: to_span(file, r),
        });

    is_sep(true)
        .repeated()
        .ignore_then(
            top_group
                .separated_by(is_sep(true).repeated().at_least(1))
                .allow_trailing(),
        )
        .then_ignore(end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_base::{Interner, cata};
    use vela_lexer::Lexer;

    #[test]
    fn parse_unified_vela_and_fold_with_cata() {
        let src = "\
Point :: data { x: f64, y: f64 }
add :: fn(a: i32, b: i32) -> i32 {
    return a + b
}
p := Point.{ x: 1.0, y: 2.0 }
";
        let interner = Interner::new();
        let mut diags = DiagSink::new();
        let lexer = Lexer::new(FileId(0), src, &interner);
        let tree = parse(lexer, &mut diags);

        assert!(!diags.has_errors(), "unexpected diags: {:?}", diags.into_vec());
        assert_eq!(tree.top_groups.len(), 3);

        let mut total_atoms = 0usize;
        for g in &tree.top_groups {
            for &id in &g.items {
                total_atoms += cata(&tree.arena, id, &mut |layer| match layer {
                    ShrubF::Atom(_) => 1,
                    ShrubF::Delimited { groups, .. } => {
                        groups.iter().flat_map(|cg| cg.items.iter()).sum()
                    }
                    ShrubF::Error(_) => 0,
                });
            }
        }
        assert!(total_atoms > 20);
    }

    #[test]
    fn recovers_from_unclosed_delimiter() {
        let src = "x := (1 + 2";
        let interner = Interner::new();
        let mut diags = DiagSink::new();
        let lexer = Lexer::new(FileId(0), src, &interner);
        let _tree = parse(lexer, &mut diags);

        assert!(diags.has_errors());
    }
}
