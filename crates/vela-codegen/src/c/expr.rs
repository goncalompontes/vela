//! C expressions, places, and rvalues.

use vela_ast::{BinOp, Literal};
use vela_base::Idx;
use vela_mir::{Aggregate, Constant, MirBody, Operand, Place, Projection, Rvalue, TypeKind};

use super::emit::{CEmitter, callee_name, place_type};
use crate::CodegenError;

impl CEmitter<'_> {
    pub(super) fn c_place(
        &mut self,
        body: &MirBody,
        place: &Place,
    ) -> Result<String, CodegenError> {
        let mut current = body.locals[place.local.0 as usize].ty;
        let mut text = format!("_{}", place.local.0);
        let mut variant = None;
        for projection in &place.projections {
            match projection {
                Projection::Deref { ty } => {
                    if !self.ref_is_transparent(current) {
                        text = format!("(*{text})");
                    }
                    current = *ty;
                }
                Projection::Field { name, ty } => {
                    text.push_str(&format!(".f_{}", name.index()));
                    current = *ty;
                }
                Projection::TupleField { index, ty } => {
                    text.push_str(&format!("._{index}"));
                    current = *ty;
                }
                Projection::Index { index, ty } => {
                    text.push_str(&format!(".ptr[_{}]", index.0));
                    current = *ty;
                }
                Projection::Downcast { variant_index, .. } => {
                    variant = Some(*variant_index);
                }
                Projection::VariantField { index, ty } => {
                    let variant = variant.unwrap_or(0);
                    text.push_str(&format!(".payload.v{variant}._{index}"));
                    current = *ty;
                }
            }
        }
        let _ = current;
        Ok(text)
    }

    fn ref_is_transparent(&mut self, ty: vela_mir::TypeId) -> bool {
        let ty = self.program.types().resolve_var(ty);
        let TypeKind::Ref { inner, .. } = self.program.types().kind(ty).clone() else {
            return false;
        };
        let inner = self.program.types().resolve_var(inner);
        matches!(
            self.program.types().kind(inner),
            TypeKind::Str | TypeKind::Array(_)
        )
    }

    pub(super) fn c_operand(
        &mut self,
        body: &MirBody,
        operand: &Operand,
    ) -> Result<String, CodegenError> {
        match operand {
            Operand::Copy(place) => self.c_place(body, place),
            Operand::Move(place) => {
                let place_text = self.c_place(body, place)?;
                let ty = place_type(self.program, body, place);
                if let Some(helper) = self.types.move_helper(ty)? {
                    Ok(format!("{helper}(&({place_text}))"))
                } else {
                    Ok(place_text)
                }
            }
            Operand::Constant(constant) => self.c_constant(constant),
        }
    }

    fn c_constant(&mut self, constant: &Constant) -> Result<String, CodegenError> {
        match constant {
            Constant::Unit { .. } => Ok("0".to_owned()),
            Constant::FnRef { key, .. } => self
                .program
                .index
                .get(key)
                .map(|id| format!("vela_fn_{}", id.0))
                .ok_or_else(|| CodegenError::new("function value was not monomorphized")),
            Constant::Literal { value, ty } => match value {
                Literal::Int(value) => Ok(format!("(({}){value})", self.types.ctype(*ty)?)),
                Literal::Float(symbol) => Ok(self
                    .program
                    .checked
                    .program
                    .interner
                    .resolve(*symbol)
                    .to_owned()),
                Literal::String(symbol) => {
                    let index = self.string_literal(*symbol);
                    Ok(format!(
                        "(vela_str){{ vela_str_{index}, sizeof(vela_str_{index}) - 1 }}"
                    ))
                }
                Literal::Char(value) => Ok(format!("((uint32_t){})", *value as u32)),
                Literal::Bool(value) => Ok(value.to_string()),
            },
        }
    }

    pub(super) fn c_rvalue(
        &mut self,
        body: &MirBody,
        rvalue: &Rvalue,
        result_ty: vela_mir::TypeId,
    ) -> Result<String, CodegenError> {
        match rvalue {
            Rvalue::Use(operand) => self.c_operand(body, operand),
            Rvalue::Ref { place, .. } => {
                let place_text = self.c_place(body, place)?;
                let place_ty = place_type(self.program, body, place);
                let result_c = self.types.ctype(result_ty)?;
                let place_c = self.types.ctype(place_ty)?;
                if result_c == place_c {
                    Ok(place_text)
                } else {
                    Ok(format!("&({place_text})"))
                }
            }
            Rvalue::Binary { op, lhs, rhs } => {
                let left = self.c_operand(body, lhs)?;
                let right = self.c_operand(body, rhs)?;
                Ok(format!("({left} {} {right})", binary_op(*op)?))
            }
            Rvalue::Cast { operand } => {
                let value = self.c_operand(body, operand)?;
                let target = self.types.ctype(result_ty)?;
                Ok(format!("(({target})({value}))"))
            }
            Rvalue::Unary { op, operand } => {
                let value = self.c_operand(body, operand)?;
                let operator = match op {
                    vela_ast::UnOp::Neg => "-",
                    vela_ast::UnOp::Not => "!",
                    vela_ast::UnOp::Deref => "*",
                };
                Ok(format!("({operator}{value})"))
            }
            Rvalue::Aggregate(aggregate) => self.c_aggregate(body, aggregate, result_ty),
            Rvalue::Call { callee, args } => {
                let name = match callee {
                    vela_mir::Callee::Indirect(operand) => {
                        format!("({})", self.c_operand(body, operand)?)
                    }
                    _ => callee_name(self.program, callee)?,
                };
                let args = args
                    .iter()
                    .map(|arg| self.c_operand(body, arg))
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join(", ");
                Ok(format!("{name}({args})"))
            }
            Rvalue::Len(place) => {
                let place = self.c_place(body, place)?;
                Ok(format!("({place}).len"))
            }
            Rvalue::Discriminant(place) => {
                let place = self.c_place(body, place)?;
                Ok(format!("({place}).tag"))
            }
        }
    }

    fn c_aggregate(
        &mut self,
        body: &MirBody,
        aggregate: &Aggregate,
        result_ty: vela_mir::TypeId,
    ) -> Result<String, CodegenError> {
        let type_name = self.types.ctype(result_ty)?;
        match aggregate {
            Aggregate::Tuple { elems } => {
                let fields = elems
                    .iter()
                    .enumerate()
                    .map(|(index, operand)| {
                        Ok(format!("._{index} = {}", self.c_operand(body, operand)?))
                    })
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join(", ");
                Ok(format!("(({type_name}){{ {fields} }})"))
            }
            Aggregate::Array { elems } => {
                let elem_ty = match self
                    .program
                    .types()
                    .kind(self.program.types().resolve_var(result_ty))
                {
                    TypeKind::Array(elem) => *elem,
                    _ => {
                        return Err(CodegenError::new(
                            "array aggregate has a non-array result type",
                        ));
                    }
                };
                let elem_c = self.types.ctype(elem_ty)?;
                if elems.is_empty() {
                    return Ok(format!("(({type_name}){{ .ptr = NULL, .len = 0 }})"));
                }
                let values = elems
                    .iter()
                    .map(|operand| self.c_operand(body, operand))
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join(", ");
                Ok(format!(
                    "(({type_name}){{ .ptr = ({elem_c}[]){{ {values} }}, .len = {} }})",
                    elems.len()
                ))
            }
            Aggregate::Record { fields } | Aggregate::Nominal { fields, .. } => {
                let fields = fields
                    .iter()
                    .map(|(name, operand)| {
                        Ok(format!(
                            ".f_{} = {}",
                            name.index(),
                            self.c_operand(body, operand)?
                        ))
                    })
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join(", ");
                Ok(format!("(({type_name}){{ {fields} }})"))
            }
            Aggregate::Variant {
                variant_index,
                payload,
                ..
            } => {
                if payload.is_empty() {
                    return Ok(format!("(({type_name}){{ .tag = {variant_index} }})"));
                }
                let fields = payload
                    .iter()
                    .enumerate()
                    .map(|(index, operand)| {
                        Ok(format!("._{index} = {}", self.c_operand(body, operand)?))
                    })
                    .collect::<Result<Vec<_>, CodegenError>>()?
                    .join(", ");
                Ok(format!(
                    "(({type_name}){{ .tag = {variant_index}, .payload.v{variant_index} = {{ {fields} }} }})"
                ))
            }
        }
    }
}

fn binary_op(op: BinOp) -> Result<&'static str, CodegenError> {
    Ok(match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Pipe => {
            return Err(CodegenError::new(
                "the pipe operator should have been lowered before codegen",
            ));
        }
    })
}
