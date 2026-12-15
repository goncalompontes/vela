//! Aggregate, block, and helper lowering.

use vela_ast::{ExprId, Stmt};
use vela_base::{Idx, Span, Symbol};
use vela_types::DefDecl;
use vela_types::types::{TypeId, TypeKind};

use super::body::Lowerer;
use crate::{Aggregate, Operand, Place, Rvalue};

impl Lowerer<'_> {
    pub(super) fn lower_block(
        &mut self,
        id: ExprId,
        stmts: &[Stmt<ExprId>],
        tail: Option<ExprId>,
        span: Span,
    ) -> Operand {
        let block_ty = self.expr_ty(id);
        let result = if self.is_unit(block_ty) || self.is_never(block_ty) {
            None
        } else {
            Some(self.new_temp(block_ty, span))
        };
        self.push_scope();
        let mut diverged = false;
        for stmt in stmts {
            if self.lower_stmt(stmt) {
                diverged = true;
                break;
            }
        }
        if !diverged && let Some(tail) = tail {
            if let Some(result) = result {
                self.lower_to_place(tail, Place::local(result));
            } else {
                let _ = self.lower_expr(tail);
            }
        }
        self.pop_scope();
        if let Some(result) = result {
            self.operand_for_local(result, block_ty)
        } else {
            self.unit_operand()
        }
    }

    pub(super) fn lower_record_lit(
        &mut self,
        id: ExprId,
        path: Option<&vela_ast::Path>,
        fields: &[vela_ast::FieldInit<ExprId>],
        span: Span,
    ) -> Operand {
        let values = fields
            .iter()
            .map(|field| (field.name, self.lower_expr(field.value)))
            .collect::<Vec<_>>();
        let ty = self.expr_ty(id);
        let aggregate = match path {
            Some(path) => match self.checked.program.resolve_type_path(self.module, path) {
                Ok(vela_types::TypePath::Def(def)) => {
                    let (def, args) = match self
                        .checked
                        .types
                        .kind(self.checked.types.resolve_var(ty))
                        .clone()
                    {
                        TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => {
                            (def, args)
                        }
                        _ => (def, Vec::new()),
                    };
                    Aggregate::Nominal {
                        def,
                        args,
                        fields: values,
                    }
                }
                _ => Aggregate::Record { fields: values },
            },
            None => Aggregate::Record { fields: values },
        };
        self.temp_rvalue(Rvalue::Aggregate(aggregate), ty, span)
    }

    pub(super) fn lower_tuple(&mut self, id: ExprId, elems: &[ExprId], span: Span) -> Operand {
        let values = elems.iter().map(|&elem| self.lower_expr(elem)).collect();
        let ty = self.expr_ty(id);
        self.temp_rvalue(
            Rvalue::Aggregate(Aggregate::Tuple { elems: values }),
            ty,
            span,
        )
    }

    pub(super) fn lower_array(&mut self, id: ExprId, elems: &[ExprId], span: Span) -> Operand {
        let values = elems.iter().map(|&elem| self.lower_expr(elem)).collect();
        let ty = self.expr_ty(id);
        self.temp_rvalue(
            Rvalue::Aggregate(Aggregate::Array { elems: values }),
            ty,
            span,
        )
    }

    pub(super) fn is_unit(&self, ty: TypeId) -> bool {
        matches!(
            self.checked.types.kind(self.checked.types.resolve_var(ty)),
            TypeKind::Unit
        )
    }

    pub(super) fn variant_tag(&self, enum_def: vela_types::DefId, index: usize) -> Symbol {
        let DefDecl::Data(decl) = self.checked.program.def(enum_def).decl.clone() else {
            return Symbol::from_usize(0);
        };
        let vela_ast::DataKind::Variant(variants) = decl.kind else {
            return Symbol::from_usize(0);
        };
        variants
            .get(index)
            .map_or(Symbol::from_usize(0), |variant| variant.name)
    }
}
