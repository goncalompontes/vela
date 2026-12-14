use vela_ast::{
    AliasDecl, DataDecl, DataKind, ExprId, FnDecl, ImplDecl, Item, ModDecl, Param, Stmt, TraitDecl,
    UseDecl,
};
use vela_base::Symbol;

use crate::render;

use super::AstPrinter;

impl<'a> AstPrinter<'a> {
    pub(super) fn item(&mut self, index: Option<usize>, item: &Item, depth: usize) {
        let prefix = index.map_or_else(|| "nested item".to_owned(), |idx| format!("item {idx}:"));
        match item {
            Item::Fn(decl) => self.fn_decl(&prefix, decl, depth),
            Item::Data(decl) => self.data_decl(&prefix, decl, depth),
            Item::Alias(decl) => self.alias_decl(&prefix, decl, depth),
            Item::Trait(decl) => self.trait_decl(&prefix, decl, depth),
            Item::Impl(decl) => self.impl_decl(&prefix, decl, depth),
            Item::Mod(decl) => self.mod_decl(&prefix, decl, depth),
            Item::Use(decl) => self.use_decl(&prefix, decl, depth),
            Item::Macro(decl) => {
                let line = format!(
                    "{prefix} Macro {} (space {}, {} params) {}",
                    self.sym(decl.name),
                    self.sym(decl.space),
                    decl.param_count,
                    self.span_str(decl.span)
                );
                self.line(depth, &line);
            }
            Item::Comptime(decl) => {
                let line = format!(
                    "{prefix} Comptime {} {}",
                    self.sym(decl.name),
                    self.span_str(decl.span)
                );
                self.line(depth, &line);
                if let Some(body) = decl.body {
                    self.expr(body, depth + 1);
                }
            }
            Item::Stmt(stmt) => {
                let line = format!("{prefix} Statement");
                self.line(depth, &line);
                self.stmt(stmt, depth + 1);
            }
            Item::Error { name, span } => {
                let name = name.map_or_else(
                    || "<error>".to_owned(),
                    |symbol| self.sym(symbol).to_owned(),
                );
                let line = format!("{prefix} Error {name} {}", self.span_str(*span));
                self.line(depth, &line);
            }
        }
    }

    fn fn_decl(&mut self, prefix: &str, decl: &FnDecl, depth: usize) {
        let header = format!(
            "{prefix} Fn {} {}",
            self.sym(decl.name),
            self.span_str(decl.span)
        );
        self.line(depth, &header);
        if !decl.type_params.is_empty() {
            let params = self.symbol_list(&decl.type_params);
            self.line_fmt(depth + 1, format_args!("type_params: {params}"));
        }
        let params = self.params(&decl.params);
        self.line_fmt(depth + 1, format_args!("params: {params}"));
        if let Some(ret) = decl.ret {
            let ret = render::ty(self.analysis, ret, 0);
            self.line_fmt(depth + 1, format_args!("ret: {ret}"));
        }
        if let Some(body) = decl.body {
            self.line(depth + 1, "body:");
            self.expr(body, depth + 2);
        }
    }

    fn data_decl(&mut self, prefix: &str, decl: &DataDecl, depth: usize) {
        let header = format!(
            "{prefix} Data {} {}",
            self.sym(decl.name),
            self.span_str(decl.span)
        );
        self.line(depth, &header);
        if !decl.type_params.is_empty() {
            let params = self.symbol_list(&decl.type_params);
            self.line_fmt(depth + 1, format_args!("type_params: {params}"));
        }
        match &decl.kind {
            DataKind::Record(fields) => {
                for field in fields {
                    let name = self.sym(field.name).to_owned();
                    let ty = render::ty(self.analysis, field.ty, 0);
                    let span = self.span_str(field.span);
                    self.line_fmt(depth + 1, format_args!("field {name}: {ty} {span}"));
                }
            }
            DataKind::Tuple(types) => {
                let parts = types
                    .iter()
                    .map(|&ty| render::ty(self.analysis, ty, 0))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.line_fmt(depth + 1, format_args!("tuple ({parts})"));
            }
            DataKind::Variant(variants) => {
                for variant in variants {
                    let name = self.sym(variant.name).to_owned();
                    let payload = variant
                        .payload
                        .iter()
                        .map(|&ty| render::ty(self.analysis, ty, 0))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let span = self.span_str(variant.span);
                    self.line_fmt(depth + 1, format_args!("variant {name}({payload}) {span}"));
                }
            }
        }
    }

