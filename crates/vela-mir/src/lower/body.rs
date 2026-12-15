//! Function-level MIR builder state and basic statement helpers.

use std::collections::HashMap;

use vela_ast::{ExprId, FnDecl};
use vela_base::{DiagSink, Idx, Span, Symbol};
use vela_types::types::TypeId;
use vela_types::{CheckedProgram, DefDecl, FnSig, ModuleId};

use super::subst::ResolvedSubst;
use crate::facts::TypeFacts;
use crate::{
    BasicBlock, BlockId, CalleeRef, Loan, LoanId, LoanKind, LocalDecl, LocalId, MirBody, MonoId,
    MonoKey, Origin, OriginId, Place, Projection, Statement, StatementKind, Terminator,
};

pub struct LoopCtx {
    pub break_bb: BlockId,
    pub continue_bb: BlockId,
    pub scope_depth: usize,
    pub result: Option<LocalId>,
}

pub struct Lowerer<'a> {
    pub checked: &'a mut CheckedProgram,
    pub diags: &'a mut DiagSink,
    pub module: ModuleId,
    pub unit: usize,
    pub decl: FnDecl,
    pub sig: FnSig,
    pub subst: ResolvedSubst,
    pub body: MirBody,
    pub current: BlockId,
    pub scopes: Vec<HashMap<Symbol, LocalId>>,
    pub scope_locals: Vec<Vec<LocalId>>,
    pub loops: Vec<LoopCtx>,
    pub discovered: Vec<MonoKey>,
}

impl<'a> Lowerer<'a> {
    pub fn new(checked: &'a mut CheckedProgram, key: MonoKey, diags: &'a mut DiagSink) -> Self {
        let (module, decl, sig, name) = source_fn(checked, &key);
        let unit = checked.program.module(module).unit;
        let subst = ResolvedSubst::from_key(&key);
        let span = decl.span;
        let mut lowerer = Self {
            checked,
            diags,
            module,
            unit,
            decl,
            sig,
            subst,
            body: MirBody {
                id: MonoId(0),
                key,
                name,
                span,
                locals: Vec::new(),
                blocks: vec![BasicBlock {
                    statements: Vec::new(),
                    terminator: Terminator::Unreachable,
                    span,
                }],
                loans: Vec::new(),
                origins: Vec::new(),
                constraints: Vec::new(),
            },
            current: BlockId(0),
            scopes: Vec::new(),
            scope_locals: Vec::new(),
            loops: Vec::new(),
            discovered: Vec::new(),
        };
        lowerer.initialize_signature();
        lowerer
    }

    fn initialize_signature(&mut self) {
        let ret = self.sig.ret;
        let ret = self.resolve_ty(ret);
        let span = self.decl.span;
        self.push_local(None, ret, span, false, false);
        self.push_scope();
        let params = self.decl.params.clone();
        let sig_params = self.sig.params.clone();
        for (index, param) in params.iter().enumerate() {
            let ty = sig_params
                .get(index)
                .copied()
                .unwrap_or(self.checked.types.error);
            let ty = self.resolve_ty(ty);
            self.declare_local(Some(param.name), ty, param.span, false, true);
        }
    }

    pub fn run(mut self) -> super::Lowered {
        let body_id = self.decl.body;
        if let Some(body_id) = body_id {
            let ret_place = Place::local(LocalId(0));
            self.lower_to_place(body_id, ret_place);
            if !self.is_terminated() {
                self.emit_all_drops();
                self.set_terminator(Terminator::Return);
            }
        } else {
            self.error(self.decl.span, "function has no body to lower");
        }
        self.body.id = MonoId(0);
        super::Lowered {
            body: self.body,
            discovered: self.discovered,
        }
    }

    pub fn error(&mut self, span: Span, message: impl Into<String>) {
        self.diags.error(span, message);
    }

    pub fn resolve_ty(&mut self, ty: TypeId) -> TypeId {
        super::subst::resolve_type(&mut self.checked.types, ty, &self.subst, 0)
    }

    pub fn expr_ty(&mut self, id: ExprId) -> TypeId {
        let ty = self
            .checked
            .expr_types
            .get(&(self.unit, id))
            .copied()
            .unwrap_or(self.checked.types.error);
        self.resolve_ty(ty)
    }

    pub fn new_local(
        &mut self,
        name: Option<Symbol>,
        ty: TypeId,
        span: Span,
        mutable: bool,
    ) -> LocalId {
        self.push_local(name, ty, span, mutable, false)
    }

    fn push_local(
        &mut self,
        name: Option<Symbol>,
        ty: TypeId,
        span: Span,
        mutable: bool,
        is_param: bool,
    ) -> LocalId {
        let id = LocalId(self.body.locals.len() as u32);
        self.body.locals.push(LocalDecl {
            ty,
            name,
            is_param,
            mutable,
            span,
        });
        id
    }

    pub fn declare_local(
        &mut self,
        name: Option<Symbol>,
        ty: TypeId,
        span: Span,
        mutable: bool,
        is_param: bool,
    ) -> LocalId {
        let id = self.push_local(name, ty, span, mutable, is_param);
        if let Some(name) = name
            && let Some(scope) = self.scopes.last_mut()
        {
            scope.insert(name, id);
        }
        if let Some(scope) = self.scope_locals.last_mut() {
            scope.push(id);
        }
        id
    }

