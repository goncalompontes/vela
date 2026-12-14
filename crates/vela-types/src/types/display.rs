//! Human-readable type formatting.

use super::*;

impl TypeStore {
    pub fn display(&self, id: TypeId) -> String {
        self.display_depth(id, 0)
    }

    fn display_depth(&self, id: TypeId, depth: usize) -> String {
        if depth > 32 {
            return "…".to_owned();
        }
        match self.kind(self.resolve_var(id)) {
            TypeKind::Error => "<error>".to_owned(),
            TypeKind::Never => "!".to_owned(),
            TypeKind::Unit => "()".to_owned(),
            TypeKind::Bool => "bool".to_owned(),
            TypeKind::Char => "char".to_owned(),
            TypeKind::Int(ty) => int_name(*ty).to_owned(),
            TypeKind::Float(ty) => float_name(*ty).to_owned(),
            TypeKind::String => "String".to_owned(),
            TypeKind::Str => "str".to_owned(),
            TypeKind::Param(param) => format!("T{}", param.0),
            TypeKind::Var(index) => format!("?{index}"),
            TypeKind::Fn { params, ret } => {
                let params = params
                    .iter()
                    .map(|&param| self.display_depth(param, depth + 1))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("fn({params}) -> {}", self.display_depth(*ret, depth + 1))
            }
            TypeKind::Ref { kind, inner } => {
                format!(
                    "{} {}",
                    kind.keyword(),
                    self.display_depth(*inner, depth + 1)
                )
            }
            TypeKind::Tuple(elems) => {
                let elems = elems
                    .iter()
                    .map(|&elem| self.display_depth(elem, depth + 1))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({elems})")
            }
            TypeKind::Array(elem) => format!("[{}]", self.display_depth(*elem, depth + 1)),
            TypeKind::Record(row) => self.display_row(row, depth, "record"),
            TypeKind::Variant(row) => self.display_row(row, depth, "variant"),
            TypeKind::Named { def, args } => {
                if args.is_empty() {
                    format!("Data#{}", def.0)
                } else {
                    let args = args
                        .iter()
                        .map(|&arg| self.display_depth(arg, depth + 1))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("Data#{}<{args}>", def.0)
                }
            }
            TypeKind::Enum { def, args, tags } => {
                let base = if args.is_empty() {
                    format!("Enum#{}", def.0)
                } else {
                    let args = args
                        .iter()
                        .map(|&arg| self.display_depth(arg, depth + 1))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("Enum#{}<{args}>", def.0)
                };
                if tags.len() == 1 {
                    format!("{base}::{{..}}")
                } else {
                    base
                }
            }
        }
    }

    fn display_row(&self, row: &Row, depth: usize, what: &str) -> String {
        let Ok(row) = self.normalize_row(row) else {
            return "<invalid row>".to_owned();
        };
        let fields = row
            .fields
            .iter()
            .map(|(label, ty)| {
                format!("?{}: {}", label.index(), self.display_depth(*ty, depth + 1))
            })
            .collect::<Vec<_>>()
            .join(", ");
        match row.tail {
            RowTail::Closed => format!("<{what} {fields}>"),
            RowTail::Var(var) => format!("<{what} {fields}, ..r{}>", var.0),
            RowTail::Rigid(param) => format!("<{what} {fields}, ..R{}>", param.0),
        }
    }
}

impl Default for TypeStore {
    fn default() -> Self {
        Self::new()
    }
}

fn int_name(ty: IntTy) -> &'static str {
    match ty {
        IntTy::I8 => "i8",
        IntTy::I16 => "i16",
        IntTy::I32 => "i32",
        IntTy::I64 => "i64",
        IntTy::Isize => "isize",
        IntTy::U8 => "u8",
        IntTy::U16 => "u16",
        IntTy::U32 => "u32",
        IntTy::U64 => "u64",
        IntTy::Usize => "usize",
    }
}

fn float_name(ty: FloatTy) -> &'static str {
    match ty {
        FloatTy::F32 => "f32",
        FloatTy::F64 => "f64",
    }
}