    fn alias_decl(&mut self, prefix: &str, decl: &AliasDecl, depth: usize) {
        let header = format!(
            "{prefix} Alias {} {}",
            self.sym(decl.name),
            self.span_str(decl.span)
        );
        self.line(depth, &header);
        if !decl.type_params.is_empty() {
            let params = self.symbol_list(&decl.type_params);
            self.line_fmt(depth + 1, format_args!("type_params: {params}"));
        }
        let ty = render::ty(self.analysis, decl.ty, 0);
        self.line_fmt(depth + 1, format_args!("type: {ty}"));
    }

    fn trait_decl(&mut self, prefix: &str, decl: &TraitDecl, depth: usize) {
        let header = format!(
            "{prefix} Trait {} {}",
            self.sym(decl.name),
            self.span_str(decl.span)
        );
        self.line(depth, &header);
        if !decl.type_params.is_empty() {
            let params = self.symbol_list(&decl.type_params);
            self.line_fmt(depth + 1, format_args!("type_params: {params}"));
        }
        for member in &decl.members {
            let name = self.sym(member.name).to_owned();
            let ty = render::ty(self.analysis, member.ty, 0);
            let span = self.span_str(member.span);
            self.line_fmt(depth + 1, format_args!("member {name}: {ty} {span}"));
        }
    }

    fn impl_decl(&mut self, prefix: &str, decl: &ImplDecl, depth: usize) {
        let trait_part = decl.trait_path.as_ref().map_or_else(String::new, |path| {
            format!("{} for ", render::path(self.analysis, path))
        });
        let self_ty = render::ty(self.analysis, decl.self_ty, 0);
        let header = format!(
            "{prefix} Impl {trait_part}{self_ty} {}",
            self.span_str(decl.span)
        );
        self.line(depth, &header);
        for member in &decl.members {
            self.fn_decl("method:", member, depth + 1);
        }
    }

    fn mod_decl(&mut self, prefix: &str, decl: &ModDecl, depth: usize) {
        let file = decl
            .file
            .map_or_else(String::new, |file| format!(" file {:?}", self.sym(file)));
        let line = format!(
            "{prefix} Mod {}{file} {}",
            self.sym(decl.name),
            self.span_str(decl.span)
        );
        self.line(depth, &line);
        for nested in &decl.items {
            self.item(None, nested, depth + 1);
        }
    }

    fn use_decl(&mut self, prefix: &str, decl: &UseDecl, depth: usize) {
        let base = render::path(self.analysis, &decl.prefix);
        let items = decl
            .items
            .iter()
            .map(|item| {
                let name = self.sym(item.name);
                match item.alias {
                    Some(alias) => format!("{name} as {}", self.sym(alias)),
                    None => name.to_owned(),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let target = if base.is_empty() {
            items
        } else if items.is_empty() {
            base
        } else {
            format!("{base}.{{ {items} }}")
        };
        let line = format!("{prefix} Use {target} {}", self.span_str(decl.span));
        self.line(depth, &line);
    }

    fn symbol_list(&self, symbols: &[Symbol]) -> String {
        symbols
            .iter()
            .map(|&symbol| self.sym(symbol))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(super) fn params(&self, params: &[Param]) -> String {
        params
            .iter()
            .map(|param| {
                let name = self.sym(param.name);
                match param.ty {
                    Some(ty) => format!("{name}: {}", render::ty(self.analysis, ty, 0)),
                    None => name.to_owned(),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(super) fn stmt(&mut self, stmt: &Stmt<ExprId>, depth: usize) {
        match stmt {
            Stmt::Bind {
                pat,
                ty,
                value,
                span,
            } => {
                let pat = render::pat(self.analysis, *pat, 0);
                let span = self.span_str(*span);
                self.line_fmt(depth, format_args!("Bind {pat} {span}"));
                if let Some(ty) = ty {
                    let ty = render::ty(self.analysis, *ty, 0);
                    self.line_fmt(depth + 1, format_args!("type: {ty}"));
                }
                self.line(depth + 1, "value:");
                self.expr(*value, depth + 2);
            }
            Stmt::Expr { expr, span } => {
                let span = self.span_str(*span);
                self.line_fmt(depth, format_args!("Expr {span}"));
                self.expr(*expr, depth + 1);
            }
            Stmt::Item { item, span } => {
                let span = self.span_str(*span);
                self.line_fmt(depth, format_args!("ItemStmt {span}"));
                self.item(None, item, depth + 1);
            }
        }
    }
}
