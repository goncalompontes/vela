# Vela Code Style

These rules are enforced by `./scripts/check-style.sh` and CI.

## Hard limits

- **Files**: at most **400 lines** (Rust source files under `crates/` and
  `editors/zed-vela/src/`). Split into focused modules instead of growing a file.
- **Functions/methods**: at most **80 lines** (`clippy::too_many_lines`, configured
  in `clippy.toml`). Extract cohesive helpers.
- **Parameters**: at most **6** (`clippy::too_many_arguments`). Group related
  arguments into a small context struct.
- **Formatting**: `cargo fmt` (see `rustfmt.toml`); `cargo fmt --all -- --check`
  must pass.

## Design preferences

- **Functional, expression-oriented style**: prefer iterators
  (`map`, `filter`, `filter_map`, `fold`, `collect`), `Option`/`Result`
  combinators (`map_or`, `and_then`, `then_some`, `?`), and `match` expressions
  over mutable accumulator loops when they are clearer.
- **Methods over free functions** when behavior belongs to a type. Put data
  operations on the relevant struct/enum (or an extension trait for foreign
  token enums) instead of passing that value as the first free-function argument.
- **Small, named passes**: each module owns one concern (for example
  `enforest/expr.rs`, `enforest/pat.rs`, `enforest/scopes.rs`). Share helpers
  through focused `impl` blocks.
- **Error recovery**: passes accumulate `Diag` values through `DiagSink` and
  produce `Error` sentinel nodes; avoid panics and early aborts on user input.
- **Tests next to their module**: put test modules in `src/tests/` with shared
  helpers in `tests/mod.rs`.

## Lints

Configured in the root `Cargo.toml` under `[workspace.lints]` and inherited by
every crate via `[lints] workspace = true`:

- `unsafe_code = "forbid"`
- `clippy::all` (deny)
- `clippy::too_many_lines` (80-line limit)
- `clippy::too_many_arguments` (6-argument limit)
- `clippy::manual_let_else`
- `clippy::semicolon_if_nothing_returned`
- `clippy::use_self`
- `clippy::uninlined_format_args`
- `clippy::match_same_arms`
- `clippy::single_match_else`
- `clippy::map_unwrap_or`
- `clippy::redundant_closure_for_method_calls`

## Running checks

```bash
./scripts/check-style.sh
```

This runs rustfmt check, the 400-line file check, `cargo clippy --workspace
--all-targets -- -D warnings`, and the test suite.
