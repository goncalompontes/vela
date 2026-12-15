//! Loop expression checking with break-value inference and divergence.

use vela_ast::ExprId;
use vela_base::Span;

use super::{LoopCtx, TypeChecker};
use crate::types::TypeId;

impl TypeChecker<'_> {
    pub(crate) fn check_while_expr(&mut self, cond: ExprId, body: ExprId) -> TypeId {
        let cond_ty = self.check_expr(cond, Some(self.store.bool_ty));
        if self.is_never(cond_ty) {
            return self.store.never;
        }
        let base = self.flow.clone();
        self.loops.push(LoopCtx {
            break_ty: None,
            allows_value: false,
            break_flows: Vec::new(),
        });
        self.push_scope();
        let body_ty = self.check_expr(body, None);
        self.pop_scope();
        let ctx = self.loops.pop().expect("loop context");
        let body_flow = self.flow.clone();
        let mut flows = vec![base];
        if !self.is_never(body_ty) {
            flows.push(body_flow);
        }
        flows.extend(ctx.break_flows);
        self.flow = self.join_flows(&flows);
        self.store.unit
    }

    pub(crate) fn check_loop_expr(&mut self, body: ExprId) -> TypeId {
        let base = self.flow.clone();
        self.loops.push(LoopCtx {
            break_ty: None,
            allows_value: true,
            break_flows: Vec::new(),
        });
        self.push_scope();
        let _ = self.check_expr(body, None);
        self.pop_scope();
        let ctx = self.loops.pop().expect("loop context");
        self.flow = if ctx.break_flows.is_empty() {
            base
        } else {
            self.join_flows(&ctx.break_flows)
        };
        ctx.break_ty.unwrap_or(self.store.never)
    }

    pub(crate) fn check_for_expr(
        &mut self,
        pat: vela_ast::PatId,
        iter: ExprId,
        body: ExprId,
        span: Span,
    ) -> TypeId {
        let iter_ty = self.check_expr(iter, None);
        if self.is_never(iter_ty) {
            return self.store.never;
        }
        let elem = self.index_type(iter_ty).unwrap_or_else(|error| {
            self.error_at(span, error);
            self.store.error
        });
        let base = self.flow.clone();
        self.push_scope();
        let _ = self.check_pattern(pat, elem, None, span);
        self.loops.push(LoopCtx {
            break_ty: None,
            allows_value: false,
            break_flows: Vec::new(),
        });
        let body_ty = self.check_expr(body, None);
        let ctx = self.loops.pop().expect("loop context");
        self.pop_scope();
        let body_flow = self.flow.clone();
        let mut flows = vec![base];
        if !self.is_never(body_ty) {
            flows.push(body_flow);
        }
        flows.extend(ctx.break_flows);
        self.flow = self.join_flows(&flows);
        self.store.unit
    }

    pub(crate) fn check_break(&mut self, value: Option<&ExprId>, span: Span) -> TypeId {
        let Some(ctx) = self.loops.last().cloned() else {
            self.error_at(span, "`break` outside a loop");
            return self.store.never;
        };
        let value_ty = match value {
            Some(&value) => {
                if !ctx.allows_value {
                    self.error_at(span, "`break` with a value is only allowed in `loop`");
                }
                let ty = self.check_expr(value, None);
                if ctx.allows_value { Some(ty) } else { None }
            }
            None => Some(self.store.unit),
        };
        if let Some(ty) = value_ty
            && !self.is_never(ty)
        {
            let existing = self.loops.last().and_then(|ctx| ctx.break_ty);
            let joined = match existing {
                Some(current) => match self.store.join(current, ty) {
                    Ok(joined) => joined,
                    Err(error) => {
                        self.error_at(span, error);
                        self.store.error
                    }
                },
                None => ty,
            };
            let flow = self.flow.clone();
            if let Some(loop_ctx) = self.loops.last_mut() {
                loop_ctx.break_ty = Some(joined);
                loop_ctx.break_flows.push(flow);
            }
        }
        self.store.never
    }
}
