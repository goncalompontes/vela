//! Expression and statement type checking.

use vela_ast::{ExprId, ExprKind, Stmt};
use vela_base::{Span, Symbol};

use super::TypeChecker;
use super::ValueTarget;
use super::flow::LocalId;
use crate::program::{DefId, DefKind, ValuePath};
use crate::types::{IntTy, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_stmt(&mut self, stmt: &Stmt<ExprId>) -> Vec<(Symbol, LocalId)> {
        self.check_stmt_outcome(stmt).binds
    }

    pub(crate) fn check_stmt_outcome(&mut self, stmt: &Stmt<ExprId>) -> super::StmtOutcome {
        match stmt {
            Stmt::Bind {
                pat,
                ty,
                value,
                span,
            } => {
                let annotated = ty.map(|ty| self.resolve_body_type(ty));
                let value_ty = self.check_expr(*value, annotated);
                let expected = annotated.unwrap_or(value_ty);
                let diverged = self.is_never(value_ty);
                let binds = self.check_pattern(*pat, expected, None, *span).binds;
                super::StmtOutcome { binds, diverged }
            }
            Stmt::Expr { expr, .. } => {
                let ty = self.check_expr(*expr, None);
                super::StmtOutcome {
                    binds: Vec::new(),
                    diverged: self.is_never(ty),
                }
            }
            Stmt::Item { .. } => super::StmtOutcome {
                binds: Vec::new(),
                diverged: false,
            },
        }
    }

    pub(crate) fn check_expr(&mut self, id: ExprId, expected: Option<TypeId>) -> TypeId {
        let kind = self.current_expr_kind(id);
        let span = kind.span();
        let synthesized = self.synth_expr(id, &kind, expected);
        let final_ty = match expected {
            Some(expected) => {
                let actual = self.store.resolve_var(synthesized);
                match self.store.coerce(actual, expected) {
                    Ok(_) => self.store.resolve_var(actual),
                    Err(error) => {
                        self.error_at(span, error);
                        self.store.error
                    }
                }
            }
            None => self.store.resolve_var(synthesized),
        };
        self.expr_types.insert((self.unit_index, id), final_ty);
        final_ty
    }

    fn check_index_expr(&mut self, target: ExprId, index: ExprId, span: Span) -> TypeId {
        let target_ty = self.check_expr(target, None);
        let index_ty = self.check_expr(index, Some(self.store.int_ty(IntTy::I32)));
        if self.is_never(target_ty) || self.is_never(index_ty) {
            return self.store.never;
        }
        self.index_type(target_ty).unwrap_or_else(|error| {
            self.error_at(span, error);
            self.store.error
        })
    }

    fn check_field_expr(&mut self, target: ExprId, field: Symbol, span: Span) -> TypeId {
        let target_ty = self.check_expr(target, None);
        if self.is_never(target_ty) {
            return self.store.never;
        }
        self.field_type(target_ty, field).unwrap_or_else(|error| {
            self.error_at(span, error);
            self.store.error
        })
    }

    fn synth_expr(
        &mut self,
        id: ExprId,
        kind: &ExprKind<ExprId>,
        expected: Option<TypeId>,
    ) -> TypeId {
        let span = kind.span();
        match kind {
            ExprKind::Error { .. } => self.store.error,
            ExprKind::Literal { value, .. } => self.literal_type(*value),
            ExprKind::Unit { .. } => self.store.unit,
            ExprKind::Ident { name, .. } => self.check_ident_value(id, *name, span, expected),
            ExprKind::Path { path, .. } => self.check_path_value(id, path, span, expected),
            ExprKind::Call { callee, args, .. } => {
                self.check_call_expr(id, *callee, args, span, expected)
            }
            ExprKind::Index { target, index, .. } => self.check_index_expr(*target, *index, span),
            ExprKind::Field { target, field, .. } => self.check_field_expr(*target, *field, span),
            ExprKind::Unary { op, operand, .. } => self.check_unary(*op, *operand, span),
            ExprKind::Binary { op, lhs, rhs, .. } => self.check_binary(*op, *lhs, *rhs, span),
            ExprKind::Borrow {
                mutable, operand, ..
            } => self.check_borrow(*mutable, *operand, span),
            ExprKind::Cast { operand, ty, .. } => self.check_cast(*operand, *ty, span),
            ExprKind::Assign {
                target, op, value, ..
            } => self.check_assign(*target, *op, *value, span),
            ExprKind::Block { stmts, tail, .. } => self.check_block_expr(stmts, *tail, expected),
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => self.check_if_expr(*cond, *then_branch, *else_branch, span, expected),
            ExprKind::Match {
                scrutinee, arms, ..
            } => self.check_match_expr(*scrutinee, arms, span, expected),
            ExprKind::Return { value, .. } => {
                match value {
                    Some(value) => {
                        let _ = self.check_expr(*value, Some(self.return_ty));
                    }
                    None => {
                        if self.store.coerce(self.store.unit, self.return_ty).is_err() {
                            self.error_at(span, "return without value in non-unit function");
                        }
                    }
                }
                self.store.never
            }
            ExprKind::RecordLit { path, fields, .. } => {
                self.check_record_lit(path.as_ref(), fields, span, expected)
            }
            ExprKind::Tuple { elems, .. } => self.check_tuple_expr(elems, span, expected),
            ExprKind::Array { elems, .. } => self.check_array_expr(elems, span, expected),
            ExprKind::Lambda {
                params, ret, body, ..
            } => self.check_lambda_expr(params, *ret, *body, span, expected),
            ExprKind::While { cond, body, .. } => self.check_while_expr(*cond, *body),
            ExprKind::Loop { body, .. } => self.check_loop_expr(*body),
            ExprKind::For {
                pat, iter, body, ..
            } => self.check_for_expr(*pat, *iter, *body, span),
            ExprKind::Break { value, .. } => self.check_break(value.as_ref(), span),
            ExprKind::Continue { .. } => {
                if self.loops.is_empty() {
                    self.error_at(span, "`continue` outside a loop");
                }
                self.store.never
            }
        }
    }

    fn check_ident_value(
        &mut self,
        id: ExprId,
        name: Symbol,
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        if let Some(local) = self.lookup_local(name) {
            if self.flow.uninit.contains(&local) {
                let text = self.program.interner.resolve(name).to_owned();
                self.error_at(span, format!("use of uninitialized variable `{text}`"));
                return self.store.error;
            }
            return self.local_type(local).unwrap_or(self.store.error);
        }
        if let Some(ty) = self.lookup_global(name) {
            return ty;
        }
        if let Some(ty) = self.expected_unit_variant(id, name, expected) {
            return ty;
        }
        let path = vela_ast::Path::single(name, span);
        match self.program.resolve_value_path(self.module, &path) {
            Ok(ValuePath::Def(def)) => self.record_static_value(id, def, span),
            Ok(ValuePath::Variant {
                enum_def,
                variant_index,
            }) => {
                let ty = self.variant_value_type(enum_def, variant_index, expected, span);
                self.record_variant_value(id, enum_def, variant_index, ty);
                ty
            }
            Err(error) => {
                self.error_at(span, error);
                self.store.error
            }
        }
    }

    fn check_path_value(
        &mut self,
        id: ExprId,
        path: &vela_ast::Path,
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        match self.program.resolve_value_path(self.module, path) {
            Ok(ValuePath::Def(def)) => self.record_static_value(id, def, span),
            Ok(ValuePath::Variant {
                enum_def,
                variant_index,
            }) => {
                let ty = self.variant_value_type(enum_def, variant_index, expected, span);
                self.record_variant_value(id, enum_def, variant_index, ty);
                ty
            }
            Err(error) => {
                self.error_at(span, error);
                self.store.error
            }
        }
    }

    fn record_variant_value(
        &mut self,
        id: ExprId,
        enum_def: DefId,
        variant_index: usize,
        ty: TypeId,
    ) {
        let resolved = self.store.resolve_var(ty);
        let TypeKind::Enum { args, .. } = self.store.kind(resolved).clone() else {
            return;
        };
        self.values.insert(
            (self.unit_index, id),
            ValueTarget::Variant {
                enum_def,
                variant_index,
                enum_args: args,
            },
        );
    }

    fn record_static_value(&mut self, id: ExprId, def: DefId, span: Span) -> TypeId {
        let def_ref = self.program.def(def);
        if def_ref.kind == DefKind::Function {
            let Some(sig) = self.fn_sigs.get(&def).cloned() else {
                return self.store.error;
            };
            let (subst, params, ret) = self.instantiate_sig_full(&sig);
            let ty = self.store.alloc(TypeKind::Fn { params, ret });
            self.values
                .insert((self.unit_index, id), ValueTarget::Function { def, subst });
            return ty;
        }
        let name = self.program.def_name(def).to_owned();
        self.error_at(span, format!("`{name}` is not a runtime value"));
        self.store.error
    }

    fn expected_unit_variant(
        &mut self,
        id: ExprId,
        name: Symbol,
        expected: Option<TypeId>,
    ) -> Option<TypeId> {
        let expected = expected?;
        let resolved = self.store.resolve_var(expected);
        match self.store.kind(resolved).clone() {
            TypeKind::Enum { def, args, tags } => {
                let variants = self.enum_variants(def);
                if !variants.contains(&name) || tags.contains(&name) {
                    return None;
                }
                let index = self.variant_index_of(def, name)?;
                let mut new_tags = tags;
                new_tags.insert(name);
                self.values.insert(
                    (self.unit_index, id),
                    ValueTarget::Variant {
                        enum_def: def,
                        variant_index: index,
                        enum_args: args.clone(),
                    },
                );
                Some(self.store.alloc(TypeKind::Enum {
                    def,
                    args,
                    tags: new_tags,
                }))
            }
            TypeKind::Variant(row) => {
                let okay = self.store.normalize_row(&row).ok().and_then(|row| {
                    row.fields
                        .iter()
                        .enumerate()
                        .find(|(_, (label, _))| **label == name)
                        .map(|(index, (_, &payload))| (index, payload))
                })?;
                let (index, payload) = okay;
                let payload = self.store.resolve_var(payload);
                if !matches!(self.store.kind(payload), TypeKind::Unit) {
                    return None;
                }
                self.values.insert(
                    (self.unit_index, id),
                    ValueTarget::StructuralVariant {
                        variant_index: index,
                        tag: name,
                    },
                );
                Some(resolved)
            }
            _ => None,
        }
    }

    pub(crate) fn lookup_global(&self, name: Symbol) -> Option<TypeId> {
        let mut current = Some(self.module);
        while let Some(module) = current {
            if let Some(&ty) = self
                .module_globals
                .get(&module)
                .and_then(|globals| globals.get(&name))
            {
                return Some(ty);
            }
            current = self.program.module(module).parent;
        }
        None
    }
}
