//! Static declaration parsing (`::` bindings) into AST items.

use vela_ast::TypeExprId;
use vela_ast::{
    AliasDecl, ComptimeDecl, DataDecl, DataKind, FnDecl, Item, RecordFieldDecl, TraitDecl,
    TraitMember, VariantField,
};
use vela_base::{Span, Symbol};
use vela_lexer::TokenKind;
use vela_shrubbery::{Delimiter, Group, ShrubId};

use super::Enforester;
use super::predeclare::DeclHead;
use super::syntax::Cursor;

impl<'a> Enforester<'a> {
    pub(super) fn parse_static_decl(&mut self, items: &[ShrubId], group_span: Span) -> Item {
        let Some(head) = self.decl_head(items) else {
            return Item::Error {
                name: None,
                span: group_span,
            };
        };
        let kind_name = self.interner.resolve(head.kind).to_string();
        let mut cur = Cursor::new(items.get(head.kind_pos..).unwrap_or_default());
        match kind_name.as_str() {
            "macro" => self.build_macro_def(items, &head, group_span).map_or(
                Item::Error {
                    name: Some(head.name),
                    span: group_span,
                },
                |(_, item)| item,
            ),
            "fn" => self.parse_fn_decl(&head, &mut cur, items, group_span),
            "data" => self.parse_data_decl(&head, &mut cur, group_span),
            "alias" => self.parse_alias_decl(&head, &mut cur, group_span),
            "trait" => self.parse_trait_decl(&head, &mut cur, group_span),
            "comptime" => self.parse_comptime_decl(&head, &mut cur, group_span),
            "mod" => self.parse_mod_decl(&head, &mut cur, group_span),
            _ => {
                self.diag(
                    group_span,
                    format!("unknown declaration kind `{kind_name}`"),
                );
                Item::Error {
                    name: Some(head.name),
                    span: group_span,
                }
            }
        }
    }

    fn parse_fn_decl(
        &mut self,
        head: &DeclHead,
        cur: &mut Cursor,
        items: &[ShrubId],
        group_span: Span,
    ) -> Item {
        let start_span = self.shrub_span(head.name_id);
        let parts = self.parse_fn_parts(cur, start_span);
        let more_tparams = parts.more_type_params;
        let params = parts.params;
        let ret = parts.ret;
        let where_bounds = parts.where_bounds;
        let body = parts.body;
        let end_span = parts.span;
        if !cur.at_end() {
            let span = self.cursor_span(cur, group_span);
            self.diag(span, "unexpected token after function body");
        }
        let mut type_params = head.type_params.clone();
        type_params.extend(more_tparams);
        let _ = items;
        Item::Fn(FnDecl {
            name: head.name,
            is_pub: head.is_pub,
            type_params,
            params,
            ret,
            where_bounds,
            body,
            span: self.merge_span(start_span, end_span),
        })
    }

    fn parse_data_decl(&mut self, head: &DeclHead, cur: &mut Cursor, group_span: Span) -> Item {
        let mut type_params = head.type_params.clone();
        type_params.extend(self.parse_type_params_cursor(cur));
        let Some(body_id) = cur.next() else {
            self.diag(group_span, "data declaration is missing a body");
            return self.empty_data_decl(head, type_params, group_span);
        };
        let Some((delim, groups, body_span)) = self.delimited_parts(body_id) else {
            self.diag(self.shrub_span(body_id), "data body must be a group");
            return self.empty_data_decl(head, type_params, group_span);
        };
        let kind = self.parse_data_kind(delim, &groups, body_span);
        Item::Data(DataDecl {
            name: head.name,
            is_pub: head.is_pub,
            attrs: head.attrs.clone(),
            type_params,
            kind,
            span: self.merge_span(self.shrub_span(head.name_id), body_span),
        })
    }

    fn empty_data_decl(&self, head: &DeclHead, type_params: Vec<Symbol>, span: Span) -> Item {
        Item::Data(DataDecl {
            name: head.name,
            is_pub: head.is_pub,
            attrs: head.attrs.clone(),
            type_params,
            kind: DataKind::Tuple(Vec::new()),
            span,
        })
    }

