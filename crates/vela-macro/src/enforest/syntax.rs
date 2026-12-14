//! Low-level Shrubbery tree access and cursor utilities.

use vela_ast::{ExprId, PatId, TypeExprId};
use vela_base::{Span, Symbol};
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::{Enforester, PendingBinding};

#[derive(Debug, Clone)]
pub(super) struct ParsedPat {
    pub id: PatId,
    pub binders: Vec<PendingBinding>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Cursor {
    pub items: Vec<ShrubId>,
    pub pos: usize,
    pub last: Option<ShrubId>,
}

impl Cursor {
    pub fn new(items: &[ShrubId]) -> Self {
        Self::from_vec(items.to_vec())
    }

    pub fn from_vec(items: Vec<ShrubId>) -> Self {
        Self {
            items,
            pos: 0,
            last: None,
        }
    }

    pub fn peek(&self) -> Option<ShrubId> {
        self.items.get(self.pos).copied()
    }

    pub fn next(&mut self) -> Option<ShrubId> {
        let id = self.items.get(self.pos).copied()?;
        self.pos += 1;
        self.last = Some(id);
        Some(id)
    }

    pub fn at_end(&self) -> bool {
        self.pos >= self.items.len()
    }

    pub fn reset(&mut self, pos: usize) {
        self.pos = pos;
    }
}

impl<'a> Enforester<'a> {
    pub(super) fn shrub_span(&self, id: ShrubId) -> Span {
        match &self.tree.arena[id] {
            ShrubF::Atom(tok) => tok.span,
            ShrubF::Delimited { span, .. } | ShrubF::Error(span) => *span,
        }
    }

    pub(super) fn atom_token(&self, id: ShrubId) -> Option<Token> {
        match &self.tree.arena[id] {
            ShrubF::Atom(tok) => Some(*tok),
            _ => None,
        }
    }

    pub(super) fn atom_kind(&self, id: ShrubId) -> Option<TokenKind> {
        self.atom_token(id).map(|tok| tok.kind)
    }

    pub(super) fn delimited_parts(
        &self,
        id: ShrubId,
    ) -> Option<(Delimiter, Vec<Group<ShrubId>>, Span)> {
        match &self.tree.arena[id] {
            ShrubF::Delimited {
                delim,
                groups,
                span,
            } => Some((*delim, groups.clone(), *span)),
            _ => None,
        }
    }

    pub(super) fn is_ident(&self, id: ShrubId, text: &str) -> bool {
        matches!(
            self.atom_kind(id),
            Some(TokenKind::Ident(sym)) if self.interner.resolve(sym) == text
        )
    }

    pub(super) fn ident_symbol(&self, id: ShrubId) -> Option<Symbol> {
        match self.atom_kind(id) {
            Some(TokenKind::Ident(sym)) => Some(sym),
            _ => None,
        }
    }

    pub(super) fn cursor_span(&self, cur: &Cursor, fallback: Span) -> Span {
        cur.last.map_or(fallback, |id| self.shrub_span(id))
    }

    pub(super) fn merge_span(&self, left: Span, right: Span) -> Span {
        if left.file == right.file {
            left.merge(right)
        } else {
            left
        }
    }

    pub(super) fn span_of_items(&self, items: &[ShrubId], fallback: Span) -> Span {
        items.iter().fold(fallback, |acc, &id| {
            self.merge_span(acc, self.shrub_span(id))
        })
    }

    pub(super) fn skip_commas(&self, cur: &mut Cursor) {
        while matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Comma)
        ) {
            cur.next();
        }
    }

    pub(super) fn pending_binding(
        &self,
        name: Symbol,
        atom_id: ShrubId,
        span: Span,
    ) -> PendingBinding {
        PendingBinding {
            name,
            scopes: self.effective_scopes(atom_id),
            span,
        }
    }

    pub(super) fn diag(&mut self, span: Span, message: impl Into<String>) {
        self.diags.error(span, message);
    }

    pub(super) fn error_expr(&mut self, span: Span) -> ExprId {
        self.expr(vela_ast::ExprKind::Error { span })
    }

    pub(super) fn error_pat(&mut self, span: Span) -> PatId {
        self.pat(vela_ast::PatKind::Error { span })
    }

    pub(super) fn error_ty(&mut self, span: Span) -> TypeExprId {
        self.ty(vela_ast::TypeExprKind::Error { span })
    }

    pub(super) fn resolved_ident(
        &mut self,
        name: Symbol,
        span: Span,
        scopes: &crate::scope::ScopeSet,
    ) -> ExprId {
        let resolved = self.resolve_var(name, scopes);
        let id = self.expr(vela_ast::ExprKind::Ident { name, span });
        self.resolutions.insert(id, resolved);
        id
    }

    pub(super) fn resolved_ident_at(
        &mut self,
        name: Symbol,
        shrub_id: ShrubId,
        span: Span,
    ) -> ExprId {
        let scopes = self.effective_scopes(shrub_id);
        self.resolved_ident(name, span, &scopes)
    }

    pub(super) fn variant_name_is_upper(&self, sym: Symbol) -> bool {
        self.interner
            .resolve(sym)
            .chars()
            .next()
            .is_some_and(char::is_uppercase)
    }

    pub(super) fn resolve_macro(
        &self,
        space: crate::scope::BindingSpace,
        shrub_id: ShrubId,
        sym: Symbol,
    ) -> Option<crate::template::MacroId> {
        let scopes = self.effective_scopes(shrub_id);
        self.resolve_static(space, sym, &scopes)
            .and_then(|binding| match binding.kind {
                super::scopes::StaticKind::Macro(id) => Some(id),
                _ => None,
            })
    }
}
