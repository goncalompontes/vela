//! Canonical C type naming and aggregate declarations.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vela_base::Idx;
use vela_mir::{MirProgram, TypeId, TypeKind};
use vela_types::{DataKindInfo, DefId, ParamId};

use crate::CodegenError;

pub(super) type Subst = HashMap<ParamId, TypeId>;

pub struct CTypeCtx<'a> {
    pub(super) program: &'a MirProgram,
    pub(super) names_by_key: BTreeMap<String, String>,
    pub(super) definitions: Vec<String>,
    pub(super) helpers: Vec<String>,
    pub(super) helper_names: BTreeMap<String, String>,
    pub(super) move_names: BTreeMap<String, String>,
    pub(super) drop_cache: BTreeMap<String, bool>,
    pub(super) in_progress: BTreeSet<String>,
    pub(super) next_id: usize,
}

impl<'a> CTypeCtx<'a> {
    pub fn new(program: &'a MirProgram) -> Self {
        Self {
            program,
            names_by_key: BTreeMap::new(),
            definitions: Vec::new(),
            helpers: Vec::new(),
            helper_names: BTreeMap::new(),
            move_names: BTreeMap::new(),
            drop_cache: BTreeMap::new(),
            in_progress: BTreeSet::new(),
            next_id: 0,
        }
    }

    pub fn definitions(&self) -> &[String] {
        &self.definitions
    }

    pub fn helper_definitions(&self) -> &[String] {
        &self.helpers
    }

    pub fn ctype(&mut self, ty: TypeId) -> Result<String, CodegenError> {
        self.ctype_in(ty, &Subst::new())
    }

    pub(super) fn ctype_in(&mut self, ty: TypeId, subst: &Subst) -> Result<String, CodegenError> {
        let ty = self.resolve_param(ty, subst);
        match self.program.types().kind(ty).clone() {
            TypeKind::Error | TypeKind::Param(_) | TypeKind::Var(_) => Err(unresolved(ty)),
            TypeKind::Never | TypeKind::Unit => Ok("uint8_t".to_owned()),
            TypeKind::Bool => Ok("bool".to_owned()),
            TypeKind::Char => Ok("uint32_t".to_owned()),
            TypeKind::Int(int) => Ok(int_name(int).to_owned()),
            TypeKind::Float(float) => Ok(float_name(float).to_owned()),
            TypeKind::String => Ok("vela_string".to_owned()),
            TypeKind::Str => Ok("vela_str".to_owned()),
            TypeKind::Fn { params, ret } => self.fn_type(&params, ret, subst),
            TypeKind::Ref { inner, .. } => self.ref_type(inner, subst),
            TypeKind::Tuple(_)
            | TypeKind::Array(_)
            | TypeKind::Record(_)
            | TypeKind::Variant(_)
            | TypeKind::Named { .. }
            | TypeKind::Enum { .. } => self.aggregate_type(ty, subst),
        }
    }

    fn aggregate_type(&mut self, ty: TypeId, subst: &Subst) -> Result<String, CodegenError> {
        let key = self.type_key(ty, subst)?;
        let kind = self.program.types().kind(ty).clone();
        let prefix = aggregate_prefix(&kind);
        self.ensure_type(&key, prefix, |ctx, name| match kind {
            TypeKind::Tuple(elems) => ctx.build_tuple(&elems, subst, name),
            TypeKind::Array(elem) => ctx.build_slice(elem, subst, name),
            TypeKind::Record(row) => ctx.build_record(&row, subst, name),
            TypeKind::Variant(row) => ctx.build_variant(&row, subst, name),
            TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => {
                ctx.build_nominal(def, &args, subst, name)
            }
            _ => Err(CodegenError::new("type is not a C aggregate")),
        })
    }

