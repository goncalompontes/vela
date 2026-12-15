//! Module declarations (`name :: mod`) and `use` imports.

use vela_ast::{Item, ModDecl, Path, UseDecl, UseItem};
use vela_base::{Span, Symbol};
use vela_lexer::TokenKind;
use vela_shrubbery::{Delimiter, Group, ShrubId};

use super::Enforester;
use super::predeclare::DeclHead;
use super::syntax::Cursor;

impl<'a> Enforester<'a> {
    pub(super) fn parse_mod_decl(
        &mut self,
        head: &DeclHead,
        cur: &mut Cursor,
        group_span: Span,
    ) -> Item {
        let start_span = self.shrub_span(head.name_id);
        if let Some(id) = cur.peek() {
            if let Some((Delimiter::Brace, groups, body_span)) = self.delimited_parts(id) {
                cur.next();
                let items = self.parse_module_body(&groups);
                return Item::Mod(ModDecl {
                    name: head.name,
                    is_pub: head.is_pub,
                    items,
                    file: None,
                    span: self.merge_span(start_span, body_span),
                });
            }
            if let Some(token) = self.atom_token(id)
                && let TokenKind::String(file) = token.kind
            {
                cur.next();
                return Item::Mod(ModDecl {
                    name: head.name,
                    is_pub: head.is_pub,
                    items: Vec::new(),
                    file: Some(file),
                    span: self.merge_span(start_span, token.span),
                });
            }
            self.diag(self.shrub_span(id), "expected module body or file path");
        }
        let _ = group_span;
        Item::Mod(ModDecl {
            name: head.name,
            is_pub: head.is_pub,
            items: Vec::new(),
            file: None,
            span: start_span,
        })
    }

    fn parse_module_body(&mut self, groups: &[Group<ShrubId>]) -> Vec<Item> {
        let module_scope = self.fresh_scope();
        self.ambient.push(module_scope);
        let predecl = self.predeclare_groups(groups);
        let mut items = Vec::new();
        for (idx, group) in groups.iter().enumerate() {
            items.extend(self.lower_top_groups(idx, group, &predecl));
        }
        self.ambient.pop();
        items
    }

    pub(super) fn is_use_group(&self, items: &[ShrubId]) -> bool {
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
            .is_some_and(|sym| self.interner.resolve(sym) == "use")
    }

    pub(super) fn parse_use_decl(&mut self, items: &[ShrubId], group_span: Span) -> Item {
        let mut cur = Cursor::new(items);
        self.consume_pub(&mut cur);
        let Some(use_id) = cur.next() else {
            return Item::Error {
                name: None,
                span: group_span,
            };
        };
        let start_span = self.shrub_span(use_id);
        let (mut segments, last_span) = self.parse_use_prefix(&mut cur, group_span, start_span);
        let alias = self.parse_use_alias(&mut cur);
        let mut use_items = Vec::new();
        let mut span = self.merge_span(start_span, last_span);
        let prefix = if let Some(next_id) = cur.peek()
            && let Some((Delimiter::RecordBrace, groups, group_span)) =
                self.delimited_parts(next_id)
        {
            cur.next();
            for group in &groups {
                if let Some(item) = self.parse_use_item(group) {
                    use_items.push(item);
                }
            }
            span = self.merge_span(span, group_span);
            Path::new(segments, self.merge_span(start_span, last_span))
        } else {
            let last = segments
                .pop()
                .unwrap_or_else(|| self.interner.intern("missing"));
            use_items.push(UseItem {
                name: last,
                alias,
                span: last_span,
            });
            Path::new(segments, self.merge_span(start_span, last_span))
        };
        if !cur.at_end() {
            let s = self.cursor_span(&cur, group_span);
            self.diag(s, "unexpected token in use declaration");
        }
        Item::Use(UseDecl {
            prefix,
            items: use_items,
            span,
        })
    }

    fn consume_pub(&self, cur: &mut Cursor) {
        if cur
            .peek()
            .and_then(|id| self.ident_symbol(id))
            .is_some_and(|sym| self.interner.resolve(sym) == "pub")
        {
            cur.next();
        }
    }

    fn parse_use_prefix(
        &mut self,
        cur: &mut Cursor,
        group_span: Span,
        start_span: Span,
    ) -> (Vec<Symbol>, Span) {
        let Some(first_id) = cur.next() else {
            self.diag(group_span, "expected path after `use`");
            return (Vec::new(), start_span);
        };
        let Some(first) = self.ident_symbol(first_id) else {
            self.diag(
                self.shrub_span(first_id),
                "expected module or item name after `use`",
            );
            return (Vec::new(), start_span);
        };
        let mut segments = vec![first];
        let mut last_span = self.shrub_span(first_id);
        while matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::ColonColon)
        ) {
            cur.next();
            let Some(next_id) = cur.next() else {
                self.diag(last_span, "expected path segment after `::`");
                break;
            };
            let Some(next) = self.ident_symbol(next_id) else {
                self.diag(self.shrub_span(next_id), "expected name after `::`");
                break;
            };
            segments.push(next);
            last_span = self.shrub_span(next_id);
        }
        (segments, last_span)
    }

    fn parse_use_alias(&mut self, cur: &mut Cursor) -> Option<Symbol> {
        if !cur.peek().is_some_and(|id| self.is_ident(id, "as")) {
            return None;
        }
        cur.next();
        let alias_id = cur.next()?;
        self.ident_symbol(alias_id)
    }

    fn parse_use_item(&mut self, group: &Group<ShrubId>) -> Option<UseItem> {
        let mut cur = Cursor::new(&group.items);
        self.skip_commas(&mut cur);
        let name_id = cur.next()?;
        let name = self.ident_symbol(name_id)?;
        let alias = self.parse_use_alias(&mut cur);
        if !cur.at_end() {
            let s = self.cursor_span(&cur, group.span);
            self.diag(s, "unexpected token in use item");
        }
        Some(UseItem {
            name,
            alias,
            span: group.span,
        })
    }
}
