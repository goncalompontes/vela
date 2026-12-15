//! Bidirectional type checking, module resolution, and variant refinement.

mod aggregates;
mod call;
mod call_args;
mod cast;
mod control;
mod expr;
mod finalize;
mod flow;
mod fn_sig;
mod items;
mod literals;
mod loops;
mod operators;
mod pat;
mod pat_variant;
mod place;
mod resolve;
mod structural;
mod subst;
mod traits;
mod widen;

use std::collections::HashMap;

use vela_ast::{DataKind, ExprId, FnDecl};
use vela_base::{DiagSink, Symbol};

use crate::program::{DefDecl, DefId, ModuleId, Program};
use crate::types::{ParamId, RowVar, TypeId, TypeStore};

use flow::{FlowState, LocalId};
pub use items::CheckedProgram;

#[derive(Debug, Clone, Copy)]
pub struct GenericParam {
    pub symbol: Symbol,
    pub id: ParamId,
    pub used_type: bool,
    pub used_row: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Subst {
    pub types: HashMap<ParamId, TypeId>,
    pub rows: HashMap<ParamId, RowVar>,
}

#[derive(Debug, Clone)]
pub struct FnSig {
    pub generics: Vec<GenericParam>,
    pub params: Vec<TypeId>,
    pub ret: TypeId,
    pub bounds: Vec<(ParamId, DefId)>,
}

#[derive(Debug, Clone)]
pub struct DataInfo {
    pub generics: Vec<GenericParam>,
    pub kind: DataKindInfo,
}

#[derive(Debug, Clone)]
pub enum DataKindInfo {
    Record(Vec<(Symbol, TypeId)>),
    #[allow(dead_code)]
    Tuple(Vec<TypeId>),
    Variant(Vec<(Symbol, Vec<TypeId>)>),
}

#[derive(Debug, Clone)]
pub struct TraitInfo {
    pub members: Vec<(Symbol, TypeId)>,
    pub self_param: Option<ParamId>,
}

#[derive(Debug, Clone)]
pub struct MethodEntry {
    pub self_ty: TypeId,
    pub sig: FnSig,
    pub name: Symbol,
    pub impl_index: usize,
    pub method_index: usize,
}

#[derive(Debug, Clone)]
pub struct ImplInfo {
    pub module: ModuleId,
    pub self_ty: TypeId,
    pub trait_def: Option<DefId>,
    pub methods: Vec<(FnDecl, FnSig)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinFn {
    Println,
    Panic,
}

#[derive(Debug, Clone)]
pub enum CallTarget {
    Function {
        def: DefId,
        subst: Subst,
    },
    Method {
        impl_index: usize,
        method_index: usize,
        subst: Subst,
    },
    Variant {
        enum_def: DefId,
        variant_index: usize,
        enum_args: Vec<TypeId>,
    },
    StructuralVariant {
        variant_index: usize,
        tag: Symbol,
    },
    TraitMethod {
        trait_def: DefId,
        method_name: Symbol,
    },
    Builtin(BuiltinFn),
    Indirect,
}

#[derive(Debug, Clone)]
pub struct CallInfo {
    pub target: CallTarget,
    pub params: Vec<TypeId>,
    pub ret: TypeId,
}

#[derive(Debug, Clone)]
pub enum ValueTarget {
    Function {
        def: DefId,
        subst: Subst,
    },
    Variant {
        enum_def: DefId,
        variant_index: usize,
        enum_args: Vec<TypeId>,
    },
    StructuralVariant {
        variant_index: usize,
        tag: Symbol,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternVariant {
    Nominal { def: DefId, index: usize },
    Structural { label: Symbol },
}

#[derive(Debug, Clone, Default)]
pub struct PatternInfo {
    pub bindings: Vec<(Symbol, TypeId)>,
    pub variant: Option<PatternVariant>,
}

#[derive(Debug, Clone)]
pub(crate) struct LoopCtx {
    pub break_ty: Option<TypeId>,
    pub allows_value: bool,
    pub break_flows: Vec<FlowState>,
}

pub(crate) struct StmtOutcome {
    pub binds: Vec<(Symbol, LocalId)>,
    pub diverged: bool,
}

pub struct TypeChecker<'d> {
    pub(crate) program: Program,
    pub(crate) store: TypeStore,
    pub(crate) diags: &'d mut DiagSink,
    pub(crate) fn_sigs: HashMap<DefId, FnSig>,
    pub(crate) data_infos: HashMap<DefId, DataInfo>,
    pub(crate) trait_infos: HashMap<DefId, TraitInfo>,
    pub(crate) methods: Vec<MethodEntry>,
    pub(crate) next_param: u32,
    pub(crate) module_globals: HashMap<ModuleId, HashMap<Symbol, TypeId>>,
    pub(crate) module: ModuleId,
    pub(crate) unit_index: usize,
    pub(crate) scopes: Vec<HashMap<Symbol, LocalId>>,
    pub(crate) next_local: LocalId,
    pub(crate) flow: FlowState,
    pub(crate) return_ty: TypeId,
    pub(crate) loops: Vec<LoopCtx>,
    pub(crate) self_ty: Option<TypeId>,
    pub(crate) expr_types: HashMap<(usize, ExprId), TypeId>,
    pub(crate) def_types: HashMap<DefId, TypeId>,
    pub(crate) impl_infos: Vec<ImplInfo>,
    pub(crate) calls: HashMap<(usize, ExprId), CallInfo>,
    pub(crate) values: HashMap<(usize, ExprId), ValueTarget>,
    pub(crate) patterns: HashMap<(usize, vela_ast::PatId), PatternInfo>,
    pub(crate) alias_stack: Vec<DefId>,
    pub(crate) current_generics: Vec<GenericParam>,
    pub(crate) current_bounds: Vec<(ParamId, DefId)>,
    pub(crate) trait_impls: HashMap<(DefId, String), bool>,
    pub(crate) inherent_methods: HashMap<(String, Symbol), bool>,
}

impl<'d> TypeChecker<'d> {
    pub fn new(program: Program, diags: &'d mut DiagSink) -> Self {
        let store = TypeStore::new();
        let unit_ty = store.unit;
        Self {
            module: program.root,
            unit_index: program.modules[0].unit,
            program,
            store,
            diags,
            fn_sigs: HashMap::new(),
            data_infos: HashMap::new(),
            trait_infos: HashMap::new(),
            methods: Vec::new(),
            next_param: 0,
            module_globals: HashMap::new(),
            scopes: Vec::new(),
            next_local: 0,
            flow: FlowState::default(),
            return_ty: unit_ty,
            loops: Vec::new(),
            self_ty: None,
            expr_types: HashMap::new(),
            def_types: HashMap::new(),
            impl_infos: Vec::new(),
            calls: HashMap::new(),
            values: HashMap::new(),
            patterns: HashMap::new(),
            alias_stack: Vec::new(),
            current_generics: Vec::new(),
            current_bounds: Vec::new(),
            trait_impls: HashMap::new(),
            inherent_methods: HashMap::new(),
        }
    }

