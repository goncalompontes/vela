//! Syntax-only expression extent scanner used to capture `$x: expr` macro
//! arguments as Shrubbery slices without building AST nodes.

use vela_base::{Interner, Symbol};
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, ShrubF, ShrubId, ShrubberyTree};

use super::ops::TokenKindExt;

pub(super) struct ExprScanner<'a> {
    tree: &'a ShrubberyTree,
    interner: &'a Interner<Symbol>,
    items: &'a [ShrubId],
}

impl<'a> ExprScanner<'a> {
    pub(super) fn new(
        tree: &'a ShrubberyTree,
        interner: &'a Interner<Symbol>,
        items: &'a [ShrubId],
    ) -> Self {
        Self {
            tree,
            interner,
            items,
        }
    }

    pub(super) fn extent(&self, start: usize) -> usize {
        let primary_end = self.scan_primary(start);
        self.scan_continuation(primary_end)
    }

    fn scan_continuation(&self, mut pos: usize) -> usize {
        while let Some(&id) = self.items.get(pos) {
            match &self.tree.arena[id] {
                ShrubF::Delimited {
                    delim: Delimiter::Paren | Delimiter::Bracket | Delimiter::RecordBrace,
                    ..
                } => pos += 1,
                ShrubF::Atom(Token {
                    kind: TokenKind::Dot,
                    ..
                }) => pos = self.scan_field_access(pos + 1),
                ShrubF::Atom(tok) if tok.kind.infix() => {
                    pos += 1;
                    if pos < self.items.len() {
                        pos = self.scan_primary(pos);
                    }
                }
                _ => break,
            }
        }
        pos
    }

    fn scan_field_access(&self, pos: usize) -> usize {
        let Some(&id) = self.items.get(pos) else {
            return pos;
        };
        if matches!(
            &self.tree.arena[id],
            ShrubF::Atom(Token {
                kind: TokenKind::Ident(_),
                ..
            })
        ) {
            pos + 1
        } else {
            pos
        }
    }

    fn scan_primary(&self, pos: usize) -> usize {
        let Some(&id) = self.items.get(pos) else {
            return pos;
        };
        match &self.tree.arena[id] {
            ShrubF::Error(_) | ShrubF::Delimited { .. } => pos + 1,
            ShrubF::Atom(tok) => self.scan_atom(tok, pos),
        }
    }

    fn scan_atom(&self, tok: &Token, pos: usize) -> usize {
        match tok.kind {
            TokenKind::Minus | TokenKind::Bang => self.scan_primary(pos + 1),
            TokenKind::Amp => self.scan_amp(pos),
            TokenKind::Ident(sym) => self.scan_ident_keyword(sym, pos),
            kind if self.is_stop(kind) => pos,
            _ => pos + 1,
        }
    }

    fn scan_amp(&self, pos: usize) -> usize {
        let next = pos + 1;
        let skip_mut = self.items.get(next).is_some_and(|&id| {
            matches!(
                &self.tree.arena[id],
                ShrubF::Atom(Token { kind: TokenKind::Ident(sym), .. })
                    if self.interner.resolve(*sym) == "mut"
            )
        });
        self.scan_primary(if skip_mut { next + 1 } else { next })
    }

    fn scan_ident_keyword(&self, sym: Symbol, pos: usize) -> usize {
        match self.interner.resolve(sym) {
            "ref" | "mut" => self.scan_primary(pos + 1),
            "if" => self.scan_if(pos),
            "return" => self.scan_return(pos),
            "match" => self.scan_match(pos),
            "fn" => self.scan_fn(pos),
            _ => pos + 1,
        }
    }

    fn scan_if(&self, pos: usize) -> usize {
        let mut p = self.scan_primary(pos + 1);
        p = self.scan_continuation(p);
        p = self.skip_delimited(p, Delimiter::Brace);
        let is_else = self.items.get(p).is_some_and(|&id| {
            matches!(
                &self.tree.arena[id],
                ShrubF::Atom(Token { kind: TokenKind::Ident(sym), .. })
                    if self.interner.resolve(*sym) == "else"
            )
        });
        if is_else {
            p = self.scan_primary(p + 1);
        }
        p
    }

    fn scan_return(&self, pos: usize) -> usize {
        let next = pos + 1;
        if next < self.items.len() && self.starts_expr(next) {
            self.extent(next)
        } else {
            next
        }
    }

    fn scan_match(&self, pos: usize) -> usize {
        let mut p = self.extent(pos + 1);
        p = self.skip_delimited(p, Delimiter::Brace);
        p
    }

    fn scan_fn(&self, pos: usize) -> usize {
        let mut p = pos + 1;
        while let Some(&id) = self.items.get(p) {
            match &self.tree.arena[id] {
                ShrubF::Delimited {
                    delim: Delimiter::Paren | Delimiter::Brace,
                    ..
                } => return p + 1,
                ShrubF::Atom(Token {
                    kind: TokenKind::FatArrow,
                    ..
                }) => {
                    return self.extent(p + 1);
                }
                _ => p += 1,
            }
        }
        p
    }

    fn skip_delimited(&self, pos: usize, want: Delimiter) -> usize {
        let Some(&id) = self.items.get(pos) else {
            return pos;
        };
        if matches!(&self.tree.arena[id], ShrubF::Delimited { delim, .. } if *delim == want) {
            pos + 1
        } else {
            pos
        }
    }

    fn starts_expr(&self, pos: usize) -> bool {
        let Some(&id) = self.items.get(pos) else {
            return false;
        };
        match &self.tree.arena[id] {
            ShrubF::Delimited { .. } | ShrubF::Error(_) => true,
            ShrubF::Atom(tok) => !matches!(
                tok.kind,
                TokenKind::Comma
                    | TokenKind::Semicolon
                    | TokenKind::FatArrow
                    | TokenKind::ColonEq
                    | TokenKind::ColonColon
                    | TokenKind::Eq
                    | TokenKind::PlusEq
                    | TokenKind::MinusEq
                    | TokenKind::StarEq
                    | TokenKind::SlashEq
                    | TokenKind::PercentEq
            ),
        }
    }

    fn is_stop(&self, kind: TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::Comma
                | TokenKind::Semicolon
                | TokenKind::FatArrow
                | TokenKind::ColonEq
                | TokenKind::ColonColon
                | TokenKind::Eq
                | TokenKind::PlusEq
                | TokenKind::MinusEq
                | TokenKind::StarEq
                | TokenKind::SlashEq
                | TokenKind::Colon
                | TokenKind::Arrow
                | TokenKind::RBrace
                | TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::Eof
        )
    }
}
