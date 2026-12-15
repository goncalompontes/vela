//! Monomorphized trait method dispatch in MIR lowering.

use vela_ast::{ExprId, ExprKind};
use vela_base::Span;
use vela_types::CallInfo;
use vela_types::types::{TypeId, TypeKind};

use super::body::Lowerer;
use super::call::MethodCall;
use crate::{Aggregate, CalleeRef, Operand, Rvalue};

impl Lowerer<'_> {
    pub(super) fn lower_trait_method_call(
        &mut self,
        call: MethodCall<'_>,
        trait_def: vela_types::DefId,
        method_name: vela_base::Symbol,
        info: &CallInfo,
    ) -> Operand {
        let kind = self.checked.program.units[self.unit]
            .unit
            .expr(call.callee)
            .kind
            .clone();
        let ExprKind::Field { target, .. } = kind else {
            self.error(call.span, "trait method call must have a field receiver");
            return self.unit_operand();
        };
        let raw_ty = self.expr_ty(target);
        let mut recv_ty = self.checked.types.resolve_var(raw_ty);
        while let TypeKind::Ref { inner, .. } = self.checked.types.kind(recv_ty).clone() {
            recv_ty = self.checked.types.resolve_var(inner);
        }
        let Some((impl_index, method_index, subst)) =
            self.resolve_trait_method(trait_def, method_name, recv_ty)
        else {
            self.error(
                call.span,
                format!(
                    "no trait implementation found for this receiver ({})",
                    self.checked.types.display(recv_ty)
                ),
            );
            return self.unit_operand();
        };
        let key = self.make_key(
            CalleeRef::Method {
                impl_index,
                method_index,
            },
            &subst,
        );
        self.lower_method_call(call, &key, info)
    }

    pub(super) fn resolve_trait_method(
        &self,
        trait_def: vela_types::DefId,
        method_name: vela_base::Symbol,
        recv_ty: vela_types::types::TypeId,
    ) -> Option<(usize, usize, vela_types::Subst)> {
        for (impl_index, info) in self.checked.impls.iter().enumerate() {
            if info.trait_def != Some(trait_def) {
                continue;
            }
            let Some(method_index) = info
                .methods
                .iter()
                .position(|(decl, _)| decl.name == method_name)
            else {
                continue;
            };
            let mut subst = vela_types::Subst::default();
            if self.match_impl_type(info.self_ty, recv_ty, &mut subst, 0) {
                return Some((impl_index, method_index, subst));
            }
        }
        None
    }

    pub(super) fn match_impl_type(
        &self,
        pattern: vela_types::types::TypeId,
        actual: vela_types::types::TypeId,
        subst: &mut vela_types::Subst,
        depth: usize,
    ) -> bool {
        if depth > 32 {
            return false;
        }
        let pattern = self.checked.types.resolve_var(pattern);
        let actual = self.checked.types.resolve_var(actual);
        let kind = self.checked.types.kind(pattern).clone();
        if let TypeKind::Param(param) = kind {
            if let Some(&existing) = subst.types.get(&param) {
                return existing == actual;
            }
            subst.types.insert(param, actual);
            return true;
        }
        if pattern == actual {
            return true;
        }
        match (kind, self.checked.types.kind(actual).clone()) {
            (TypeKind::Named { def: d1, args: a1 }, TypeKind::Named { def: d2, args: a2 })
            | (
                TypeKind::Enum {
                    def: d1, args: a1, ..
                },
                TypeKind::Enum {
                    def: d2, args: a2, ..
                },
            ) if d1 == d2 && a1.len() == a2.len() => a1
                .into_iter()
                .zip(a2)
                .all(|(p, a)| self.match_impl_type(p, a, subst, depth + 1)),
            (TypeKind::Tuple(a), TypeKind::Tuple(b)) if a.len() == b.len() => a
                .into_iter()
                .zip(b)
                .all(|(p, a)| self.match_impl_type(p, a, subst, depth + 1)),
            (TypeKind::Array(p), TypeKind::Array(a)) => {
                self.match_impl_type(p, a, subst, depth + 1)
            }
            (
                TypeKind::Ref {
                    kind: k1,
                    inner: i1,
                },
                TypeKind::Ref {
                    kind: k2,
                    inner: i2,
                },
            ) if k1 == k2 => self.match_impl_type(i1, i2, subst, depth + 1),
            _ => self.checked.types.display(pattern) == self.checked.types.display(actual),
        }
    }
    pub(super) fn structural_payload_type(&mut self, ty: TypeId, index: usize) -> Option<TypeId> {
        let ty = self.checked.types.resolve_var(ty);
        let TypeKind::Variant(row) = self.checked.types.kind(ty).clone() else {
            return None;
        };
        let row = self.checked.types.normalize_row(&row).ok()?;
        row.fields.values().nth(index).copied()
    }

    pub(super) fn structural_params(&mut self, ty: TypeId, index: usize) -> Vec<TypeId> {
        let Some(mut payload) = self.structural_payload_type(ty, index) else {
            return Vec::new();
        };
        payload = self.resolve_ty(payload);
        payload = self.checked.types.resolve_var(payload);
        match self.checked.types.kind(payload).clone() {
            TypeKind::Unit => Vec::new(),
            TypeKind::Tuple(elems) => elems
                .into_iter()
                .map(|elem| self.resolve_ty(elem))
                .collect(),
            _ => vec![payload],
        }
    }

    pub(super) fn lower_structural_variant_call(
        &mut self,
        id: ExprId,
        variant_index: usize,
        tag: vela_base::Symbol,
        args: &[ExprId],
        span: Span,
    ) -> Operand {
        let ty = self.expr_ty(id);
        let params = self.structural_params(ty, variant_index);
        let payload = if params.len() > 1 {
            let elems = args
                .iter()
                .enumerate()
                .map(|(index, &arg)| {
                    let expected = params
                        .get(index)
                        .copied()
                        .unwrap_or(self.checked.types.error);
                    self.lower_call_arg(arg, expected, span)
                })
                .collect();
            let tuple_ty = self.checked.types.alloc(TypeKind::Tuple(params.clone()));
            let tuple = self.temp_rvalue(
                Rvalue::Aggregate(Aggregate::Tuple { elems }),
                tuple_ty,
                span,
            );
            vec![tuple]
        } else if let Some(&arg) = args.first() {
            let expected = params.first().copied().unwrap_or(self.checked.types.error);
            vec![self.lower_call_arg(arg, expected, span)]
        } else {
            Vec::new()
        };
        let aggregate = Aggregate::Variant {
            enum_def: vela_types::DefId(0),
            variant_index,
            tag,
            enum_args: Vec::new(),
            payload,
        };
        self.temp_rvalue(Rvalue::Aggregate(aggregate), ty, span)
    }
}
