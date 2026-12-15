# Changelog

All notable changes to Vela are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project intends to follow [Semantic Versioning](https://semver.org/) once a stable release exists.

## [Unreleased]

### Added

- Initial Rust workspace: lexer, Shrubbery parser, hygienic macro enforester, AST, type checker, MIR, C bootstrap codegen, inspector, LSP, and `velac`.
- Module/path resolution, inline and file modules, visibility, `use` imports, traits, and impls.
- Row-polymorphic records/variants, nominal tagged unions with flow-sensitive refinement, references/views, `String`/`str`, and `@linear` data attributes.
- Monomorphized CFG MIR with typed places/projections, initialization/move/drop analysis, loans/origins, Polonius-style borrow checks, and `!Move` enforcement.
- `velac check`, `tokens`, `shrub`, `ast`, `mir`, `build`, `run`, and `playground` commands.
- Nord-themed local playground with syntax highlighting, AST/Shrubbery trees, diagnostics, and MIR JSON.
- `vela-lsp` diagnostics, semantic tokens, hover, definitions, symbols, and completions.
- Typed hover, inferred-type inlay hints, signature help, field/method completion, references, rename, cross-file definitions for file modules, document formatting, and quick-fix code actions in `vela-lsp`.

### Fixed

- LSP no longer scans the entire parent directory tree on every request; it only
  loads explicitly referenced module files, preventing formatting/request hangs
  in large directories.
- Diagnostics are revision-guarded and cleared on `didClose` to prevent stale
  editor diagnostics.

### Changed

- The first native backend is a C11 bootstrap backend; a QBE backend remains planned behind the `Backend` trait.
