//! Expression and statement type checking.

use vela_ast::{BinOp, ExprId, ExprKind, Literal, Stmt, UnOp};
use vela_base::{Span, Symbol};

use super::TypeChecker;
use super::ValueTarget;
use super::flow::LocalId;
use crate::program::{DefId, DefKind, ValuePath};
use crate::types::{IntTy, RefMode, TypeId, TypeKind, VarKind};

impl TypeChecker<'_> {
    pub(crate) fn check_stmt(&mut self, stmt: &Stmt<ExprId>) -> Vec<(Symbol, LocalId)> {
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
                self.check_pattern(*pat, expected, None, *span).binds
            }
            Stmt::Expr { expr, .. } => {
                let _ = self.check_expr(*expr, None);
                Vec::new()
            }
            Stmt::Item { .. } => Vec::new(),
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
            ExprKind::Index { target, index, .. } => {
                let target_ty = self.check_expr(*target, None);
                let elem = self.index_type(target_ty).unwrap_or_else(|error| {
                    self.error_at(span, error);
                    self.store.error
                });
                let _ = self.check_expr(*index, Some(self.store.int_ty(IntTy::I32)));
                elem
            }
            ExprKind::Field { target, field, .. } => {
                let target_ty = self.check_expr(*target, None);
                self.field_type(target_ty, *field).unwrap_or_else(|error| {
                    self.error_at(span, error);
                    self.store.error
                })
            }
            ExprKind::Unary { op, operand, .. } => self.check_unary(*op, *operand, span),
            ExprKind::Binary { op, lhs, rhs, .. } => self.check_binary(*op, *lhs, *rhs, span),
            ExprKind::Borrow {
                mutable, operand, ..
            } => self.check_borrow(*mutable, *operand, span),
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
            ExprKind::Break { .. } | ExprKind::Continue { .. } => {
                if self.loop_depth == 0 {
                    self.error_at(span, "`break`/`continue` outside a loop");
                }
                self.store.never
            }
        }
    }

    pub(crate) fn literal_type(&mut self, value: Literal) -> TypeId {
        match value {
            Literal::Int(_) => self.store.fresh_int_var(),
            Literal::Float(_) => self.store.fresh_float_var(),
            Literal::String(_) => self.store.alloc(TypeKind::Ref {
                kind: RefMode::Shared,
                inner: self.store.str_ty,
            }),
            Literal::Char(_) => self.store.char_ty,
            Literal::Bool(_) => self.store.bool_ty,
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
        if let Some(ty) = self.expected_unit_variant(name, expected) {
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

    fn expected_unit_variant(&mut self, name: Symbol, expected: Option<TypeId>) -> Option<TypeId> {
        let expected = expected?;
        let resolved = self.store.resolve_var(expected);
        let TypeKind::Enum { def, args, tags } = self.store.kind(resolved).clone() else {
            return None;
        };
        let variants = self.enum_variants(def);
        if !variants.contains(&name) || tags.contains(&name) {
            return None;
        }
        let mut new_tags = tags;
        new_tags.insert(name);
        Some(self.store.alloc(TypeKind::Enum {
            def,
            args,
            tags: new_tags,
        }))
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

    fn check_unary(&mut self, op: UnOp, operand: ExprId, span: Span) -> TypeId {
        let operand_ty = self.check_expr(operand, None);
        match op {
            UnOp::Neg => self.ensure_numeric(operand_ty, span),
            UnOp::Not => {
                if self.store.coerce(operand_ty, self.store.bool_ty).is_err() {
                    self.error_at(span, "`!` requires a bool operand");
                    self.store.error
                } else {
                    self.store.bool_ty
                }
            }
            UnOp::Deref => {
                let ty = self.store.resolve_var(operand_ty);
                match self.store.kind(ty).clone() {
                    TypeKind::Ref { inner, .. } => inner,
                    TypeKind::Error => self.store.error,
                    _ => {
                        self.error_at(span, "cannot dereference non-reference type");
                        self.store.error
                    }
                }
            }
        }
    }

    fn check_binary(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let left = self.check_expr(lhs, None);
                let right = self.check_expr(rhs, None);
                let left = self.ensure_numeric(left, span);
                let right = self.ensure_numeric(right, span);
                match self.store.unify(left, right) {
                    Ok(ty) => self.store.resolve_var(ty),
                    Err(error) => {
                        self.error_at(span, error);
                        self.store.error
                    }
                }
            }
            BinOp::And | BinOp::Or => {
                let left = self.check_expr(lhs, Some(self.store.bool_ty));
                let right = self.check_expr(rhs, Some(self.store.bool_ty));
                let _ = (left, right);
                self.store.bool_ty
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let left = self.check_expr(lhs, None);
                let right = self.check_expr(rhs, None);
                let left_ty = self.store.resolve_var(left);
                let right_ty = self.store.resolve_var(right);
                let ordered = matches!(self.store.kind(left_ty), TypeKind::Char)
                    && matches!(self.store.kind(right_ty), TypeKind::Char);
                if !ordered {
                    let left = self.ensure_numeric(left, span);
                    let right = self.ensure_numeric(right, span);
                    if let Err(error) = self.store.unify(left, right) {
                        self.error_at(span, error);
                    }
                }
                self.store.bool_ty
            }
            BinOp::Eq | BinOp::Ne => {
                let left = self.check_expr(lhs, None);
                let right = self.check_expr(rhs, None);
                if self.store.unify(left, right).is_err() {
                    self.error_at(span, "comparison operands have incompatible types");
                }
                self.store.bool_ty
            }
            BinOp::Pipe => {
                let left = self.check_expr(lhs, None);
                let right = self.check_expr(rhs, None);
                let right = self.store.resolve_var(right);
                match self.store.kind(right).clone() {
                    TypeKind::Fn { params, ret } if params.len() == 1 => {
                        if let Err(error) = self.store.coerce(left, params[0]) {
                            self.error_at(span, error);
                        }
                        ret
                    }
                    _ => {
                        self.error_at(
                            span,
                            "`|>` requires a single-argument function on the right",
                        );
                        self.store.error
                    }
                }
            }
        }
    }

    pub(crate) fn ensure_numeric(&mut self, ty: TypeId, span: Span) -> TypeId {
        let ty = self.store.resolve_var(ty);
        match self.store.kind(ty).clone() {
            TypeKind::Int(_) | TypeKind::Float(_) => ty,
            TypeKind::Var(index) => match self.store.type_var_kind(index) {
                VarKind::Int | VarKind::Float => ty,
                VarKind::Any => {
                    let fresh = self.store.fresh_int_var();
                    self.store.unify(ty, fresh).unwrap_or(self.store.error)
                }
            },
            TypeKind::Error => self.store.error,
            _ => {
                self.error_at(span, "expected numeric type");
                self.store.error
            }
        }
    }
}
