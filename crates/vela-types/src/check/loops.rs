//! Loop expression checking with conservative flow joins.

use vela_ast::ExprId;
use vela_base::Span;

use super::TypeChecker;
use crate::types::TypeId;

impl TypeChecker<'_> {
    pub(crate) fn check_while_expr(&mut self, cond: ExprId, body: ExprId) -> TypeId {
        let _ = self.check_expr(cond, Some(self.store.bool_ty));
        let base = self.flow.clone();
        self.loop_depth += 1;
        self.push_scope();
        let _ = self.check_expr(body, None);
        self.pop_scope();
        self.loop_depth -= 1;
        let body_flow = self.flow.clone();
        self.flow = self.join_flows(&[base, body_flow]);
        self.store.unit
    }

    pub(crate) fn check_loop_expr(&mut self, body: ExprId) -> TypeId {
        let base = self.flow.clone();
        self.loop_depth += 1;
        self.push_scope();
        let _ = self.check_expr(body, None);
        self.pop_scope();
        self.loop_depth -= 1;
        let body_flow = self.flow.clone();
        self.flow = self.join_flows(&[base, body_flow]);
        self.store.never
    }

    pub(crate) fn check_for_expr(
        &mut self,
        pat: vela_ast::PatId,
        iter: ExprId,
        body: ExprId,
        span: Span,
    ) -> TypeId {
        let iter_ty = self.check_expr(iter, None);
        let elem = self.index_type(iter_ty).unwrap_or_else(|error| {
            self.error_at(span, error);
            self.store.error
        });
        let base = self.flow.clone();
        self.push_scope();
        let _ = self.check_pattern(pat, elem, None, span);
        self.loop_depth += 1;
        let _ = self.check_expr(body, None);
        self.loop_depth -= 1;
        self.pop_scope();
        let body_flow = self.flow.clone();
        self.flow = self.join_flows(&[base, body_flow]);
        self.store.unit
    }
}
