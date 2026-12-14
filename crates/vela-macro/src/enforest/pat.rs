//! Pattern enforestation (binding space `pat`).

use vela_ast::{Literal, PatId, PatKind, Path, RecordPatField};
use vela_base::{Span, Symbol};
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId};

use super::Enforester;
use super::PendingBinding;
use super::syntax::{Cursor, ParsedPat};
use crate::scope::BindingSpace;

enum RecordPatEntry {
    Rest(PendingBinding),
    Field(RecordPatField<PatId>, Vec<PendingBinding>),
}

impl<'a> Enforester<'a> {
    pub(super) fn parse_pattern(&mut self, cur: &mut Cursor) -> ParsedPat {
        let Some(shrub_id) = cur.next() else {
            let span = self.cursor_span(cur, Span::dummy());
            self.diag(span, "expected pattern");
            return self.error_pattern(span);
        };
        match self.shrub(shrub_id) {
            ShrubF::Error(span) => self.error_pattern(span),
            ShrubF::Delimited {
                delim: Delimiter::Paren,
                groups,
                span,
            } => self.parse_paren_pattern(&groups, span),
            ShrubF::Delimited {
                delim: Delimiter::Brace,
                groups,
                span,
            } => self.parse_record_pattern(&groups, span),
            ShrubF::Delimited {
                delim: other, span, ..
            } => {
                self.diag(span, format!("unsupported delimiter in pattern: {other:?}"));
                self.error_pattern(span)
            }
            ShrubF::Atom(tok) => self.parse_atom_pattern(tok, shrub_id, cur),
        }
    }

    fn error_pattern(&mut self, span: Span) -> ParsedPat {
        ParsedPat {
            id: self.error_pat(span),
            binders: Vec::new(),
        }
    }

    fn literal_pattern(&mut self, value: Literal, span: Span) -> ParsedPat {
        ParsedPat {
            id: self.pat(PatKind::Literal { value, span }),
            binders: Vec::new(),
        }
    }

    fn parse_paren_pattern(&mut self, groups: &[Group<ShrubId>], span: Span) -> ParsedPat {
        if groups.is_empty() {
            return ParsedPat {
                id: self.pat(PatKind::Tuple {
                    elems: Vec::new(),
                    span,
                }),
                binders: Vec::new(),
            };
        }
        if groups.len() == 1 {
            let mut inner = Cursor::new(&groups[0].items);
            return self.parse_pattern(&mut inner);
        }
        let mut elems = Vec::new();
        let mut binders = Vec::new();
        for group in groups {
            let mut gcur = Cursor::new(&group.items);
            let parsed = self.parse_pattern(&mut gcur);
            elems.push(parsed.id);
            binders.extend(parsed.binders);
        }
        ParsedPat {
            id: self.pat(PatKind::Tuple { elems, span }),
            binders,
        }
    }

    fn parse_record_pattern(&mut self, groups: &[Group<ShrubId>], span: Span) -> ParsedPat {
        let mut fields = Vec::new();
        let mut binders = Vec::new();
        let mut rest = None;
        for group in groups {
            match self.parse_record_pat_entry(group) {
                Some(RecordPatEntry::Rest(binder)) => {
                    rest = Some(binder.name);
                    binders.push(binder);
                }
                Some(RecordPatEntry::Field(field, mut field_binders)) => {
                    fields.push(field);
                    binders.append(&mut field_binders);
                }
                None => {}
            }
        }
        ParsedPat {
            id: self.pat(PatKind::Record { fields, rest, span }),
            binders,
        }
    }

