//! Blocks, branching, matches, loops, and aggregate expression checking.

use std::collections::{BTreeMap, BTreeSet};

use vela_ast::{ExprId, ExprKind, FieldInit, MatchArm, Path, Stmt};
use vela_base::Span;

use super::{DataKindInfo, TypeChecker};
use crate::program::{DefDecl, DefId, TypePath};
use crate::types::{RefMode, Row, TypeId, TypeKind};

impl TypeChecker<'_> {
    pub(crate) fn check_block_expr(
        &mut self,
        stmts: &[Stmt<ExprId>],
        tail: Option<ExprId>,
        expected: Option<TypeId>,
    ) -> TypeId {
        self.push_scope();
        let mut diverged = false;
        for stmt in stmts {
            match stmt.clone() {
                Stmt::Expr { expr, .. } => {
                    let ty = self.check_expr(expr, None);
                    if self.is_never(ty) {
                        diverged = true;
                        break;
                    }
                }
                other => {
                    if self.check_stmt_outcome(&other).diverged {
                        diverged = true;
                        break;
                    }
                }
            }
        }
        let ty = if diverged {
            self.store.never
        } else if let Some(tail) = tail {
            self.check_expr(tail, expected)
        } else {
            self.store.unit
        };
        self.pop_scope();
        ty
    }

    pub(crate) fn check_if_expr(
        &mut self,
        cond: ExprId,
        then_branch: ExprId,
        else_branch: Option<ExprId>,
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let _ = span;
        let cond_ty = self.check_expr(cond, Some(self.store.bool_ty));
        let base_flow = self.flow.clone();
        let then_ty = self.check_expr(then_branch, expected);
        let then_flow = self.flow.clone();
        self.flow = base_flow.clone();
        let (else_ty, else_flow) = if let Some(else_branch) = else_branch {
            let ty = self.check_expr(else_branch, expected);
            (ty, self.flow.clone())
        } else {
            (self.store.unit, base_flow.clone())
        };
        if self.is_never(cond_ty) {
            self.flow = base_flow;
            return self.store.never;
        }
        let mut flows = Vec::new();
        if !self.is_never(then_ty) {
            flows.push(then_flow);
        }
        if !self.is_never(else_ty) {
            flows.push(else_flow);
        }
        self.flow = if flows.is_empty() {
            base_flow
        } else {
            self.join_flows(&flows)
        };
        self.store
            .join(then_ty, else_ty)
            .unwrap_or(self.store.error)
    }

    pub(crate) fn check_match_expr(
        &mut self,
        scrutinee: ExprId,
        arms: &[MatchArm<ExprId>],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let scrutinee_ty = self.check_expr(scrutinee, None);
        if self.is_never(scrutinee_ty) {
            return self.store.never;
        }
        let base_flow = self.flow.clone();
        let scrutinee_place = self.resolve_place(scrutinee);
        let (match_ty, view) = self.match_view(scrutinee, scrutinee_ty);
        let enum_info = self.enum_view_info(match_ty);
        let structural_info = self.structural_view_info(match_ty);
        let mut remaining: BTreeSet<vela_base::Symbol> = enum_info
            .as_ref()
            .map_or_else(BTreeSet::new, |(_, _, tags)| tags.clone());
        if let Some((labels, _)) = &structural_info {
            remaining = labels.clone();
        }
        let mut structural_open = structural_info.as_ref().is_some_and(|(_, closed)| !*closed);
        let mut catch_all = false;
        let mut arm_flows = Vec::new();
        let mut arm_types = Vec::new();
        for arm in arms {
            self.flow = base_flow.clone();
            self.push_scope();
            let result = self.check_pattern(arm.pat, match_ty, view, arm.span);
            if let (Some((def, variant)), Some((enum_def, args, tags))) =
                (&result.matched_variant, &enum_info)
                && def == enum_def
                && tags.contains(variant)
            {
                let mut refined_tags = BTreeSet::new();
                refined_tags.insert(*variant);
                let refined = self.store.alloc(TypeKind::Enum {
                    def: *enum_def,
                    args: args.clone(),
                    tags: refined_tags,
                });
                if let Some(place) = &scrutinee_place {
                    let place_ty = self.place_type(place).unwrap_or(self.store.error);
                    let place_ty = self.store.resolve_var(place_ty);
                    if let TypeKind::Ref { kind, .. } = self.store.kind(place_ty).clone() {
                        let wrapped = self.store.alloc(TypeKind::Ref {
                            kind,
                            inner: refined,
                        });
                        self.assign_place_type(place, wrapped);
                    } else {
                        self.assign_place_type(place, refined);
                    }
                }
                remaining.remove(variant);
            }
            if let Some(label) = result.matched_label {
                remaining.remove(&label);
            }
            if result.catch_all {
                catch_all = true;
                remaining.clear();
                structural_open = false;
            }
            let body_ty = self.check_expr(arm.body, expected);
            if !self.is_never(body_ty) {
                arm_flows.push(self.flow.clone());
            }
            arm_types.push(body_ty);
            self.pop_scope();
        }
        if enum_info.is_some() {
            self.report_non_exhaustive(span, &enum_info, &remaining, catch_all);
        } else if structural_info.is_some() {
            self.report_structural_non_exhaustive(span, &remaining, structural_open, catch_all);
        }
        self.flow = if arm_flows.is_empty() {
            base_flow
        } else {
            self.join_flows(&arm_flows)
        };
        self.join_arm_types(span, &arm_types)
    }

    fn report_structural_non_exhaustive(
        &mut self,
        span: Span,
        remaining: &BTreeSet<vela_base::Symbol>,
        structural_open: bool,
        catch_all: bool,
    ) {
        if catch_all || (remaining.is_empty() && !structural_open) {
            return;
        }
        let missing = remaining
            .iter()
            .map(|symbol| self.program.interner.resolve(*symbol))
            .collect::<Vec<_>>()
            .join(", ");
        self.error_at(
            span,
            format!("non-exhaustive match on structural variant: missing {missing}"),
        );
    }

    fn report_non_exhaustive(
        &mut self,
        span: Span,
        enum_info: &Option<(DefId, Vec<TypeId>, BTreeSet<vela_base::Symbol>)>,
        remaining: &BTreeSet<vela_base::Symbol>,
        catch_all: bool,
    ) {
        let Some((def, _, _)) = enum_info else {
            return;
        };
        if remaining.is_empty() || catch_all {
            return;
        }
        let missing = remaining
            .iter()
            .map(|symbol| self.program.interner.resolve(*symbol))
            .collect::<Vec<_>>()
            .join(", ");
        let name = self.enum_var_name(*def);
        self.error_at(
            span,
            format!("non-exhaustive match on `{name}`: missing {missing}"),
        );
    }

    fn join_arm_types(&mut self, span: Span, arm_types: &[TypeId]) -> TypeId {
        let Some((&first, rest)) = arm_types.split_first() else {
            return self.store.never;
        };
        let mut result = first;
        for &ty in rest {
            result = match self.store.join(result, ty) {
                Ok(joined) => joined,
                Err(error) => {
                    self.error_at(span, error);
                    self.store.error
                }
            };
        }
        result
    }

    fn match_view(&mut self, scrutinee: ExprId, ty: TypeId) -> (TypeId, Option<RefMode>) {
        let ty = self.store.resolve_var(ty);
        if let TypeKind::Ref { kind, inner } = self.store.kind(ty).clone() {
            return (inner, Some(kind));
        }
        let kind = self.current_expr_kind(scrutinee);
        if let ExprKind::Unary {
            op: vela_ast::UnOp::Deref,
            operand,
            ..
        } = kind
        {
            let operand_ty = self
                .expr_types
                .get(&(self.unit_index, operand))
                .copied()
                .unwrap_or(self.store.error);
            let operand_ty = self.store.resolve_var(operand_ty);
            if let TypeKind::Ref { kind, .. } = self.store.kind(operand_ty).clone() {
                return (ty, Some(kind));
            }
        }
        (ty, None)
    }

    fn structural_view_info(&self, ty: TypeId) -> Option<(BTreeSet<vela_base::Symbol>, bool)> {
        let ty = self.store.resolve_var(ty);
        let TypeKind::Variant(row) = self.store.kind(ty).clone() else {
            return None;
        };
        let row = self.store.normalize_row(&row).ok()?;
        let closed = matches!(row.tail, crate::types::RowTail::Closed);
        Some((row.fields.keys().copied().collect(), closed))
    }

    fn enum_view_info(
        &self,
        ty: TypeId,
    ) -> Option<(DefId, Vec<TypeId>, BTreeSet<vela_base::Symbol>)> {
        let ty = self.store.resolve_var(ty);
        if let TypeKind::Enum { def, args, tags } = self.store.kind(ty).clone() {
            Some((def, args, tags))
        } else {
            None
        }
    }

    pub(crate) fn check_record_lit(
        &mut self,
        path: Option<&Path>,
        fields: &[FieldInit<ExprId>],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        if let Some(path) = path {
            return self.check_nominal_record_lit(path, fields, span, expected);
        }
        let expected_fields = expected.and_then(|expected| {
            let expected = self.store.resolve_var(expected);
            match self.store.kind(expected).clone() {
                TypeKind::Record(row) => self.store.normalize_row(&row).ok(),
                _ => None,
            }
        });
        let mut actual = BTreeMap::new();
        for field in fields {
            let expected_ty = expected_fields
                .as_ref()
                .and_then(|row| row.fields.get(&field.name).copied());
            let ty = self.check_expr(field.value, expected_ty);
            if actual.insert(field.name, ty).is_some() {
                self.error_at(field.span, "duplicate record field");
            }
        }
        self.store.alloc(TypeKind::Record(Row::closed(actual)))
    }

    fn check_nominal_record_lit(
        &mut self,
        path: &Path,
        fields: &[FieldInit<ExprId>],
        span: Span,
        expected: Option<TypeId>,
    ) -> TypeId {
        let def = match self.program.resolve_type_path(self.module, path) {
            Ok(TypePath::Def(def)) => def,
            Ok(_) => {
                self.error_at(span, "record literal requires a record data type");
                self.check_record_fields_untyped(fields);
                return self.store.error;
            }
            Err(error) => {
                self.error_at(span, error);
                self.check_record_fields_untyped(fields);
                return self.store.error;
            }
        };
        let DefDecl::Data(decl) = self.program.def(def).decl.clone() else {
            self.error_at(span, "record literal requires a record data type");
            self.check_record_fields_untyped(fields);
            return self.store.error;
        };
        let args = match expected.map(|expected| self.store.resolve_var(expected)) {
            Some(expected) => match self.store.kind(expected).clone() {
                TypeKind::Named { def: edef, args } if edef == def => args,
                TypeKind::Enum {
                    def: edef, args, ..
                } if edef == def => args,
                _ => (0..decl.type_params.len())
                    .map(|_| self.store.fresh_type_var())
                    .collect(),
            },
            None => (0..decl.type_params.len())
                .map(|_| self.store.fresh_type_var())
                .collect(),
        };
        let Some(info) = self.data_infos.get(&def).cloned() else {
            return self.store.error;
        };
        let DataKindInfo::Record(decl_fields) = &info.kind else {
            let name = self.program.def_name(def).to_owned();
            self.error_at(span, format!("`{name}` is not a record type"));
            self.check_record_fields_untyped(fields);
            return self.store.error;
        };
        let field_types: BTreeMap<_, _> = decl_fields
            .iter()
            .map(|(name, ty)| (*name, self.substitute_for_data(&info, *ty, &args)))
            .collect();
        let mut seen = BTreeSet::new();
        for field in fields {
            let expected_ty = field_types.get(&field.name).copied();
            if expected_ty.is_none() {
                let name = self.program.interner.resolve(field.name).to_owned();
                self.error_at(field.span, format!("unknown field `{name}`"));
            }
            let _ = self.check_expr(field.value, expected_ty);
            if !seen.insert(field.name) {
                self.error_at(field.span, "duplicate record field");
            }
        }
        for missing in field_types.keys() {
            if !seen.contains(missing) {
                let name = self.program.interner.resolve(*missing).to_owned();
                self.error_at(span, format!("missing field `{name}`"));
            }
        }
        self.store.alloc(TypeKind::Named { def, args })
    }

    fn check_record_fields_untyped(&mut self, fields: &[FieldInit<ExprId>]) {
        for field in fields {
            let _ = self.check_expr(field.value, None);
        }
    }
}
