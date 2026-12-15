//! Declaration prepass: populates the static namespace (macros included)
//! before bodies are enforested, so forward macro references resolve.

use std::collections::HashMap;

use vela_ast::{Attribute, Item, MacroDecl};
use vela_base::{Span, Symbol};
use vela_lexer::TokenKind;
use vela_shrubbery::{Delimiter, Group, ShrubId};

use super::scopes::StaticKind;
use super::{Enforester, ScopeSet};
use crate::scope::BindingSpace;
use crate::template::{MacroDef, MacroId, MacroParam, ParamKind, compile_template_body};

#[derive(Debug, Clone)]
pub(super) struct DeclHead {
    pub name: Symbol,
    pub name_id: ShrubId,
    pub is_pub: bool,
    pub attrs: Vec<Attribute>,
    pub type_params: Vec<Symbol>,
    pub kind: Symbol,
    pub kind_pos: usize,
}

impl<'a> Enforester<'a> {
    fn parse_decl_attrs(&self, items: &[ShrubId]) -> (Vec<Attribute>, usize) {
        let mut attrs = Vec::new();
        let mut pos = 0;
        while let Some(&id) = items.get(pos) {
            if !matches!(self.atom_kind(id), Some(TokenKind::At)) {
                break;
            }
            let Some(&name_id) = items.get(pos + 1) else {
                break;
            };
            let Some(name) = self.ident_symbol(name_id) else {
                break;
            };
            let span = self.merge_span(self.shrub_span(id), self.shrub_span(name_id));
            attrs.push(Attribute { name, span });
            pos += 2;
            if let Some(&next) = items.get(pos)
                && let Some((Delimiter::Paren, _, _)) = self.delimited_parts(next)
            {
                pos += 1;
            }
        }
        (attrs, pos)
    }

    pub(super) fn decl_head(&self, items: &[ShrubId]) -> Option<DeclHead> {
        let (attrs, mut pos) = self.parse_decl_attrs(items);
        let mut is_pub = false;
        if let Some(&first) = items.get(pos)
            && let Some(sym) = self.ident_symbol(first)
            && self.interner.resolve(sym) == "pub"
        {
            is_pub = true;
            pos += 1;
        }
        let name_id = *items.get(pos)?;
        let name = self.ident_symbol(name_id)?;
        let (type_params, after_params) = self.scan_decl_type_params(items, pos + 1)?;
        let colon_colon = *items.get(after_params)?;
        if !matches!(self.atom_kind(colon_colon), Some(TokenKind::ColonColon)) {
            return None;
        }
        let kind_id = *items.get(after_params + 1)?;
        let kind = self.ident_symbol(kind_id)?;
        Some(DeclHead {
            name,
            name_id,
            is_pub,
            attrs,
            type_params,
            kind,
            kind_pos: after_params + 2,
        })
    }

    fn scan_decl_type_params(
        &self,
        items: &[ShrubId],
        mut pos: usize,
    ) -> Option<(Vec<Symbol>, usize)> {
        let is_lt = items
            .get(pos)
            .is_some_and(|&id| matches!(self.atom_kind(id), Some(TokenKind::Lt)));
        if !is_lt {
            return Some((Vec::new(), pos));
        }
        pos += 1;
        let mut params = Vec::new();
        while pos < items.len() {
            match self.atom_kind(items[pos]) {
                Some(TokenKind::Gt) => return Some((params, pos + 1)),
                Some(TokenKind::Ident(sym)) => {
                    params.push(sym);
                    pos += 1;
                }
                Some(TokenKind::Comma) => pos += 1,
                _ => return None,
            }
        }
        None
    }

    pub(super) fn predeclare_groups(&mut self, groups: &[Group<ShrubId>]) -> HashMap<usize, Item> {
        let mut macro_items = HashMap::new();
        for (idx, group) in groups.iter().enumerate() {
            if let Some(item) = self.predeclare_one(&group.items, group.span) {
                macro_items.insert(idx, item);
            }
        }
        macro_items
    }

