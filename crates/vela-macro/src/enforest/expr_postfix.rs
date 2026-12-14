//! Postfix expressions, parenthesized expressions, and record literals.

use vela_ast::{ExprId, ExprKind, FieldInit, Path};
use vela_base::Span;
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::Enforester;
use super::syntax::Cursor;

impl<'a> Enforester<'a> {
    pub(super) fn parse_paren_expr(&mut self, span: Span, groups: &[Group<ShrubId>]) -> ExprId {
        if groups.is_empty() {
            return self.expr(ExprKind::Unit { span });
        }
        if groups.len() == 1 {
            let mut cur = Cursor::new(&groups[0].items);
            let expr = self.parse_expr_bp(&mut cur, 0);
            if !cur.at_end() {
                let s = self.cursor_span(&cur, span);
                self.diag(s, "unexpected token in parenthesized expression");
            }
            return expr;
        }
        let elems = groups
            .iter()
            .map(|group| {
                let mut cur = Cursor::new(&group.items);
                let expr = self.parse_expr_bp(&mut cur, 0);
                if !cur.at_end() {
                    let s = self.cursor_span(&cur, group.span);
                    self.diag(s, "unexpected token in tuple element");
                }
                expr
            })
            .collect();
        self.expr(ExprKind::Tuple { elems, span })
    }

    pub(super) fn parse_record_lit(
        &mut self,
        path: Option<Path>,
        span: Span,
        groups: &[Group<ShrubId>],
    ) -> ExprId {
        let fields = groups
            .iter()
            .filter_map(|group| self.parse_record_field(group))
            .collect();
        self.expr(ExprKind::RecordLit { path, fields, span })
    }

    fn parse_record_field(&mut self, group: &Group<ShrubId>) -> Option<FieldInit<ExprId>> {
        let mut cur = Cursor::new(&group.items);
        self.skip_commas(&mut cur);
        let name_id = cur.next()?;
        let name = self.ident_symbol(name_id).or_else(|| {
            self.diag(self.shrub_span(name_id), "expected record field name");
            None
        })?;
        let name_span = self.shrub_span(name_id);
        let value = if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) {
            cur.next();
            self.parse_expr_bp(&mut cur, 0)
        } else {
            self.resolved_ident_at(name, name_id, name_span)
        };
        if !cur.at_end() {
            let s = self.cursor_span(&cur, group.span);
            self.diag(s, "unexpected token in record field");
        }
        let vspan = self.unit.exprs[value].span();
        Some(FieldInit {
            name,
            value,
            span: self.merge_span(name_span, vspan),
        })
    }

    pub(super) fn try_parse_postfix(&mut self, lhs: ExprId, cur: &mut Cursor) -> Option<ExprId> {
        let id = cur.peek()?;
        match self.shrub(id) {
            ShrubF::Delimited {
                delim: Delimiter::Paren,
                groups,
                span,
            } => Some(self.parse_postfix_call(lhs, &groups, span, cur)),
            ShrubF::Delimited {
                delim: Delimiter::Bracket,
                groups,
                span,
            } => Some(self.parse_postfix_index(lhs, &groups, span, cur)),
            ShrubF::Delimited {
                delim: Delimiter::RecordBrace,
                groups,
                span,
            } => Some(self.parse_postfix_record(lhs, &groups, span, cur)),
            ShrubF::Atom(tok) if tok.kind == TokenKind::Dot => {
                Some(self.parse_postfix_field(lhs, tok, cur))
            }
            _ => None,
        }
    }

    fn parse_postfix_call(
        &mut self,
        lhs: ExprId,
        groups: &[Group<ShrubId>],
        span: Span,
        cur: &mut Cursor,
    ) -> ExprId {
        cur.next();
        let args = groups
            .iter()
            .filter_map(|group| {
                let mut gcur = Cursor::new(&group.items);
                if gcur.at_end() {
                    return None;
                }
                let arg = self.parse_expr_bp(&mut gcur, 0);
                if !gcur.at_end() {
                    let s = self.cursor_span(&gcur, group.span);
                    self.diag(s, "unexpected token in argument");
                }
                Some(arg)
            })
            .collect();
        let span = self.merge_span(self.unit.exprs[lhs].span(), span);
        self.expr(ExprKind::Call {
            callee: lhs,
            args,
            span,
        })
    }

    fn parse_postfix_index(
        &mut self,
        lhs: ExprId,
        groups: &[Group<ShrubId>],
        span: Span,
        cur: &mut Cursor,
    ) -> ExprId {
        cur.next();
        let index = if let Some(group) = groups.first() {
            let mut gcur = Cursor::new(&group.items);
            self.parse_expr_bp(&mut gcur, 0)
        } else {
            self.diag(span, "empty index expression");
            self.error_expr(span)
        };
        let span = self.merge_span(self.unit.exprs[lhs].span(), span);
        self.expr(ExprKind::Index {
            target: lhs,
            index,
            span,
        })
    }

    fn parse_postfix_record(
        &mut self,
        lhs: ExprId,
        groups: &[Group<ShrubId>],
        span: Span,
        cur: &mut Cursor,
    ) -> ExprId {
        cur.next();
        let path = match &self.unit.exprs[lhs].kind {
            ExprKind::Ident {
                name,
                span: ident_span,
            } => Some(Path::single(*name, *ident_span)),
            ExprKind::Path { path, .. } => Some(path.clone()),
            _ => {
                self.diag(span, "nominal record literal requires a type path");
                None
            }
        };
        self.parse_record_lit(path, span, groups)
    }

    fn parse_postfix_field(&mut self, lhs: ExprId, dot: Token, cur: &mut Cursor) -> ExprId {
        cur.next();
        let Some(field_id) = cur.next() else {
            let s = self.cursor_span(cur, dot.span);
            self.diag(s, "expected field name after `.`");
            return self.error_expr(dot.span);
        };
        let Some(field) = self.ident_symbol(field_id) else {
            self.diag(self.shrub_span(field_id), "expected field name after `.`");
            return self.error_expr(dot.span);
        };
        let span = self.merge_span(self.unit.exprs[lhs].span(), self.shrub_span(field_id));
        self.expr(ExprKind::Field {
            target: lhs,
            field,
            span,
        })
    }
}
