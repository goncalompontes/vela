//! Row unification with unique-label lacks constraints.

use std::collections::BTreeMap;

use vela_base::Symbol;

use super::*;

impl TypeStore {
    pub(crate) fn unify_rows(&mut self, left: &Row, right: &Row) -> Result<(), String> {
        let left = self.normalize_row(left)?;
        let right = self.normalize_row(right)?;
        self.unify_rows_normalized(left, right)
    }

    fn unify_rows_normalized(&mut self, left: Row, right: Row) -> Result<(), String> {
        let mut left_fields = left.fields;
        let mut right_fields = right.fields;
        let common: Vec<Symbol> = left_fields
            .keys()
            .filter(|label| right_fields.contains_key(label))
            .copied()
            .collect();
        for label in common {
            let a = left_fields.remove(&label).expect("common label");
            let b = right_fields.remove(&label).expect("common label");
            self.unify(a, b)?;
        }
        let left_tail = left.tail;
        let right_tail = right.tail;
        if left_fields.is_empty() && right_fields.is_empty() {
            return self.unify_row_tails(left_tail, right_tail);
        }
        if left_fields.is_empty() {
            return self.extend_tail(left_tail, right_fields, right_tail);
        }
        if right_fields.is_empty() {
            return self.extend_tail(right_tail, left_fields, left_tail);
        }
        let (RowTail::Var(v1), RowTail::Var(v2)) = (left_tail, right_tail) else {
            return Err("row mismatch: fields do not match".to_owned());
        };
        if v1 == v2 {
            return Err("infinite row".to_owned());
        }
        self.check_lacks(v1, right_fields.keys().copied())?;
        self.check_lacks(v2, left_fields.keys().copied())?;
        let mut lacks = self.row_vars[v1.0 as usize].lacks.clone();
        lacks.extend(self.row_vars[v2.0 as usize].lacks.iter().copied());
        lacks.extend(left_fields.keys().copied());
        lacks.extend(right_fields.keys().copied());
        let fresh = self.fresh_row_var(lacks);
        let left_rhs = Row {
            fields: right_fields,
            tail: RowTail::Var(fresh),
        };
        let right_rhs = Row {
            fields: left_fields,
            tail: RowTail::Var(fresh),
        };
        self.bind_row_var(v1, left_rhs)?;
        self.bind_row_var(v2, right_rhs)?;
        Ok(())
    }

    fn unify_row_tails(&mut self, left: RowTail, right: RowTail) -> Result<(), String> {
        match (left, right) {
            (RowTail::Closed, RowTail::Closed) => Ok(()),
            (RowTail::Rigid(a), RowTail::Rigid(b)) if a == b => Ok(()),
            (RowTail::Var(v), RowTail::Closed) | (RowTail::Closed, RowTail::Var(v)) => {
                self.bind_row_var(v, Row::closed(BTreeMap::new()))
            }
            (RowTail::Var(v), RowTail::Rigid(p)) | (RowTail::Rigid(p), RowTail::Var(v)) => self
                .bind_row_var(
                    v,
                    Row {
                        fields: BTreeMap::new(),
                        tail: RowTail::Rigid(p),
                    },
                ),
            (RowTail::Var(a), RowTail::Var(b)) => {
                if a == b {
                    Ok(())
                } else {
                    self.bind_row_var(
                        a,
                        Row {
                            fields: BTreeMap::new(),
                            tail: RowTail::Var(b),
                        },
                    )
                }
            }
            _ => Err("row tail mismatch".to_owned()),
        }
    }

    fn extend_tail(
        &mut self,
        tail: RowTail,
        fields: std::collections::BTreeMap<Symbol, TypeId>,
        other_tail: RowTail,
    ) -> Result<(), String> {
        match tail {
            RowTail::Var(var) => self.bind_row_var(
                var,
                Row {
                    fields,
                    tail: other_tail,
                },
            ),
            _ => Err("row mismatch: missing fields".to_owned()),
        }
    }

    fn check_lacks(&self, var: RowVar, labels: impl Iterator<Item = Symbol>) -> Result<(), String> {
        for label in labels {
            if self.row_vars[var.0 as usize].lacks.contains(&label) {
                return Err("duplicate/forbidden row label".to_owned());
            }
        }
        Ok(())
    }

    pub(crate) fn bind_row_var(&mut self, var: RowVar, row: Row) -> Result<(), String> {
        if self.row_vars[var.0 as usize].bound.is_some() {
            let existing = self.row_vars[var.0 as usize]
                .bound
                .clone()
                .expect("bound row");
            return self.unify_rows(&existing, &row);
        }
        let row = self.normalize_row(&row)?;
        if let RowTail::Var(tail) = row.tail
            && tail == var
        {
            if row.fields.is_empty() {
                return Ok(());
            }
            return Err("infinite row".to_owned());
        }
        let lacks = self.row_vars[var.0 as usize].lacks.clone();
        for label in row.fields.keys() {
            if lacks.contains(label) {
                return Err("duplicate/forbidden row label".to_owned());
            }
        }
        if let RowTail::Var(tail) = row.tail {
            self.row_vars[tail.0 as usize]
                .lacks
                .extend(lacks.iter().copied());
        }
        self.row_vars[var.0 as usize].bound = Some(row);
        Ok(())
    }
}
