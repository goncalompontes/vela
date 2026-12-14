//! Path and import resolution across the module tree.

use vela_ast::{DataKind, Path};
use vela_base::Symbol;

use super::{DefId, ModuleId, Program};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypePath {
    Def(DefId),
    Variant {
        enum_def: DefId,
        variant_index: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValuePath {
    Def(DefId),
    Variant {
        enum_def: DefId,
        variant_index: usize,
    },
}

impl Program {
    pub fn resolve_module_path(&self, from: ModuleId, path: &Path) -> Result<ModuleId, String> {
        let segments = &path.segments;
        if segments.is_empty() {
            return Ok(from);
        }
        let mut current = from;
        let mut index = 0;
        loop {
            let Some(&segment) = segments.get(index) else {
                return Ok(current);
            };
            match self.interner.resolve(segment) {
                "crate" => {
                    current = self.root;
                    index += 1;
                }
                "self" => index += 1,
                "super" => {
                    current = self
                        .module(current)
                        .parent
                        .ok_or_else(|| "`super` has no parent module".to_owned())?;
                    index += 1;
                }
                _ => break,
            }
        }
        if index == 0 {
            let first = segments[0];
            current = self
                .find_module_in_chain(from, first)
                .ok_or_else(|| format!("unknown module `{}`", self.interner.resolve(first)))?;
            index = 1;
        }
        while let Some(&segment) = segments.get(index) {
            current = self
                .lookup_module_child(current, segment)
                .ok_or_else(|| format!("unknown module `{}`", self.interner.resolve(segment)))?;
            index += 1;
        }
        Ok(current)
    }

    pub fn resolve_type_path(&self, from: ModuleId, path: &Path) -> Result<TypePath, String> {
        let segments = &path.segments;
        if segments.is_empty() {
            return Err("empty type path".to_owned());
        }
        if let Some((module, consumed)) = self.try_module_prefix(from, segments) {
            let remaining = &segments[consumed..];
            return match remaining {
                [name] => self
                    .lookup_type_in_module(module, from, *name)
                    .map(TypePath::Def),
                [type_name, variant] => {
                    let def = self.lookup_type_in_module(module, from, *type_name)?;
                    let variant_index = self.variant_index(def, *variant)?;
                    Ok(TypePath::Variant {
                        enum_def: def,
                        variant_index,
                    })
                }
                _ => Err("unsupported type path".to_owned()),
            };
        }
        match segments.as_slice() {
            [name] => self.lookup_type_in_chain(from, *name).map(TypePath::Def),
            [type_name, variant] => {
                let def = self.lookup_type_in_chain(from, *type_name)?;
                let variant_index = self.variant_index(def, *variant)?;
                Ok(TypePath::Variant {
                    enum_def: def,
                    variant_index,
                })
            }
            _ => Err("unknown type path".to_owned()),
        }
    }

    pub fn resolve_value_path(&self, from: ModuleId, path: &Path) -> Result<ValuePath, String> {
        let segments = &path.segments;
        if segments.is_empty() {
            return Err("empty value path".to_owned());
        }
        if let Some((module, consumed)) = self.try_module_prefix(from, segments) {
            let remaining = &segments[consumed..];
            return match remaining {
                [name] => self
                    .lookup_value_in_module(module, from, *name)
                    .map(ValuePath::Def),
                [type_name, variant] => {
                    let def = self.lookup_type_in_module(module, from, *type_name)?;
                    let variant_index = self.variant_index(def, *variant)?;
                    Ok(ValuePath::Variant {
                        enum_def: def,
                        variant_index,
                    })
                }
                _ => Err("unsupported value path".to_owned()),
            };
        }
        match segments.as_slice() {
            [name] => self.lookup_value_in_chain(from, *name).map(ValuePath::Def),
            [type_name, variant] => {
                let def = self.lookup_type_in_chain(from, *type_name)?;
                let variant_index = self.variant_index(def, *variant)?;
                Ok(ValuePath::Variant {
                    enum_def: def,
                    variant_index,
                })
            }
            _ => Err("unknown value path".to_owned()),
        }
    }

    pub fn variant_index(&self, enum_def: DefId, variant: Symbol) -> Result<usize, String> {
        let def = self.def(enum_def);
        let super::DefDecl::Data(decl) = &def.decl else {
            return Err(format!(
                "`{}` is not an enum",
                self.interner.resolve(def.name)
            ));
        };
        let DataKind::Variant(variants) = &decl.kind else {
            return Err(format!(
                "`{}` is not an enum",
                self.interner.resolve(def.name)
            ));
        };
        variants
            .iter()
            .position(|candidate| candidate.name == variant)
            .ok_or_else(|| {
                format!(
                    "unknown variant `{}::{}`",
                    self.interner.resolve(def.name),
                    self.interner.resolve(variant)
                )
            })
    }

    fn try_module_prefix(&self, from: ModuleId, segments: &[Symbol]) -> Option<(ModuleId, usize)> {
        let first_text = self.interner.resolve(segments[0]);
        let (mut current, mut index) = match first_text {
            "crate" => (self.root, 1),
            "self" => (from, 1),
            "super" => (self.module(from).parent?, 1),
            _ => (self.find_module_in_chain(from, segments[0])?, 1),
        };
        while index + 1 < segments.len() {
            let Some(next) = self.lookup_module_child(current, segments[index]) else {
                break;
            };
            current = next;
            index += 1;
        }
        Some((current, index))
    }

    fn find_module_in_chain(&self, from: ModuleId, name: Symbol) -> Option<ModuleId> {
        let mut current = Some(from);
        while let Some(module) = current {
            if let Some(child) = self.lookup_module_child(module, name) {
                return Some(child);
            }
            current = self.module(module).parent;
        }
        None
    }

    pub(super) fn lookup_module_child(&self, module: ModuleId, name: Symbol) -> Option<ModuleId> {
        if let Some(&child) = self.scope(module).modules.get(&name) {
            return Some(child);
        }
        self.module(module)
            .children
            .iter()
            .copied()
            .find(|&child| self.module(child).name == Some(name))
    }

    fn lookup_type_in_module(
        &self,
        module: ModuleId,
        from: ModuleId,
        name: Symbol,
    ) -> Result<DefId, String> {
        let Some(&def) = self.scope(module).types.get(&name) else {
            return Err(format!("unknown type `{}`", self.interner.resolve(name)));
        };
        if self.can_access_def(from, def) {
            Ok(def)
        } else {
            Err(format!("type `{}` is private", self.interner.resolve(name)))
        }
    }

    fn lookup_type_in_chain(&self, from: ModuleId, name: Symbol) -> Result<DefId, String> {
        let mut current = Some(from);
        while let Some(module) = current {
            if let Some(&def) = self.scope(module).types.get(&name) {
                if self.can_access_def(from, def) {
                    return Ok(def);
                }
                return Err(format!("type `{}` is private", self.interner.resolve(name)));
            }
            current = self.module(module).parent;
        }
        Err(format!("unknown type `{}`", self.interner.resolve(name)))
    }

    fn lookup_value_in_module(
        &self,
        module: ModuleId,
        from: ModuleId,
        name: Symbol,
    ) -> Result<DefId, String> {
        let Some(&def) = self.scope(module).values.get(&name) else {
            return Err(format!("unknown value `{}`", self.interner.resolve(name)));
        };
        if self.can_access_def(from, def) {
            Ok(def)
        } else {
            Err(format!(
                "value `{}` is private",
                self.interner.resolve(name)
            ))
        }
    }

    fn lookup_value_in_chain(&self, from: ModuleId, name: Symbol) -> Result<DefId, String> {
        let mut current = Some(from);
        while let Some(module) = current {
            if let Some(&def) = self.scope(module).values.get(&name) {
                if self.can_access_def(from, def) {
                    return Ok(def);
                }
                return Err(format!(
                    "value `{}` is private",
                    self.interner.resolve(name)
                ));
            }
            current = self.module(module).parent;
        }
        Err(format!("unknown value `{}`", self.interner.resolve(name)))
    }

    pub(super) fn can_access_def(&self, from: ModuleId, def: DefId) -> bool {
        let def = self.def(def);
        def.is_pub || self.is_ancestor(def.module, from)
    }

    pub(super) fn can_access_module(&self, from: ModuleId, module: ModuleId) -> bool {
        let module_ref = self.module(module);
        if let Some(parent) = module_ref.parent
            && self.is_ancestor(parent, from)
        {
            return true;
        }
        module_ref.is_pub
    }
}