    fn parse_data_kind(
        &mut self,
        delim: Delimiter,
        groups: &[Group<ShrubId>],
        body_span: Span,
    ) -> DataKind {
        match delim {
            Delimiter::Brace => DataKind::Record(self.parse_record_decls(groups)),
            Delimiter::Paren => DataKind::Tuple(self.parse_tuple_decls(groups)),
            Delimiter::Bracket => {
                let (variants, _rest) = self.parse_variant_fields(groups, body_span);
                DataKind::Variant(variants)
            }
            Delimiter::RecordBrace => {
                self.diag(body_span, "data body cannot be a record literal group");
                DataKind::Tuple(Vec::new())
            }
        }
    }

    fn parse_record_decls(&mut self, groups: &[Group<ShrubId>]) -> Vec<RecordFieldDecl> {
        let normalized = self.normalize_type_groups(groups);
        normalized
            .iter()
            .filter_map(|group| self.parse_record_decl(group))
            .collect()
    }

    fn parse_record_decl(&mut self, group: &Group<ShrubId>) -> Option<RecordFieldDecl> {
        let mut cur = Cursor::new(&group.items);
        let name_id = cur.next()?;
        let name = self.ident_symbol(name_id)?;
        if !matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) {
            self.diag(group.span, "expected `:` after field name");
            return None;
        }
        cur.next();
        let ty = self.parse_type(&mut cur);
        Some(RecordFieldDecl {
            name,
            ty,
            span: group.span,
        })
    }

    fn parse_tuple_decls(&mut self, groups: &[Group<ShrubId>]) -> Vec<TypeExprId> {
        let normalized = self.normalize_type_groups(groups);
        normalized
            .iter()
            .filter_map(|group| {
                let mut cur = Cursor::new(&group.items);
                (!cur.at_end()).then(|| self.parse_type(&mut cur))
            })
            .collect()
    }

    fn parse_alias_decl(&mut self, head: &DeclHead, cur: &mut Cursor, group_span: Span) -> Item {
        let extra = self.parse_type_params_cursor(cur);
        let ty = if cur.at_end() {
            self.diag(group_span, "alias declaration is missing a type");
            self.error_ty(group_span)
        } else {
            self.parse_type(cur)
        };
        if !cur.at_end() {
            let span = self.cursor_span(cur, group_span);
            self.diag(span, "unexpected token after alias type");
        }
        let mut type_params = head.type_params.clone();
        type_params.extend(extra);
        Item::Alias(AliasDecl {
            name: head.name,
            is_pub: head.is_pub,
            type_params,
            ty,
            span: group_span,
        })
    }

    fn parse_trait_decl(&mut self, head: &DeclHead, cur: &mut Cursor, group_span: Span) -> Item {
        let Some(body_id) = cur.next() else {
            self.diag(group_span, "trait declaration is missing a body");
            return self.empty_trait_decl(head, group_span);
        };
        let Some((Delimiter::Brace, groups, body_span)) = self.delimited_parts(body_id) else {
            self.diag(
                self.shrub_span(body_id),
                "trait body must be a braced group",
            );
            return self.empty_trait_decl(head, group_span);
        };
        let normalized = self.normalize_type_groups(&groups);
        let members = normalized
            .iter()
            .filter_map(|group| self.parse_trait_member(group))
            .collect();
        Item::Trait(TraitDecl {
            name: head.name,
            is_pub: head.is_pub,
            type_params: head.type_params.clone(),
            members,
            span: self.merge_span(self.shrub_span(head.name_id), body_span),
        })
    }

    fn empty_trait_decl(&self, head: &DeclHead, span: Span) -> Item {
        Item::Trait(TraitDecl {
            name: head.name,
            is_pub: head.is_pub,
            type_params: head.type_params.clone(),
            members: Vec::new(),
            span,
        })
    }

    fn parse_trait_member(&mut self, group: &Group<ShrubId>) -> Option<TraitMember> {
        let mut cur = Cursor::new(&group.items);
        let name_id = cur.next()?;
        let name = self.ident_symbol(name_id).or_else(|| {
            self.diag(group.span, "expected trait member name");
            None
        })?;
        self.skip_commas(&mut cur);
        let sep = cur.next()?;
        if !matches!(
            self.atom_kind(sep),
            Some(TokenKind::Colon | TokenKind::ColonColon)
        ) {
            self.diag(
                self.shrub_span(sep),
                "expected `:` or `::` after trait member",
            );
            return None;
        }
        let ty = self.parse_type(&mut cur);
        Some(TraitMember {
            name,
            ty,
            span: group.span,
        })
    }

    fn parse_comptime_decl(&mut self, head: &DeclHead, cur: &mut Cursor, group_span: Span) -> Item {
        let body = (!cur.at_end()).then(|| self.parse_expr_bp(cur, 0));
        if !cur.at_end() {
            let span = self.cursor_span(cur, group_span);
            self.diag(span, "unexpected token after comptime declaration");
        }
        Item::Comptime(ComptimeDecl {
            name: head.name,
            is_pub: head.is_pub,
            body,
            span: group_span,
        })
    }

    pub(super) fn parse_type_params_cursor(&mut self, cur: &mut Cursor) -> Vec<Symbol> {
        if !matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Lt)
        ) {
            return Vec::new();
        }
        cur.next();
        let mut out = Vec::new();
        while let Some(id) = cur.peek() {
            match self.atom_kind(id) {
                Some(TokenKind::Gt) => {
                    cur.next();
                    break;
                }
                Some(TokenKind::Comma) => {
                    cur.next();
                }
                Some(TokenKind::Ident(sym)) => {
                    out.push(sym);
                    cur.next();
                }
                _ => break,
            }
        }
        out
    }

    pub(super) fn parse_variant_fields(
        &mut self,
        groups: &[Group<ShrubId>],
        fallback: Span,
    ) -> (Vec<VariantField<TypeExprId>>, Option<Symbol>) {
        let mut variants = Vec::new();
        let mut rest = None;
        for group in groups {
            let mut part = Vec::new();
            for &id in &group.items {
                if matches!(self.atom_kind(id), Some(TokenKind::Pipe)) {
                    let span = self.span_of_items(&part, fallback);
                    self.push_variant_part(&part, span, &mut variants, &mut rest);
                    part.clear();
                } else {
                    part.push(id);
                }
            }
            if !part.is_empty() {
                let span = self.span_of_items(&part, group.span);
                self.push_variant_part(&part, span, &mut variants, &mut rest);
            }
        }
        (variants, rest)
    }

    fn push_variant_part(
        &mut self,
        part: &[ShrubId],
        span: Span,
        variants: &mut Vec<VariantField<TypeExprId>>,
        rest: &mut Option<Symbol>,
    ) {
        let mut cur = Cursor::new(part);
        self.skip_commas(&mut cur);
        let Some(first) = cur.peek() else { return };
        if matches!(self.atom_kind(first), Some(TokenKind::DotDot)) {
            cur.next();
            if let Some(name) = cur.next().and_then(|id| self.ident_symbol(id)) {
                *rest = Some(name);
            }
            return;
        }
        let Some(name_id) = cur.next() else { return };
        let Some(name) = self.ident_symbol(name_id) else {
            self.diag(self.shrub_span(name_id), "expected variant name");
            return;
        };
        let payload = self.parse_variant_payload(&mut cur);
        self.skip_commas(&mut cur);
        if let Some(extra) = cur.peek() {
            let span = self.shrub_span(extra);
            self.diag(span, "unexpected token in variant field");
        }
        variants.push(VariantField {
            name,
            payload,
            span,
        });
    }

    fn parse_variant_payload(&mut self, cur: &mut Cursor) -> Vec<TypeExprId> {
        let Some((Delimiter::Paren, groups, _)) =
            cur.peek().and_then(|id| self.delimited_parts(id))
        else {
            return Vec::new();
        };
        cur.next();
        let normalized = self.normalize_type_groups(&groups);
        normalized
            .iter()
            .filter_map(|group| {
                let mut gcur = Cursor::new(&group.items);
                (!gcur.at_end()).then(|| self.parse_type(&mut gcur))
            })
            .collect()
    }
}
