//! Tier 1 macro definitions: parameter patterns and syntax-tree templates.
//!
//! Templates are compiled from the Shrubbery tree and instantiated as
//! syntax objects (never string/token-substituted text). Substitutions splice
//! captured shrub IDs, while template-introduced atoms receive a fresh macro
//! scope for hygiene.

use vela_base::{Span, Symbol};
use vela_lexer::{Token, TokenKind};
use vela_shrubbery::{Delimiter, Group, ShrubF, ShrubId, ShrubberyTree};

use crate::scope::{BindingSpace, ScopeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacroId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    Expr,
    Ident,
    Type,
    Brace,
    Paren,
    Bracket,
}

#[derive(Debug, Clone)]
pub struct MacroParam {
    pub name: Symbol,
    pub kind: ParamKind,
}

#[derive(Debug, Clone)]
pub struct TemplateGroup {
    pub items: Vec<Template>,
    pub span: Span,
}

/// A macro template node. `Subst` refers to a parameter by interned symbol.
#[derive(Debug, Clone)]
pub enum Template {
    Body(Vec<TemplateGroup>),
    Subst {
        name: Symbol,
        span: Span,
    },
    Atom(Token),
    Delimited {
        delim: Delimiter,
        groups: Vec<TemplateGroup>,
        span: Span,
    },
    Error(Span),
}

#[derive(Debug, Clone)]
pub struct MacroDef {
    pub id: MacroId,
    pub name: Symbol,
    pub space: BindingSpace,
    pub params: Vec<MacroParam>,
    pub template: Template,
    /// Lexical scopes visible where the macro was declared (definition context).
    pub scopes: ScopeSet,
    pub span: Span,
}

pub fn compile_template_body(tree: &ShrubberyTree, groups: &[Group<ShrubId>]) -> Template {
    Template::Body(groups.iter().map(|g| compile_group(tree, g)).collect())
}

fn compile_group(tree: &ShrubberyTree, group: &Group<ShrubId>) -> TemplateGroup {
    TemplateGroup {
        items: compile_items(tree, &group.items),
        span: group.span,
    }
}

fn compile_items(tree: &ShrubberyTree, items: &[ShrubId]) -> Vec<Template> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < items.len() {
        let id = items[i];
        match &tree.arena[id] {
            ShrubF::Atom(tok) if tok.kind == TokenKind::Dollar => {
                if let Some(next_id) = items.get(i + 1)
                    && let ShrubF::Atom(next) = &tree.arena[*next_id]
                    && let TokenKind::Ident(name) = next.kind
                {
                    out.push(Template::Subst {
                        name,
                        span: tok.span.merge(next.span),
                    });
                    i += 2;
                    continue;
                }
                out.push(Template::Atom(*tok));
                i += 1;
            }
            ShrubF::Atom(tok) => {
                out.push(Template::Atom(*tok));
                i += 1;
            }
            ShrubF::Delimited {
                delim,
                groups,
                span,
            } => {
                out.push(Template::Delimited {
                    delim: *delim,
                    groups: groups.iter().map(|g| compile_group(tree, g)).collect(),
                    span: *span,
                });
                i += 1;
            }
            ShrubF::Error(span) => {
                out.push(Template::Error(*span));
                i += 1;
            }
        }
    }
    out
}
