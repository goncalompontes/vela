//! Tier 1 macro invocation, argument capture, and hygienic template
//! instantiation as Shrubbery syntax objects.

use std::collections::HashMap;

use vela_ast::{ExprId, TypeExprId};
use vela_base::{Span, Symbol};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::Enforester;
use super::syntax::{Cursor, ParsedPat};
use crate::scope::ScopeSet;
use crate::template::{MacroDef, MacroId, Template};

impl<'a> Enforester<'a> {
    pub(super) fn expand_macro_expr(
        &mut self,
        macro_id: MacroId,
        head_span: Span,
        cur: &mut Cursor,
    ) -> ExprId {
        if let Some((call_span, groups)) = self.expand_macro_replacement(macro_id, head_span, cur) {
            self.enforest_replacement_expr(call_span, groups)
        } else {
            cur.reset(cur.items.len());
            self.error_expr(head_span)
        }
    }

    pub(super) fn expand_macro_ty(
        &mut self,
        macro_id: MacroId,
        head_span: Span,
        cur: &mut Cursor,
    ) -> TypeExprId {
        let Some((call_span, groups)) = self.expand_macro_replacement(macro_id, head_span, cur)
        else {
            cur.reset(cur.items.len());
            return self.error_ty(head_span);
        };
        let Some(items) = self.single_macro_group(groups, call_span, "type") else {
            return self.error_ty(call_span);
        };
        let mut inner = Cursor::from_vec(items);
        let ty = self.parse_type(&mut inner);
        if !inner.at_end() {
            let s = self.cursor_span(&inner, call_span);
            self.diag(s, "unexpected token after type macro expansion");
        }
        ty
    }

    pub(super) fn expand_macro_pat(
        &mut self,
        macro_id: MacroId,
        head_span: Span,
        cur: &mut Cursor,
    ) -> ParsedPat {
        let Some((call_span, groups)) = self.expand_macro_replacement(macro_id, head_span, cur)
        else {
            cur.reset(cur.items.len());
            return ParsedPat {
                id: self.error_pat(head_span),
                binders: Vec::new(),
            };
        };
        let Some(items) = self.single_macro_group(groups, call_span, "pattern") else {
            return ParsedPat {
                id: self.error_pat(call_span),
                binders: Vec::new(),
            };
        };
        let mut inner = Cursor::from_vec(items);
        let parsed = self.parse_pattern(&mut inner);
        if !inner.at_end() {
            let s = self.cursor_span(&inner, call_span);
            self.diag(s, "unexpected token after pattern macro expansion");
        }
        parsed
    }

    pub(super) fn try_expand_item_macro_groups(
        &mut self,
        items: &[ShrubId],
    ) -> Option<Vec<Vec<ShrubId>>> {
        let &head_id = items.first()?;
        let sym = self.ident_symbol(head_id)?;
        let macro_id = self.resolve_macro(crate::scope::BindingSpace::Item, head_id, sym)?;
        let head_span = self.shrub_span(head_id);
        let mut cur = Cursor::from_vec(items.get(1..).unwrap_or(&[]).to_vec());
        let (_, groups) = self.expand_macro_replacement(macro_id, head_span, &mut cur)?;
        if !cur.at_end() {
            let span = self.cursor_span(&cur, head_span);
            self.diag(span, "unexpected token after item macro expansion");
        }
        Some(groups)
    }

    pub(super) fn expand_macro_replacement(
        &mut self,
        macro_id: MacroId,
        head_span: Span,
        cur: &mut Cursor,
    ) -> Option<(Span, Vec<Vec<ShrubId>>)> {
        let def = self.macros[macro_id.0 as usize].clone();
        let args = self.match_macro_params(&def, cur)?;
        let end_span = cur.last.map_or(head_span, |id| self.shrub_span(id));
        let expansion = self.fresh_expansion();
        let call_span = Span {
            expansion: Some(expansion),
            ..self.merge_span(head_span, end_span)
        };
        let fresh_scope = self.fresh_scope();
        let introduced_at = self.ambient.len();
        let groups = self.instantiate_body(&def, &args, fresh_scope, introduced_at, call_span);
        Some((call_span, groups))
    }

    fn enforest_replacement_expr(&mut self, span: Span, groups: Vec<Vec<ShrubId>>) -> ExprId {
        match groups.len() {
            0 => self.expr(vela_ast::ExprKind::Unit { span }),
            1 => {
                let items = groups.into_iter().next().unwrap_or_default();
                let mut cur = Cursor::from_vec(items);
                let expr = self.parse_expr_bp(&mut cur, 0);
                if !cur.at_end() {
                    let s = self.cursor_span(&cur, span);
                    self.diag(s, "unexpected token after macro expansion");
                }
                expr
            }
            _ => self.parse_block_vec(span, groups),
        }
    }

