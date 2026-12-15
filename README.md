# Vela

**Vela** (`.vl`) is an AOT-compiled systems programming language bootstrapped in Rust. It blends imperative control and zero-cost abstractions with functional expressiveness.

## Core Pillars

- **Value Semantics & Ownership**: Destructive moves by default, explicit `Copy` and `Clone` traits, affine/linear ownership, and first-class borrows (`&T`, `&mut T`).
- **Row Polymorphism (Unique Labels)**: Extensible records (`{ x: T, ..R }`) and variants (`[ A(T) | ..R ]`) with duplicate labels disallowed, enabling disjoint `&mut` field borrows, row-splitting (`let { x, ..rest } = r`), and monomorphized zero-cost field access.
- **Traits / Type Classes**: Ad-hoc polymorphism unified with row constraints and monomorphized AOT.
- **Two-Tier Staged Macros**:
  - **Tier 1 (Syntactic)**: Braced, Shrubbery-inspired uniform syntax tree for hygienic syntactic macros and DSLs without Lisp parentheses.
  - **Tier 2 (Typed Staging)**: Compile-time `comptime` functions and typed `quote` / `splice` (`Expr<T>`) with access to types, traits, and row fields.

## Documentation

- [Language Specification Draft](docs/SPEC.md)
- [Compiler Architecture](docs/ARCHITECTURE.md)
- [Compiler Tech Stack](docs/TECH_STACK.md)
- [Tier 1 Syntax, Enforestation, & Hygienic Macros](docs/SYNTAX_MACROS.md)
- [Type System, Row Unification, & Tier 2 Staging](docs/TYPE_SYSTEM.md)
- [Ownership, Destructive Moves, & MIR Borrow Checking](docs/OWNERSHIP_MIR.md)
- [Code Style Guide](docs/STYLE.md)
- [Compiler Inspection & Playground](docs/TOOLING.md)

## Building

```bash
cargo build
cargo test
./scripts/check-style.sh   # rustfmt, file/function style limits, clippy, tests
```

## Experimenting

```bash
cargo run -p velac -- check program.vl
cargo run -p velac -- ast program.vl          # add --json or --dot for machine output
cargo run -p velac -- mir program.vl          # CFG, typed places, loans, origins
cargo run -p velac -- shrub --dot program.vl | dot -Tsvg > shrub.svg
cargo run -p velac -- playground              # live AST/shrubbery/token explorer at :7878
```
