# Contributing to Vela

Vela is an early-stage systems language and compiler. Small, focused contributions are very welcome — especially bug reports, parser/type-checker cases, MIR tests, documentation fixes, and editor support.

## Prerequisites

- Rust stable (see `rust-toolchain.toml`)
- A C compiler (`cc`) for the current C bootstrap codegen path
- `rustfmt` and `clippy` components

```bash
rustup component add rustfmt clippy
```

QBE is not required for the current bootstrap backend. The QBE backend is planned behind the same codegen boundary.

## Build and test

```bash
cargo build
cargo test --workspace --exclude zed-vela
./scripts/check-style.sh
```

`check-style.sh` is the same gate CI runs: rustfmt, the 400-line file limit, Clippy with `-D warnings`, and the workspace tests.

## Code style

Read [docs/STYLE.md](docs/STYLE.md). The hard limits are:

- at most 400 lines per Rust file
- at most 80 lines per function
- at most 6 parameters per function
- no `unsafe`
- functional/expression-oriented code where it improves clarity
- tests next to their module under `src/tests/` or `tests/`

## Commit and pull request conventions

- Use conventional commit prefixes: `feat:`, `fix:`, `refactor:`, `test:`, `docs:`, `chore:`.
- Keep commits atomic and explain *why* in the body when the change is not obvious.
- Do not mix formatting-only changes with behavior changes.
- Add or update tests for behavior changes.
- Update the relevant document under `docs/` when semantics or tooling change.
- Open a pull request against `main` and describe the behavior change, tests run, and known limitations.

## Adding a language feature

A complete vertical slice usually touches:

1. `vela-ast` — syntax tree shape
2. `vela-macro` — enforester/parser
3. `vela-types` — resolution and type checking
4. `vela-mir` — lowering and ownership checks
5. `vela-codegen` — native output
6. `vela-inspect` / `vela-lsp` — diagnostics and editor support
7. tests and docs

If a feature is intentionally partial, say so in the pull request and add a clear diagnostic or documentation note rather than silently accepting it.

## Reporting bugs

Use the GitHub issue templates. Include a minimal `.vl` reproduction, expected behavior, actual output, and the commit or version you tested. Do not include secrets or personal data.

Security issues should follow [SECURITY.md](SECURITY.md), not the public issue tracker.

## Code of conduct

Participation is governed by [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
