//! Tier 1 macro invocation, argument capture, and hygienic template
//! instantiation as Shrubbery syntax objects.

use std::collections::HashMap;

use vela_ast::{ExprId, TypeExprId};
use vela_base::{Span, Symbol};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::Enforester;
use super::scan::ExprScanner;
use super::syntax::{Cursor, ParsedPat};
use crate::scope::ScopeSet;
use crate::template::{MacroDef, MacroId, ParamKind, Template};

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

    fn expand_macro_replacement(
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
        let mut args = HashMap::new();
        for param in &def.params {
            self.skip_commas(cur);
            let captured = self.capture_macro_arg(def, param, cur)?;
            args.insert(param.name, captured);
        }
        Some(args)
    }

    fn capture_macro_arg(
        &mut self,
        def: &MacroDef,
        param: &crate::template::MacroParam,
        cur: &mut Cursor,
    ) -> Option<Vec<ShrubId>> {
        let Some(id) = cur.peek() else {
            let name = self.interner.resolve(param.name).to_string();
            let macro_name = self.interner.resolve(def.name).to_string();
            self.diag(
                def.span,
                format!("macro `{macro_name}` is missing argument `{name}`"),
            );
            return None;
        };
        match param.kind {
            ParamKind::Expr => self.capture_expr_arg(cur),
            ParamKind::Ident => self.capture_ident_arg(id, cur),
            kind => self.capture_delim_arg(kind, id, cur),
        }
    }

    fn capture_expr_arg(&mut self, cur: &mut Cursor) -> Option<Vec<ShrubId>> {
        let start = cur.pos;
        let &id = cur.items.get(start)?;
        let end = ExprScanner::new(&self.tree, self.interner, &cur.items).extent(start);
        if end == start {
            self.diag(
                self.shrub_span(id),
                "expected expression in macro invocation",
            );
            return None;
        }
        let captured = cur.items[start..end].to_vec();
        cur.pos = end;
        cur.last = captured.last().copied();
        Some(captured)
    }

    fn capture_ident_arg(&mut self, id: ShrubId, cur: &mut Cursor) -> Option<Vec<ShrubId>> {
        if matches!(self.atom_kind(id), Some(vela_lexer::TokenKind::Ident(_))) {
            cur.next();
            Some(vec![id])
        } else {
            self.diag(self.shrub_span(id), "macro argument must be an identifier");
            None
        }
    }

    fn capture_delim_arg(
        &mut self,
        kind: ParamKind,
        id: ShrubId,
        cur: &mut Cursor,
    ) -> Option<Vec<ShrubId>> {
        let want = match kind {
            ParamKind::Brace => Delimiter::Brace,
            ParamKind::Paren => Delimiter::Paren,
            ParamKind::Bracket => Delimiter::Bracket,
            _ => return None,
        };
        let Some((delim, _, _)) = self.delimited_parts(id) else {
            self.diag(
                self.shrub_span(id),
                "macro argument must be a delimited group",
            );
            return None;
        };
        if delim != want {
            self.diag(
                self.shrub_span(id),
                "macro argument has the wrong delimiter",
            );
            return None;
        }
        cur.next();
        Some(vec![id])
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
