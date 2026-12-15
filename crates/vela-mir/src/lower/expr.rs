//! Expression and statement lowering.

use vela_ast::{ExprId, ExprKind, Literal, Stmt, UnOp};
use vela_base::{Span, Symbol};
use vela_types::ValueTarget;
use vela_types::types::TypeId;

use super::body::Lowerer;
use crate::facts::TypeFacts;
use crate::{Aggregate, CalleeRef, Constant, Operand, Place, Rvalue, StatementKind};

impl Lowerer<'_> {
    pub fn lower_expr(&mut self, id: ExprId) -> Operand {
        let kind = self.checked.program.units[self.unit]
            .unit
            .expr(id)
            .kind
            .clone();
        let span = kind.span();
        match kind {
            ExprKind::Error { .. } | ExprKind::Unit { .. } => self.unit_operand(),
            ExprKind::Literal { value, .. } => self.literal_operand(value, id, span),
            ExprKind::Ident { name, .. } => self.lower_ident(id, name, span),
            ExprKind::Path { .. } => self.lower_path(id, span),
            ExprKind::Call { callee, args, .. } => self.lower_call(id, callee, &args, span),
            ExprKind::Index { .. }
            | ExprKind::Field { .. }
            | ExprKind::Unary {
                op: UnOp::Deref, ..
            } => self.lower_place_value(id, span),
            ExprKind::Unary { op, operand, .. } => self.lower_unary(id, op, operand, span),
            ExprKind::Binary { op, lhs, rhs, .. } => self.lower_binary(id, op, lhs, rhs, span),
            ExprKind::Cast { operand, .. } => self.lower_cast(id, operand, span),
            ExprKind::Borrow {
                mutable, operand, ..
            } => self.lower_borrow(id, mutable, operand, span),
            ExprKind::Assign {
                target, op, value, ..
            } => {
                self.lower_assign(target, op, value, span);
                self.unit_operand()
            }
            ExprKind::Block { stmts, tail, .. } => self.lower_block(id, &stmts, tail, span),
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => self.lower_if_expr(id, cond, then_branch, else_branch, span),
            ExprKind::Match {
                scrutinee, arms, ..
            } => self.lower_match_expr(id, scrutinee, &arms, span),
            ExprKind::Return { value, .. } => {
                self.lower_return(value, span);
                self.unit_operand()
            }
            ExprKind::RecordLit { path, fields, .. } => {
                self.lower_record_lit(id, path.as_ref(), &fields, span)
            }
            ExprKind::Tuple { elems, .. } => self.lower_tuple(id, &elems, span),
            ExprKind::Array { elems, .. } => self.lower_array(id, &elems, span),
            ExprKind::While { cond, body, .. } => {
                self.lower_while(cond, body, span);
                self.unit_operand()
            }
            ExprKind::Loop { body, .. } => self.lower_loop(id, body, span),
            ExprKind::For {
                pat, iter, body, ..
            } => {
                self.lower_for(pat, iter, body, span);
                self.unit_operand()
            }
            ExprKind::Break { value, span: bspan } => {
                self.lower_break(value.as_ref().copied(), bspan);
                self.unit_operand()
            }
            ExprKind::Continue { .. } => {
                self.lower_continue(span);
                self.unit_operand()
            }
            ExprKind::Lambda { .. } => self.lower_lambda(id, span),
        }
    }

    fn lower_unary(&mut self, id: ExprId, op: UnOp, operand: ExprId, span: Span) -> Operand {
        let ty = self.expr_ty(id);
        let operand_ty = self.expr_ty(operand);
        let value = self.lower_expr(operand);
        if self.is_never(operand_ty) {
            return self.unit_operand();
        }
        self.temp_rvalue(Rvalue::Unary { op, operand: value }, ty, span)
    }

    fn lower_cast(&mut self, id: ExprId, operand: ExprId, span: Span) -> Operand {
        let ty = self.expr_ty(id);
        let operand_ty = self.expr_ty(operand);
        let value = self.lower_expr(operand);
        if self.is_never(operand_ty) {
            return self.unit_operand();
        }
        self.temp_rvalue(Rvalue::Cast { operand: value }, ty, span)
    }

    pub fn lower_to_place(&mut self, id: ExprId, place: Place) {
        let span = self.checked.program.units[self.unit].unit.expr(id).span();
        let ty = self.expr_ty(id);
        if self.is_never(ty) {
            let _ = self.lower_expr(id);
            return;
        }
        let value = self.lower_expr(id);
        self.emit_assign(place, Rvalue::Use(value), span);
    }

    pub fn lower_stmt(&mut self, stmt: &Stmt<ExprId>) -> bool {
        match stmt {
            Stmt::Bind {
                pat, value, span, ..
            } => {
                let ty = self.expr_ty(*value);
                if self.is_never(ty) {
                    let _ = self.lower_expr(*value);
                    return true;
                }
                self.lower_bind(*pat, *value, *span);
                false
            }
            Stmt::Expr { expr, .. } => {
                let ty = self.expr_ty(*expr);
                let _ = self.lower_expr(*expr);
                self.is_never(ty)
            }
            Stmt::Item { .. } => false,
        }
    }

    fn lower_bind(&mut self, pat: vela_ast::PatId, value: ExprId, span: Span) {
        let kind = self.checked.program.units[self.unit]
            .unit
            .pat(pat)
            .kind
            .clone();
        if let vela_ast::PatKind::Binding { name, mutable, .. } = kind {
            let ty = self.pattern_binding_ty(pat, name);
            let local = self.declare_local(Some(name), ty, span, mutable, false);
            self.emit(StatementKind::StorageLive(local), span);
            self.lower_to_place(value, Place::local(local));
            return;
        }
        let ty = self.expr_ty(value);
        let temp = self.new_temp(ty, span);
        self.lower_to_place(value, Place::local(temp));
        self.bind_pattern(pat, Place::local(temp), None);
    }

    pub fn pattern_binding_ty(&mut self, pat: vela_ast::PatId, name: Symbol) -> TypeId {
        let ty = self
            .checked
            .patterns
            .get(&(self.unit, pat))
            .and_then(|info| {
                info.bindings
                    .iter()
                    .find(|(symbol, _)| *symbol == name)
                    .map(|(_, ty)| *ty)
            })
            .unwrap_or(self.checked.types.error);
        self.resolve_ty(ty)
    }

    pub fn new_temp(&mut self, ty: TypeId, span: Span) -> crate::LocalId {
        let local = self.new_local(None, ty, span, false);
        self.emit(StatementKind::StorageLive(local), span);
        local
    }

    pub fn temp_rvalue(&mut self, rvalue: Rvalue, ty: TypeId, span: Span) -> Operand {
        let temp = self.new_temp(ty, span);
        self.emit_assign(Place::local(temp), rvalue, span);
        self.operand_for_local(temp, ty)
    }

    pub fn operand_for_local(&self, local: crate::LocalId, ty: TypeId) -> Operand {
        let place = Place::local(local);
        if TypeFacts::of(self.checked, ty).copy {
            Operand::Copy(place)
        } else {
            Operand::Move(place)
        }
    }

    fn literal_operand(&mut self, value: Literal, id: ExprId, span: Span) -> Operand {
        let ty = self.expr_ty(id);
        let _ = span;
        Operand::Constant(Constant::Literal { value, ty })
    }

    pub fn unit_operand(&mut self) -> Operand {
        Operand::Constant(Constant::Unit {
            ty: self.checked.types.unit,
        })
    }

    fn lower_lambda(&mut self, id: ExprId, span: Span) -> Operand {
        let mut types: Vec<_> = self
            .subst
            .types
            .iter()
            .map(|(&param, &ty)| (param, ty))
            .collect();
        types.sort_by_key(|(param, _)| *param);
        let mut rows: Vec<_> = self
            .subst
            .rows
            .iter()
            .map(|(&param, row)| (param, row.clone()))
            .collect();
        rows.sort_by_key(|(param, _)| *param);
        let key = crate::MonoKey {
            callee: CalleeRef::Lambda {
                unit: self.unit,
                module: self.module,
                expr: id,
            },
            types,
            rows,
        };
        if !self.discovered.contains(&key) {
            self.discovered.push(key.clone());
        }
        let ty = self.expr_ty(id);
        self.temp_rvalue(
            Rvalue::Use(Operand::Constant(Constant::FnRef { key, ty })),
            ty,
            span,
        )
    }

    fn lower_ident(&mut self, id: ExprId, name: Symbol, span: Span) -> Operand {
        if let Some(local) = self.lookup_local(name) {
            let ty = self
                .body
                .locals
                .get(local.0 as usize)
                .map_or(self.checked.types.error, |decl| decl.ty);
            return self.operand_for_place(Place::local(local), ty);
        }
        if self.checked.values.contains_key(&(self.unit, id)) {
            return self.lower_path(id, span);
        }
        let text = self.checked.program.interner.resolve(name);
        if matches!(self.body.key.callee, CalleeRef::Lambda { .. }) {
            self.error(
                span,
                format!("captured variable `{text}` is not supported in lambdas yet"),
            );
        } else {
            self.error(
                span,
                format!("module-level value `{text}` is not yet supported in MIR"),
            );
        }
        self.unit_operand()
    }

    fn lower_path(&mut self, id: ExprId, span: Span) -> Operand {
        match self.checked.values.get(&(self.unit, id)).cloned() {
            Some(ValueTarget::Variant {
                enum_def,
                variant_index,
                enum_args,
            }) => {
                let ty = self.expr_ty(id);
                let args = enum_args
                    .iter()
                    .map(|&arg| self.resolve_ty(arg))
                    .collect::<Vec<_>>();
                let tag = self.variant_tag(enum_def, variant_index);
                let aggregate = Aggregate::Variant {
                    enum_def,
                    variant_index,
                    tag,
                    enum_args: args,
                    payload: Vec::new(),
                };
                self.temp_rvalue(Rvalue::Aggregate(aggregate), ty, span)
            }
            Some(ValueTarget::StructuralVariant { variant_index, tag }) => {
                let ty = self.expr_ty(id);
                let aggregate = Aggregate::Variant {
                    enum_def: vela_types::DefId(0),
                    variant_index,
                    tag,
                    enum_args: Vec::new(),
                    payload: Vec::new(),
                };
                self.temp_rvalue(Rvalue::Aggregate(aggregate), ty, span)
            }
            Some(ValueTarget::Function { .. }) => {
                let Some(ValueTarget::Function { def, subst }) =
                    self.checked.values.get(&(self.unit, id)).cloned()
                else {
                    unreachable!();
                };
                let key = self.make_key(CalleeRef::Function(def), &subst);
                let ty = self.expr_ty(id);
                self.temp_rvalue(
                    Rvalue::Use(Operand::Constant(Constant::FnRef { key, ty })),
                    ty,
                    span,
                )
            }
            None => {
                self.error(span, "unresolved value path in MIR");
                self.unit_operand()
            }
        }
    }

    fn lower_place_value(&mut self, id: ExprId, span: Span) -> Operand {
        let Some(place) = self.place_from_expr(id) else {
            self.error(span, "expression is not a place");
            return self.unit_operand();
        };
        let ty = self.place_type(&place);
        self.operand_for_place(place, ty)
    }

    pub(super) fn operand_for_place(&self, place: Place, ty: TypeId) -> Operand {
        if TypeFacts::of(self.checked, ty).copy {
            Operand::Copy(place)
        } else {
            Operand::Move(place)
        }
    }
}
