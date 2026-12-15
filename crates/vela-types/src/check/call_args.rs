//! Function-call argument checking and implicit borrows.

use vela_ast::{ExprId, ExprKind};
use vela_base::Span;

use super::TypeChecker;
use crate::types::{RefMode, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(super) fn check_args_untyped(&mut self, args: &[ExprId]) {
        for &arg in args {
            let _ = self.check_expr(arg, None);
        }
    }

    pub(crate) fn check_arg_list(&mut self, args: &[ExprId], params: &[TypeId], span: Span) {
        if args.len() != params.len() {
            self.error_at(
                span,
                format!("expected {} arguments, found {}", params.len(), args.len()),
            );
        }
        for (index, &arg) in args.iter().enumerate() {
            let Some(&param) = params.get(index) else {
                let _ = self.check_expr(arg, None);
                continue;
            };
            let param = self.store.resolve_var(param);
            self.check_one_arg(arg, param);
            let param = self.store.resolve_var(param);
            self.widen_mut_arg(arg, param);
        }
    }

    pub(super) fn check_one_arg(&mut self, arg: ExprId, param: TypeId) {
        let param = self.store.resolve_var(param);
        if matches!(self.current_expr_kind(arg), ExprKind::Borrow { .. }) {
            let _ = self.check_expr(arg, Some(param));
            return;
        }
        let TypeKind::Ref { kind, inner } = self.store.kind(param).clone() else {
            let _ = self.check_expr(arg, Some(param));
            return;
        };
        if matches!(kind, RefMode::Out) {
            let _ = self.check_expr(arg, Some(param));
            return;
        }
        if self.auto_borrow_arg(arg, param) {
            let _ = self.check_expr(arg, None);
            return;
        }
        if self.resolve_place(arg).is_some() {
            let _ = self.check_expr(arg, Some(param));
            return;
        }
        let actual = self.check_expr(arg, None);
        if self.store.coerce(actual, param).is_ok() {
            return;
        }
        if self.store.coerce(actual, inner).is_ok() {
            return;
        }
        let span = self.current_expr_kind(arg).span();
        let expected = self.store.display(param);
        self.error_at(span, format!("type mismatch: expected {expected}"));
    }

    pub(super) fn auto_borrow_arg(&mut self, arg: ExprId, param: TypeId) -> bool {
        let param = self.store.resolve_var(param);
        let TypeKind::Ref { kind, inner } = self.store.kind(param).clone() else {
            return false;
        };
        if matches!(kind, RefMode::Out) {
            return false;
        }
        let Some(place) = self.resolve_place(arg) else {
            return false;
        };
        if matches!(kind, RefMode::Mutable | RefMode::Own) && self.place_writable(&place).is_err() {
            return false;
        }
        let actual = match self.place_type(&place) {
            Ok(ty) => self.store.resolve_var(ty),
            Err(_) => return false,
        };
        self.store.coerce(actual, inner).is_ok()
    }
}
