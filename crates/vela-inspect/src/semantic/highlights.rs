//! Token and comment highlighting with AST-derived overrides.

use std::collections::{BTreeMap, HashSet};

use vela_base::{Interner, Span, Symbol};
use vela_lexer::{Token, TokenKind};

use super::comments;
use super::decls::{self, DeclEntry};
use super::{Highlight, HighlightKind, SymbolCategory};
use crate::pipeline::Analysis;

const KEYWORDS: &[&str] = &[
    "fn", "data", "alias", "trait", "impl", "macro", "comptime", "mod", "pub", "use", "mut", "ref",
    "if", "else", "match", "return", "while", "for", "in", "let", "quote", "splice", "where",
    "Self", "true", "false", "break", "continue", "loop", "as",
];

const BUILTIN_TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize", "f32", "f64", "bool",
    "char", "str", "String",
];

pub fn highlights(analysis: &Analysis) -> Vec<Highlight> {
    Highlighter::new(analysis).run()
}

pub(super) fn is_keyword(text: &str) -> bool {
    KEYWORDS.contains(&text)
}

pub(super) fn is_builtin_type(text: &str) -> bool {
    BUILTIN_TYPES.contains(&text)
}

pub(super) struct DeclSets {
    pub functions: HashSet<Symbol>,
    pub types: HashSet<Symbol>,
    pub macros: HashSet<Symbol>,
}

impl DeclSets {
    fn from_entries(entries: &[DeclEntry]) -> Self {
        let mut sets = Self {
            functions: HashSet::new(),
            types: HashSet::new(),
            macros: HashSet::new(),
        };
        for entry in entries {
            match entry.kind {
                SymbolCategory::Function | SymbolCategory::Comptime => {
                    sets.functions.insert(entry.symbol);
                }
                SymbolCategory::Data | SymbolCategory::Alias | SymbolCategory::Trait => {
                    sets.types.insert(entry.symbol);
                }
                SymbolCategory::Macro => {
                    sets.macros.insert(entry.symbol);
                }
                SymbolCategory::Field | SymbolCategory::Method | SymbolCategory::Variant => {}
            }
            for member in &entry.members {
                if member.kind == SymbolCategory::Method {
                    sets.functions.insert(member.symbol);
                }
            }
        }
        sets
    }
}

pub(super) struct Highlighter<'a> {
    pub(super) analysis: &'a Analysis,
    pub(super) decls: DeclSets,
    pub(super) tokens: BTreeMap<u32, Token>,
    pub(super) spans: BTreeMap<u32, (u32, HighlightKind)>,
}

impl<'a> Highlighter<'a> {
    fn new(analysis: &'a Analysis) -> Self {
        let entries = decls::collect(analysis);
        let decls = DeclSets::from_entries(&entries);
        let tokens = analysis
            .tokens
            .iter()
            .map(|token| (token.span.start, *token))
            .collect();
        Self {
            analysis,
            decls,
            tokens,
            spans: BTreeMap::new(),
        }
    }

    fn run(mut self) -> Vec<Highlight> {
        self.classify_tokens();
        self.classify_comments();
        self.walk_units();
        self.spans
            .into_iter()
            .map(|(start, (end, kind))| Highlight { start, end, kind })
            .collect()
    }

    fn classify_tokens(&mut self) {
        let mut found = Vec::new();
        for token in &self.analysis.tokens {
            if let Some(kind) = classify_token(token, &self.analysis.interner, &self.decls) {
                found.push((token.span.start, token.span.end, kind));
            }
        }
        for (start, end, kind) in found {
            self.mark(start, end, kind);
        }
    }

    fn classify_comments(&mut self) {
        for (start, end) in comments::scan(&self.analysis.source) {
            self.mark(start, end, HighlightKind::Comment);
        }
    }

    pub(super) fn mark(&mut self, start: u32, end: u32, kind: HighlightKind) {
        if end > start {
            self.spans.insert(start, (end, kind));
        }
    }

    pub(super) fn mark_span(
        &mut self,
        span: Span,
        symbol: Symbol,
        kind: HighlightKind,
        last: bool,
    ) {
        if span.expansion.is_some() {
            return;
        }
        if let Some(token) = self.find_token(span, symbol, last) {
            self.mark(token.span.start, token.span.end, kind);
        }
    }

    pub(super) fn find_token(&self, span: Span, symbol: Symbol, last: bool) -> Option<Token> {
        let matches = |token: &Token| {
            token.span.end <= span.end
                && matches!(token.kind, TokenKind::Ident(found) if found == symbol)
        };
        if last {
            self.tokens
                .range(span.start..=span.end)
                .rev()
                .map(|(_, token)| *token)
                .find(|token| matches(token))
        } else {
            self.tokens
                .range(span.start..=span.end)
                .map(|(_, token)| *token)
                .find(|token| matches(token))
        }
    }
}

fn classify_token(
    token: &Token,
    interner: &Interner<Symbol>,
    decls: &DeclSets,
) -> Option<HighlightKind> {
    match token.kind {
        TokenKind::Ident(sym) => {
            let text = interner.resolve(sym);
            if is_keyword(text) {
                return Some(HighlightKind::Keyword);
            }
            if is_builtin_type(text) || decls.types.contains(&sym) {
                return Some(HighlightKind::Type);
            }
            if decls.functions.contains(&sym) {
                return Some(HighlightKind::Function);
            }
            if decls.macros.contains(&sym) {
                return Some(HighlightKind::Macro);
            }
            if text.chars().next().is_some_and(char::is_uppercase) {
                return Some(HighlightKind::Type);
            }
            Some(HighlightKind::Variable)
        }
        TokenKind::Int(_) | TokenKind::Float(_) => Some(HighlightKind::Number),
        TokenKind::String(_) | TokenKind::Char(_) => Some(HighlightKind::String),
        kind if is_operator_kind(kind) => Some(HighlightKind::Operator),
        _ => None,
    }
}

fn is_operator_kind(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::ColonColon
            | TokenKind::ColonEq
            | TokenKind::Arrow
            | TokenKind::FatArrow
            | TokenKind::Eq
            | TokenKind::EqEq
            | TokenKind::Bang
            | TokenKind::BangEq
            | TokenKind::Lt
            | TokenKind::LtEq
            | TokenKind::Gt
            | TokenKind::GtEq
            | TokenKind::Plus
            | TokenKind::PlusEq
            | TokenKind::Minus
            | TokenKind::MinusEq
            | TokenKind::Star
            | TokenKind::StarEq
            | TokenKind::Slash
            | TokenKind::SlashEq
            | TokenKind::Percent
            | TokenKind::PercentEq
            | TokenKind::Pipe
            | TokenKind::PipeGt
            | TokenKind::AndAnd
            | TokenKind::Amp
            | TokenKind::OrOr
            | TokenKind::Dot
            | TokenKind::DotDot
            | TokenKind::DotLBrace
            | TokenKind::At
            | TokenKind::Dollar
    )
}
