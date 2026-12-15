//! Type-expression resolution, generics, aliases, and instantiation.

use std::collections::{BTreeSet, HashMap};

use vela_ast::{DataKind, RefKind as AstRefKind, TypeExprId, TypeExprKind};
use vela_base::{Span, Symbol};

use super::{GenericParam, TypeChecker};
use crate::program::{DefDecl, DefId, ModuleId, TypePath};
use crate::types::{FloatTy, IntTy, ParamId, RefMode, Row, RowTail, TypeId, TypeKind};

pub(crate) struct ResolveCtx {
    pub module: ModuleId,
    pub unit: usize,
    pub generics: Vec<GenericParam>,
    pub self_ty: Option<TypeId>,
}

impl ResolveCtx {
    pub fn new(module: ModuleId, unit: usize, self_ty: Option<TypeId>) -> Self {
        Self {
            module,
            unit,
            generics: Vec::new(),
            self_ty,
        }
    }

    pub fn add_params(&mut self, symbols: &[Symbol], next: &mut u32) {
        for &symbol in symbols {
            let id = ParamId(*next);
            *next += 1;
            self.generics.push(GenericParam {
                symbol,
                id,
                used_type: false,
                used_row: false,
            });
        }
    }

    fn lookup_type(&mut self, symbol: Symbol) -> Option<ParamId> {
        let param = self
            .generics
            .iter_mut()
            .find(|param| param.symbol == symbol)?;
        param.used_type = true;
        Some(param.id)
    }

    fn lookup_row(&mut self, symbol: Symbol) -> Option<ParamId> {
        let param = self
            .generics
            .iter_mut()
            .find(|param| param.symbol == symbol)?;
        param.used_row = true;
        Some(param.id)
    }
}

