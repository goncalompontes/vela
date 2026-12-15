//! Expression and statement lowering.

use vela_ast::{ExprId, ExprKind, Literal, Stmt, UnOp};
use vela_base::{Span, Symbol};
use vela_types::ValueTarget;
use vela_types::types::TypeId;

use super::body::Lowerer;
use crate::facts::TypeFacts;
use crate::{Aggregate, Constant, Operand, Place, Rvalue, StatementKind};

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
            ExprKind::Unary { op, operand, .. } => {
                let ty = self.expr_ty(id);
                let value = self.lower_expr(operand);
                self.temp_rvalue(Rvalue::Unary { op, operand: value }, ty, span)
            }
            ExprKind::Binary { op, lhs, rhs, .. } => self.lower_binary(id, op, lhs, rhs, span),
            ExprKind::Borrow {
                mutable, operand, ..
            } => self.lower_borrow(id, mutable, operand, span),
            ExprKind::Assign {
                target, op, value, ..
            } => {
                self.lower_assign(target, op, value, span);
                self.unit_operand()
            }
            ExprKind::Block { stmts, tail, .. } => self.lower_block(&stmts, tail, span),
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
            ExprKind::Loop { body, .. } => {
                self.lower_loop(body, span);
                self.unit_operand()
            }
            ExprKind::For {
                pat, iter, body, ..
            } => {
                self.lower_for(pat, iter, body, span);
                self.unit_operand()
            }
            ExprKind::Break { .. } => {
                self.lower_break(span);
                self.unit_operand()
            }
            ExprKind::Continue { .. } => {
                self.lower_continue(span);
                self.unit_operand()
            }
            ExprKind::Lambda { span: lspan, .. } => {
                self.error(lspan, "lambdas are not yet supported in MIR");
                self.unit_operand()
            }
        }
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

    pub fn lower_stmt(&mut self, stmt: &Stmt<ExprId>) {
        match stmt {
            Stmt::Bind {
                pat, value, span, ..
            } => self.lower_bind(*pat, *value, *span),
            Stmt::Expr { expr, .. } => {
                let _ = self.lower_expr(*expr);
            }
            Stmt::Item { .. } => {}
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
        self.error(
            span,
            format!(
                "module-level value `{}` is not yet supported in MIR",
                self.checked.program.interner.resolve(name)
            ),
        );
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
            Some(ValueTarget::Function { .. }) => {
                self.error(span, "function values are not yet supported in MIR");
                self.unit_operand()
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
