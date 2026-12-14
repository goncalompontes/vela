//! Type-expression enforestation (binding space `type`).

use vela_ast::{RowField, TypeExprId, TypeExprKind};
use vela_base::{Span, Symbol};
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::Enforester;
use super::syntax::Cursor;
use crate::scope::BindingSpace;

enum RowEntry {
    Field(RowField<TypeExprId>),
    Rest(Symbol),
}

impl<'a> Enforester<'a> {
    pub(super) fn parse_type(&mut self, cur: &mut Cursor) -> TypeExprId {
        let Some(shrub_id) = cur.next() else {
            let span = self.cursor_span(cur, Span::dummy());
            self.diag(span, "expected type");
            return self.error_ty(span);
        };
        match self.shrub(shrub_id) {
            ShrubF::Error(span) => self.error_ty(span),
            ShrubF::Delimited {
                delim: Delimiter::Brace,
                groups,
                span,
            } => self.parse_record_type(&groups, span),
            ShrubF::Delimited {
                delim: Delimiter::Bracket,
                groups,
                span,
            } => self.parse_variant_type(&groups, span),
            ShrubF::Delimited {
                delim: Delimiter::Paren,
                groups,
                span,
            } => self.parse_paren_type(&groups, span),
            ShrubF::Delimited {
                delim: other, span, ..
            } => {
                self.diag(span, format!("unexpected delimiter in type: {other:?}"));
                self.error_ty(span)
            }
            ShrubF::Atom(tok) => self.parse_atom_type(tok, shrub_id, cur),
        }
    }

    fn parse_paren_type(&mut self, groups: &[Group<ShrubId>], span: Span) -> TypeExprId {
        if groups.is_empty() {
            return self.ty(TypeExprKind::Unit { span });
        }
        if groups.len() == 1 {
            let mut inner = Cursor::new(&groups[0].items);
            return self.parse_type(&mut inner);
        }
        let elems = groups
            .iter()
            .map(|group| {
                let mut gcur = Cursor::new(&group.items);
                self.parse_type(&mut gcur)
            })
            .collect();
        self.ty(TypeExprKind::Tuple { elems, span })
    }

    fn parse_record_type(&mut self, groups: &[Group<ShrubId>], span: Span) -> TypeExprId {
        let mut fields = Vec::new();
        let mut rest = None;
        for group in groups {
            match self.parse_row_entry(group) {
                Some(RowEntry::Field(field)) => fields.push(field),
                Some(RowEntry::Rest(name)) => rest = Some(name),
                None => {}
            }
        }
        self.ty(TypeExprKind::Record { fields, rest, span })
    }

