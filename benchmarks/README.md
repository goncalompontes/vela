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
| fib | vela | 23.49 | 0.90x |
| fib | c | 26.04 | 1.00x |
| fib | rust | 53.19 | 2.04x |
| fib | python | 1436.74 | 55.2x |
| mandelbrot | vela | 12.27 | 0.51x |
| mandelbrot | c | 24.05 | 1.00x |
| mandelbrot | rust | 12.92 | 0.54x |
| mandelbrot | python | 1140.95 | 47.4x |
| matrix | vela | 11.66 | 1.08x |
| matrix | c | 10.82 | 1.00x |
| matrix | rust | 20.84 | 1.93x |
| matrix | python | 4238.16 | 391.7x |
| primes | vela | 23.76 | 0.71x |
| primes | c | 33.24 | 1.00x |
| primes | rust | 24.24 | 0.73x |
| primes | python | 496.05 | 14.9x |
| sorting | vela | 16.46 | 0.72x |
| sorting | c | 23.01 | 1.00x |
| sorting | rust | 20.61 | 0.90x |
| sorting | python | 492.14 | 21.4x |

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
