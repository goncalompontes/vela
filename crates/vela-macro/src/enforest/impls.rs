//! `impl` block parsing.

use vela_ast::{ImplDecl, Item, TypeExprKind};
use vela_base::Span;
use vela_shrubbery::{Delimiter, ShrubId};

use super::Enforester;
use super::syntax::Cursor;

impl<'a> Enforester<'a> {
    pub(super) fn is_impl_group(&self, items: &[ShrubId]) -> bool {
        let mut idx = 0;
        if let Some(&first) = items.first()
            && let Some(sym) = self.ident_symbol(first)
            && self.interner.resolve(sym) == "pub"
        {
            idx = 1;
        }
        items
            .get(idx)
            .and_then(|&id| self.ident_symbol(id))
            .is_some_and(|sym| self.interner.resolve(sym) == "impl")
    }

    pub(super) fn parse_impl_decl(&mut self, items: &[ShrubId], group_span: Span) -> Item {
        let mut cur = Cursor::new(items);
        let mut is_pub = false;
        if cur
            .peek()
            .and_then(|id| self.ident_symbol(id))
            .is_some_and(|sym| self.interner.resolve(sym) == "pub")
        {
            is_pub = true;
            cur.next();
        }
        let Some(impl_id) = cur.next() else {
            return self.error_impl(group_span);
        };
        let start_span = self.shrub_span(impl_id);
        let type_params = self.parse_type_params_cursor(&mut cur);
        let first = if cur.at_end() {
            self.diag(start_span, "expected trait or type after `impl`");
            self.error_ty(start_span)
        } else {
            self.parse_type(&mut cur)
        };
        let (trait_path, self_ty) = if cur.peek().is_some_and(|id| self.is_ident(id, "for")) {
            cur.next();
            let trait_path = if let TypeExprKind::Named { path, .. } = &self.unit.types[first].kind
            {
                Some(path.clone())
            } else {
                self.diag(
                    self.unit.types[first].span(),
                    "expected a trait path before `for`",
                );
                None
            };
            let self_ty = if cur.at_end() {
                self.diag(
                    self.unit.types[first].span(),
                    "expected self type after `for`",
                );
                self.error_ty(self.unit.types[first].span())
            } else {
                self.parse_type(&mut cur)
            };
            (trait_path, self_ty)
        } else {
            (None, first)
        };
        let where_bounds = self.parse_where_bounds(&mut cur);
        let (members, end_span) = self.parse_impl_body(&mut cur, group_span);
        Item::Impl(ImplDecl {
            type_params,
            trait_path,
            self_ty,
            where_bounds,
            members,
            is_pub,
            span: self.merge_span(start_span, end_span),
        })
    }

    fn parse_impl_body(
        &mut self,
        cur: &mut Cursor,
        fallback: Span,
    ) -> (Vec<vela_ast::FnDecl>, Span) {
        let Some(body_id) = cur.next() else {
            self.diag(fallback, "impl block is missing a body");
            return (Vec::new(), fallback);
        };
        let Some((Delimiter::Brace, groups, body_span)) = self.delimited_parts(body_id) else {
            self.diag(self.shrub_span(body_id), "impl body must be a braced group");
            return (Vec::new(), fallback);
        };
        let normalized = self.normalize_type_groups(&groups);
        let mut members = Vec::new();
        for group in &normalized {
            if let Some(expanded) = self.try_expand_item_macro_groups(&group.items) {
                for items in expanded {
                    let span = self.span_of_items(&items, group.span);
                    match self.parse_static_decl(&items, span) {
                        Item::Fn(decl) => members.push(decl),
                        _ => self.diag(span, "impl body expects `name :: fn ...` methods"),
                    }
                }
                continue;
            }
            match self.parse_static_decl(&group.items, group.span) {
                Item::Fn(decl) => members.push(decl),
                _ => self.diag(group.span, "impl body expects `name :: fn ...` methods"),
            }
        }
        (members, body_span)
    }

    fn error_impl(&self, span: Span) -> Item {
        Item::Error { name: None, span }
    }
}
