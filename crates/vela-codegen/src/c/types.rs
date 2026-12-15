//! C type naming and aggregate declarations for the bootstrap backend.

use std::collections::{BTreeMap, BTreeSet};

use vela_base::Idx;
use vela_mir::{MirProgram, TypeId, TypeKind};
use vela_types::{DataKindInfo, DefDecl};

use crate::CodegenError;

pub struct CTypeCtx<'a> {
    program: &'a MirProgram,
    names: BTreeMap<TypeId, String>,
    definitions: Vec<String>,
    declared: BTreeSet<String>,
    in_progress: BTreeSet<TypeId>,
}

impl<'a> CTypeCtx<'a> {
    pub fn new(program: &'a MirProgram) -> Self {
        Self {
            program,
            names: BTreeMap::new(),
            definitions: Vec::new(),
            declared: BTreeSet::new(),
            in_progress: BTreeSet::new(),
        }
    }

    pub fn definitions(&self) -> &[String] {
        &self.definitions
    }

    pub fn ctype(&mut self, ty: TypeId) -> Result<String, CodegenError> {
        let ty = self.program.types().resolve_var(ty);
        if let Some(name) = self.names.get(&ty) {
            return Ok(name.clone());
        }
        let kind = self.program.types().kind(ty).clone();
        let name = match kind.clone() {
            TypeKind::Error | TypeKind::Param(_) | TypeKind::Var(_) => {
                return Err(CodegenError::new(format!(
                    "cannot generate C for unresolved type {}",
                    self.program.types().display(ty)
                )));
            }
            TypeKind::Never | TypeKind::Unit => "uint8_t".to_owned(),
            TypeKind::Bool => "bool".to_owned(),
            TypeKind::Char => "uint32_t".to_owned(),
            TypeKind::Int(int) => int_name(int).to_owned(),
            TypeKind::Float(float) => float_name(float).to_owned(),
            TypeKind::String => "vela_string".to_owned(),
            TypeKind::Str => "vela_str".to_owned(),
            TypeKind::Fn { .. } => {
                return Err(CodegenError::new(
                    "function values are not supported by the C backend yet",
                ));
            }
            TypeKind::Ref { inner, .. } => {
                let inner_ty = self.program.types().resolve_var(inner);
                match self.program.types().kind(inner_ty).clone() {
                    TypeKind::Str | TypeKind::Array(_) => self.ctype(inner_ty)?,
                    _ => format!("{}*", self.ctype(inner_ty)?),
                }
            }
            _ => self.aggregate_type(ty, kind)?,
        };
        self.names.insert(ty, name.clone());
        Ok(name)
    }

    fn aggregate_type(&mut self, ty: TypeId, kind: TypeKind) -> Result<String, CodegenError> {
        match kind {
            TypeKind::Tuple(elems) => {
                let name = format!("vela_tuple_{}", ty.0);
                self.declare(&ty, &name, |ctx| {
                    let fields = elems
                        .iter()
                        .enumerate()
                        .map(|(index, &elem)| Ok(format!("    {} _{};", ctx.ctype(elem)?, index)))
                        .collect::<Result<Vec<_>, CodegenError>>()?
                        .join("\n");
                    Ok(format!("typedef struct {{\n{fields}\n}} {name};"))
                })?;
                Ok(name)
            }
            TypeKind::Array(elem) => {
                let elem_ty = self.program.types().resolve_var(elem);
                let elem_c = self.ctype(elem_ty)?;
                let name = format!("vela_slice_{}", sanitize_name(&elem_c));
                self.declare(&ty, &name, |_ctx| {
                    Ok(format!(
                        "typedef struct {{\n    {elem_c}* ptr;\n    size_t len;\n}} {name};"
                    ))
                })?;
                Ok(name)
            }
            TypeKind::Record(row) => {
                let name = format!("vela_record_{}", ty.0);
                let row =
                    self.program.types().normalize_row(&row).map_err(|error| {
                        CodegenError::new(format!("invalid record row: {error}"))
                    })?;
                self.declare(&ty, &name, |ctx| {
                    let fields = row
                        .fields
                        .iter()
                        .map(|(label, &field)| {
                            Ok(format!("    {} f_{};", ctx.ctype(field)?, label.index()))
                        })
                        .collect::<Result<Vec<_>, CodegenError>>()?
                        .join("\n");
                    Ok(format!("typedef struct {{\n{fields}\n}} {name};"))
                })?;
                Ok(name)
            }
            TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => {
                self.nominal(&ty, def, &args)
            }
            TypeKind::Variant(_) => Err(CodegenError::new(
                "structural variant codegen is not supported yet",
            )),
            _ => Err(CodegenError::new("type is not a C aggregate")),
        }
    }

