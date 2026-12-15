//! Function signature resolution and where-clause bounds.

use vela_ast::FnDecl;
use vela_base::Span;

use super::resolve::ResolveCtx;
use super::{FnSig, GenericParam, TypeChecker};
use crate::program::{DefKind, TypePath};

impl TypeChecker<'_> {
    pub(crate) fn resolve_fn_sig(&mut self, decl: &FnDecl, ctx: &mut ResolveCtx) -> FnSig {
        let mut params = Vec::new();
        for param in &decl.params {
            let ty = if let Some(ty) = param.ty {
                self.resolve_type(ty, ctx)
            } else {
                self.error_at(param.span, "parameter requires a type annotation");
                self.store.error
            };
            params.push(ty);
        }
        let ret = decl
            .ret
            .map_or(self.store.unit, |ret| self.resolve_type(ret, ctx));
        let mut bounds = Vec::new();
        let unit = ctx.unit;
        for bound in &decl.where_bounds {
            let Some(param) = ctx
                .generics
                .iter()
                .find(|param| param.symbol == bound.param)
                .map(|param| param.id)
            else {
                let name = self.program.interner.resolve(bound.param).to_owned();
                self.error_at(
                    bound.span,
                    format!("unknown where-clause parameter `{name}`"),
                );
                continue;
            };
            for &ty in &bound.bounds {
                let kind = self.program.units[unit].unit.types[ty].kind.clone();
                if let vela_ast::TypeExprKind::Named { path, .. } = kind {
                    match self.program.resolve_type_path(ctx.module, &path) {
                        Ok(TypePath::Def(def)) if self.program.def(def).kind == DefKind::Trait => {
                            bounds.push((param, def));
                        }
                        Ok(_) => {
                            self.error_at(bound.span, "where-clause bound is not a trait");
                        }
                        Err(error) => self.error_at(bound.span, error),
                    }
                } else {
                    self.error_at(bound.span, "where-clause bound must name a trait");
                }
            }
        }
        FnSig {
            generics: ctx.generics.clone(),
            params,
            ret,
            bounds,
        }
    }

    pub(crate) fn check_generic_usage(&mut self, generics: &[GenericParam], span: Span) {
        for param in generics {
            if param.used_type && param.used_row {
                self.error_at(
                    span,
                    format!(
                        "type parameter `{}` used as both a type and a row",
                        self.program.interner.resolve(param.symbol)
                    ),
                );
            }
        }
    }
}
