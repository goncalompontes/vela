//! Tuple, array, and lambda expression checking.

use vela_ast::{ExprId, Param, TypeExprId};
use vela_base::Span;

use super::TypeChecker;
use crate::types::{TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_tuple_expr(
        &mut self,
        elems: &[ExprId],
        _span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let expected_elems = expected.and_then(|expected| {
            let expected = self.store.resolve_var(expected);
            match self.store.kind(expected).clone() {
                TypeKind::Tuple(types) if types.len() == elems.len() => Some(types),
                _ => None,
            }
        });
        let types = elems
            .iter()
            .enumerate()
            .map(|(index, &elem)| {
                let hint = expected_elems
                    .as_ref()
                    .and_then(|types| types.get(index).copied());
                self.check_expr(elem, hint)
            })
            .collect();
        self.store.alloc(TypeKind::Tuple(types))
    }

    pub(crate) fn check_array_expr(
        &mut self,
        elems: &[ExprId],
        _span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let expected_elem = expected.and_then(|expected| {
            let expected = self.store.resolve_var(expected);
            match self.store.kind(expected).clone() {
                TypeKind::Array(elem) => Some(elem),
                _ => None,
            }
        });
        let mut inferred: Option<TypeId> = expected_elem;
        for &elem in elems {
            let ty = self.check_expr(elem, inferred);
            inferred = Some(match inferred {
                Some(current) => self.store.join(current, ty).unwrap_or(current),
                None => ty,
            });
        }
        let elem_ty = inferred.unwrap_or_else(|| self.store.fresh_type_var());
        self.store.alloc(TypeKind::Array(elem_ty))
    }

    pub(crate) fn check_lambda_expr(
        &mut self,
        params: &[Param],
        ret: Option<TypeExprId>,
        body: ExprId,
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let expected_fn = expected.and_then(|expected| {
            let expected = self.store.resolve_var(expected);
            match self.store.kind(expected).clone() {
                TypeKind::Fn { params, ret } => Some((params, ret)),
                _ => None,
            }
        });
        self.push_scope();
        let mut param_types = Vec::new();
        for (index, param) in params.iter().enumerate() {
            let ty = if let Some(ty) = param.ty {
                self.resolve_body_type(ty)
            } else if let Some((expected_params, _)) = &expected_fn {
                expected_params.get(index).copied().unwrap_or_else(|| {
                    self.error_at(param.span, "lambda parameter requires a type");
                    self.store.error
                })
            } else {
                self.error_at(param.span, "lambda parameter requires a type annotation");
                self.store.error
            };
            self.declare_local(param.name, ty, true);
            param_types.push(ty);
        }
        let ret_ty = if let Some(ret) = ret {
            self.resolve_body_type(ret)
        } else if let Some((_, expected_ret)) = expected_fn {
            expected_ret
        } else {
            self.error_at(span, "lambda requires a return type annotation");
            self.store.error
        };
        let _ = self.check_expr(body, Some(ret_ty));
        self.pop_scope();
        self.store.alloc(TypeKind::Fn {
            params: param_types,
            ret: ret_ty,
        })
    }
}
