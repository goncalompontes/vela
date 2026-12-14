//! Method receiver and mutable-argument refinement widening.

use vela_ast::{ExprId, ExprKind, UnOp};

use super::TypeChecker;
use super::flow::Place;
use crate::types::{RefMode, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn auto_deref_type(&self, ty: TypeId) -> TypeId {
        let mut current = self.store.resolve_var(ty);
        for _ in 0..32 {
            match self.store.kind(current).clone() {
                TypeKind::Ref {
                    kind: RefMode::Shared | RefMode::Mutable | RefMode::Own,
                    inner,
                } => current = self.store.resolve_var(inner),
                _ => break,
            }
        }
        current
    }

    pub(crate) fn widen_receiver_place(&mut self, place: &Place, expected_inner: TypeId) {
        let expected_inner = self.store.resolve_var(expected_inner);
        let TypeKind::Enum {
            tags: expected_tags,
            ..
        } = self.store.kind(expected_inner).clone()
        else {
            return;
        };
        let Ok(current) = self.place_type(place) else {
            return;
        };
        let current = self.store.resolve_var(current);
        if let TypeKind::Ref {
            kind,
            inner: current_inner,
        } = self.store.kind(current).clone()
        {
            let current_inner = self.store.resolve_var(current_inner);
            if let TypeKind::Enum { def, args, tags } = self.store.kind(current_inner).clone()
                && tags.is_subset(&expected_tags)
            {
                let inner = self.store.alloc(TypeKind::Enum {
                    def,
                    args,
                    tags: expected_tags,
                });
                let refined = self.store.alloc(TypeKind::Ref { kind, inner });
                self.assign_place_type(place, refined);
            }
        } else if let TypeKind::Enum { def, args, tags } = self.store.kind(current).clone()
            && tags.is_subset(&expected_tags)
        {
            let refined = self.store.alloc(TypeKind::Enum {
                def,
                args,
                tags: expected_tags,
            });
            self.assign_place_type(place, refined);
        }
    }

    pub(crate) fn widen_mut_arg(&mut self, arg_id: ExprId, expected: TypeId) {
        let expected = self.store.resolve_var(expected);
        let TypeKind::Ref {
            kind: expected_kind,
            inner: expected_inner,
        } = self.store.kind(expected).clone()
        else {
            return;
        };
        if !matches!(
            expected_kind,
            RefMode::Mutable | RefMode::Own | RefMode::Out
        ) {
            return;
        }
        let expected_inner = self.store.resolve_var(expected_inner);
        let TypeKind::Enum {
            def: expected_def,
            args: expected_args,
            tags: expected_tags,
        } = self.store.kind(expected_inner).clone()
        else {
            return;
        };
        let arg_kind = self.current_expr_kind(arg_id);
        match arg_kind {
            ExprKind::Borrow {
                mutable: true,
                operand,
                ..
            } => {
                let Some(place) = self.resolve_place(operand) else {
                    return;
                };
                let Ok(current) = self.place_type(&place) else {
                    return;
                };
                let current = self.store.resolve_var(current);
                if let TypeKind::Enum { def, args, tags } = self.store.kind(current).clone()
                    && def == expected_def
                    && args.len() == expected_args.len()
                    && tags.is_subset(&expected_tags)
                {
                    self.assign_place_type(&place, expected_inner);
                }
            }
            ExprKind::Ident { .. }
            | ExprKind::Field { .. }
            | ExprKind::Index { .. }
            | ExprKind::Unary {
                op: UnOp::Deref, ..
            } => {
                let Some(place) = self.resolve_place(arg_id) else {
                    return;
                };
                let Ok(current) = self.place_type(&place) else {
                    return;
                };
                let current = self.store.resolve_var(current);
                if let TypeKind::Ref {
                    kind: current_kind,
                    inner: current_inner,
                } = self.store.kind(current).clone()
                    && current_kind == expected_kind
                {
                    let current_inner = self.store.resolve_var(current_inner);
                    if let TypeKind::Enum { def, args, tags } =
                        self.store.kind(current_inner).clone()
                        && def == expected_def
                        && args.len() == expected_args.len()
                        && tags.is_subset(&expected_tags)
                    {
                        self.assign_place_type(&place, expected);
                    }
                }
            }
            _ => {}
        }
    }
}
