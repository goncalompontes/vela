//! AST walking that overrides lexical highlight guesses with resolved roles.

mod patterns;

use vela_ast::{DataKind, ExprId, ExprKind, FnDecl, Item, Param, Path, Stmt};
use vela_base::Symbol;

use super::HighlightKind;
use super::highlights::Highlighter;

impl Highlighter<'_> {
    pub(super) fn walk_units(&mut self) {
        let items = self.analysis.enforest.unit.items.clone();
        for item in &items {
            self.walk_item(item, 0);
        }
    }

    fn walk_item(&mut self, item: &Item, depth: u32) {
        if depth > 64 {
            return;
        }
        match item {
            Item::Fn(decl) => self.walk_fn_decl(decl, depth),
            Item::Impl(decl) => self.walk_impl(decl, depth),
            Item::Mod(decl) => {
                for nested in &decl.items {
                    self.walk_item(nested, depth + 1);
                }
            }
            Item::Use(decl) => {
                self.mark_path(&decl.prefix, HighlightKind::Type);
                for item in &decl.items {
                    self.mark_span(item.span, item.name, HighlightKind::Type, false);
                }
            }
            Item::Data(decl) => {
                self.mark_span(decl.span, decl.name, HighlightKind::Type, false);
                self.mark_type_params(decl.span, &decl.type_params);
                match &decl.kind {
                    DataKind::Record(fields) => {
                        for field in fields {
                            self.mark_span(field.span, field.name, HighlightKind::Property, false);
                            self.walk_ty(field.ty, depth + 1);
                        }
                    }
                    DataKind::Tuple(types) => {
                        for &ty in types {
                            self.walk_ty(ty, depth + 1);
                        }
                    }
                    DataKind::Variant(variants) => {
                        for variant in variants {
                            self.mark_span(
                                variant.span,
                                variant.name,
                                HighlightKind::EnumMember,
                                false,
                            );
                            for &ty in &variant.payload {
                                self.walk_ty(ty, depth + 1);
                            }
                        }
                    }
                }
            }
            Item::Alias(decl) => {
                self.mark_span(decl.span, decl.name, HighlightKind::Type, false);
                self.mark_type_params(decl.span, &decl.type_params);
                self.walk_ty(decl.ty, depth + 1);
            }
            Item::Trait(decl) => {
                self.mark_span(decl.span, decl.name, HighlightKind::Type, false);
                for member in &decl.members {
                    self.mark_span(member.span, member.name, HighlightKind::Function, false);
                    self.walk_ty(member.ty, depth + 1);
                }
            }
            Item::Macro(decl) => {
                self.mark_span(decl.span, decl.name, HighlightKind::Macro, false);
            }
            Item::Comptime(decl) => {
                self.mark_span(decl.span, decl.name, HighlightKind::Function, false);
                if let Some(body) = decl.body {
                    self.walk_expr(body, depth + 1);
                }
            }
            Item::Stmt(stmt) => self.walk_stmt(stmt, depth + 1),
            Item::Error { .. } => {}
        }
    }

    fn walk_fn_decl(&mut self, decl: &FnDecl, depth: u32) {
        self.mark_span(decl.span, decl.name, HighlightKind::Function, false);
        self.mark_type_params(decl.span, &decl.type_params);
        for param in &decl.params {
            self.walk_param(param, depth);
        }
        if let Some(ret) = decl.ret {
            self.walk_ty(ret, depth + 1);
        }
        for bound in &decl.where_bounds {
            self.mark_span(bound.span, bound.param, HighlightKind::Type, false);
            for &ty in &bound.bounds {
                self.walk_ty(ty, depth + 1);
            }
        }
        if let Some(body) = decl.body {
            self.walk_expr(body, depth + 1);
        }
    }

    fn walk_impl(&mut self, decl: &vela_ast::ImplDecl, depth: u32) {
        if let Some(path) = &decl.trait_path {
            self.mark_path(path, HighlightKind::Type);
        }
        self.walk_ty(decl.self_ty, depth + 1);
        for bound in &decl.where_bounds {
            self.mark_span(bound.span, bound.param, HighlightKind::Type, false);
            for &ty in &bound.bounds {
                self.walk_ty(ty, depth + 1);
            }
        }
        for member in &decl.members {
            self.walk_fn_decl(member, depth + 1);
        }
    }

    fn mark_path(&mut self, path: &Path, kind: HighlightKind) {
        for &segment in &path.segments {
            self.mark_span(path.span, segment, kind, false);
        }
    }

    fn mark_type_params(&mut self, span: vela_base::Span, params: &[Symbol]) {
        for &param in params {
            self.mark_span(span, param, HighlightKind::Type, false);
        }
    }

    fn walk_param(&mut self, param: &Param, depth: u32) {
        self.mark_span(param.span, param.name, HighlightKind::Variable, false);
        if let Some(ty) = param.ty {
            self.walk_ty(ty, depth + 1);
        }
    }

    fn walk_stmt(&mut self, stmt: &Stmt<ExprId>, depth: u32) {
        match stmt {
            Stmt::Bind { pat, ty, value, .. } => {
                self.walk_pat(*pat, depth + 1);
                if let Some(ty) = ty {
                    self.walk_ty(*ty, depth + 1);
                }
                self.walk_expr(*value, depth + 1);
            }
            Stmt::Expr { expr, .. } => self.walk_expr(*expr, depth + 1),
            Stmt::Item { item, .. } => self.walk_item(item, depth + 1),
        }
    }

    fn walk_expr(&mut self, id: ExprId, depth: u32) {
        if depth > 128 {
            return;
        }
        let kind = self.analysis.enforest.unit.expr(id).kind.clone();
        match &kind {
            ExprKind::Ident { name, span } => self.mark_ident_expr(id, *name, *span),
            ExprKind::Literal { .. }
            | ExprKind::Unit { .. }
            | ExprKind::Error { .. }
            | ExprKind::Break { .. }
            | ExprKind::Continue { .. } => {}
            ExprKind::Path { path, .. } => self.mark_path(path, HighlightKind::Type),
            ExprKind::Call { .. }
            | ExprKind::Index { .. }
            | ExprKind::Field { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Borrow { .. }
            | ExprKind::Cast { .. }
            | ExprKind::Assign { .. } => self.walk_expr_ops(&kind, depth),
            ExprKind::Block { .. }
            | ExprKind::If { .. }
            | ExprKind::Match { .. }
            | ExprKind::Return { .. }
            | ExprKind::While { .. }
            | ExprKind::Loop { .. }
            | ExprKind::For { .. } => self.walk_expr_control(&kind, depth),
            ExprKind::RecordLit { .. }
            | ExprKind::Tuple { .. }
            | ExprKind::Array { .. }
            | ExprKind::Lambda { .. } => {
                self.walk_expr_data(&kind, depth);
            }
        }
    }

    fn mark_ident_expr(&mut self, id: ExprId, name: Symbol, span: vela_base::Span) {
        if span.expansion.is_some() {
            return;
        }
        let resolved = matches!(self.analysis.enforest.resolutions.get(&id), Some(Some(_)));
        let text = self.analysis.interner.resolve(name);
        let kind = if resolved {
            HighlightKind::Variable
        } else if self.decls.functions.contains(&name) {
            HighlightKind::Function
        } else if self.decls.types.contains(&name)
            || super::highlights::is_builtin_type(text)
            || text.chars().next().is_some_and(char::is_uppercase)
        {
            HighlightKind::Type
        } else if self.decls.macros.contains(&name) {
            HighlightKind::Macro
        } else {
            HighlightKind::Variable
        };
        self.mark_span(span, name, kind, false);
    }

    fn walk_expr_ops(&mut self, kind: &ExprKind<ExprId>, depth: u32) {
        match kind {
            ExprKind::Call { callee, args, .. } => {
                self.walk_expr(*callee, depth + 1);
                for &arg in args {
                    self.walk_expr(arg, depth + 1);
                }
            }
            ExprKind::Index { target, index, .. } => {
                self.walk_expr(*target, depth + 1);
                self.walk_expr(*index, depth + 1);
            }
            ExprKind::Field {
                target,
                field,
                span,
            } => {
                self.mark_span(*span, *field, HighlightKind::Property, true);
                self.walk_expr(*target, depth + 1);
            }
            ExprKind::Unary { operand, .. } | ExprKind::Borrow { operand, .. } => {
                self.walk_expr(*operand, depth + 1);
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.walk_expr(*lhs, depth + 1);
                self.walk_expr(*rhs, depth + 1);
            }
            ExprKind::Cast { operand, ty, .. } => {
                self.walk_expr(*operand, depth + 1);
                self.walk_ty(*ty, depth + 1);
            }
            ExprKind::Assign { target, value, .. } => {
                self.walk_expr(*target, depth + 1);
                self.walk_expr(*value, depth + 1);
            }
            _ => {}
        }
    }

    fn walk_expr_control(&mut self, kind: &ExprKind<ExprId>, depth: u32) {
        match kind {
            ExprKind::Block { stmts, tail, .. } => {
                for stmt in stmts {
                    self.walk_stmt(stmt, depth + 1);
                }
                if let Some(tail) = tail {
                    self.walk_expr(*tail, depth + 1);
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.walk_expr(*cond, depth + 1);
                self.walk_expr(*then_branch, depth + 1);
                if let Some(else_branch) = else_branch {
                    self.walk_expr(*else_branch, depth + 1);
                }
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.walk_expr(*scrutinee, depth + 1);
                for arm in arms {
                    self.walk_pat(arm.pat, depth + 1);
                    self.walk_expr(arm.body, depth + 1);
                }
            }
            ExprKind::Return {
                value: Some(value), ..
            } => self.walk_expr(*value, depth + 1),
            ExprKind::While { cond, body, .. } => {
                self.walk_expr(*cond, depth + 1);
                self.walk_expr(*body, depth + 1);
            }
            ExprKind::Loop { body, .. } => self.walk_expr(*body, depth + 1),
            ExprKind::For {
                pat, iter, body, ..
            } => {
                self.walk_expr(*iter, depth + 1);
                self.walk_pat(*pat, depth + 1);
                self.walk_expr(*body, depth + 1);
            }
            _ => {}
        }
    }

    fn walk_expr_data(&mut self, kind: &ExprKind<ExprId>, depth: u32) {
        match kind {
            ExprKind::RecordLit { path, fields, span } => {
                let _ = span;
                if let Some(path) = path {
                    self.mark_path(path, HighlightKind::Type);
                }
                for field in fields {
                    self.mark_span(field.span, field.name, HighlightKind::Property, false);
                    self.walk_expr(field.value, depth + 1);
                }
            }
            ExprKind::Tuple { elems, .. } | ExprKind::Array { elems, .. } => {
                for &elem in elems {
                    self.walk_expr(elem, depth + 1);
                }
            }
            ExprKind::Lambda {
                params, ret, body, ..
            } => {
                for param in params {
                    self.walk_param(param, depth + 1);
                }
                if let Some(ret) = ret {
                    self.walk_ty(*ret, depth + 1);
                }
                self.walk_expr(*body, depth + 1);
            }
            _ => {}
        }
    }
}