    fn ensure_type(
        &mut self,
        key: &str,
        prefix: &str,
        build: impl FnOnce(&mut Self, &str) -> Result<String, CodegenError>,
    ) -> Result<String, CodegenError> {
        if self.in_progress.contains(key) {
            return Err(CodegenError::new(
                "recursive by-value C layout is not supported yet",
            ));
        }
        if let Some(name) = self.names_by_key.get(key) {
            return Ok(name.clone());
        }
        let name = format!("vela_{prefix}_{}", self.next_id);
        self.next_id += 1;
        self.names_by_key.insert(key.to_owned(), name.clone());
        self.in_progress.insert(key.to_owned());
        let definition = build(self, &name)?;
        self.in_progress.remove(key);
        self.definitions.push(definition);
        Ok(name)
    }

    fn build_tuple(
        &mut self,
        elems: &[TypeId],
        subst: &Subst,
        name: &str,
    ) -> Result<String, CodegenError> {
        let fields = elems
            .iter()
            .enumerate()
            .map(|(index, &elem)| Ok(format!("    {} _{};", self.ctype_in(elem, subst)?, index)))
            .collect::<Result<Vec<_>, CodegenError>>()?
            .join("\n");
        Ok(format!("typedef struct {name} {{\n{fields}\n}} {name};"))
    }

    fn build_slice(
        &mut self,
        elem: TypeId,
        subst: &Subst,
        name: &str,
    ) -> Result<String, CodegenError> {
        let elem_c = self.ctype_in(elem, subst)?;
        Ok(format!(
            "typedef struct {name} {{\n    {elem_c}* ptr;\n    size_t len;\n}} {name};"
        ))
    }

    fn build_record(
        &mut self,
        row: &vela_types::Row,
        subst: &Subst,
        name: &str,
    ) -> Result<String, CodegenError> {
        let row = self
            .program
            .types()
            .normalize_row(row)
            .map_err(|error| CodegenError::new(format!("invalid record row: {error}")))?;
        let fields = row
            .fields
            .iter()
            .map(|(label, &field)| {
                Ok(format!(
                    "    {} f_{};",
                    self.ctype_in(field, subst)?,
                    label.index()
                ))
            })
            .collect::<Result<Vec<_>, CodegenError>>()?
            .join("\n");
        Ok(format!("typedef struct {name} {{\n{fields}\n}} {name};"))
    }

    fn build_variant(
        &mut self,
        row: &vela_types::Row,
        subst: &Subst,
        name: &str,
    ) -> Result<String, CodegenError> {
        let row = self
            .program
            .types()
            .normalize_row(row)
            .map_err(|error| CodegenError::new(format!("invalid variant row: {error}")))?;
        let mut members = Vec::new();
        for (index, (tag, &payload)) in row.fields.iter().enumerate() {
            let payload = self.resolve_param(payload, subst);
            if matches!(self.program.types().kind(payload), TypeKind::Unit) {
                continue;
            }
            let payload_c = self.ctype_in(payload, subst)?;
            let tag_name = self.program.checked.program.interner.resolve(*tag);
            members.push(format!(
                "        struct {{\n            {payload_c} _0;\n        }} v{index}; /* {tag_name} */"
            ));
        }
        Ok(variant_struct(name, &members))
    }

    fn build_nominal(
        &mut self,
        def: DefId,
        args: &[TypeId],
        subst: &Subst,
        name: &str,
    ) -> Result<String, CodegenError> {
        let info = self
            .program
            .checked
            .data_infos
            .get(&def)
            .cloned()
            .ok_or_else(|| CodegenError::new("missing data layout information"))?;
        let mut data_subst = subst.clone();
        for (param, &arg) in info.generics.iter().zip(args.iter()) {
            if param.used_type {
                data_subst.insert(param.id, arg);
            }
        }
        match &info.kind {
            DataKindInfo::Record(fields) => {
                let fields = fields
                    .iter()
                    .map(|&(label, field)| {
                        Ok(format!(
                            "    {} f_{};",
                            self.ctype_in(field, &data_subst)?,
                            label.index()
                        ))
                    })
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join("\n");
                Ok(format!("typedef struct {name} {{\n{fields}\n}} {name};"))
            }
            DataKindInfo::Tuple(fields) => {
                let fields = fields
                    .iter()
                    .enumerate()
                    .map(|(index, &field)| {
                        Ok(format!(
                            "    {} _{};",
                            self.ctype_in(field, &data_subst)?,
                            index
                        ))
                    })
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join("\n");
                Ok(format!("typedef struct {name} {{\n{fields}\n}} {name};"))
            }
            DataKindInfo::Variant(variants) => {
                let mut members = Vec::new();
                for (index, (tag, payload)) in variants.iter().enumerate() {
                    if payload.is_empty() {
                        continue;
                    }
                    let fields = payload
                        .iter()
                        .enumerate()
                        .map(|(field_index, &field)| {
                            Ok(format!(
                                "            {} _{};",
                                self.ctype_in(field, &data_subst)?,
                                field_index
                            ))
                        })
                        .collect::<Result<Vec<_>, CodegenError>>()?
                        .join("\n");
                    let tag_name = self.program.checked.program.interner.resolve(*tag);
                    members.push(format!(
                        "        struct {{\n{fields}\n        }} v{index}; /* {tag_name} */"
                    ));
                }
                Ok(variant_struct(name, &members))
            }
        }
    }

