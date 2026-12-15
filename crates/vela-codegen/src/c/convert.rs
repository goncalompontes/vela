//! Conversions between structural variant layouts (width coercion).

use vela_mir::{TypeId, TypeKind};

use crate::CodegenError;

use super::types::{CTypeCtx, Subst};

impl CTypeCtx<'_> {
    pub(super) fn convert_variant(
        &mut self,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<String>, CodegenError> {
        self.convert_variant_depth(source, target, 0)
    }

    fn convert_variant_depth(
        &mut self,
        source: TypeId,
        target: TypeId,
        depth: usize,
    ) -> Result<Option<String>, CodegenError> {
        if depth > 32 {
            return Err(CodegenError::new(
                "structural variant conversion recursion limit exceeded",
            ));
        }
        let source = self.program.types().resolve_var(source);
        let target = self.program.types().resolve_var(target);
        let (TypeKind::Variant(srow), TypeKind::Variant(trow)) = (
            self.program.types().kind(source).clone(),
            self.program.types().kind(target).clone(),
        ) else {
            return Ok(None);
        };
        let source_c = self.ctype(source)?;
        let target_c = self.ctype(target)?;
        if source_c == target_c {
            return Ok(None);
        }
        let srow = self
            .program
            .types()
            .normalize_row(&srow)
            .map_err(|error| CodegenError::new(format!("invalid variant row: {error}")))?;
        let trow = self
            .program
            .types()
            .normalize_row(&trow)
            .map_err(|error| CodegenError::new(format!("invalid variant row: {error}")))?;
        let key = format!(
            "conv:{}->{}",
            self.type_key(source, &Subst::new())?,
            self.type_key(target, &Subst::new())?
        );
        if let Some(name) = self.helper_names.get(&key) {
            return Ok(Some(name.clone()));
        }
        let name = format!("vela_conv_{}", self.next_id);
        self.next_id += 1;
        self.helper_names.insert(key, name.clone());
        let mut cases = Vec::new();
        for (source_index, (&label, &source_payload)) in srow.fields.iter().enumerate() {
            let Some(target_index) = trow.fields.keys().position(|key| *key == label) else {
                return Err(CodegenError::new(
                    "variant coercion target is missing a source label",
                ));
            };
            let target_payload = trow.fields[&label];
            let assignment = self.convert_payload(
                source_payload,
                target_payload,
                source_index,
                target_index,
                depth + 1,
            )?;
            cases.push(format!(
                "        case {source_index}: {{ output.tag = {target_index}; {assignment} break; }}"
            ));
        }
        let helper = format!(
            "static {target_c} {name}({source_c} input) {{\n    {target_c} output = {{0}};\n    switch (input.tag) {{\n{}\n        default: break;\n    }}\n    return output;\n}}",
            cases.join("\n")
        );
        self.helpers.push(helper);
        Ok(Some(name))
    }

    fn convert_payload(
        &mut self,
        source_payload: TypeId,
        target_payload: TypeId,
        source_index: usize,
        target_index: usize,
        depth: usize,
    ) -> Result<String, CodegenError> {
        let source_payload = self.program.types().resolve_var(source_payload);
        let target_payload = self.program.types().resolve_var(target_payload);
        let source_unit = matches!(self.program.types().kind(source_payload), TypeKind::Unit);
        let target_unit = matches!(self.program.types().kind(target_payload), TypeKind::Unit);
        if source_unit || target_unit {
            return Ok(String::new());
        }
        let source_c = self.ctype_in(source_payload, &Subst::new())?;
        let target_c = self.ctype_in(target_payload, &Subst::new())?;
        if source_c == target_c {
            return Ok(format!(
                "output.payload.v{target_index}._0 = input.payload.v{source_index}._0;"
            ));
        }
        if let Some(converted) =
            self.convert_variant_depth(source_payload, target_payload, depth)?
        {
            return Ok(format!(
                "output.payload.v{target_index}._0 = {converted}(input.payload.v{source_index}._0);"
            ));
        }
        Err(CodegenError::new(
            "nested structural variant payload coercion is not supported",
        ))
    }
}
