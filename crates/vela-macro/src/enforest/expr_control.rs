//! Control-flow expression forms (`if`, `match`, `fn` lambdas).

use vela_ast::{ExprId, ExprKind, MatchArm};
use vela_base::Span;
use vela_lexer::TokenKind;
use vela_shrubbery::{Delimiter, Group, ShrubId};

use super::Enforester;
use super::syntax::Cursor;

impl<'a> Enforester<'a> {
    pub(super) fn parse_if(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let cond = if cur.at_end() {
            self.diag(span, "expected condition after `if`");
            self.error_expr(span)
        } else {
            self.parse_expr_bp(cur, 0)
        };
        let then_branch = self.parse_if_branch(span, cur, "`if` condition");
        let else_branch = self.parse_optional_else(cur);
        let end_span = else_branch.map_or_else(
            || self.unit.exprs[then_branch].span(),
            |e| self.unit.exprs[e].span(),
        );
        self.expr(ExprKind::If {
            cond,
            then_branch,
            else_branch,
            span: self.merge_span(span, end_span),
        })
    }

    fn parse_if_branch(&mut self, span: Span, cur: &mut Cursor, what: &str) -> ExprId {
        match cur.peek().and_then(|id| self.delimited_parts(id)) {
            Some((Delimiter::Brace, groups, bspan)) => {
                cur.next();
                self.parse_block_groups(bspan, &groups)
            }
            Some(_) => {
                let id = cur.next().unwrap_or_else(|| panic!("peeked item vanished"));
                let s = self.shrub_span(id);
                self.diag(s, format!("expected braced block after {what}"));
                self.error_expr(s)
            }
            None => {
                let s = self.cursor_span(cur, span);
                self.diag(s, format!("expected braced block after {what}"));
                self.error_expr(s)
            }
        }
    }

    fn parse_optional_else(&mut self, cur: &mut Cursor) -> Option<ExprId> {
        let id = cur.peek()?;
        if !self.is_ident(id, "else") {
            return None;
        }
        let else_span = self.shrub_span(id);
        cur.next();
        let Some(next_id) = cur.peek() else {
            self.diag(else_span, "expected expression after `else`");
            return Some(self.error_expr(else_span));
        };
        if self.is_ident(next_id, "if") {
            let if_span = self.shrub_span(next_id);
            cur.next();
            return Some(self.parse_if(if_span, cur));
        }
        if let Some((Delimiter::Brace, groups, bspan)) = self.delimited_parts(next_id) {
            cur.next();
            return Some(self.parse_block_groups(bspan, &groups));
        }
        let s = self.shrub_span(next_id);
        self.diag(s, "expected braced block or `if` after `else`");
        Some(self.error_expr(s))
    }

    pub(super) fn parse_match(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let scrutinee = if cur.at_end() {
            self.diag(span, "expected scrutinee after `match`");
            self.error_expr(span)
        } else {
            self.parse_expr_bp(cur, 0)
        };
        let Some(body_id) = cur.next() else {
            self.diag(span, "expected match arms");
            return self.expr(ExprKind::Match {
                scrutinee,
                arms: Vec::new(),
                span,
            });
        };
        let Some((Delimiter::Brace, groups, body_span)) = self.delimited_parts(body_id) else {
            self.diag(self.shrub_span(body_id), "expected braced match arms");
            return self.expr(ExprKind::Match {
                scrutinee,
                arms: Vec::new(),
                span,
            });
        };
        let arms = groups
            .iter()
            .filter_map(|group| self.parse_match_arm(group))
            .collect();
        self.expr(ExprKind::Match {
            scrutinee,
            arms,
            span: self.merge_span(span, body_span),
        })
    }

    fn parse_match_arm(&mut self, group: &Group<ShrubId>) -> Option<MatchArm<ExprId>> {
        let mut acur = Cursor::new(&group.items);
        if acur.at_end() {
            return None;
        }
        let arm_scope = self.fresh_scope();
        self.ambient.push(arm_scope);
        let parsed_pat = self.parse_pattern(&mut acur);
        self.activate_pending(&parsed_pat.binders);
        self.skip_commas(&mut acur);
        if matches!(
            acur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::FatArrow)
        ) {
            acur.next();
        } else {
            let s = self.cursor_span(&acur, group.span);
            self.diag(s, "expected `=>` in match arm");
        }
        let body = if acur.at_end() {
            self.diag(group.span, "match arm is missing a body");
            self.error_expr(group.span)
        } else {
            let expr = self.parse_expr_bp(&mut acur, 0);
            if !acur.at_end() {
                let s = self.cursor_span(&acur, group.span);
                self.diag(s, "unexpected token in match arm");
            }
            expr
        };
        self.ambient.pop();
        Some(MatchArm {
            pat: parsed_pat.id,
            body,
            span: group.span,
        })
    }

    pub(super) fn parse_while(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let cond = if cur.at_end() {
            self.diag(span, "expected condition after `while`");
            self.error_expr(span)
        } else {
            self.parse_expr_bp(cur, 0)
        };
        let body = self.parse_if_branch(span, cur, "`while` condition");
        let end = self.unit.exprs[body].span();
        self.expr(ExprKind::While {
            cond,
            body,
            span: self.merge_span(span, end),
        })
    }

    pub(super) fn parse_loop(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let body = self.parse_if_branch(span, cur, "`loop`");
        let end = self.unit.exprs[body].span();
        self.expr(ExprKind::Loop {
            body,
            span: self.merge_span(span, end),
        })
    }

    pub(super) fn parse_for(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let loop_scope = self.fresh_scope();
        self.ambient.push(loop_scope);
        let parsed = self.parse_pattern(cur);
        if cur.peek().is_some_and(|id| self.is_ident(id, "in")) {
            cur.next();
        } else {
            let s = self.cursor_span(cur, span);
            self.diag(s, "expected `in` after `for` pattern");
        }
        let iter = if cur.at_end() {
            self.diag(span, "expected iterable expression after `in`");
            self.error_expr(span)
        } else {
            self.parse_expr_bp(cur, 0)
        };
        self.activate_pending(&parsed.binders);
        let body = self.parse_if_branch(span, cur, "`for`");
        self.ambient.pop();
        let end = self.unit.exprs[body].span();
        self.expr(ExprKind::For {
            pat: parsed.id,
            iter,
            body,
            span: self.merge_span(span, end),
        })
    }

    pub(super) fn parse_lambda(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let parts = self.parse_fn_parts(cur, span);
        let body = parts.body.unwrap_or_else(|| self.error_expr(parts.span));
        self.expr(ExprKind::Lambda {
            params: parts.params,
            ret: parts.ret,
            body,
            span: self.merge_span(span, parts.span),
        })
    }
}