    fn fn_type(
        &mut self,
        params: &[TypeId],
        ret: TypeId,
        subst: &Subst,
    ) -> Result<String, CodegenError> {
        let key = self.fn_key(params, ret, subst)?;
        if let Some(name) = self.names_by_key.get(&key) {
            return Ok(name.clone());
        }
        let name = format!("vela_fnty_{}", self.next_id);
        self.next_id += 1;
        let ret_c = self.ctype_in(ret, subst)?;
        let params_c = params
            .iter()
            .map(|&param| self.ctype_in(param, subst))
            .collect::<Result<Vec<_>, CodegenError>>()?
            .join(", ");
        let params_c = if params_c.is_empty() {
            "void".to_owned()
        } else {
            params_c
        };
        self.definitions
            .push(format!("typedef {ret_c} (*{name})({params_c});"));
        self.names_by_key.insert(key, name.clone());
        Ok(name)
    }

    fn ref_type(&mut self, inner: TypeId, subst: &Subst) -> Result<String, CodegenError> {
        let inner = self.resolve_param(inner, subst);
        match self.program.types().kind(inner).clone() {
            TypeKind::Str | TypeKind::Array(_) => self.ctype_in(inner, subst),
            TypeKind::String => Ok("vela_string*".to_owned()),
            TypeKind::Named { .. }
            | TypeKind::Enum { .. }
            | TypeKind::Record(_)
            | TypeKind::Tuple(_)
            | TypeKind::Variant(_) => {
                let key = self.type_key(inner, subst)?;
                if let Some(name) = self.names_by_key.get(&key) {
                    return Ok(format!("struct {name}*"));
                }
                let name = self.aggregate_type(inner, subst)?;
                Ok(format!("struct {name}*"))
            }
            TypeKind::Error | TypeKind::Param(_) | TypeKind::Var(_) => Err(unresolved(inner)),
            _ => {
                let inner_c = self.ctype_in(inner, subst)?;
                Ok(format!("{inner_c}*"))
            }
        }
    }
}

fn aggregate_prefix(kind: &TypeKind) -> &'static str {
    match kind {
        TypeKind::Tuple(_) => "tuple",
        TypeKind::Array(_) => "slice",
        TypeKind::Record(_) => "record",
        TypeKind::Variant(_) => "variant",
        _ => "data",
    }
}

fn variant_struct(name: &str, members: &[String]) -> String {
    let members = if members.is_empty() {
        "        char _unit;".to_owned()
    } else {
        members.join("\n")
    };
    format!(
        "typedef struct {name} {{\n    int32_t tag;\n    union {{\n{members}\n    }} payload;\n}} {name};"
    )
}

pub(super) fn unresolved(ty: TypeId) -> CodegenError {
    CodegenError::new(format!("cannot generate C for type {ty:?}"))
}

pub(super) fn int_name(ty: vela_types::IntTy) -> &'static str {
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

pub(super) fn float_name(ty: vela_types::FloatTy) -> &'static str {
    match ty {
        vela_types::FloatTy::F32 => "float",
        vela_types::FloatTy::F64 => "double",
    }
}