    fn match_macro_params(
        &mut self,
        def: &MacroDef,
        cur: &mut Cursor,
    ) -> Option<HashMap<Symbol, Vec<ShrubId>>> {
        if let Some(id) = cur.peek()
            && let Some((Delimiter::Paren, groups, _)) = self.delimited_parts(id)
        {
            cur.next();
            if groups.len() != def.params.len() {
                self.diag(
                    self.shrub_span(id),
                    format!(
                        "macro expects {} arguments, found {}",
                        def.params.len(),
                        groups.len()
                    ),
                );
                return None;
            }
            let mut args = HashMap::new();
            for (param, group) in def.params.iter().zip(groups.iter()) {
                let captured = self.capture_macro_arg_items(def, param, &group.items)?;
                args.insert(param.name, captured);
            }
            return Some(args);
        }
        let mut args = HashMap::new();
        for param in &def.params {
            self.skip_commas(cur);
            let captured = self.capture_macro_arg(def, param, cur)?;
            args.insert(param.name, captured);
        }
        Some(args)
    }

    fn instantiate_body(
        &mut self,
        def: &MacroDef,
        args: &HashMap<Symbol, Vec<ShrubId>>,
        fresh_scope: super::ScopeId,
        introduced_at: usize,
        call_span: Span,
    ) -> Vec<Vec<ShrubId>> {
        let Template::Body(groups) = &def.template else {
            return Vec::new();
        };
        let groups = groups.clone();
        let def_scopes = def.scopes.clone();
        let ctx = InstantiateCtx {
            args,
            fresh_scope,
            def_scopes: &def_scopes,
            introduced_at,
            call_span,
        };
        groups
            .iter()
            .map(|group| {
                group
                    .items
                    .iter()
                    .flat_map(|node| self.instantiate_node(node, &ctx))
                    .collect()
            })
            .collect()
    }

    fn instantiate_node(&mut self, node: &Template, ctx: &InstantiateCtx<'_>) -> Vec<ShrubId> {
        match node {
            Template::Subst { name, .. } => ctx.args.get(name).cloned().unwrap_or_else(|| {
                self.diag(ctx.call_span, "unbound macro template parameter");
                Vec::new()
            }),
            Template::Atom(tok) => vec![self.instantiate_atom(*tok, ctx)],
            Template::Delimited { delim, groups, .. } => {
                vec![self.instantiate_delimited(*delim, groups, ctx)]
            }
            Template::Error(_) => vec![self.tree.arena.push(ShrubF::Error(ctx.call_span))],
            Template::Body(_) => Vec::new(),
        }
    }

    fn instantiate_atom(&mut self, tok: vela_lexer::Token, ctx: &InstantiateCtx<'_>) -> ShrubId {
        let mut token = tok;
        token.span = ctx.call_span;
        let id = self.tree.arena.push(ShrubF::Atom(token));
        let mut base = ctx.def_scopes.clone();
        base.insert(ctx.fresh_scope);
        self.atom_scopes.insert(
            id,
            super::scopes::AtomScopes {
                base,
                introduced_at: Some(ctx.introduced_at),
            },
        );
        id
    }

    fn instantiate_delimited(
        &mut self,
        delim: Delimiter,
        groups: &[crate::template::TemplateGroup],
        ctx: &InstantiateCtx<'_>,
    ) -> ShrubId {
        let built_groups = groups
            .iter()
            .map(|group| Group {
                items: group
                    .items
                    .iter()
                    .flat_map(|item| self.instantiate_node(item, ctx))
                    .collect(),
                span: ctx.call_span,
            })
            .collect();
        self.tree.arena.push(ShrubF::Delimited {
            delim,
            groups: built_groups,
            span: ctx.call_span,
        })
    }
}

impl<'a> Enforester<'a> {
    fn single_macro_group(
        &mut self,
        groups: Vec<Vec<ShrubId>>,
        span: Span,
        what: &str,
    ) -> Option<Vec<ShrubId>> {
        if groups.len() != 1 {
            self.diag(span, format!("{what} macro must expand to a single {what}"));
            return None;
        }
        groups.into_iter().next()
    }
}

struct InstantiateCtx<'a> {
    args: &'a HashMap<Symbol, Vec<ShrubId>>,
    fresh_scope: super::ScopeId,
    def_scopes: &'a ScopeSet,
    introduced_at: usize,
    call_span: Span,
}
