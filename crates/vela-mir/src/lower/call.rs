//! Call, constructor, builtin, and method lowering.

use vela_ast::{ExprId, ExprKind};
use vela_base::Span;
use vela_types::types::{RefMode, TypeId, TypeKind};
use vela_types::{BuiltinFn, CallInfo, CallTarget, Subst};

use super::body::Lowerer;
use super::subst::ResolvedSubst;
use crate::{
    Aggregate, Callee, CalleeRef, MonoKey, Operand, Place, Projection, Rvalue, Terminator,
};

pub(super) struct MethodCall<'a> {
    pub(super) id: ExprId,
    pub(super) callee: ExprId,
    pub(super) args: &'a [ExprId],
    pub(super) span: Span,
}

struct VariantCall<'a> {
    id: ExprId,
    enum_def: vela_types::DefId,
    variant_index: usize,
    enum_args: &'a [TypeId],
    args: &'a [ExprId],
    span: Span,
}

impl Lowerer<'_> {
    pub fn lower_call(
        &mut self,
        id: ExprId,
        callee_id: ExprId,
        args: &[ExprId],
        span: Span,
    ) -> Operand {
        let Some(info) = self.checked.calls.get(&(self.unit, id)).cloned() else {
            self.error(span, "missing type-checked call information");
            for &arg in args {
                let _ = self.lower_expr(arg);
            }
            return self.unit_operand();
        };
        match info.target.clone() {
            CallTarget::Variant {
                enum_def,
                variant_index,
                enum_args,
            } => self.lower_variant_call(VariantCall {
                id,
                enum_def,
                variant_index,
                enum_args: &enum_args,
                args,
                span,
            }),
            CallTarget::StructuralVariant { variant_index, tag } => {
                self.lower_structural_variant_call(id, variant_index, tag, args, span)
            }
            CallTarget::TraitMethod {
                trait_def,
                method_name,
            } => self.lower_trait_method_call(
                MethodCall {
                    id,
                    callee: callee_id,
                    args,
                    span,
                },
                trait_def,
                method_name,
                &info,
            ),
            CallTarget::Builtin(builtin) => {
                let args = self.lower_args(args, &info.params, span);
                self.finish_call(id, Callee::Builtin(builtin), args, span, builtin)
            }
            CallTarget::Function { def, subst } => {
                let key = self.make_key(CalleeRef::Function(def), &subst);
                self.lower_direct_call(id, key, args, &info.params, span)
            }
            CallTarget::Method {
                impl_index,
                method_index,
                subst,
            } => {
                let key = self.make_key(
                    CalleeRef::Method {
                        impl_index,
                        method_index,
                    },
                    &subst,
                );
                self.lower_method_call(
                    MethodCall {
                        id,
                        callee: callee_id,
                        args,
                        span,
                    },
                    &key,
                    &info,
                )
            }
            CallTarget::Indirect => {
                let callee = self.lower_expr(callee_id);
                let args = self.lower_args(args, &info.params, span);
                self.finish_call(id, Callee::Indirect(callee), args, span, BuiltinFn::Println)
            }
        }
    }

    pub(super) fn lower_method_call(
        &mut self,
        call: MethodCall<'_>,
        key: &MonoKey,
        info: &CallInfo,
    ) -> Operand {
        let kind = self.checked.program.units[self.unit]
            .unit
            .expr(call.callee)
            .kind
            .clone();
        let mut operands = Vec::new();
        let rest_params = match &kind {
            ExprKind::Field { target, .. } => {
                let receiver_param = info
                    .params
                    .first()
                    .copied()
                    .unwrap_or(self.checked.types.error);
                let receiver = self.lower_call_arg(*target, receiver_param, call.span);
                operands.push(receiver);
                info.params.get(1..).unwrap_or(&[])
            }
            _ => info.params.as_slice(),
        };
        let rest = self.lower_args(call.args, rest_params, call.span);
        operands.extend(rest);
        let temp_ty = self.expr_ty(call.id);
        let temp = self.new_temp(temp_ty, call.span);
        self.emit_assign(
            Place::local(temp),
            Rvalue::Call {
                callee: Callee::Mono(key.clone()),
                args: operands,
            },
            call.span,
        );
        self.operand_for_local(temp, temp_ty)
    }

    fn lower_direct_call(
        &mut self,
        id: ExprId,
        key: MonoKey,
        args: &[ExprId],
        params: &[TypeId],
        span: Span,
    ) -> Operand {
        let args = self.lower_args(args, params, span);
        let temp_ty = self.expr_ty(id);
        let temp = self.new_temp(temp_ty, span);
        self.emit_assign(
            Place::local(temp),
            Rvalue::Call {
                callee: Callee::Mono(key),
                args,
            },
            span,
        );
        self.operand_for_local(temp, temp_ty)
    }

    fn lower_variant_call(&mut self, call: VariantCall<'_>) -> Operand {
        let concrete_args = call
            .enum_args
            .iter()
            .map(|&arg| self.resolve_ty(arg))
            .collect::<Vec<_>>();
        let payload_types =
            self.enum_payload_types(call.enum_def, &concrete_args, call.variant_index);
        let payload = call
            .args
            .iter()
            .enumerate()
            .map(|(index, &arg)| {
                let expected = payload_types
                    .get(index)
                    .copied()
                    .unwrap_or(self.checked.types.error);
                self.lower_call_arg(arg, expected, call.span)
            })
            .collect();
        let ty = self.expr_ty(call.id);
        let aggregate = Aggregate::Variant {
            enum_def: call.enum_def,
            variant_index: call.variant_index,
            tag: self.variant_tag(call.enum_def, call.variant_index),
            enum_args: concrete_args,
            payload,
        };
        self.temp_rvalue(Rvalue::Aggregate(aggregate), ty, call.span)
    }

    fn finish_call(
        &mut self,
        id: ExprId,
        callee: Callee,
        args: Vec<Operand>,
        span: Span,
        builtin: BuiltinFn,
    ) -> Operand {
        if builtin == BuiltinFn::Panic {
            let temp = self.new_temp(self.checked.types.unit, span);
            self.emit_assign(Place::local(temp), Rvalue::Call { callee, args }, span);
            self.set_terminator(Terminator::Unreachable);
            let next = self.new_block();
            self.start_block(next);
            return self.unit_operand();
        }
        let temp_ty = self.expr_ty(id);
        self.temp_rvalue(Rvalue::Call { callee, args }, temp_ty, span)
    }

    fn lower_args(&mut self, args: &[ExprId], params: &[TypeId], span: Span) -> Vec<Operand> {
        args.iter()
            .enumerate()
            .map(|(index, &arg)| {
                let param = params
                    .get(index)
                    .copied()
                    .unwrap_or(self.checked.types.error);
                self.lower_call_arg(arg, param, span)
            })
            .collect()
    }

    pub(super) fn lower_call_arg(&mut self, arg: ExprId, param: TypeId, span: Span) -> Operand {
        let param = self.resolve_ty(param);
        let resolved = self.checked.types.resolve_var(param);
        let ref_kind = match self.checked.types.kind(resolved).clone() {
            TypeKind::Ref { kind, inner } => Some((kind, inner)),
            _ => None,
        };
        let Some((kind, inner)) = ref_kind else {
            return self.lower_value_arg(arg, param, span);
        };
        let arg_kind = self.checked.program.units[self.unit]
            .unit
            .expr(arg)
            .kind
            .clone();
        if matches!(arg_kind, ExprKind::Borrow { .. }) {
            return self.lower_expr(arg);
        }
        let arg_ty = self.expr_ty(arg);
        let arg_ty_resolved = self.checked.types.resolve_var(arg_ty);
        if let TypeKind::Ref { kind: arg_kind, .. } =
            self.checked.types.kind(arg_ty_resolved).clone()
        {
            let reborrow = !matches!(arg_kind, RefMode::Shared) || !matches!(kind, RefMode::Shared);
            if reborrow && let Some(place) = self.place_from_expr(arg) {
                let pointee_ty = self.resolve_ty(inner);
                let deref = place.with_projection(Projection::Deref { ty: pointee_ty });
                let mutable = !matches!(kind, RefMode::Shared);
                let (loan, origin) = self.new_loan(mutable, deref.clone(), span);
                let temp = self.new_temp(param, span);
                self.emit_assign(
                    Place::local(temp),
                    Rvalue::Ref {
                        mutable,
                        place: deref,
                        loan,
                        origin,
                    },
                    span,
                );
                return self.operand_for_local(temp, param);
            }
            return self.lower_expr(arg);
        }
        let place = if let Some(place) = self.place_from_expr(arg) {
            place
        } else {
            let value = self.lower_expr(arg);
            let temp_ty = self.resolve_ty(inner);
            let temp = self.new_temp(temp_ty, span);
            self.emit_assign(Place::local(temp), Rvalue::Use(value), span);
            Place::local(temp)
        };
        let mutable = !matches!(kind, RefMode::Shared);
        let (loan, origin) = self.new_loan(mutable, place.clone(), span);
        let temp = self.new_temp(param, span);
        self.emit_assign(
            Place::local(temp),
            Rvalue::Ref {
                mutable,
                place,
                loan,
                origin,
            },
            span,
        );
        self.operand_for_local(temp, param)
    }

    fn lower_value_arg(&mut self, arg: ExprId, param: TypeId, span: Span) -> Operand {
        let value = self.lower_expr(arg);
        let arg_ty = self.expr_ty(arg);
        let arg_resolved = self.checked.types.resolve_var(arg_ty);
        let param_resolved = self.checked.types.resolve_var(param);
        let both_variants = matches!(self.checked.types.kind(arg_resolved), TypeKind::Variant(_))
            && matches!(
                self.checked.types.kind(param_resolved),
                TypeKind::Variant(_)
            );
        if both_variants && arg_resolved != param_resolved {
            let temp_ty = self.resolve_ty(param);
            let temp = self.new_temp(temp_ty, span);
            self.emit_assign(Place::local(temp), Rvalue::Use(value), span);
            return self.operand_for_local(temp, temp_ty);
        }
        value
    }

    pub(super) fn make_key(&mut self, callee: CalleeRef, subst: &Subst) -> MonoKey {
        let resolved = ResolvedSubst::compose(self.checked, subst, &self.subst);
        let key = MonoKey {
            callee,
            types: resolved.types.into_iter().collect(),
            rows: resolved.rows.into_iter().collect(),
        };
        if !self.discovered.contains(&key) {
            self.discovered.push(key.clone());
        }
        key
    }

    fn enum_payload_types(
        &mut self,
        enum_def: vela_types::DefId,
        enum_args: &[TypeId],
        variant_index: usize,
    ) -> Vec<TypeId> {
        let Some(info) = self.checked.data_infos.get(&enum_def).cloned() else {
            return Vec::new();
        };
        let vela_types::DataKindInfo::Variant(variants) = &info.kind else {
            return Vec::new();
        };
        let Some((_, payload)) = variants.get(variant_index) else {
            return Vec::new();
        };
        payload
            .iter()
            .map(|&ty| self.data_type(enum_def, enum_args, ty))
            .collect()
    }
}
