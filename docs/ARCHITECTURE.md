# Vela Compiler (`velac`) & LSP Architecture

`velac` is a Rust workspace organized around a pass-based, **LSP-ready** compilation pipeline using functional patterns (`vela-base` arenas, recursion schemes, Trees That Grow, typestate phases, and pull-based streams).

---

## 1. Compilation & Analysis Pipeline

```text
Source (.vl)
  │
  ▼
[1. vela-lexer]       Pull-based token stream (Iterator<Item = Token>) with FileId + Span
  │
  ▼
[2. vela-shrubbery]   Error-recovering braced group tree (ShrubF<ShrubId>)
  │
  ▼
[3. vela-macro]       Tier 1 hygienic macro expansion (ScopeSet, binding spaces, macro trace spans)
  │
  ▼
[4. vela-ast]         Trees That Grow AST (ExprF<P: Phase, ExprId>)
  │
  ▼
[5. vela-types]       Program/Module tree + path resolution, bidirectional type checking,
  │                   row unification, tagged-union flow refinement, ref modes, trait impls
  │                   └─► Produces CheckedProgram + type diagnostics for LSP/CLI
  ▼
[6. vela-mir]         Monomorphization -> CFG MIR -> init/move/drop, loans/origins,
  │                   Polonius-style alias checking, !Move and @linear checks
  ▼
[7. vela-codegen]     Backend trait -> C11 bootstrap backend -> system cc
  │                   (QBE IR backend planned behind the same boundary)
```

---

## 2. Core Functional & Type-Safety Patterns (`vela-base`)

- **Newtyped Containers & Strongly-Typed Indices**: `IndexVec<I: Idx, T>` and `Arena<I: Idx, T>` keyed by `u32` newtypes (`ExprId`, `TypeId`, `RowId`, `DefId`, `LoanId`, `OriginId`, `LocalId`, `BlockId`). Prevents index mix-ups at compile time.
- **Typed Interners**: `Interner<Symbol>` (identifiers) and `Interner<Label>` (canonical row labels).
- **Arena-Backed Recursion Schemes**: One-layer functors (`ShrubF<A>`, `ExprF<P, A>`, `TypeF<A>`, `RowF<A>`) stored in arenas, with `Functor`, `cata`, `ana`, and `hylo` algebras for substitution, free-variable/reachability collection, pretty-printing, and lowering.
- **Trees That Grow (`trait Phase`) + Typestate**: Shared `ExprF<P: Phase, A>` across untyped/expanded/typed phases, wrapped in phantom typestates (`SourceUnit<Shrubbery>` → `SourceUnit<Expanded>` → `SourceUnit<Typed>` → `MirModule<PoloniusChecked>`).
- **Streaming & Error Recovery**: Pull-based lexer iterator and a `DiagSink` accumulator. Every pass emits `Error` sentinel nodes rather than panicking or aborting on the first error, keeping IDE feedback responsive on incomplete code.

---

## 3. LSP-First Design (`vela-lsp` & Editor Support)

`vela-lsp` runs the non-incremental pass pipeline up through `vela-types` and `vela-mir` on open `.vl` buffers to produce an immutable analysis snapshot:
- **Diagnostics**: Multi-span errors mapped back through macro expansion traces.
- **Span Index**: Binary-searchable `Span → (ExprId | DefId | TypeId)` map for **hover types**, **go-to-definition**, and **semantic tokens**.
- **Scope/Row Completion**: Symbol table + row-field lookup for `r.` completions.
- **Editor Tooling (`editors/vscode-vela`)**: TextMate grammar + lightweight VS Code LSP client (plus Neovim config) for live testing while building the language.

---

## 4. Workspace Crates

| Crate | Responsibility |
| --- | --- |
| `vela-base` | `Idx`, `IndexVec`, `Arena`, `Interner`, `Span`, `DiagSink`, `Functor` / recursion schemes |
| `vela-lexer` | Streaming lexer (`Iterator<Item = Token>`) |
| `vela-shrubbery` | Uniform braced group tree (`ShrubF`) and parser |
| `vela-macro` | Tier 1 hygienic macro expander, `ScopeSet`, binding spaces, Pratt enforester |
| `vela-ast` | `Phase`-parameterized AST (`ExprF`, `PatF`, `TypeExprF`) |
| `vela-types` | Program/Module tree, path resolution, bidirectional type checker, row/tagged-union unification and refinement, reference modes, trait impl checks (Tier 2 staging planned) |
| `vela-mir` | Monomorphization, CFG MIR with typed places/projections, init/move/drop and `@linear` analysis, loans/origins and Polonius-style borrow checking, text/JSON/DOT dumps |
| `vela-codegen` | Backend trait + C11 bootstrap emitter (QBE backend planned) |
| `vela-inspect` | Front-end analysis pipeline (tokens/Shrubbery/AST + typed diagnostics + MIR) with text, JSON, and DOT renderers |
| `vela-lsp` | Language Server Protocol binary (`tower-lsp`) |
| `velac` | Compiler driver CLI, dump subcommands, and local AST playground |