    fn parse_record_pat_entry(&mut self, group: &Group<ShrubId>) -> Option<RecordPatEntry> {
        let mut cur = Cursor::new(&group.items);
        self.skip_commas(&mut cur);
        let first_id = cur.peek()?;
        if matches!(self.atom_kind(first_id), Some(TokenKind::DotDot)) {
            cur.next();
            let rest_id = cur.next()?;
            let name = self.ident_symbol(rest_id)?;
            return Some(RecordPatEntry::Rest(self.pending_binding(
                name,
                rest_id,
                self.shrub_span(rest_id),
            )));
        }
        let field_id = cur.next()?;
        let field_name = self.ident_symbol(field_id).or_else(|| {
            self.diag(self.shrub_span(field_id), "expected pattern field name");
            None
        })?;
        let field_span = self.shrub_span(field_id);
        if matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::Colon)
        ) {
            cur.next();
            let parsed = self.parse_pattern(&mut cur);
            let span = self.merge_span(field_span, self.unit.pats[parsed.id].span());
            let field = RecordPatField {
                name: field_name,
                pat: parsed.id,
                span,
            };
            return Some(RecordPatEntry::Field(field, parsed.binders));
        }
        let pat_id = self.pat(PatKind::Binding {
            name: field_name,
            mutable: false,
            span: field_span,
        });
        let binder = self.pending_binding(field_name, field_id, field_span);
        let field = RecordPatField {
            name: field_name,
            pat: pat_id,
            span: field_span,
        };
        Some(RecordPatEntry::Field(field, vec![binder]))
    }

    fn parse_atom_pattern(&mut self, tok: Token, shrub_id: ShrubId, cur: &mut Cursor) -> ParsedPat {
        match tok.kind {
            TokenKind::DotDot => self.parse_rest_pattern(tok, cur),
            TokenKind::Int(value) => self.literal_pattern(Literal::Int(value), tok.span),
            TokenKind::Float(sym) => self.literal_pattern(Literal::Float(sym), tok.span),
            TokenKind::String(sym) => self.literal_pattern(Literal::String(sym), tok.span),
            TokenKind::Char(ch) => self.literal_pattern(Literal::Char(ch), tok.span),
            TokenKind::Minus => self.parse_negative_literal(tok, cur),
            TokenKind::Ident(sym) => self.parse_ident_pattern(tok, sym, shrub_id, cur),
            _ => {
                self.diag(tok.span, "unexpected token in pattern");
                self.error_pattern(tok.span)
            }
        }
    }

    fn parse_rest_pattern(&mut self, tok: Token, cur: &mut Cursor) -> ParsedPat {
        let Some(name_id) = cur.next() else {
            self.diag(tok.span, "expected binding name after `..`");
            return self.error_pattern(tok.span);
        };
        let Some(name) = self.ident_symbol(name_id) else {
            self.diag(self.shrub_span(name_id), "expected binding name after `..`");
            return self.error_pattern(tok.span);
        };
        let name_span = self.shrub_span(name_id);
        let span = self.merge_span(tok.span, name_span);
        ParsedPat {
            id: self.pat(PatKind::Rest { name, span }),
            binders: vec![self.pending_binding(name, name_id, name_span)],
        }
    }

    fn parse_negative_literal(&mut self, tok: Token, cur: &mut Cursor) -> ParsedPat {
        if let Some(next_id) = cur.peek()
            && let Some(TokenKind::Int(value)) = self.atom_kind(next_id)
        {
            cur.next();
            let span = self.merge_span(tok.span, self.shrub_span(next_id));
            return self.literal_pattern(Literal::Int(-value), span);
        }
        self.diag(tok.span, "expected integer after `-` in pattern");
        self.error_pattern(tok.span)
    }

    fn parse_ident_pattern(
        &mut self,
        tok: Token,
        sym: Symbol,
        shrub_id: ShrubId,
        cur: &mut Cursor,
    ) -> ParsedPat {
        let text = self.interner.resolve(sym).to_string();
        match text.as_str() {
            "_" => ParsedPat {
                id: self.pat(PatKind::Wildcard { span: tok.span }),
                binders: Vec::new(),
            },
            "true" | "false" => self.literal_pattern(Literal::Bool(text == "true"), tok.span),
            "mut" => self.parse_mut_pattern(tok, cur),
            _ => self.parse_named_pattern(tok, sym, shrub_id, cur),
        }
    }

    fn parse_mut_pattern(&mut self, tok: Token, cur: &mut Cursor) -> ParsedPat {
        if let Some(next_id) = cur.peek()
            && let Some(name) = self.ident_symbol(next_id)
        {
            cur.next();
            let next_span = self.shrub_span(next_id);
            return ParsedPat {
                id: self.pat(PatKind::Binding {
                    name,
                    mutable: true,
                    span: self.merge_span(tok.span, next_span),
                }),
                binders: vec![self.pending_binding(name, next_id, next_span)],
            };
        }
        self.diag(tok.span, "expected binding name after `mut`");
        self.error_pattern(tok.span)
    }

    fn parse_named_pattern(
        &mut self,
        tok: Token,
        sym: Symbol,
        shrub_id: ShrubId,
        cur: &mut Cursor,
    ) -> ParsedPat {
        let has_path = matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::ColonColon)
        );
        if !has_path && let Some(macro_id) = self.resolve_macro(BindingSpace::Pat, shrub_id, sym) {
            return self.expand_macro_pat(macro_id, tok.span, cur);
        }
        let mut segments = vec![sym];
        while matches!(
            cur.peek().and_then(|id| self.atom_kind(id)),
            Some(TokenKind::ColonColon)
        ) {
            cur.next();
            let Some(next_id) = cur.next() else {
                self.diag(tok.span, "expected path segment after `::`");
                break;
            };
            let Some(next) = self.ident_symbol(next_id) else {
                self.diag(self.shrub_span(next_id), "expected variant name after `::`");
                break;
            };
            segments.push(next);
        }
        let path_span = self.cursor_span(cur, tok.span);
        let path = Path::new(segments, path_span);
        if let Some(next_id) = cur.peek()
            && let Some((Delimiter::Paren, groups, paren_span)) = self.delimited_parts(next_id)
        {
            cur.next();
            let (payload, binders) = self.parse_variant_payload_patterns(&groups);
            return ParsedPat {
                id: self.pat(PatKind::Variant {
                    path,
                    payload,
                    span: self.merge_span(path_span, paren_span),
                }),
                binders,
            };
        }
        if !path.is_single() || self.variant_name_is_upper(sym) {
            return ParsedPat {
                id: self.pat(PatKind::Variant {
                    path,
                    payload: Vec::new(),
                    span: path_span,
                }),
                binders: Vec::new(),
            };
        }
        ParsedPat {
            id: self.pat(PatKind::Binding {
                name: sym,
                mutable: false,
                span: tok.span,
            }),
            binders: vec![self.pending_binding(sym, shrub_id, tok.span)],
        }
    }

    fn parse_variant_payload_patterns(
        &mut self,
        groups: &[Group<ShrubId>],
    ) -> (Vec<PatId>, Vec<PendingBinding>) {
        let mut payload = Vec::new();
        let mut binders = Vec::new();
        for group in groups {
            let mut gcur = Cursor::new(&group.items);
            if gcur.at_end() {
                continue;
            }
            let parsed = self.parse_pattern(&mut gcur);
            payload.push(parsed.id);
            binders.extend(parsed.binders);
        }
        (payload, binders)
    }
}
