# Vela

[![CI](https://github.com/goncalompontes/vela/actions/workflows/ci.yml/badge.svg)](https://github.com/goncalompontes/vela/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

**Vela** (`.vl`) is an AOT-compiled systems programming language bootstrapped in Rust. It blends imperative control and zero-cost abstractions with functional expressiveness.

> Vela is under active development. The C bootstrap backend can build and run native programs today; QBE, effects, layout optimization, and the full standard library are still ahead. A pure-Vela standard library seed lives in [`std/`](std/std.vl).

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
cargo test --workspace --exclude zed-vela
./scripts/check-style.sh   # rustfmt, file/function style limits, clippy, tests
```

The current codegen backend emits C11 and invokes the system `cc`. QBE is not required yet; the QBE backend will live behind the same `Backend` trait.

## Experimenting

```bash
cargo run -p velac -- check program.vl
cargo run -p velac -- ast program.vl          # add --json or --dot for machine output
cargo run -p velac -- mir program.vl          # CFG, typed places, loans, origins
cargo run -p velac -- build program.vl -o app # compile to a native executable
cargo run -p velac -- run program.vl          # compile and execute
cargo run -p velac -- shrub --dot program.vl | dot -Tsvg > shrub.svg
cargo run -p velac -- playground              # live AST/shrubbery/token explorer at :7878
```

## Standard Library & Benchmarks

The initial standard library is written entirely in Vela and lives under `std/`
(`math`, `option`, `result`, `random`, `sort`, `primes`, `matrix`, `stats`,
`vec`). Operations are methods on their relevant types (including `i32`, `i64`,
`f64`, slices, enums, and records), with item macros generating much of the
`impl` boilerplate. Import the facade with:

```text
std :: mod "std/std.vl"
```

Run the standard library checks and cross-language benchmarks with:

```bash
cargo run --release -p velac -- run tests/stdlib.vl
python3 benchmarks/run.py
```

See [benchmarks/README.md](benchmarks/README.md) for methodology and results.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md). The project follows the style limits in [docs/STYLE.md](docs/STYLE.md).

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Vela shall be dual-licensed as above, without additional terms or conditions.
