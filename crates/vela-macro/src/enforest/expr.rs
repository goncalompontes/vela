//! Pratt expression enforestation: prefix parsing and infix dispatch.

use vela_ast::{ExprId, ExprKind, Literal, Path, UnOp};
use vela_base::Span;
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::Enforester;
use super::ops::TokenKindExt;
use super::syntax::Cursor;
use crate::scope::BindingSpace;

impl<'a> Enforester<'a> {
    pub(super) fn parse_expr_bp(&mut self, cur: &mut Cursor, min_bp: u8) -> ExprId {
        let mut lhs = self.parse_prefix(cur);
        loop {
            if let Some(next) = self.try_parse_postfix(lhs, cur) {
                lhs = next;
                continue;
            }
            let Some(next) = self.try_parse_infix(lhs, cur, min_bp) else {
                break;
            };
            lhs = next;
        }
        lhs
    }

    fn try_parse_infix(&mut self, lhs: ExprId, cur: &mut Cursor, min_bp: u8) -> Option<ExprId> {
        let id = cur.peek()?;
        let tok = self.atom_token(id)?;
        if let TokenKind::Ident(sym) = tok.kind
            && self.interner.resolve(sym) == "as"
        {
            if 9 < min_bp {
                return None;
            }
            cur.next();
            let ty = self.parse_type(cur);
            let span = self.merge_span(self.unit.exprs[lhs].span(), self.unit.types[ty].span());
            return Some(self.expr(ExprKind::Cast {
                operand: lhs,
                ty,
                span,
            }));
        }
        if let Some((op, bp)) = tok.kind.assign_op() {
            if bp < min_bp {
                return None;
            }
            cur.next();
            let rhs = self.parse_expr_bp(cur, bp);
            let span = self.merge_span(self.unit.exprs[lhs].span(), self.unit.exprs[rhs].span());
            return Some(self.expr(ExprKind::Assign {
                target: lhs,
                op,
                value: rhs,
                span,
            }));
        }
        let (op, bp) = tok.kind.bin_op()?;
        if bp < min_bp {
            return None;
        }
        cur.next();
        let rhs = self.parse_expr_bp(cur, bp + 1);
        let span = self.merge_span(self.unit.exprs[lhs].span(), self.unit.exprs[rhs].span());
        Some(self.expr(ExprKind::Binary { op, lhs, rhs, span }))
    }

    fn parse_prefix(&mut self, cur: &mut Cursor) -> ExprId {
        let Some(shrub_id) = cur.next() else {
            let span = self.cursor_span(cur, Span::dummy());
            self.diag(span, "expected expression");
            return self.error_expr(span);
        };
        match self.shrub(shrub_id) {
            ShrubF::Error(span) => self.error_expr(span),
            ShrubF::Delimited {
                delim,
                groups,
                span,
            } => self.parse_delimited_prefix(delim, &groups, span),
            ShrubF::Atom(tok) => self.parse_atom_prefix(tok, shrub_id, cur),
        }
    }

    fn parse_delimited_prefix(
        &mut self,
        delim: Delimiter,
        groups: &[Group<ShrubId>],
        span: Span,
    ) -> ExprId {
        match delim {
            Delimiter::Brace => self.parse_block_groups(span, groups),
            Delimiter::RecordBrace => self.parse_record_lit(None, span, groups),
            Delimiter::Paren => self.parse_paren_expr(span, groups),
            Delimiter::Bracket => self.parse_array_lit(groups, span),
        }
    }

    fn parse_atom_prefix(&mut self, tok: Token, shrub_id: ShrubId, cur: &mut Cursor) -> ExprId {
        match tok.kind {
            TokenKind::Int(value) => self.literal(Literal::Int(value), tok.span),
            TokenKind::Float(sym) => self.literal(Literal::Float(sym), tok.span),
            TokenKind::String(sym) => self.literal(Literal::String(sym), tok.span),
            TokenKind::Char(ch) => self.literal(Literal::Char(ch), tok.span),
            TokenKind::Minus | TokenKind::Bang => self.parse_unary(tok, cur),
            TokenKind::Star => self.parse_deref(tok, cur),
            TokenKind::Amp => self.parse_borrow(tok, cur),
            TokenKind::Ident(sym) => self.parse_ident_prefix(tok, sym, shrub_id, cur),
            _ => {
                self.diag(tok.span, "unexpected token in expression");
                self.error_expr(tok.span)
            }
        }
    }

    fn literal(&mut self, value: Literal, span: Span) -> ExprId {
        self.expr(ExprKind::Literal { value, span })
    }

    fn parse_unary(&mut self, tok: Token, cur: &mut Cursor) -> ExprId {
        let op = if tok.kind == TokenKind::Minus {
            UnOp::Neg
        } else {
            UnOp::Not
        };
        let operand = self.parse_expr_bp(cur, 8);
        let span = self.merge_span(tok.span, self.unit.exprs[operand].span());
        self.expr(ExprKind::Unary { op, operand, span })
    }

