# Vela Benchmarks

A small cross-language benchmark suite that exercises the Vela C bootstrap
backend and the pure-Vela standard library (`std/`). Every benchmark performs
the same work in every language and self-checks its result before exiting.

## Layout

```text
benchmarks/
  vela/       Vela implementations (compiled with velac build -> C11 -> cc -O2)
  c/          C11 reference implementations
  rust/       Rust reference implementations (rustc -O)
  python/     Python 3 reference implementations
  run.py      Build, verify, and time every implementation
  results.md  Last recorded run on this machine
```

The Vela implementations are ordinary Vela programs using `std::sort`,
`std::primes`, and `std::matrix` where useful; there are no benchmark-specific
compiler builtins or runtime shortcuts.

## Running

```bash
./benchmarks/run.py                  # rebuild and run all benchmarks/languages
./benchmarks/run.py --repeats 5
./benchmarks/run.py --benchmarks fib,sorting --langs vela,c
./benchmarks/run.py --no-build       # reuse binaries in benchmarks/build
./benchmarks/run.py --markdown benchmarks/results.md
```

The runner checks that every process exits with status 0 and prints the expected
`<benchmark> ok` marker. Times are wall-clock durations including process
startup; the reported value is the best of `--repeats` runs (up to 3 repeats,
stopping early on slower interpreted runs). Build artifacts live in
`benchmarks/build/` and are ignored by git.

## Benchmarks

- `fib`: recursive `fib(n)` evaluated for n = 20..35, summed and checked.
- `mandelbrot`: 400x400 escape-time grid, 100 iterations, two passes.
- `matrix`: repeated 64x64 f64 matrix multiplication with a shifting input.
- `primes`: trial-division prime counting below ~200,000, five times.
- `sorting`: 100 passes of filling a 4096-element i32 array with an LCG and
  sorting it with heap sort via `std::sort`.

## Sample results

From `benchmarks/results.md` on Linux x86_64 (GCC, Rust 1.101, Python 3.14),
best of 3 runs:

| Benchmark | Language | Best (ms) | Relative to C |
|---|---|---:|---:|
| fib | vela | 24.64 | 0.88x |
| fib | c | 28.05 | 1.00x |
| fib | rust | 54.60 | 1.95x |
| fib | python | 1451.32 | 51.7x |
| mandelbrot | vela | 13.71 | 0.78x |
| mandelbrot | c | 17.48 | 1.00x |
| mandelbrot | rust | 13.93 | 0.80x |
| mandelbrot | python | 1125.28 | 64.4x |
| matrix | vela | 12.46 | 0.62x |
| matrix | c | 20.17 | 1.00x |
| matrix | rust | 17.32 | 0.86x |
| matrix | python | 4193.36 | 207.9x |
| primes | vela | 25.90 | 1.09x |
| primes | c | 23.80 | 1.00x |
| primes | rust | 29.12 | 1.22x |
| primes | python | 508.26 | 21.4x |
| sorting | vela | 15.02 | 0.63x |
| sorting | c | 23.83 | 1.00x |
| sorting | rust | 19.61 | 0.82x |
| sorting | python | 465.01 | 19.5x |

Absolute numbers vary with hardware and compiler versions. Since the bootstrap
backend emits C11 and delegates optimization to `cc -O2`, Vela performance is
expected to track C closely; differences above are within short-workload noise
and code-generation layout choices.

## Standard library test

A broader correctness test for the pure-Vela standard library lives at
`tests/stdlib.vl`:

```bash
./target/release/velac run tests/stdlib.vl
```