    fn predeclare_one(&mut self, items: &[ShrubId], group_span: Span) -> Option<Item> {
        let head = self.decl_head(items)?;
        let kind_name = self.interner.resolve(head.kind).to_string();
        let name_scopes = self.effective_scopes(head.name_id);
        let space_kind = match kind_name.as_str() {
            "macro" => {
                let (def, item) = self.build_macro_def(items, &head, group_span)?;
                let id = MacroId(self.macros.len() as u32);
                let space = def.space;
                let mut def = def;
                def.id = id;
                def.scopes = name_scopes.clone();
                self.macros.push(def);
                self.register_static(head.name, space, name_scopes, StaticKind::Macro(id));
                return Some(item);
            }
            "fn" => (BindingSpace::Expr, StaticKind::Function),
            "data" | "alias" => (BindingSpace::Type, StaticKind::Type),
            "trait" => (BindingSpace::Type, StaticKind::Trait),
            "comptime" => (BindingSpace::Expr, StaticKind::Comptime),
            _ => return None,
        };
        self.register_static(head.name, space_kind.0, name_scopes, space_kind.1);
        None
    }

    pub(super) fn build_macro_def(
        &mut self,
        items: &[ShrubId],
        head: &DeclHead,
        group_span: Span,
    ) -> Option<(MacroDef, Item)> {
        let (space, mut pos) = self.parse_macro_space(items, head.kind_pos);
        let params = if let Some((Delimiter::Paren, groups, _)) =
            items.get(pos).and_then(|&id| self.delimited_parts(id))
        {
            pos += 1;
            self.parse_macro_params(&groups)
        } else {
            Vec::new()
        };
        let Some(&body_id) = items.get(pos) else {
            self.diag(group_span, "macro declaration is missing a template body");
            return None;
        };
        let Some((Delimiter::Brace, body_groups, body_span)) = self.delimited_parts(body_id) else {
            self.diag(
                self.shrub_span(body_id),
                "macro template must be a braced group",
            );
            return None;
        };
        let template = compile_template_body(&self.tree, &body_groups);
        let space_sym = self.interner.intern(space.as_str());
        let item = Item::Macro(MacroDecl {
            name: head.name,
            is_pub: head.is_pub,
            space: space_sym,
            param_count: params.len(),
            span: self.merge_span(self.shrub_span(head.name_id), body_span),
        });
        let def = MacroDef {
            id: MacroId(0),
            name: head.name,
            space,
            params,
            template,
            scopes: ScopeSet::new(),
            span: self.merge_span(self.shrub_span(head.name_id), group_span),
        };
        Some((def, item))
    }

    fn parse_macro_space(&self, items: &[ShrubId], mut pos: usize) -> (BindingSpace, usize) {
        if let Some(sym) = items.get(pos).and_then(|&id| self.ident_symbol(id))
            && let Some(space) = BindingSpace::from_name(self.interner.resolve(sym))
        {
            pos += 1;
            return (space, pos);
        }
        (BindingSpace::Expr, pos)
    }

    fn parse_macro_params(&mut self, groups: &[Group<ShrubId>]) -> Vec<MacroParam> {
        groups
            .iter()
            .filter_map(|group| self.parse_macro_param(group))
            .collect()
    }

    fn parse_macro_param(&mut self, group: &Group<ShrubId>) -> Option<MacroParam> {
        let mut tokens = group.items.iter().copied().filter(|&id| {
            !matches!(
                self.atom_kind(id),
                Some(TokenKind::Comma | TokenKind::Dollar)
            )
        });
        let name_id = tokens.next()?;
        let name = self.ident_symbol(name_id)?;
        let colon_id = tokens.next()?;
        if !matches!(self.atom_kind(colon_id), Some(TokenKind::Colon)) {
            self.diag(
                self.shrub_span(colon_id),
                "expected `:` after macro parameter",
            );
            return None;
        }
        let kind_id = tokens.next()?;
        let kind = self.parse_param_kind(kind_id)?;
        Some(MacroParam { name, kind })
    }

    fn parse_param_kind(&mut self, id: ShrubId) -> Option<ParamKind> {
        let sym = self.ident_symbol(id)?;
        let text = self.interner.resolve(sym);
        let kind = match text {
            "expr" => ParamKind::Expr,
            "ident" => ParamKind::Ident,
            "type" => ParamKind::Type,
            "brace" => ParamKind::Brace,
            "paren" => ParamKind::Paren,
            "bracket" => ParamKind::Bracket,
            _ => {
                self.diag(
                    self.shrub_span(id),
                    "unknown macro parameter matcher (expected expr, ident, type, brace, paren, or bracket)",
                );
                return None;
            }
        };
        Some(kind)
    }
}
