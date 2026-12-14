//! Function, constructor, builtin, and method call checking.

use std::collections::BTreeSet;

use vela_ast::{ExprId, ExprKind, Path};
use vela_base::{Span, Symbol};

use super::{DataKindInfo, TypeChecker};
use crate::program::{DefDecl, DefId, DefKind, ValuePath};
use crate::types::{RefMode, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_call_expr(
        &mut self,
        _call_id: ExprId,
        callee: ExprId,
        args: &[ExprId],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let callee_kind = self.current_expr_kind(callee);
        match &callee_kind {
            ExprKind::Ident { name, span: cspan } => {
                self.call_ident(*name, *cspan, args, span, expected)
            }
            ExprKind::Path { path, .. } => {
                match self.program.resolve_value_path(self.module, path) {
                    Ok(ValuePath::Def(def)) => self.static_call(def, args, span),
                    Ok(ValuePath::Variant {
                        enum_def,
                        variant_index,
                    }) => self.variant_ctor_call(enum_def, variant_index, args, span, expected),
                    Err(error) => {
                        self.error_at(span, error);
                        self.check_args_untyped(args);
                        self.store.error
                    }
                }
            }
            ExprKind::Field { target, field, .. } => {
                self.method_or_field_call(callee, *target, *field, args, span)
            }
            _ => {
                let callee_ty = self.check_expr(callee, None);
                self.call_function_value(callee_ty, args, span)
            }
        }
    }

    fn call_ident(
        &mut self,
        name: Symbol,
        name_span: Span,
        args: &[ExprId],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        if let Some(local) = self.lookup_local(name) {
            if self.flow.uninit.contains(&local) {
                let text = self.program.interner.resolve(name).to_owned();
                self.error_at(name_span, format!("use of uninitialized variable `{text}`"));
                self.check_args_untyped(args);
                return self.store.error;
            }
            let callee_ty = self.local_type(local).unwrap_or(self.store.error);
            return self.call_function_value(callee_ty, args, span);
        }
        if let Some(callee_ty) = self.lookup_global(name) {
            return self.call_function_value(callee_ty, args, span);
        }
        let path = Path::single(name, name_span);
        match self.program.resolve_value_path(self.module, &path) {
            Ok(ValuePath::Def(def)) => return self.static_call(def, args, span),
            Ok(ValuePath::Variant {
                enum_def,
                variant_index,
            }) => {
                return self.variant_ctor_call(enum_def, variant_index, args, span, expected);
            }
            Err(_) => {}
        }
        if let Some(ty) = self.expected_variant_ctor(name, expected) {
            let _ = ty;
            return self.variant_ctor_from_expected(name, args, span, expected);
        }
        let text = self.program.interner.resolve(name).to_owned();
        if text == "println" || text == "panic" {
            return self.builtin_call(&text, args, span);
        }
        self.error_at(span, format!("unknown function or constructor `{text}`"));
        self.check_args_untyped(args);
        self.store.error
    }

    fn expected_variant_ctor(&self, name: Symbol, expected: Option<TypeId>) -> Option<TypeId> {
        let expected = self.store.resolve_var(expected?);
        let TypeKind::Enum { def, .. } = self.store.kind(expected).clone() else {
            return None;
        };
        self.enum_variants(def).contains(&name).then_some(expected)
    }

    fn variant_ctor_from_expected(
        &mut self,
        name: Symbol,
        args: &[ExprId],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let expected = expected.expect("expected variant");
        let expected = self.store.resolve_var(expected);
        let TypeKind::Enum { def, .. } = self.store.kind(expected).clone() else {
            return self.store.error;
        };
        let DefDecl::Data(decl) = self.program.def(def).decl.clone() else {
            return self.store.error;
        };
        let vela_ast::DataKind::Variant(variants) = &decl.kind else {
            return self.store.error;
        };
        let Some(index) = variants.iter().position(|variant| variant.name == name) else {
            return self.store.error;
        };
        self.variant_ctor_call(def, index, args, span, Some(expected))
    }

    fn static_call(&mut self, def: DefId, args: &[ExprId], span: Span) -> TypeId {
        if self.program.def(def).kind != DefKind::Function {
            let name = self.program.def_name(def).to_owned();
            self.error_at(span, format!("`{name}` is not a function"));
            self.check_args_untyped(args);
            return self.store.error;
        }
        let Some(sig) = self.fn_sigs.get(&def).cloned() else {
            return self.store.error;
        };
        let (params, ret) = self.instantiate_sig(&sig);
        self.check_arg_list(args, &params, span);
        ret
    }

    fn call_function_value(&mut self, callee_ty: TypeId, args: &[ExprId], span: Span) -> TypeId {
        let callee_ty = self.store.resolve_var(callee_ty);
        match self.store.kind(callee_ty).clone() {
            TypeKind::Error => {
                self.check_args_untyped(args);
                self.store.error
            }
            TypeKind::Fn { params, ret } => {
                self.check_arg_list(args, &params, span);
                ret
            }
            _ => {
                self.error_at(
                    span,
                    format!(
                        "cannot call value of type {}",
                        self.store.display(callee_ty)
                    ),
                );
                self.check_args_untyped(args);
                self.store.error
            }
        }
    }

    fn check_args_untyped(&mut self, args: &[ExprId]) {
        for &arg in args {
            let _ = self.check_expr(arg, None);
        }
    }

    pub(crate) fn check_arg_list(&mut self, args: &[ExprId], params: &[TypeId], span: Span) {
        if args.len() != params.len() {
            self.error_at(
                span,
                format!("expected {} arguments, found {}", params.len(), args.len()),
            );
        }
        for (index, &arg) in args.iter().enumerate() {
            let Some(&param) = params.get(index) else {
                let _ = self.check_expr(arg, None);
                continue;
            };
            let param = self.store.resolve_var(param);
            let _ = self.check_expr(arg, Some(param));
            let param = self.store.resolve_var(param);
            self.widen_mut_arg(arg, param);
        }
    }

    fn builtin_call(&mut self, name: &str, args: &[ExprId], span: Span) -> TypeId {
        let str_ref = self.store.alloc(TypeKind::Ref {
            kind: RefMode::Shared,
            inner: self.store.str_ty,
        });
        if args.len() != 1 {
            self.error_at(span, format!("`{name}` expects one argument"));
            self.check_args_untyped(args);
        } else {
            let _ = self.check_expr(args[0], Some(str_ref));
        }
        if name == "panic" {
            self.store.never
        } else {
            self.store.unit
        }
    }

    pub(crate) fn variant_ctor_call(
        &mut self,
        enum_def: DefId,
        variant_index: usize,
        args: &[ExprId],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let DefDecl::Data(decl) = self.program.def(enum_def).decl.clone() else {
            self.error_at(span, "variant path does not refer to an enum");
            return self.store.error;
        };
        let vela_ast::DataKind::Variant(variants) = &decl.kind else {
            self.error_at(span, "variant path does not refer to an enum");
            return self.store.error;
        };
        let Some(variant) = variants.get(variant_index) else {
            return self.store.error;
        };
        let variant_name = variant.name;
        let enum_args = self.variant_args(enum_def, &decl, expected, span);
        let payload_types = self
            .data_infos
            .get(&enum_def)
            .cloned()
            .and_then(|info| match &info.kind {
                DataKindInfo::Variant(variants) => variants
                    .iter()
                    .find(|(name, _)| *name == variant_name)
                    .map(|(_, payload)| {
                        payload
                            .iter()
                            .map(|&ty| self.substitute_for_data(&info, ty, &enum_args))
                            .collect::<Vec<_>>()
                    }),
                _ => None,
            })
            .unwrap_or_default();
        if args.is_empty() && payload_types.is_empty() {
            // unit variant called like `Enum::Unit()`
        } else {
            self.check_arg_list(args, &payload_types, span);
        }
        let mut tags = BTreeSet::new();
        tags.insert(variant_name);
        self.store.alloc(TypeKind::Enum {
            def: enum_def,
            args: enum_args,
            tags,
        })
    }

    fn method_or_field_call(
        &mut self,
        callee: ExprId,
        target: ExprId,
        field: Symbol,
        args: &[ExprId],
        span: Span,
    ) -> TypeId {
        let recv_ty = self.check_expr(target, None);
        let recv_base = self.auto_deref_type(recv_ty);
        for index in 0..self.methods.len() {
            let entry = self.methods[index].clone();
            if entry.name != field {
                continue;
            }
            let (self_inst, params, ret) = self.instantiate_method(&entry);
            let compatible = self.store.coerce(recv_base, self_inst).is_ok()
                || self.store.coerce(self_inst, recv_base).is_ok();
            if !compatible {
                continue;
            }
            if params.is_empty() {
                self.error_at(span, "method requires a receiver parameter");
                self.check_args_untyped(args);
                return self.store.error;
            }
            let receiver_param = self.store.resolve_var(params[0]);
            if let TypeKind::Ref { kind, inner } = self.store.kind(receiver_param).clone()
                && matches!(kind, RefMode::Mutable | RefMode::Own | RefMode::Out)
            {
                if let Some(place) = self.resolve_place(target) {
                    if let Err(error) = self.place_writable(&place) {
                        self.error_at(span, error);
                    } else {
                        self.widen_receiver_place(&place, inner);
                    }
                } else {
                    self.error_at(span, "mutable method requires a place receiver");
                }
            }
            self.check_arg_list(args, &params[1..], span);
            return ret;
        }
        let Ok(field_ty) = self.field_type(recv_ty, field) else {
            let callee_ty = self.check_expr(callee, None);
            if matches!(
                self.store.kind(self.store.resolve_var(callee_ty)),
                TypeKind::Fn { .. }
            ) {
                return self.call_function_value(callee_ty, args, span);
            }
            let name = self.program.interner.resolve(field).to_owned();
            self.error_at(span, format!("unknown method or field `{name}`"));
            self.check_args_untyped(args);
            return self.store.error;
        };
        self.call_function_value(field_ty, args, span)
    }
}
