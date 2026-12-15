//! Signature help from checked call sites.

use vela_ast::ExprKind;

use super::typed::{display_type, typed_root};
use crate::pipeline::Analysis;

#[derive(Debug, Clone)]
pub struct SignatureInfo {
    pub label: String,
    pub parameters: Vec<String>,
    pub active_parameter: u32,
}

pub fn signature_at_offset(analysis: &Analysis, offset: u32) -> Option<SignatureInfo> {
    let (checked, unit) = typed_root(analysis)?;
    let (id, call_span, callee_end) = enclosing_call(analysis, offset)?;
    let call = checked.calls.get(&(unit, id))?;
    let parameters = call
        .params
        .iter()
        .map(|&param| display_type(checked, param))
        .collect::<Vec<_>>();
    let ret = display_type(checked, call.ret);
    let label = format!("fn({}) -> {ret}", parameters.join(", "));
    let active = active_parameter(&analysis.source, callee_end, offset);
    let active = active.min(parameters.len().saturating_sub(1) as u32);
    let _ = call_span;
    Some(SignatureInfo {
        label,
        parameters,
        active_parameter: active,
    })
}

fn enclosing_call(
    analysis: &Analysis,
    offset: u32,
) -> Option<(vela_ast::ExprId, vela_base::Span, u32)> {
    let unit = &analysis.enforest.unit;
    unit.exprs
        .iter()
        .filter_map(|(id, expr)| {
            let ExprKind::Call {
                callee,
                args: _,
                span,
            } = &expr.kind
            else {
                return None;
            };
            let callee_span = unit.expr(*callee).span();
            if offset < callee_span.end || offset > span.end {
                return None;
            }
            Some((id, *span, callee_span.end))
        })
        .min_by_key(|(_, span, _)| span.end - span.start)
}

fn active_parameter(source: &str, start: u32, offset: u32) -> u32 {
    let start = (start as usize).min(source.len());
    let end = (offset as usize).min(source.len());
    let mut depth = 0i32;
    let mut active = 0u32;
    let mut chars = source[start..end].chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 1 => active += 1,
            '"' => {
                while let Some(inner) = chars.next() {
                    if inner == '\\' {
                        let _ = chars.next();
                    } else if inner == '"' {
                        break;
                    }
                }
            }
            '\'' => {
                while let Some(inner) = chars.next() {
                    if inner == '\\' {
                        let _ = chars.next();
                    } else if inner == '\'' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    active
}