    fn parse_row_entry(&mut self, group: &Group<ShrubId>) -> Option<RowEntry> {
        let mut cur = Cursor::new(&group.items);
        self.skip_commas(&mut cur);
        let first_id = cur.peek()?;
        if matches!(self.atom_kind(first_id), Some(TokenKind::DotDot)) {
            cur.next();
            let name = cur.next().and_then(|id| self.ident_symbol(id));
            return name.map(RowEntry::Rest);
        }
        let name_id = cur.next()?;
        let Some(name) = self.ident_symbol(name_id) else {
            self.diag(group.span, "expected field name in record type");
            return None;
        };
        if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) {
            cur.next();
        } else {
            self.diag(group.span, "expected `:` after record type field");
            return None;
        }
        let ty = self.parse_type(&mut cur);
        Some(RowEntry::Field(RowField {
            name,
            ty,
            span: group.span,
        }))
    }

    fn parse_variant_type(&mut self, groups: &[Group<ShrubId>], span: Span) -> TypeExprId {
        let (variants, rest) = self.parse_variant_fields(groups, span);
        self.ty(TypeExprKind::Variant {
            variants,
            rest,
            span,
        })
    }

    fn parse_atom_type(
        &mut self,
        tok: Token,
        shrub_id: vela_shrubbery::ShrubId,
        cur: &mut Cursor,
    ) -> TypeExprId {
        match tok.kind {
            TokenKind::Amp => self.parse_amp_type(tok, cur),
            TokenKind::Ident(sym) => self.parse_ident_type(tok, sym, shrub_id, cur),
            _ => {
                self.diag(tok.span, "unexpected token in type");
                self.error_ty(tok.span)
            }
        }
    }

    fn parse_amp_type(&mut self, tok: Token, cur: &mut Cursor) -> TypeExprId {
        let mutable = cur.peek().is_some_and(|id| self.is_ident(id, "mut"));
        if mutable {
            cur.next();
        }
        let inner = self.parse_type(cur);
        let span = self.merge_span(tok.span, self.unit.types[inner].span());
        self.ty(TypeExprKind::Ref {
            mutable,
            origin: None,
            inner,
            span,
        })
    }

    fn parse_ident_type(
        &mut self,
        tok: Token,
        sym: Symbol,
        shrub_id: vela_shrubbery::ShrubId,
        cur: &mut Cursor,
    ) -> TypeExprId {
        let text = self.interner.resolve(sym).to_string();
        match text.as_str() {
            "fn" => self.parse_fn_type(tok, cur),
            "ref" | "mut" => self.parse_ref_keyword_type(tok, text == "mut", cur),
            _ => {
                if let Some(macro_id) = self.resolve_macro(BindingSpace::Type, shrub_id, sym) {
                    return self.expand_macro_ty(macro_id, tok.span, cur);
                }
                let args = self.parse_type_args(tok.span, cur);
                let span = args.last().map_or(tok.span, |last| {
                    self.merge_span(tok.span, self.unit.types[*last].span())
                });
                self.ty(TypeExprKind::Named {
                    name: sym,
                    args,
                    span,
                })
            }
        }
    }

    fn parse_fn_type(&mut self, tok: Token, cur: &mut Cursor) -> TypeExprId {
        let _ = self.parse_type_params_cursor(cur);
        let params = self.parse_fn_type_params(cur);
        let ret = if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Arrow)
        ) {
            cur.next();
            Some(self.parse_type(cur))
        } else {
            None
        };
        let end = ret.map_or(tok.span, |ty| self.unit.types[ty].span());
        self.ty(TypeExprKind::Fn {
            params,
            ret,
            span: self.merge_span(tok.span, end),
        })
    }

    fn parse_fn_type_params(&mut self, cur: &mut Cursor) -> Vec<TypeExprId> {
        let Some(id) = cur.next() else {
            return Vec::new();
        };
        let Some((Delimiter::Paren, groups, _)) = self.delimited_parts(id) else {
            self.diag(self.shrub_span(id), "expected parameter list in fn type");
            return Vec::new();
        };
        groups
            .iter()
            .filter_map(|group| {
                let mut gcur = Cursor::new(&group.items);
                (!gcur.at_end()).then(|| self.parse_type(&mut gcur))
            })
            .collect()
    }

    fn parse_ref_keyword_type(
        &mut self,
        tok: Token,
        mutable: bool,
        cur: &mut Cursor,
    ) -> TypeExprId {
        let mut origin = None;
        if let Some(id) = cur.peek()
            && let Some((Delimiter::Paren, groups, _)) = self.delimited_parts(id)
        {
            cur.next();
            origin = groups
                .first()
                .and_then(|group| group.items.first())
                .and_then(|&origin_id| self.ident_symbol(origin_id));
        }
        let inner = self.parse_type(cur);
        let span = self.merge_span(tok.span, self.unit.types[inner].span());
        self.ty(TypeExprKind::Ref {
            mutable,
            origin,
            inner,
            span,
        })
    }

    fn parse_type_args(&mut self, span: Span, cur: &mut Cursor) -> Vec<TypeExprId> {
        if !matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Lt)
        ) {
            return Vec::new();
        }
        cur.next();
        let mut args = Vec::new();
        loop {
            self.skip_commas(cur);
            match cur.peek().and_then(|id| self.atom_kind(id)) {
                Some(TokenKind::Gt) => {
                    cur.next();
                    break;
                }
                None => {
                    self.diag(span, "unterminated generic argument list");
                    break;
                }
                _ => args.push(self.parse_type(cur)),
            }
        }
        args
    }
}