    pub fn run(mut self) -> CheckedProgram {
        self.check_all();
        self.store.default_literals();
        self.diagnose_unresolved_types();
        CheckedProgram {
            program: self.program,
            types: self.store,
            def_types: self.def_types,
            expr_types: self.expr_types,
            fn_sigs: self.fn_sigs,
            data_infos: self.data_infos,
            impls: self.impl_infos,
            calls: self.calls,
            values: self.values,
            patterns: self.patterns,
            module_globals: self.module_globals,
        }
    }

    pub(crate) fn check_all(&mut self) {
        self.collect_signatures();
        self.collect_data_infos();
        self.collect_trait_infos();
        self.collect_impls();
        self.check_module_statements();
        self.check_function_bodies();
        self.check_impl_bodies();
    }

    pub(crate) fn next_param_id(&mut self) -> ParamId {
        let id = ParamId(self.next_param);
        self.next_param += 1;
        id
    }

    pub(crate) fn current_unit(&self) -> &crate::program::Unit {
        &self.program.units[self.unit_index]
    }

    pub(crate) fn current_expr_kind(&self, id: ExprId) -> vela_ast::ExprKind<ExprId> {
        self.current_unit().unit.expr(id).kind.clone()
    }

    pub(crate) fn error_at(&mut self, span: vela_base::Span, message: impl Into<String>) {
        self.diags.error(span, message);
    }

    pub(crate) fn is_never(&self, ty: TypeId) -> bool {
        matches!(
            self.store.kind(self.store.resolve_var(ty)),
            crate::types::TypeKind::Never
        )
    }

    pub(crate) fn enum_variants(&self, def: DefId) -> Vec<Symbol> {
        let decl = self.program.def(def).decl.clone();
        let DefDecl::Data(decl) = decl else {
            return Vec::new();
        };
        let DataKind::Variant(variants) = decl.kind else {
            return Vec::new();
        };
        variants.into_iter().map(|variant| variant.name).collect()
    }

    pub(crate) fn enum_var_name(&self, def: DefId) -> String {
        self.program
            .interner
            .resolve(self.program.def(def).name)
            .to_owned()
    }

    pub(crate) fn variant_index_of(&self, def: DefId, name: Symbol) -> Option<usize> {
        let DefDecl::Data(decl) = self.program.def(def).decl.clone() else {
            return None;
        };
        let DataKind::Variant(variants) = decl.kind else {
            return None;
        };
        variants.iter().position(|variant| variant.name == name)
    }
    pub(crate) fn reset_function_state(
        &mut self,
        module: ModuleId,
        return_ty: TypeId,
        self_ty: Option<TypeId>,
    ) {
        self.module = module;
        self.unit_index = self.program.module(module).unit;
        self.scopes.clear();
        self.flow = FlowState::default();
        self.return_ty = return_ty;
        self.loops.clear();
        self.self_ty = self_ty;
    }
}

pub fn check_program(
    source: &str,
    files: &HashMap<String, String>,
    diags: &mut DiagSink,
) -> CheckedProgram {
    let program = Program::build(source, files, diags);
    TypeChecker::new(program, diags).run()
}