    pub fn lookup_local(&self, name: Symbol) -> Option<LocalId> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&name).copied())
    }

    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.scope_locals.push(Vec::new());
    }

    pub fn pop_scope(&mut self) {
        self.emit_scope_drops(self.scopes.len().saturating_sub(1));
        self.scopes.pop();
        self.scope_locals.pop();
    }

    pub fn new_block(&mut self) -> BlockId {
        let id = BlockId(self.body.blocks.len() as u32);
        let span = self
            .body
            .blocks
            .get(self.current.0 as usize)
            .map_or(self.decl.span, |block| block.span);
        self.body.blocks.push(BasicBlock {
            statements: Vec::new(),
            terminator: Terminator::Unreachable,
            span,
        });
        id
    }

    pub fn set_terminator(&mut self, terminator: Terminator) {
        self.body.blocks[self.current.0 as usize].terminator = terminator;
    }

    pub fn goto(&mut self, target: BlockId) {
        self.set_terminator(Terminator::Goto(target));
    }

    pub fn start_block(&mut self, block: BlockId) {
        self.current = block;
    }

    pub fn is_terminated(&self) -> bool {
        !matches!(
            self.body.blocks[self.current.0 as usize].terminator,
            Terminator::Unreachable
        )
    }

    pub fn emit(&mut self, kind: StatementKind, span: Span) {
        self.body.blocks[self.current.0 as usize]
            .statements
            .push(Statement { kind, span });
    }

    pub fn emit_assign(&mut self, place: Place, rvalue: crate::Rvalue, span: Span) {
        self.emit(StatementKind::Assign { place, rvalue }, span);
    }

    pub fn emit_all_drops(&mut self) {
        for depth in (0..self.scope_locals.len()).rev() {
            self.emit_scope_drops(depth);
        }
    }

    pub fn emit_scope_drops(&mut self, depth: usize) {
        let Some(locals) = self.scope_locals.get(depth).cloned() else {
            return;
        };
        for local in locals.into_iter().rev() {
            let (span, facts) = match self.body.locals.get(local.0 as usize) {
                Some(decl) => (decl.span, TypeFacts::of(self.checked, decl.ty)),
                None => continue,
            };
            if !facts.copy && !facts.linear && facts.needs_drop {
                self.emit(StatementKind::Drop(Place::local(local)), span);
            }
            self.emit(StatementKind::StorageDead(local), span);
        }
    }

    pub fn new_loan(&mut self, mutable: bool, place: Place, span: Span) -> (LoanId, OriginId) {
        let loan = LoanId(self.body.loans.len() as u32);
        let origin = OriginId(self.body.origins.len() as u32);
        let kind = if mutable {
            LoanKind::Exclusive
        } else {
            LoanKind::Shared
        };
        self.body.loans.push(Loan {
            id: loan,
            place,
            kind,
            origin,
            span,
        });
        self.body.origins.push(Origin {
            id: origin,
            loans: vec![loan],
        });
        (loan, origin)
    }

    pub fn place_type(&self, place: &Place) -> TypeId {
        place
            .projections
            .last()
            .and_then(Projection::ty)
            .unwrap_or_else(|| {
                self.body
                    .locals
                    .get(place.local.0 as usize)
                    .map_or(self.checked.types.error, |decl| decl.ty)
            })
    }
}

fn source_fn(checked: &CheckedProgram, key: &MonoKey) -> (ModuleId, FnDecl, FnSig, String) {
    match key.callee {
        CalleeRef::Function(def) => {
            let info = checked.program.def(def);
            let DefDecl::Fn(decl) = info.decl.clone() else {
                panic!("MIR source is not a function");
            };
            let sig = checked.fn_sigs.get(&def).cloned().unwrap_or(FnSig {
                generics: Vec::new(),
                params: Vec::new(),
                ret: checked.types.unit,
                bounds: Vec::new(),
            });
            let name = checked.program.interner.resolve(decl.name).to_owned();
            (info.module, decl, sig, name)
        }
        CalleeRef::Method {
            impl_index,
            method_index,
        } => {
            let info = &checked.impls[impl_index];
            let (decl, sig) = info.methods[method_index].clone();
            let name = checked.program.interner.resolve(decl.name).to_owned();
            (info.module, decl, sig, name)
        }
        CalleeRef::Lambda { unit, module, expr } => lambda_fn(checked, unit, module, expr),
    }
}

fn lambda_fn(
    checked: &CheckedProgram,
    unit: usize,
    module: ModuleId,
    expr: vela_ast::ExprId,
) -> (ModuleId, FnDecl, FnSig, String) {
    let kind = checked.program.units[unit].unit.expr(expr).kind.clone();
    let vela_ast::ExprKind::Lambda {
        params,
        ret,
        body,
        span,
    } = kind
    else {
        panic!("lambda MIR source is not a lambda");
    };
    let fn_ty = checked
        .expr_types
        .get(&(unit, expr))
        .copied()
        .unwrap_or(checked.types.error);
    let fn_ty = checked.types.resolve_var(fn_ty);
    let (sig_params, sig_ret) = match checked.types.kind(fn_ty).clone() {
        vela_types::types::TypeKind::Fn { params, ret } => (params, ret),
        _ => (Vec::new(), checked.types.unit),
    };
    let name_sym = checked
        .program
        .interner
        .resolve(checked.program.defs[0].name);
    let _ = name_sym;
    let decl = FnDecl {
        name: vela_base::Symbol::from_usize(0),
        is_pub: false,
        type_params: Vec::new(),
        params,
        ret,
        where_bounds: Vec::new(),
        body: Some(body),
        span,
    };
    let sig = FnSig {
        generics: Vec::new(),
        params: sig_params,
        ret: sig_ret,
        bounds: Vec::new(),
    };
    (module, decl, sig, format!("lambda_{}", expr.0))
}