impl TypeChecker<'_> {
    pub(crate) fn resolve_type(&mut self, id: TypeExprId, ctx: &mut ResolveCtx) -> TypeId {
        let kind = self.program.units[ctx.unit].unit.types[id].kind.clone();
        match kind {
            TypeExprKind::Error { .. } => self.store.error,
            TypeExprKind::Unit { .. } => self.store.unit,
            TypeExprKind::Named { path, args, span } => {
                self.resolve_named_type(&path, &args, span, ctx)
            }
            TypeExprKind::Tuple { elems, .. } => {
                let elems = elems
                    .iter()
                    .map(|&elem| self.resolve_type(elem, ctx))
                    .collect();
                self.store.alloc(TypeKind::Tuple(elems))
            }
            TypeExprKind::Array { elem, .. } => {
                let elem = self.resolve_type(elem, ctx);
                self.store.alloc(TypeKind::Array(elem))
            }
            TypeExprKind::Fn { params, ret, .. } => {
                let params = params
                    .iter()
                    .map(|&param| self.resolve_type(param, ctx))
                    .collect();
                let ret = ret.map_or(self.store.unit, |ret| self.resolve_type(ret, ctx));
                self.store.alloc(TypeKind::Fn { params, ret })
            }
            TypeExprKind::Ref {
                kind,
                origin: _,
                inner,
                ..
            } => {
                let inner = self.resolve_type(inner, ctx);
                let mode = match kind {
                    AstRefKind::Shared => RefMode::Shared,
                    AstRefKind::Mutable => RefMode::Mutable,
                    AstRefKind::Own => RefMode::Own,
                    AstRefKind::Out => RefMode::Out,
                };
                self.store.alloc(TypeKind::Ref { kind: mode, inner })
            }
            TypeExprKind::Record { fields, rest, span } => {
                let row = self.resolve_row(Some(&fields), rest, span, ctx, None);
                self.store.alloc(TypeKind::Record(row))
            }
            TypeExprKind::Variant {
                variants,
                rest,
                span,
            } => {
                let row = self.resolve_row(None, rest, span, ctx, Some(&variants));
                self.store.alloc(TypeKind::Variant(row))
            }
        }
    }

    fn resolve_named_type(
        &mut self,
        path: &vela_ast::Path,
        arg_ids: &[TypeExprId],
        span: Span,
        ctx: &mut ResolveCtx,
    ) -> TypeId {
        if path.segments.len() == 1 {
            let symbol = path.segments[0];
            if let Some(param) = ctx.lookup_type(symbol) {
                if !arg_ids.is_empty() {
                    for &arg in arg_ids {
                        let _ = self.resolve_type(arg, ctx);
                    }
                    self.error_at(span, "type parameter cannot take type arguments");
                }
                return self.store.alloc(TypeKind::Param(param));
            }
            let text = self.program.interner.resolve(symbol).to_string();
            if text == "Self"
                && let Some(self_ty) = ctx.self_ty
            {
                if !arg_ids.is_empty() {
                    for &arg in arg_ids {
                        let _ = self.resolve_type(arg, ctx);
                    }
                    self.error_at(span, "`Self` cannot take type arguments");
                }
                return self_ty;
            }
            if let Some(builtin) = self.builtin_type(&text) {
                if !arg_ids.is_empty() {
                    for &arg in arg_ids {
                        let _ = self.resolve_type(arg, ctx);
                    }
                    self.error_at(span, "builtin type cannot take type arguments");
                }
                return builtin;
            }
        }
        let args = arg_ids
            .iter()
            .map(|&arg| self.resolve_type(arg, ctx))
            .collect::<Vec<_>>();
        match self.program.resolve_type_path(ctx.module, path) {
            Ok(TypePath::Def(def)) => self.resolve_named_def(def, args, span),
            Ok(TypePath::Variant {
                enum_def,
                variant_index,
            }) => self.resolve_variant_type(enum_def, variant_index, args, span),
            Err(error) => {
                self.error_at(span, error);
                self.store.error
            }
        }
    }

    fn resolve_named_def(&mut self, def: DefId, args: Vec<TypeId>, span: Span) -> TypeId {
        let decl = self.program.def(def).decl.clone();
        match decl {
            DefDecl::Data(decl) => self.build_data_type(def, &decl, args, span),
            DefDecl::Alias(decl) => {
                if args.len() != decl.type_params.len() {
                    self.error_at(span, "alias type argument count mismatch");
                }
                let unit = self.program.module(self.program.def(def).module).unit;
                let mut ctx = ResolveCtx::new(self.program.def(def).module, unit, None);
                ctx.add_params(&decl.type_params, &mut self.next_param);
                if self.alias_stack.contains(&def) {
                    self.error_at(span, "recursive type alias cycle");
                    return self.store.error;
                }
                self.alias_stack.push(def);
                let target = self.resolve_type(decl.ty, &mut ctx);
                self.alias_stack.pop();
                let mut type_map = HashMap::new();
                let mut row_map = HashMap::new();
                for (param, &arg) in ctx.generics.iter().zip(args.iter()) {
                    if param.used_type {
                        type_map.insert(param.id, arg);
                    }
                    if param.used_row {
                        row_map.insert(param.id, self.store.fresh_row_var(BTreeSet::new()));
                    }
                }
                self.substitute_type(target, &type_map, &row_map)
            }
            DefDecl::Trait(_) => {
                self.error_at(span, "trait cannot be used as a value type");
                self.store.error
            }
            _ => {
                self.error_at(span, "path does not name a type");
                self.store.error
            }
        }
    }

    pub(crate) fn build_data_type(
        &mut self,
        def: DefId,
        decl: &vela_ast::DataDecl,
        args: Vec<TypeId>,
        span: Span,
    ) -> TypeId {
        if decl.type_params.len() != args.len() {
            self.error_at(span, "data type argument count mismatch");
        }
        let mut args = args;
        args.resize(decl.type_params.len(), self.store.error);
        match &decl.kind {
            DataKind::Variant(variants) => {
                let tags = variants.iter().map(|variant| variant.name).collect();
                self.store.alloc(TypeKind::Enum { def, args, tags })
            }
            DataKind::Record(_) | DataKind::Tuple(_) => {
                self.store.alloc(TypeKind::Named { def, args })
            }
        }
    }

    fn resolve_variant_type(
        &mut self,
        enum_def: DefId,
        variant_index: usize,
        args: Vec<TypeId>,
        span: Span,
    ) -> TypeId {
        let decl = self.program.def(enum_def).decl.clone();
        let DefDecl::Data(decl) = decl else {
            self.error_at(span, "variant path does not refer to an enum");
            return self.store.error;
        };
        let DataKind::Variant(variants) = &decl.kind else {
            self.error_at(span, "variant path does not refer to an enum");
            return self.store.error;
        };
        let Some(variant) = variants.get(variant_index) else {
            return self.store.error;
        };
        let mut tags = BTreeSet::new();
        tags.insert(variant.name);
        if decl.type_params.len() != args.len() {
            self.error_at(span, "enum type argument count mismatch");
        }
        let mut args = args;
        args.resize(decl.type_params.len(), self.store.error);
        self.store.alloc(TypeKind::Enum {
            def: enum_def,
            args,
            tags,
        })
    }

    fn resolve_row(
        &mut self,
        record_fields: Option<&[vela_ast::RowField<TypeExprId>]>,
        rest: Option<Symbol>,
        span: Span,
        ctx: &mut ResolveCtx,
        variants: Option<&[vela_ast::VariantField<TypeExprId>]>,
    ) -> Row {
        let mut fields = std::collections::BTreeMap::new();
        if let Some(record_fields) = record_fields {
            for field in record_fields {
                let ty = self.resolve_type(field.ty, ctx);
                if fields.insert(field.name, ty).is_some() {
                    self.error_at(field.span, "duplicate row label");
                }
            }
        }
        if let Some(variants) = variants {
            for variant in variants {
                let types = variant
                    .payload
                    .iter()
                    .map(|&ty| self.resolve_type(ty, ctx))
                    .collect::<Vec<_>>();
                let payload = match types.len() {
                    0 => self.store.unit,
                    1 => types[0],
                    _ => self.store.alloc(TypeKind::Tuple(types)),
                };
                if fields.insert(variant.name, payload).is_some() {
                    self.error_at(variant.span, "duplicate variant label");
                }
            }
        }
        let tail = match rest {
            None => RowTail::Closed,
            Some(symbol) => {
                if let Some(param) = ctx.lookup_row(symbol) {
                    RowTail::Rigid(param)
                } else {
                    self.error_at(
                        span,
                        format!(
                            "undeclared row variable `{}`",
                            self.program.interner.resolve(symbol)
                        ),
                    );
                    RowTail::Closed
                }
            }
        };
        Row { fields, tail }
    }

    fn builtin_type(&self, name: &str) -> Option<TypeId> {
        Some(match name {
            "i8" => self.store.int_ty(IntTy::I8),
            "i16" => self.store.int_ty(IntTy::I16),
            "i32" => self.store.int_ty(IntTy::I32),
            "i64" => self.store.int_ty(IntTy::I64),
            "isize" => self.store.int_ty(IntTy::Isize),
            "u8" => self.store.int_ty(IntTy::U8),
            "u16" => self.store.int_ty(IntTy::U16),
            "u32" => self.store.int_ty(IntTy::U32),
            "u64" => self.store.int_ty(IntTy::U64),
            "usize" => self.store.int_ty(IntTy::Usize),
            "f32" => self.store.float_ty(FloatTy::F32),
            "f64" => self.store.float_ty(FloatTy::F64),
            "bool" => self.store.bool_ty,
            "char" => self.store.char_ty,
            "String" => self.store.string_ty,
            "str" => self.store.str_ty,
            "!" => self.store.never,
            _ => return None,
        })
    }
}