    fn parse_deref(&mut self, tok: Token, cur: &mut Cursor) -> ExprId {
        let operand = self.parse_expr_bp(cur, 8);
        let span = self.merge_span(tok.span, self.unit.exprs[operand].span());
        self.expr(ExprKind::Unary {
            op: UnOp::Deref,
            operand,
            span,
        })
    }

    fn parse_array_lit(&mut self, groups: &[Group<ShrubId>], span: Span) -> ExprId {
        let elems = groups
            .iter()
            .filter_map(|group| {
                let mut cur = Cursor::new(&group.items);
                if cur.at_end() {
                    return None;
                }
                let expr = self.parse_expr_bp(&mut cur, 0);
                if !cur.at_end() {
                    let s = self.cursor_span(&cur, group.span);
                    self.diag(s, "unexpected token in array element");
                }
                Some(expr)
            })
            .collect();
        self.expr(ExprKind::Array { elems, span })
    }

    fn parse_borrow(&mut self, tok: Token, cur: &mut Cursor) -> ExprId {
        let mutable = cur.peek().is_some_and(|id| self.is_ident(id, "mut"));
        if mutable {
            cur.next();
        }
        let operand = self.parse_expr_bp(cur, 8);
        let span = self.merge_span(tok.span, self.unit.exprs[operand].span());
        self.expr(ExprKind::Borrow {
            mutable,
            operand,
            span,
        })
    }

    fn parse_ident_prefix(
        &mut self,
        tok: Token,
        sym: vela_base::Symbol,
        shrub_id: ShrubId,
        cur: &mut Cursor,
    ) -> ExprId {
        let text = self.interner.resolve(sym).to_string();
        match text.as_str() {
            "true" | "false" => self.literal(Literal::Bool(text == "true"), tok.span),
            "if" => self.parse_if(tok.span, cur),
            "match" => self.parse_match(tok.span, cur),
            "return" => self.parse_return(tok.span, cur),
            "fn" => self.parse_lambda(tok.span, cur),
            "while" => self.parse_while(tok.span, cur),
            "loop" => self.parse_loop(tok.span, cur),
            "for" => self.parse_for(tok.span, cur),
            "break" => self.parse_break(tok.span, cur),
            "continue" => self.expr(ExprKind::Continue { span: tok.span }),
            "ref" | "mut" => {
                let operand = self.parse_expr_bp(cur, 8);
                let span = self.merge_span(tok.span, self.unit.exprs[operand].span());
                self.expr(ExprKind::Borrow {
                    mutable: text == "mut",
                    operand,
                    span,
                })
            }
            _ => {
                let has_path = matches!(
                    cur.peek().and_then(|id| self.atom_kind(id)),
                    Some(TokenKind::ColonColon)
                );
                if !has_path
                    && let Some(macro_id) = self.resolve_macro(BindingSpace::Expr, shrub_id, sym)
                {
                    return self.expand_macro_expr(macro_id, tok.span, cur);
                }
                if has_path {
                    return self.parse_path_expr(tok, sym, cur);
                }
                self.resolved_ident_at(sym, shrub_id, tok.span)
            }
        }
    }

    fn parse_path_expr(
        &mut self,
        tok: Token,
        first: vela_base::Symbol,
        cur: &mut Cursor,
    ) -> ExprId {
        let mut segments = vec![first];
        while matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::ColonColon)
        ) {
            cur.next();
            let Some(next_id) = cur.next() else {
                self.diag(tok.span, "expected path segment after `::`");
                break;
            };
            let Some(next) = self.ident_symbol(next_id) else {
                self.diag(self.shrub_span(next_id), "expected name after `::`");
                break;
            };
            segments.push(next);
        }
        let span = self.cursor_span(cur, tok.span);
        self.expr(ExprKind::Path {
            path: Path::new(segments, span),
            span,
        })
    }

    fn parse_break(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let has_value = cur.peek().is_some_and(|id| self.starts_expr_item(id));
        let value = has_value.then(|| self.parse_expr_bp(cur, 0));
        let end = value.map_or(span, |v| self.unit.exprs[v].span());
        self.expr(ExprKind::Break {
            value,
            span: self.merge_span(span, end),
        })
    }

    fn parse_return(&mut self, span: Span, cur: &mut Cursor) -> ExprId {
        let has_value = cur.peek().is_some_and(|id| self.starts_expr_item(id));
        let value = has_value.then(|| self.parse_expr_bp(cur, 0));
        let end = value.map_or(span, |v| self.unit.exprs[v].span());
        self.expr(ExprKind::Return {
            value,
            span: self.merge_span(span, end),
        })
    }

    fn starts_expr_item(&self, id: ShrubId) -> bool {
        match self.shrub(id) {
            ShrubF::Delimited { .. } => true,
            ShrubF::Error(_) => false,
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
}
