//! Drop and move helper generation for the C bootstrap backend.

use vela_base::Idx;
use vela_mir::{TypeId, TypeKind};
use vela_types::{DataKindInfo, DefId};

use super::types::{CTypeCtx, Subst};
use crate::CodegenError;

impl CTypeCtx<'_> {
    pub(super) fn needs_drop(&mut self, ty: TypeId) -> Result<bool, CodegenError> {
        self.needs_drop_in(ty, &Subst::new(), 0)
    }

    fn needs_drop_in(
        &mut self,
        ty: TypeId,
        subst: &Subst,
        depth: usize,
    ) -> Result<bool, CodegenError> {
        if depth > 32 {
            return Err(CodegenError::new(
                "C drop analysis recursion limit exceeded",
            ));
        }
        let ty = self.resolve_param(ty, subst);
        let key = self.type_key(ty, subst)?;
        if let Some(cached) = self.drop_cache.get(&key) {
            return Ok(*cached);
        }
        let result = match self.program.types().kind(ty).clone() {
            TypeKind::String => true,
            TypeKind::Tuple(elems) => self.any_needs_drop(&elems, subst, depth)?,
            TypeKind::Record(row) | TypeKind::Variant(row) => {
                let row = self
                    .program
                    .types()
                    .normalize_row(&row)
                    .map_err(|error| CodegenError::new(format!("invalid row: {error}")))?;
                let fields = row.fields.values().copied().collect::<Vec<_>>();
                self.any_needs_drop(&fields, subst, depth)?
            }
            TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => {
                let (info, data_subst) = self.data_info(def, &args, subst)?;
                let fields = match &info.kind {
                    DataKindInfo::Record(fields) => {
                        fields.iter().map(|(_, ty)| *ty).collect::<Vec<_>>()
                    }
                    DataKindInfo::Tuple(fields) => fields.clone(),
                    DataKindInfo::Variant(variants) => variants
                        .iter()
                        .flat_map(|(_, payload)| payload.iter().copied())
                        .collect(),
                };
                self.any_needs_drop(&fields, &data_subst, depth)?
            }
            _ => false,
        };
        self.drop_cache.insert(key, result);
        Ok(result)
    }

    fn any_needs_drop(
        &mut self,
        fields: &[TypeId],
        subst: &Subst,
        depth: usize,
    ) -> Result<bool, CodegenError> {
        for &field in fields {
            if self.needs_drop_in(field, subst, depth + 1)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn drop_helper(&mut self, ty: TypeId) -> Result<Option<String>, CodegenError> {
        self.drop_helper_in(ty, &Subst::new())
    }

    fn drop_helper_in(
        &mut self,
        ty: TypeId,
        subst: &Subst,
    ) -> Result<Option<String>, CodegenError> {
        if !self.needs_drop_in(ty, subst, 0)? {
            return Ok(None);
        }
        let ty = self.resolve_param(ty, subst);
        let key = self.type_key(ty, subst)?;
        if let Some(name) = self.helper_names.get(&key) {
            return Ok(Some(name.clone()));
        }
        let ctype = self.ctype_in(ty, subst)?;
        let name = format!("vela_drop_{}", self.next_id);
        self.next_id += 1;
        self.helper_names.insert(key, name.clone());
        let body = self.drop_body(ty, subst)?;
        let body = if body.trim().is_empty() {
            "    (void)value;".to_owned()
        } else {
            body
        };
        self.helpers
            .push(format!("static void {name}({ctype}* value) {{\n{body}\n}}"));
        Ok(Some(name))
    }

    fn drop_body(&mut self, ty: TypeId, subst: &Subst) -> Result<String, CodegenError> {
        match self.program.types().kind(ty).clone() {
            TypeKind::String => Ok("    vela_string_drop(value);".to_owned()),
            TypeKind::Tuple(elems) => {
                self.drop_fields(elems.iter().copied(), subst, |i| format!("value->_{i}"))
            }
            TypeKind::Record(row) => {
                let row = self
                    .program
                    .types()
                    .normalize_row(&row)
                    .map_err(|error| CodegenError::new(format!("invalid row: {error}")))?;
                let fields = row.fields.into_iter().collect::<Vec<_>>();
                let mut lines = Vec::new();
                for (label, field) in fields {
                    if !self.needs_drop_in(field, subst, 0)? {
                        continue;
                    }
                    if let Some(helper) = self.drop_helper_in(field, subst)? {
                        lines.push(format!("    {helper}(&value->f_{});", label.index()));
                    }
                }
                Ok(lines.join("\n"))
            }
            TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => {
                self.nominal_drop_body(def, &args, subst)
            }
            TypeKind::Variant(row) => self.structural_variant_drop_body(&row, subst),
            TypeKind::Array(_)
            | TypeKind::Ref { .. }
            | TypeKind::Fn { .. }
            | TypeKind::Error
            | TypeKind::Never
            | TypeKind::Unit
            | TypeKind::Bool
            | TypeKind::Char
            | TypeKind::Int(_)
            | TypeKind::Float(_)
            | TypeKind::Str
            | TypeKind::Param(_)
            | TypeKind::Var(_) => Ok(String::new()),
        }
    }

    fn drop_fields<I, F>(
        &mut self,
        fields: I,
        subst: &Subst,
        access: F,
    ) -> Result<String, CodegenError>
    where
        I: Iterator<Item = TypeId>,
        F: Fn(usize) -> String,
    {
        let mut lines = Vec::new();
        for (index, field) in fields.enumerate() {
            if !self.needs_drop_in(field, subst, 0)? {
                continue;
            }
            if let Some(helper) = self.drop_helper_in(field, subst)? {
                let place = access(index);
                lines.push(format!("    {helper}(&{place});"));
            }
        }
        Ok(lines.join("\n"))
    }

    fn nominal_drop_body(
        &mut self,
        def: DefId,
        args: &[TypeId],
        subst: &Subst,
    ) -> Result<String, CodegenError> {
        let (info, data_subst) = self.data_info(def, args, subst)?;
        match &info.kind {
            DataKindInfo::Record(fields) => {
                let mut lines = Vec::new();
                for &(label, field) in fields {
                    if !self.needs_drop_in(field, &data_subst, 0)? {
                        continue;
                    }
                    if let Some(helper) = self.drop_helper_in(field, &data_subst)? {
                        lines.push(format!("    {helper}(&value->f_{});", label.index()));
                    }
                }
                Ok(lines.join("\n"))
            }
            DataKindInfo::Tuple(fields) => {
                let mut lines = Vec::new();
                for (index, &field) in fields.iter().enumerate() {
                    if !self.needs_drop_in(field, &data_subst, 0)? {
                        continue;
                    }
                    if let Some(helper) = self.drop_helper_in(field, &data_subst)? {
                        lines.push(format!("    {helper}(&value->_{index});"));
                    }
                }
                Ok(lines.join("\n"))
            }
            DataKindInfo::Variant(variants) => {
                let mut cases = Vec::new();
                for (variant_index, (_, payload)) in variants.iter().enumerate() {
                    let mut lines = Vec::new();
                    for (field_index, &field) in payload.iter().enumerate() {
                        if !self.needs_drop_in(field, &data_subst, 0)? {
                            continue;
                        }
                        if let Some(helper) = self.drop_helper_in(field, &data_subst)? {
                            lines.push(format!(
                                "            {helper}(&value->payload.v{variant_index}._{field_index});"
                            ));
                        }
                    }
                    if !lines.is_empty() {
                        cases.push(format!(
                            "        case {variant_index}: {{\n{}\n            break;\n        }}",
                            lines.join("\n")
                        ));
                    }
                }
                if cases.is_empty() {
                    return Ok(String::new());
                }
                Ok(format!(
                    "    switch (value->tag) {{\n{}\n    }}",
                    cases.join("\n")
                ))
            }
        }
    }

    fn structural_variant_drop_body(
        &mut self,
        row: &vela_types::Row,
        subst: &Subst,
    ) -> Result<String, CodegenError> {
        let row = self
            .program
            .types()
            .normalize_row(row)
            .map_err(|error| CodegenError::new(format!("invalid variant row: {error}")))?;
        let mut cases = Vec::new();
        for (variant_index, (_, &payload)) in row.fields.iter().enumerate() {
            let payload = self.resolve_param(payload, subst);
            if matches!(self.program.types().kind(payload), TypeKind::Unit) {
                continue;
            }
            if !self.needs_drop_in(payload, subst, 0)? {
                continue;
            }
            if let Some(helper) = self.drop_helper_in(payload, subst)? {
                cases.push(format!(
                    "        case {variant_index}: {{\n            {helper}(&value->payload.v{variant_index}._0);\n            break;\n        }}"
                ));
            }
        }
        if cases.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "    switch (value->tag) {{\n{}\n    }}",
            cases.join("\n")
        ))
    }

    pub(super) fn move_helper(&mut self, ty: TypeId) -> Result<Option<String>, CodegenError> {
        if !self.needs_drop(ty)? {
            return Ok(None);
        }
        let key = self.type_key(ty, &Subst::new())?;
        if let Some(name) = self.move_names.get(&key) {
            return Ok(Some(name.clone()));
        }
        let ctype = self.ctype(ty)?;
        let name = format!("vela_move_{}", self.next_id);
        self.next_id += 1;
        self.helpers.push(format!(
            "static {ctype} {name}({ctype}* value) {{\n    {ctype} moved = *value;\n    *value = ({ctype}){{0}};\n    return moved;\n}}"
        ));
        self.move_names.insert(key, name.clone());
        Ok(Some(name))
    }

    fn data_info(
        &self,
        def: DefId,
        args: &[TypeId],
        outer: &Subst,
    ) -> Result<(vela_types::DataInfo, Subst), CodegenError> {
        let info = self
            .program
            .checked
            .data_infos
            .get(&def)
            .cloned()
            .ok_or_else(|| CodegenError::new("missing data layout information"))?;
        let mut data_subst = outer.clone();
        for (param, &arg) in info.generics.iter().zip(args.iter()) {
            if param.used_type {
                data_subst.insert(param.id, arg);
            }
        }
        Ok((info, data_subst))
    }
}
