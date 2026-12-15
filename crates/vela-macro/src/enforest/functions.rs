//! Functions, blocks, and statement parsing.

use vela_ast::{ExprId, ExprKind, Param, Stmt, TypeExprId, WhereBound};
use vela_base::{Span, Symbol};
use vela_lexer::TokenKind;
use vela_shrubbery::{Delimiter, Group, ShrubId};

use super::syntax::Cursor;
use super::{Enforester, PendingBinding};

pub(super) struct FnParts {
    pub more_type_params: Vec<Symbol>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExprId>,
    pub where_bounds: Vec<WhereBound>,
    pub body: Option<ExprId>,
    pub span: Span,
}

impl<'a> Enforester<'a> {
    pub(super) fn parse_fn_parts(&mut self, cur: &mut Cursor, start_span: Span) -> FnParts {
        let more_type_params = self.parse_type_params_cursor(cur);
        let fn_scope = self.fresh_scope();
        self.ambient.push(fn_scope);
        let (params, binders) = self.parse_fn_params(cur);
        self.activate_pending(&binders);
        let ret = self.parse_optional_ret(cur);
        let where_bounds = self.parse_where_bounds(cur);
        let body = self.parse_fn_body(cur, start_span);
        let end_span = body.map_or(start_span, |id| self.unit.exprs[id].span());
        self.ambient.pop();
        FnParts {
            more_type_params,
            params,
            ret,
            where_bounds,
            body,
            span: self.merge_span(start_span, end_span),
        }
    }

    pub(super) fn parse_where_bounds(&mut self, cur: &mut Cursor) -> Vec<WhereBound> {
        if !cur.peek().is_some_and(|id| self.is_ident(id, "where")) {
            return Vec::new();
        }
        cur.next();
        let mut bounds = Vec::new();
        loop {
            self.skip_commas(cur);
            let Some(param_id) = cur.peek() else {
                break;
            };
            let Some(param) = self.ident_symbol(param_id) else {
                break;
            };
            cur.next();
            if matches!(
                cur.peek().and_then(|id| self.atom_kind(id)),
                Some(TokenKind::Colon)
            ) {
                cur.next();
            } else {
                let s = self.cursor_span(cur, self.shrub_span(param_id));
                self.diag(s, "expected `:` after where-clause parameter");
                break;
            }
            let start = self.shrub_span(param_id);
            let mut predicates = Vec::new();
            if !cur.at_end() {
                predicates.push(self.parse_type(cur));
            } else {
                self.diag(start, "expected trait bound after `:`");
            }
            while matches!(
                cur.peek().and_then(|id| self.atom_kind(id)),
                Some(TokenKind::Plus)
            ) {
                cur.next();
                predicates.push(self.parse_type(cur));
            }
            let end = predicates
                .last()
                .map_or(start, |ty| self.unit.types[*ty].span());
            bounds.push(WhereBound {
                param,
                bounds: predicates,
                span: self.merge_span(start, end),
            });
            if matches!(
                cur.peek().and_then(|id| self.atom_kind(id)),
                Some(TokenKind::Comma)
            ) {
                cur.next();
                continue;
            }
            break;
        }
        bounds
    }

