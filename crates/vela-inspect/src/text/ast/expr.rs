use vela_ast::{ExprId, ExprKind};

use crate::render;

use super::AstPrinter;

impl<'a> AstPrinter<'a> {
    fn slot_expr(&mut self, role: &str, id: ExprId, depth: usize) {
        self.line_fmt(depth, format_args!("{role}:"));
        self.expr(id, depth + 1);
    }

    pub(super) fn expr(&mut self, id: ExprId, depth: usize) {
        let kind = self.analysis.enforest.unit.expr(id).kind.clone();
        let span = self.span_str(kind.span());
        match &kind {
            ExprKind::Error { .. } => self.line_fmt(depth, format_args!("e{} Error {span}", id.0)),
            ExprKind::Literal { value, .. } => {
                let value = render::literal(self.analysis, *value);
                self.line_fmt(depth, format_args!("e{} Literal {value} {span}", id.0));
            }
            ExprKind::Ident { name, .. } => {
                let name = self.sym(*name).to_owned();
                let resolved = self
                    .analysis
                    .enforest
                    .resolutions
                    .get(&id)
                    .and_then(|entry| *entry);
                let suffix = resolved
                    .map_or_else(String::new, |binding| format!(" -> binding #{}", binding.0));
                self.line_fmt(depth, format_args!("e{} Ident {name}{suffix} {span}", id.0));
            }
            ExprKind::Unit { .. } => self.line_fmt(depth, format_args!("e{} Unit {span}", id.0)),
            ExprKind::Path { path, .. } => {
                let path = render::path(self.analysis, path);
                self.line_fmt(depth, format_args!("e{} Path {path} {span}", id.0));
            }
            ExprKind::Break { value, .. } => {
                self.line_fmt(depth, format_args!("e{} Break {span}", id.0));
                if let Some(value) = value {
                    self.slot_expr("value", *value, depth + 1);
                }
            }
            ExprKind::Continue { .. } => {
                self.line_fmt(depth, format_args!("e{} Continue {span}", id.0));
            }
            ExprKind::Call { .. }
            | ExprKind::Index { .. }
            | ExprKind::Field { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Borrow { .. }
            | ExprKind::Cast { .. }
            | ExprKind::Assign { .. } => self.operator_expr(id, &kind, &span, depth),
            ExprKind::Block { .. }
            | ExprKind::If { .. }
            | ExprKind::Match { .. }
            | ExprKind::Return { .. }
            | ExprKind::While { .. }
            | ExprKind::Loop { .. }
            | ExprKind::For { .. } => self.control_expr(id, &kind, &span, depth),
            ExprKind::RecordLit { .. }
            | ExprKind::Tuple { .. }
            | ExprKind::Array { .. }
            | ExprKind::Lambda { .. } => {
                self.data_expr(id, &kind, &span, depth);
            }
        }
    }

    fn operator_expr(&mut self, id: ExprId, kind: &ExprKind<ExprId>, span: &str, depth: usize) {
        match kind {
            ExprKind::Call { callee, args, .. } => {
                self.line_fmt(
                    depth,
                    format_args!("e{} Call ({} args) {span}", id.0, args.len()),
                );
                self.slot_expr("callee", *callee, depth + 1);
                for (index, &arg) in args.iter().enumerate() {
                    let role = format!("arg {index}");
                    self.slot_expr(&role, arg, depth + 1);
                }
            }
            ExprKind::Index { target, index, .. } => {
                self.line_fmt(depth, format_args!("e{} Index {span}", id.0));
                self.slot_expr("target", *target, depth + 1);
                self.slot_expr("index", *index, depth + 1);
            }
            ExprKind::Field { target, field, .. } => {
                let field = self.sym(*field).to_owned();
                self.line_fmt(depth, format_args!("e{} Field .{field} {span}", id.0));
                self.slot_expr("target", *target, depth + 1);
            }
            ExprKind::Unary { op, operand, .. } => {
                let op = render::un_op(*op);
                self.line_fmt(depth, format_args!("e{} Unary {op} {span}", id.0));
                self.slot_expr("operand", *operand, depth + 1);
            }
            ExprKind::Binary { op, lhs, rhs, .. } => {
                let op = render::bin_op(*op);
                self.line_fmt(depth, format_args!("e{} Binary {op} {span}", id.0));
                self.slot_expr("lhs", *lhs, depth + 1);
                self.slot_expr("rhs", *rhs, depth + 1);
            }
            ExprKind::Borrow {
                mutable, operand, ..
            } => {
                let keyword = if *mutable { "&mut" } else { "&" };
                self.line_fmt(depth, format_args!("e{} Borrow {keyword} {span}", id.0));
                self.slot_expr("operand", *operand, depth + 1);
            }
            ExprKind::Cast { operand, ty, .. } => {
                let ty = render::ty(self.analysis, *ty, 0);
                self.line_fmt(depth, format_args!("e{} Cast as {ty} {span}", id.0));
                self.slot_expr("operand", *operand, depth + 1);
            }
            ExprKind::Assign {
                target, op, value, ..
            } => {
                let op = render::assign_op(*op);
                self.line_fmt(depth, format_args!("e{} Assign {op} {span}", id.0));
                self.slot_expr("target", *target, depth + 1);
                self.slot_expr("value", *value, depth + 1);
            }
            _ => {}
        }
    }

    fn control_expr(&mut self, id: ExprId, kind: &ExprKind<ExprId>, span: &str, depth: usize) {
        match kind {
            ExprKind::Block { stmts, tail, .. } => {
                self.line_fmt(
                    depth,
                    format_args!("e{} Block ({} statements) {span}", id.0, stmts.len()),
                );
                for (index, stmt) in stmts.iter().enumerate() {
                    self.line_fmt(depth + 1, format_args!("stmt {index}:"));
                    self.stmt(stmt, depth + 2);
                }
                if let Some(tail) = tail {
                    self.slot_expr("tail", *tail, depth + 1);
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
                ..
            } => {
                self.line_fmt(depth, format_args!("e{} If {span}", id.0));
                self.slot_expr("cond", *cond, depth + 1);
                self.slot_expr("then", *then_branch, depth + 1);
                if let Some(else_branch) = else_branch {
                    self.slot_expr("else", *else_branch, depth + 1);
                }
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.line_fmt(
                    depth,
                    format_args!("e{} Match ({} arms) {span}", id.0, arms.len()),
                );
                self.slot_expr("scrutinee", *scrutinee, depth + 1);
                for (index, arm) in arms.iter().enumerate() {
                    let pat = render::pat(self.analysis, arm.pat, 0);
                    self.line_fmt(depth + 1, format_args!("arm {index} ({pat}):"));
                    self.expr(arm.body, depth + 2);
                }
            }
            ExprKind::Return { value, .. } => {
                self.line_fmt(depth, format_args!("e{} Return {span}", id.0));
                if let Some(value) = value {
                    self.slot_expr("value", *value, depth + 1);
                }
            }
            ExprKind::While { cond, body, .. } => {
                self.line_fmt(depth, format_args!("e{} While {span}", id.0));
                self.slot_expr("cond", *cond, depth + 1);
                self.slot_expr("body", *body, depth + 1);
            }
            ExprKind::Loop { body, .. } => {
                self.line_fmt(depth, format_args!("e{} Loop {span}", id.0));
                self.slot_expr("body", *body, depth + 1);
            }
            ExprKind::For {
                pat, iter, body, ..
            } => {
                let pattern = render::pat(self.analysis, *pat, 0);
                self.line_fmt(depth, format_args!("e{} For ({pattern}) {span}", id.0));
                self.slot_expr("iter", *iter, depth + 1);
                self.slot_expr("body", *body, depth + 1);
            }
            _ => {}
        }
    }

    fn data_expr(&mut self, id: ExprId, kind: &ExprKind<ExprId>, span: &str, depth: usize) {
        match kind {
            ExprKind::RecordLit { path, fields, .. } => {
                let path = path.as_ref().map_or_else(String::new, |path| {
                    format!(" {}", render::path(self.analysis, path))
                });
                self.line_fmt(
                    depth,
                    format_args!("e{} RecordLit{path} ({} fields) {span}", id.0, fields.len()),
                );
                for field in fields {
                    let name = self.sym(field.name).to_owned();
                    self.line_fmt(depth + 1, format_args!("field {name}:"));
                    self.expr(field.value, depth + 2);
                }
            }
            ExprKind::Tuple { elems, .. } | ExprKind::Array { elems, .. } => {
                let label = if matches!(kind, ExprKind::Array { .. }) {
                    "Array"
                } else {
                    "Tuple"
                };
                self.line_fmt(
                    depth,
                    format_args!("e{} {label} ({} elems) {span}", id.0, elems.len()),
                );
                for (index, &elem) in elems.iter().enumerate() {
                    let role = format!("elem {index}");
                    self.slot_expr(&role, elem, depth + 1);
                }
            }
            ExprKind::Lambda {
                params, ret, body, ..
            } => {
                let params = self.params(params);
                let ret = ret.map_or_else(String::new, |ty| {
                    format!(" -> {}", render::ty(self.analysis, ty, 0))
                });
                self.line_fmt(
                    depth,
                    format_args!("e{} Lambda ({params}){ret} {span}", id.0),
                );
                self.slot_expr("body", *body, depth + 1);
            }
            _ => {}
        }
    }
}