    fn declare(
        &mut self,
        ty: &TypeId,
        name: &str,
        build: impl FnOnce(&mut Self) -> Result<String, CodegenError>,
    ) -> Result<(), CodegenError> {
        if self.declared.contains(name) {
            return Ok(());
        }
        if self.in_progress.contains(ty) {
            return Err(CodegenError::new(
                "recursive by-value C layout is not supported yet",
            ));
        }
        self.in_progress.insert(*ty);
        let definition = build(self)?;
        self.in_progress.remove(ty);
        self.declared.insert(name.to_owned());
        self.definitions.push(definition);
        Ok(())
    }

    fn nominal(
        &mut self,
        ty: &TypeId,
        def: vela_types::DefId,
        args: &[TypeId],
    ) -> Result<String, CodegenError> {
        let info = self
            .program
            .checked
            .data_infos
            .get(&def)
            .cloned()
            .ok_or_else(|| CodegenError::new("missing data layout information"))?;
        if !info.generics.is_empty() {
            return Err(CodegenError::new(
                "generic data codegen is not supported by the C backend yet",
            ));
        }
        let _ = args;
        let name = format!("vela_data_{}", def.0);
        match &info.kind {
            DataKindInfo::Record(fields) => {
                let fields = fields
                    .iter()
                    .map(|&(label, field)| {
                        Ok(format!("    {} f_{};", self.ctype(field)?, label.index()))
                    })
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join("\n");
                self.declare(ty, &name, |_ctx| {
                    Ok(format!("typedef struct {{\n{fields}\n}} {name};"))
                })?;
            }
            DataKindInfo::Tuple(fields) => {
                let fields = fields
                    .iter()
                    .enumerate()
                    .map(|(index, &field)| Ok(format!("    {} _{};", self.ctype(field)?, index)))
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join("\n");
                self.declare(ty, &name, |_ctx| {
                    Ok(format!("typedef struct {{\n{fields}\n}} {name};"))
                })?;
            }
            DataKindInfo::Variant(_) => {
                let definition = self.enum_definition(def, &name)?;
                self.declare(ty, &name, |_ctx| Ok(definition))?;
            }
        }
        Ok(name)
    }

    fn enum_definition(
        &mut self,
        def: vela_types::DefId,
        name: &str,
    ) -> Result<String, CodegenError> {
        let variants = enum_variants(self.program, def);
        let mut members = Vec::new();
        for (index, (tag, payload)) in variants.iter().enumerate() {
            if payload.is_empty() {
                continue;
            }
            let fields = payload
                .iter()
                .enumerate()
                .map(|(field_index, &field)| {
                    Ok(format!("        {} _{};", self.ctype(field)?, field_index))
                })
                .collect::<Result<Vec<_>, CodegenError>>()?
                .join("\n");
            let tag_name = self.program.checked.program.interner.resolve(*tag);
            members.push(format!(
                "        struct {{\n{fields}\n        }} v{index}; /* {tag_name} */"
            ));
        }
        let members = if members.is_empty() {
            "        char _unit;".to_owned()
        } else {
            members.join("\n")
        };
        Ok(format!(
            "typedef struct {{\n    int32_t tag;\n    union {{\n{members}\n    }} payload;\n}} {name};"
        ))
    }
}

fn enum_variants(
    program: &MirProgram,
    def: vela_types::DefId,
) -> Vec<(vela_base::Symbol, Vec<TypeId>)> {
    let DefDecl::Data(decl) = program.checked.program.def(def).decl.clone() else {
        return Vec::new();
    };
    let vela_ast::DataKind::Variant(variants) = decl.kind else {
        return Vec::new();
    };
    let Some(info) = program.checked.data_infos.get(&def) else {
        return Vec::new();
    };
    let DataKindInfo::Variant(fields) = &info.kind else {
        return Vec::new();
    };
    variants
        .iter()
        .zip(fields.iter())
        .map(|(variant, (_, payload))| (variant.name, payload.clone()))
        .collect()
}

fn int_name(ty: vela_types::IntTy) -> &'static str {
    match ty {
        vela_types::IntTy::I8 => "int8_t",
        vela_types::IntTy::I16 => "int16_t",
        vela_types::IntTy::I32 => "int32_t",
        vela_types::IntTy::I64 => "int64_t",
        vela_types::IntTy::Isize => "intptr_t",
        vela_types::IntTy::U8 => "uint8_t",
        vela_types::IntTy::U16 => "uint16_t",
        vela_types::IntTy::U32 => "uint32_t",
        vela_types::IntTy::U64 => "uint64_t",
        vela_types::IntTy::Usize => "size_t",
    }
}

fn float_name(ty: vela_types::FloatTy) -> &'static str {
    match ty {
        vela_types::FloatTy::F32 => "float",
        vela_types::FloatTy::F64 => "double",
    }
}

fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}
