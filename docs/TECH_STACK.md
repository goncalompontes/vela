# Vela Compiler (`velac`) Tech Stack

This document outlines the Rust crates and architectural choices used to build `velac` cleanly for **Core v0.1**, prioritizing fast iteration, zero C++ build headaches, and clear separation of compiler phases.

---

## 1. Core Pipeline & Data Structures

| Concern | Choice | Why |
| --- | --- | --- |
| **Compilation Model** | Pass-based pipeline (v0.1) + `rayon` | Data-parallel across files/functions (`Send + Sync` arenas & tokens); simpler than `salsa` for v0.1. |
| **Arenas & IDs** | `la-arena` or `u32` newtype `Vec` arenas | Cache-friendly, zero-lifetime-pain AST/Type/MIR nodes (`ExprId`, `TypeId`, `LocalId`). |
| **String Interning** | `lasso::ThreadedRodeo` | Lock-free/sharded concurrent `Symbol` & `Label` interning across threads (`Spur` keys). |
| **Ordered Maps** | `std::collections::BTreeMap` / `indexmap` | Deterministic canonical field ordering for row types and reproducible codegen. |

---

## 2. Frontend: Lexing, Shrubbery, & Tier 1 Macros

| Crate | Choice | Why |
| --- | --- | --- |
| `vela-lexer` | `logos` | DFA-generated pull-based lexer (`spanned()`), fast zero-copy scanning + nested comment callback. |
| `vela-shrubbery` | `chumsky` | Functional parser combinators with declarative `nested_delimiters` error recovery. |
| `vela-macro` | Pratt enforester + `ScopeSet` hygiene | `smallvec` / sorted `Vec<ScopeId>` for Sets-of-Scopes hygiene and binding-space lookup. |

---

## 3. Middle-End: Types, Rows, Staging, & Polonius MIR

| Crate | Choice | Why |
| --- | --- | --- |
| `vela-types` | `ena` (or custom union-find) + constraint solver | Clean unification for `Type`, `Row` (`BTreeMap<Label, TypeId>` + `Lacks` sets), and `Trait` bounds. |
| **Tier 2 `comptime`** | Bytecode / AST evaluator in `vela-types` | Evaluates `comptime` functions, `quote`/`splice`, `Lift` serialization, and `fields_of<R>()` reflection. |
| `vela-mir` | Fixed-point Polonius solver (or `polonius-engine`) | Tracks `Loan`, `Origin`, `Subset`, and initialization/move state across MIR basic blocks. |

---

## 4. Backend: AOT Native Code Generation

| Phase | Choice | Why |
| --- | --- | --- |
| **v0.1 Bootstrap Backend** | **C11** emitted from MIR + system `cc` | Keeps the pipeline end-to-end runnable without a QBE install while the backend boundary stabilizes. |
| **Primary Backend (planned)** | **QBE IR** (`qbe` + system `cc`) | Zero Rust backend dependencies, tiny SSA IR, targets x86-64 and AArch64. The `qbe` crate only builds IL text, so the native `qbe` executable remains required. |
| **v0.2+ Custom / Release Backend** | **Custom Native Backend** (or LLVM) | Replace QBE with a custom native x86-64/AArch64 emitter (or LLVM) once the frontend, row unifier, and Polonius MIR are mature. |

---

## 5. CLI, LSP, Diagnostics, & Testing

| Concern | Choice | Why |
| --- | --- | --- |
| **CLI** | `clap` (derive) | Subcommands: `velac build`, `velac run`, `velac check`, `velac dump-{shrub,ast,mir}`. |
| **LSP Server** | `tower-lsp` + `tokio` | Standard async Rust LSP framework for `vela-lsp` (diagnostics, hover, go-to-def, completions). |
| **Diagnostics** | `ariadne` (CLI) + `DiagSink` (LSP) | Rich multi-span CLI errors and structured LSP diagnostics with macro expansion traces. |
| **Testing** | `cargo test` + `insta` | Snapshot testing for lexer tokens, Shrubbery trees, inferred row types, MIR dumps, and end-to-end compiled binaries. |