    fn parse_optional_ret(&mut self, cur: &mut Cursor) -> Option<TypeExprId> {
        if !matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Arrow)
        ) {
            return None;
        }
        cur.next();
        Some(self.parse_type(cur))
    }

    fn parse_fn_body(&mut self, cur: &mut Cursor, start_span: Span) -> Option<ExprId> {
        let Some(id) = cur.peek() else {
            let span = self.cursor_span(cur, start_span);
            self.diag(span, "expected function body");
            return None;
        };
        if let Some((Delimiter::Brace, groups, span)) = self.delimited_parts(id) {
            cur.next();
            return Some(self.parse_block_groups(span, &groups));
        }
        if matches!(self.atom_kind(id), Some(TokenKind::FatArrow)) {
            cur.next();
            return Some(self.parse_expr_bp(cur, 0));
        }
        self.diag(self.shrub_span(id), "expected function body");
        None
    }

    fn parse_fn_params(&mut self, cur: &mut Cursor) -> (Vec<Param>, Vec<PendingBinding>) {
        let Some(id) = cur.next() else {
            let span = self.cursor_span(cur, Span::dummy());
            self.diag(span, "expected parameter list");
            return (Vec::new(), Vec::new());
        };
        let Some((Delimiter::Paren, groups, _)) = self.delimited_parts(id) else {
            self.diag(
                self.shrub_span(id),
                "expected parameter list in parentheses",
            );
            return (Vec::new(), Vec::new());
        };
        let normalized = self.normalize_type_groups(&groups);
        let parsed: Vec<_> = normalized
            .iter()
            .filter_map(|group| self.parse_fn_param(group))
            .collect();
        parsed.into_iter().unzip()
    }

    fn parse_fn_param(&mut self, group: &Group<ShrubId>) -> Option<(Param, PendingBinding)> {
        let mut cur = Cursor::new(&group.items);
        self.skip_commas(&mut cur);
        let name_id = cur.next()?;
        let Some(name) = self.ident_symbol(name_id) else {
            self.diag(group.span, "expected parameter name");
            return None;
        };
        let name_span = self.shrub_span(name_id);
        let ty = if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) {
            cur.next();
            Some(self.parse_type(&mut cur))
        } else {
            None
        };
        if !cur.at_end() {
            let span = self.cursor_span(&cur, group.span);
            self.diag(span, "unexpected token in parameter");
        }
        let param = Param {
            name,
            ty,
            span: group.span,
        };
        let binder = self.pending_binding(name, name_id, name_span);
        Some((param, binder))
    }

    pub(super) fn parse_block_groups(&mut self, span: Span, groups: &[Group<ShrubId>]) -> ExprId {
        let normalized = self.normalize_block_groups(groups);
        let groups = &normalized;
        let block_scope = self.fresh_scope();
        self.ambient.push(block_scope);
        let predecl = self.predeclare_groups(groups);
        let mut stmts = Vec::new();
        let mut tail = None;
        let last_idx = groups.len().saturating_sub(1);
        for (idx, group) in groups.iter().enumerate() {
            if let Some(item) = predecl.get(&idx) {
                stmts.push(Stmt::Item {
                    item: Box::new(item.clone()),
                    span: group.span,
                });
                continue;
            }
            let stmt = self.parse_stmt_group(&group.items, group.span);
            if idx == last_idx
                && let Some(expr_id) = self.take_tail(&stmt)
            {
                tail = Some(expr_id);
                continue;
            }
            stmts.push(stmt);
        }
        self.ambient.pop();
        self.expr(ExprKind::Block { stmts, tail, span })
    }

    fn take_tail(&self, stmt: &Stmt<ExprId>) -> Option<ExprId> {
        let Stmt::Expr { expr, .. } = stmt else {
            return None;
        };
        self.expr_is_tailable(*expr).then_some(*expr)
    }

    pub(super) fn parse_block_vec(&mut self, span: Span, items: Vec<Vec<ShrubId>>) -> ExprId {
        let groups = items
            .into_iter()
            .map(|items| {
                let gspan = self.span_of_items(&items, span);
                Group { items, span: gspan }
            })
            .collect::<Vec<_>>();
        self.parse_block_groups(span, &groups)
    }

    pub(super) fn expr_is_tailable(&self, id: ExprId) -> bool {
        !matches!(
            self.unit.exprs[id].kind,
            ExprKind::Return { .. } | ExprKind::Assign { .. } | ExprKind::Error { .. }
        )
    }

    pub(super) fn parse_stmt_group(&mut self, items: &[ShrubId], span: Span) -> Stmt<ExprId> {
        if items.is_empty() {
            return Stmt::Expr {
                expr: self.error_expr(span),
                span,
            };
        }
        if self.decl_head(items).is_some() {
            let item = self.parse_static_decl(items, span);
            return Stmt::Item {
                item: Box::new(item),
                span,
            };
        }
        if self.has_top_level_token(items, TokenKind::ColonEq) {
            return self.parse_colon_eq_bind(items, span);
        }
        if self.looks_like_typed_binding(items) {
            return self.parse_typed_bind(items, span);
        }
        self.parse_expr_stmt(items, span)
    }

    fn has_top_level_token(&self, items: &[ShrubId], kind: TokenKind) -> bool {
        items.iter().any(|&id| self.atom_kind(id) == Some(kind))
    }

    fn looks_like_typed_binding(&self, items: &[ShrubId]) -> bool {
        let offset = usize::from(
            items
                .first()
                .and_then(|&id| self.ident_symbol(id))
                .is_some_and(|sym| self.interner.resolve(sym) == "mut"),
        );
        matches!(
            items.get(offset).and_then(|&id| self.atom_kind(id)),
            Some(TokenKind::Ident(_))
        ) && matches!(
            items.get(offset + 1).and_then(|&id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) && self.has_top_level_token(items, TokenKind::Eq)
    }

    fn parse_colon_eq_bind(&mut self, items: &[ShrubId], span: Span) -> Stmt<ExprId> {
        let mut cur = Cursor::new(items);
        let parsed_pat = self.parse_pattern(&mut cur);
        self.skip_commas(&mut cur);
        if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::ColonEq)
        ) {
            cur.next();
        } else {
            let s = self.cursor_span(&cur, span);
            self.diag(s, "expected `:=` in binding");
        }
        let value = self.parse_initializer(&mut cur, span);
        self.activate_pending(&parsed_pat.binders);
        Stmt::Bind {
            pat: parsed_pat.id,
            ty: None,
            value,
            span,
        }
    }

    fn parse_typed_bind(&mut self, items: &[ShrubId], span: Span) -> Stmt<ExprId> {
        let mut cur = Cursor::new(items);
        let parsed_pat = self.parse_pattern(&mut cur);
        if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) {
            cur.next();
        }
        let ty = self.parse_type(&mut cur);
        if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Eq)
        ) {
            cur.next();
        } else {
            let s = self.cursor_span(&cur, span);
            self.diag(s, "expected `=` in typed binding");
        }
        let value = self.parse_initializer(&mut cur, span);
        self.activate_pending(&parsed_pat.binders);
        Stmt::Bind {
            pat: parsed_pat.id,
            ty: Some(ty),
            value,
            span,
        }
    }

    fn parse_initializer(&mut self, cur: &mut Cursor, span: Span) -> ExprId {
        let value = if cur.at_end() {
            self.diag(span, "binding is missing an initializer");
            self.error_expr(span)
        } else {
            self.parse_expr_bp(cur, 0)
        };
        if !cur.at_end() {
            let s = self.cursor_span(cur, span);
            self.diag(s, "unexpected token after binding initializer");
        }
        value
    }

    fn parse_expr_stmt(&mut self, items: &[ShrubId], span: Span) -> Stmt<ExprId> {
        let mut cur = Cursor::new(items);
        let expr = self.parse_expr_bp(&mut cur, 0);
        if !cur.at_end() {
            let s = self.cursor_span(&cur, span);
            self.diag(s, "unexpected token after expression");
        }
        Stmt::Expr { expr, span }
    }
}
