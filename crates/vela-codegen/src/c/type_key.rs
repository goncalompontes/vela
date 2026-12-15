use vela_base::Idx;
use vela_mir::{TypeId, TypeKind};
use vela_types::types::RowTail;

use crate::CodegenError;

use super::types::{CTypeCtx, Subst, float_name, int_name, unresolved};

impl CTypeCtx<'_> {
    pub(super) fn resolve_param(&self, ty: TypeId, subst: &Subst) -> TypeId {
        let mut ty = self.program.types().resolve_var(ty);
        for _ in 0..32 {
            let TypeKind::Param(id) = self.program.types().kind(ty).clone() else {
                break;
            };
            let Some(&next) = subst.get(&id) else {
                break;
            };
            let next = self.program.types().resolve_var(next);
            if next == ty {
                break;
            }
            ty = next;
        }
        ty
    }

    pub(super) fn type_key(&self, ty: TypeId, subst: &Subst) -> Result<String, CodegenError> {
        self.type_key_depth(ty, subst, 0)
    }

    fn type_key_depth(
        &self,
        ty: TypeId,
        subst: &Subst,
        depth: usize,
    ) -> Result<String, CodegenError> {
        if depth > 48 {
            return Err(CodegenError::new("C type key recursion limit exceeded"));
        }
        let ty = self.resolve_param(ty, subst);
        Ok(match self.program.types().kind(ty).clone() {
            TypeKind::Error | TypeKind::Param(_) | TypeKind::Var(_) => return Err(unresolved(ty)),
            TypeKind::Never | TypeKind::Unit => "unit".to_owned(),
            TypeKind::Bool => "bool".to_owned(),
            TypeKind::Char => "char".to_owned(),
            TypeKind::Int(int) => int_name(int).to_owned(),
            TypeKind::Float(float) => float_name(float).to_owned(),
            TypeKind::String => "string".to_owned(),
            TypeKind::Str => "str".to_owned(),
            TypeKind::Ref { kind, inner } => {
                format!(
                    "{}<{}>",
                    kind.keyword(),
                    self.type_key_depth(inner, subst, depth + 1)?
                )
            }
            TypeKind::Fn { params, ret } => self.fn_key(&params, ret, subst)?,
            TypeKind::Tuple(elems) => {
                format!("tuple<{}>", self.keys_join(&elems, subst, depth + 1)?)
            }
            TypeKind::Array(elem) => {
                format!("slice<{}>", self.type_key_depth(elem, subst, depth + 1)?)
            }
            TypeKind::Record(row) => self.row_key(&row, subst, depth + 1, true)?,
            TypeKind::Variant(row) => self.row_key(&row, subst, depth + 1, false)?,
            TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => format!(
                "data:{}<{}>",
                def.0,
                self.keys_join(&args, subst, depth + 1)?
            ),
        })
    }

    fn keys_join(
        &self,
        types: &[TypeId],
        subst: &Subst,
        depth: usize,
    ) -> Result<String, CodegenError> {
        types
            .iter()
            .map(|&ty| self.type_key_depth(ty, subst, depth))
            .collect::<Result<Vec<_>, _>>()
            .map(|keys| keys.join(","))
    }

    fn row_key(
        &self,
        row: &vela_types::Row,
        subst: &Subst,
        depth: usize,
        record: bool,
    ) -> Result<String, CodegenError> {
        let row = self
            .program
            .types()
            .normalize_row(row)
            .map_err(|error| CodegenError::new(format!("invalid row: {error}")))?;
        let fields = row
            .fields
            .iter()
            .map(|(label, &field)| {
                Ok(format!(
                    "{}:{}",
                    label.index(),
                    self.type_key_depth(field, subst, depth)?
                ))
            })
            .collect::<Result<Vec<_>, CodegenError>>()?
            .join(",");
        let tail = match row.tail {
            RowTail::Closed => "closed".to_owned(),
            RowTail::Var(var) => format!("var{}", var.0),
            RowTail::Rigid(param) => format!("rigid{}", param.0),
        };
        Ok(format!(
            "{}{{ {} ; {} }}",
            if record { "record" } else { "variant" },
            fields,
            tail
        ))
    }

    pub(super) fn fn_key(
        &self,
        params: &[TypeId],
        ret: TypeId,
        subst: &Subst,
    ) -> Result<String, CodegenError> {
        Ok(format!(
            "fn({})->{}",
            self.keys_join(params, subst, 0)?,
            self.type_key(ret, subst)?
        ))
    }
}
