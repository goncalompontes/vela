//! Derived type facts used by MIR drop, linearity, and ownership checks.

use std::collections::HashMap;

use vela_types::types::{ParamId, RefMode, TypeId, TypeKind};
use vela_types::{CheckedProgram, DataKindInfo, DefDecl};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TypeFacts {
    pub copy: bool,
    pub needs_drop: bool,
    pub linear: bool,
    pub frozen: bool,
    pub movable: bool,
}

impl TypeFacts {
    pub fn of(checked: &CheckedProgram, ty: TypeId) -> Self {
        Self::in_scope(checked, ty, &HashMap::new(), 0)
    }

    fn in_scope(
        checked: &CheckedProgram,
        ty: TypeId,
        subst: &HashMap<ParamId, TypeId>,
        depth: usize,
    ) -> Self {
        if depth > 64 {
            return Self::unknown();
        }
        let ty = checked.types.resolve_var(ty);
        match checked.types.kind(ty).clone() {
            TypeKind::Error | TypeKind::Never | TypeKind::Param(_) | TypeKind::Var(_) => {
                Self::unknown()
            }
            TypeKind::Unit
            | TypeKind::Bool
            | TypeKind::Char
            | TypeKind::Int(_)
            | TypeKind::Float(_)
            | TypeKind::Fn { .. }
            | TypeKind::Str => Self::plain(),
            TypeKind::String => Self {
                copy: false,
                needs_drop: true,
                linear: false,
                frozen: true,
                movable: true,
            },
            TypeKind::Ref { kind, .. } => Self {
                copy: matches!(kind, RefMode::Shared),
                needs_drop: false,
                linear: false,
                frozen: true,
                movable: true,
            },
            TypeKind::Tuple(elems) => Self::fields(checked, &elems, subst, depth),
            TypeKind::Array(elem) => Self::in_scope(checked, elem, subst, depth + 1),
            TypeKind::Record(row) | TypeKind::Variant(row) => {
                let fields = checked
                    .types
                    .normalize_row(&row)
                    .map_or_else(|_| Vec::new(), |row| row.fields.into_values().collect());
                Self::fields(checked, &fields, subst, depth)
            }
            TypeKind::Named { def, args } | TypeKind::Enum { def, args, .. } => {
                Self::nominal(checked, def, &args, subst, depth)
            }
        }
    }

    fn fields(
        checked: &CheckedProgram,
        fields: &[TypeId],
        subst: &HashMap<ParamId, TypeId>,
        depth: usize,
    ) -> Self {
        let facts = fields
            .iter()
            .map(|&field| Self::in_scope(checked, field, subst, depth + 1))
            .collect::<Vec<_>>();
        Self {
            copy: facts.iter().all(|fact| fact.copy),
            needs_drop: facts.iter().any(|fact| fact.needs_drop),
            linear: facts.iter().any(|fact| fact.linear),
            frozen: facts.iter().all(|fact| fact.frozen),
            movable: facts.iter().all(|fact| fact.movable),
        }
    }

    fn nominal(
        checked: &CheckedProgram,
        def: vela_types::DefId,
        args: &[TypeId],
        outer: &HashMap<ParamId, TypeId>,
        depth: usize,
    ) -> Self {
        let Some(info) = checked.data_infos.get(&def) else {
            return Self::unknown();
        };
        let mut subst = outer.clone();
        for (param, &arg) in info.generics.iter().zip(args.iter()) {
            if param.used_type {
                subst.insert(param.id, arg);
            }
        }
        let mut linear_attr = false;
        if let DefDecl::Data(decl) = &checked.program.def(def).decl {
            linear_attr = decl
                .attrs
                .iter()
                .any(|attr| checked.program.interner.resolve(attr.name) == "linear");
        }
        let field_types = match &info.kind {
            DataKindInfo::Record(fields) => fields.iter().map(|(_, ty)| *ty).collect::<Vec<_>>(),
            DataKindInfo::Tuple(types) => types.clone(),
            DataKindInfo::Variant(variants) => variants
                .iter()
                .flat_map(|(_, payload)| payload.iter().copied())
                .collect(),
        };
        let mut facts = Self::fields(checked, &field_types, &subst, depth);
        facts.linear |= linear_attr;
        if linear_attr {
            facts.copy = false;
        }
        facts
    }

    fn plain() -> Self {
        Self {
            copy: true,
            needs_drop: false,
            linear: false,
            frozen: true,
            movable: true,
        }
    }

    fn unknown() -> Self {
        Self {
            copy: false,
            needs_drop: true,
            linear: false,
            frozen: true,
            movable: true,
        }
    }
}
