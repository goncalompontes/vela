//! Structural row-variant construction and payload helpers.

use vela_ast::ExprId;
use vela_base::{Span, Symbol};

use super::call::CallOutcome;
use super::{CallTarget, TypeChecker};
use crate::types::{Row, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn structural_variant_ctor(
        &mut self,
        name: Symbol,
        args: &[ExprId],
        span: Span,
        expected: TypeId,
        row: Row,
    ) -> CallOutcome {
        let Ok(row) = self.store.normalize_row(&row) else {
            self.error_at(span, "invalid structural variant row");
            return CallOutcome::plain(self.store.error);
        };
        let Some(index) = row.fields.keys().position(|label| *label == name) else {
            let text = self.program.interner.resolve(name).to_owned();
            self.error_at(span, format!("unknown structural variant `{text}`"));
            for &arg in args {
                let _ = self.check_expr(arg, None);
            }
            return CallOutcome::plain(self.store.error);
        };
        let payload_ty = row
            .fields
            .values()
            .nth(index)
            .copied()
            .unwrap_or(self.store.error);
        let payload_types = self.structural_payload_types(payload_ty);
        self.check_arg_list(args, &payload_types, span);
        CallOutcome::target(
            expected,
            CallTarget::StructuralVariant {
                variant_index: index,
                tag: name,
            },
            payload_types,
        )
    }

    pub(crate) fn structural_payload_types(&mut self, payload: TypeId) -> Vec<TypeId> {
        let payload = self.store.resolve_var(payload);
        match self.store.kind(payload).clone() {
            TypeKind::Unit => Vec::new(),
            TypeKind::Tuple(elems) => elems,
            _ => vec![payload],
        }
    }
}
