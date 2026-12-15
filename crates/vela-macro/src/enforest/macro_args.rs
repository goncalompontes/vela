//! Macro argument capture helpers.

use vela_base::Span;
use vela_lexer::TokenKind;
use vela_shrubbery::{Delimiter, ShrubId};

use super::Enforester;
use super::scan::ExprScanner;
use super::syntax::Cursor;
use crate::template::{MacroDef, ParamKind};

impl<'a> Enforester<'a> {
    pub(super) fn capture_macro_arg_items(
        &mut self,
        def: &MacroDef,
        param: &crate::template::MacroParam,
        items: &[ShrubId],
    ) -> Option<Vec<ShrubId>> {
        match param.kind {
            ParamKind::Expr
            | ParamKind::Type
            | ParamKind::Paren
            | ParamKind::Brace
            | ParamKind::Bracket => {
                if items.is_empty() {
                    self.diag(def.span, "macro argument cannot be empty");
                    return None;
                }
                Some(items.to_vec())
            }
            ParamKind::Ident => {
                if items.len() == 1 && self.ident_symbol(items[0]).is_some() {
                    Some(items.to_vec())
                } else {
                    self.diag(def.span, "macro argument must be an identifier");
                    None
                }
            }
        }
    }

    pub(super) fn capture_macro_arg(
        &mut self,
        def: &MacroDef,
        param: &crate::template::MacroParam,
        cur: &mut Cursor,
    ) -> Option<Vec<ShrubId>> {
        let Some(id) = cur.peek() else {
            let name = self.interner.resolve(param.name).to_string();
            let macro_name = self.interner.resolve(def.name).to_string();
            self.diag(
                def.span,
                format!("macro `{macro_name}` is missing argument `{name}`"),
            );
            return None;
        };
        match param.kind {
            ParamKind::Expr => self.capture_expr_arg(cur),
            ParamKind::Ident => self.capture_ident_arg(id, cur),
            ParamKind::Type => self.capture_type_arg(cur),
            kind => self.capture_delim_arg(kind, id, cur),
        }
    }

    pub(super) fn capture_expr_arg(&mut self, cur: &mut Cursor) -> Option<Vec<ShrubId>> {
        let start = cur.pos;
        let &id = cur.items.get(start)?;
        let end = ExprScanner::new(&self.tree, self.interner, &cur.items).extent(start);
        if end == start {
            self.diag(
                self.shrub_span(id),
                "expected expression in macro invocation",
            );
            return None;
        }
        let captured = cur.items[start..end].to_vec();
        cur.pos = end;
        cur.last = captured.last().copied();
        Some(captured)
    }

    pub(super) fn capture_type_arg(&mut self, cur: &mut Cursor) -> Option<Vec<ShrubId>> {
        let start = cur.pos;
        let mut depth = 0i32;
        let mut end = start;
        while let Some(&id) = cur.items.get(end) {
            match self.atom_kind(id) {
                Some(TokenKind::Lt) => depth += 1,
                Some(TokenKind::Gt) => depth = (depth - 1).max(0),
                Some(TokenKind::Comma) if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        if end == start {
            self.diag(
                self.cursor_span(cur, Span::dummy()),
                "expected type in macro invocation",
            );
            return None;
        }
        let captured = cur.items[start..end].to_vec();
        cur.pos = end;
        cur.last = captured.last().copied();
        Some(captured)
    }

    pub(super) fn capture_ident_arg(
        &mut self,
        id: ShrubId,
        cur: &mut Cursor,
    ) -> Option<Vec<ShrubId>> {
        if matches!(self.atom_kind(id), Some(vela_lexer::TokenKind::Ident(_))) {
            cur.next();
            Some(vec![id])
        } else {
            self.diag(self.shrub_span(id), "macro argument must be an identifier");
            None
        }
    }

    pub(super) fn capture_delim_arg(
        &mut self,
        kind: ParamKind,
        id: ShrubId,
        cur: &mut Cursor,
    ) -> Option<Vec<ShrubId>> {
        let want = match kind {
            ParamKind::Brace => Delimiter::Brace,
            ParamKind::Paren => Delimiter::Paren,
            ParamKind::Bracket => Delimiter::Bracket,
            _ => return None,
        };
        let Some((delim, _, _)) = self.delimited_parts(id) else {
            self.diag(
                self.shrub_span(id),
                "macro argument must be a delimited group",
            );
            return None;
        };
        if delim != want {
            self.diag(
                self.shrub_span(id),
                "macro argument has the wrong delimiter",
            );
            return None;
        }
        cur.next();
        Some(vec![id])
    }
}
