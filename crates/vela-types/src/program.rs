//! Program/module tree construction, definition collection, and path lookup.

mod builder;
mod imports;
mod resolve;

use std::collections::HashMap;
use std::fmt;

use vela_ast::{
    AliasDecl, ComptimeDecl, DataDecl, FnDecl, ImplDecl, Item, MacroDecl, SourceUnit, TraitDecl,
    TypeExprId, Untyped,
};
use vela_base::{DiagSink, Interner, Span, Symbol};

use builder::Builder;

pub use resolve::{TypePath, ValuePath};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModuleId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefKind {
    Function,
    Data,
    Alias,
    Trait,
    Macro,
    Comptime,
    Field,
    Variant,
    TraitMethod,
}

#[derive(Debug, Clone)]
pub enum DefDecl {
    Fn(FnDecl),
    Data(DataDecl),
    Alias(AliasDecl),
    Trait(TraitDecl),
    Macro(MacroDecl),
    Comptime(ComptimeDecl),
    Field {
        name: Symbol,
        ty: TypeExprId,
        span: Span,
    },
    Variant {
        name: Symbol,
        payload: Vec<TypeExprId>,
        span: Span,
    },
    TraitMethod {
        name: Symbol,
        ty: TypeExprId,
        span: Span,
    },
}

#[derive(Debug, Clone)]
pub struct Def {
    pub id: DefId,
    pub module: ModuleId,
    pub parent: Option<DefId>,
    pub name: Symbol,
    pub kind: DefKind,
    pub is_pub: bool,
    pub span: Span,
    pub members: Vec<DefId>,
    pub decl: DefDecl,
}

#[derive(Debug, Clone, Default)]
pub struct ModuleScope {
    pub types: HashMap<Symbol, DefId>,
    pub values: HashMap<Symbol, DefId>,
    pub modules: HashMap<Symbol, ModuleId>,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub id: ModuleId,
    pub parent: Option<ModuleId>,
    pub name: Option<Symbol>,
    pub is_pub: bool,
    pub children: Vec<ModuleId>,
    pub items: Vec<Item>,
    pub unit: usize,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Unit {
    pub source: String,
    pub unit: SourceUnit<Untyped>,
    pub path: Option<String>,
}

pub struct Program {
    pub interner: Interner<Symbol>,
    pub modules: Vec<Module>,
    pub scopes: Vec<ModuleScope>,
    pub defs: Vec<Def>,
    pub units: Vec<Unit>,
    pub impls: Vec<(ModuleId, ImplDecl)>,
    pub root: ModuleId,
}

impl fmt::Debug for Program {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Program")
            .field("modules", &self.modules.len())
            .field("defs", &self.defs.len())
            .field("root", &self.root)
            .finish()
    }
}

impl Program {
    pub fn build(source: &str, files: &HashMap<String, String>, diags: &mut DiagSink) -> Self {
        let mut builder = Builder {
            interner: Interner::new(),
            modules: Vec::new(),
            scopes: Vec::new(),
            defs: Vec::new(),
            units: Vec::new(),
            impls: Vec::new(),
            files,
            loading: Vec::new(),
        };
        builder.build_root(source, diags);
        builder.collect_all_defs(diags);
        let mut program = Self {
            interner: builder.interner,
            modules: builder.modules,
            scopes: builder.scopes,
            defs: builder.defs,
            units: builder.units,
            impls: builder.impls,
            root: ModuleId(0),
        };
        program.resolve_all_imports(diags);
        program
    }

    pub fn module(&self, id: ModuleId) -> &Module {
        &self.modules[id.0 as usize]
    }

    pub fn scope(&self, id: ModuleId) -> &ModuleScope {
        &self.scopes[id.0 as usize]
    }

    pub fn def(&self, id: DefId) -> &Def {
        &self.defs[id.0 as usize]
    }

    pub fn unit_of(&self, module: ModuleId) -> &Unit {
        &self.units[self.modules[module.0 as usize].unit]
    }

    pub fn def_name(&self, id: DefId) -> &str {
        self.interner.resolve(self.def(id).name)
    }

    pub fn unit_paths(&self) -> Vec<Option<String>> {
        self.units.iter().map(|unit| unit.path.clone()).collect()
    }

    pub fn is_ancestor(&self, ancestor: ModuleId, mut module: ModuleId) -> bool {
        loop {
            if module == ancestor {
                return true;
            }
            match self.modules[module.0 as usize].parent {
                Some(parent) => module = parent,
                None => return false,
            }
        }
    }
}
