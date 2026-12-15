//! Re-joins Shrubbery groups that were split on commas inside `<...>`
//! generic argument lists in type-bearing positions.

use vela_base::Span;
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Group, ShrubF, ShrubId};

use super::Enforester;

impl<'a> Enforester<'a> {
    /// Normalizes a comma-separated list of type-bearing items so that commas
    /// inside generic argument lists stay inside their parent group.
    pub(super) fn normalize_type_groups(
        &mut self,
        groups: &[Group<ShrubId>],
    ) -> Vec<Group<ShrubId>> {
        if groups.is_empty() {
            return Vec::new();
        }
        let fallback = groups[0].span;
        let mut flat: Vec<ShrubId> = Vec::new();
        for group in groups {
            if group.items.is_empty() {
                continue;
            }
            if !flat.is_empty() {
                let comma = self.synthetic_comma(group.span);
                flat.push(comma);
            }
            flat.extend(group.items.iter().copied());
        }
        self.split_top_commas(&flat)
            .into_iter()
            .map(|items| {
                let span = self.span_of_items(&items, fallback);
                Group { items, span }
            })
            .collect()
    }

    /// Normalizes block-level statement groups, merging only when a type
    /// annotation opens an angle bracket that spans consecutive groups.
    pub(super) fn normalize_block_groups(
        &mut self,
        groups: &[Group<ShrubId>],
    ) -> Vec<Group<ShrubId>> {
        let mut out = Vec::new();
        let mut index = 0usize;
        while index < groups.len() {
            let start = groups[index].span;
            let mut items = groups[index].items.clone();
            let (mut depth, mut type_ctx) = self.angle_state(&items);
            index += 1;
            while depth > 0 && type_ctx && index < groups.len() {
                let comma = self.synthetic_comma(groups[index].span);
                items.push(comma);
                items.extend(groups[index].items.iter().copied());
                let (next_depth, next_ctx) = self.angle_state(&items);
                depth = next_depth;
                type_ctx = next_ctx;
                index += 1;
            }
            let span = self.span_of_items(&items, start);
            out.push(Group { items, span });
        }
        out
    }

    fn split_top_commas(&self, items: &[ShrubId]) -> Vec<Vec<ShrubId>> {
        let mut groups = Vec::new();
        let mut current = Vec::new();
        let mut depth = 0i32;
        for &id in items {
            match self.atom_kind(id) {
                Some(TokenKind::Lt) => {
                    depth += 1;
                    current.push(id);
                }
                Some(TokenKind::Gt) => {
                    depth = (depth - 1).max(0);
                    current.push(id);
                }
                Some(TokenKind::Comma) if depth == 0 => {
                    if !current.is_empty() {
                        groups.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(id),
            }
        }
        if !current.is_empty() {
            groups.push(current);
        }
        groups
    }

    fn angle_state(&self, items: &[ShrubId]) -> (i32, bool) {
        let mut depth = 0i32;
        let mut saw_type_marker = false;
        let mut opened = false;
        for &id in items {
            let Some(kind) = self.atom_kind(id) else {
                continue;
            };
            match kind {
                TokenKind::Lt => {
                    if depth == 0 && !opened {
                        opened = true;
                    }
                    depth += 1;
                }
                TokenKind::Gt => {
                    depth = (depth - 1).max(0);
                }
                TokenKind::Colon
                | TokenKind::ColonColon
                | TokenKind::Arrow
                | TokenKind::ColonEq
                    if depth == 0 =>
                {
                    saw_type_marker = true;
                }
                TokenKind::Ident(sym) if depth == 0 && self.interner.resolve(sym) == "as" => {
                    saw_type_marker = true;
                }
                _ => {}
            }
        }
        (depth, opened && saw_type_marker)
    }

    fn synthetic_comma(&mut self, span: Span) -> ShrubId {
        self.tree.arena.push(ShrubF::Atom(Token {
            kind: TokenKind::Comma,
            span,
        }))
    }
}
