#!/usr/bin/env python3
"""Build, verify, and time the Vela benchmark suite against C, Rust, and Python."""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BENCH_ROOT = ROOT / "benchmarks"
BUILD_DIR = BENCH_ROOT / "build"
BENCHMARKS = ["fib", "mandelbrot", "matrix", "primes", "sorting"]
LANGUAGES = ["vela", "c", "rust", "python"]


def run_command(command: list[str], cwd: Path | None = None, timeout: float = 600.0):
    return subprocess.run(
        command,
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=timeout,
    )


def ensure_velac(force_build: bool) -> Path:
    binary = ROOT / "target" / "release" / "velac"
    if force_build or not binary.exists():
        print("building release velac...", flush=True)
        result = run_command(["cargo", "build", "--release", "-p", "velac"], cwd=ROOT)
        if result.returncode != 0:
            print(result.stderr, file=sys.stderr)
            raise SystemExit("failed to build velac")
    return binary


def build_impl(name: str, lang: str, velac: Path) -> list[str] | None:
    BUILD_DIR.mkdir(parents=True, exist_ok=True)
    if lang == "vela":
        source = BENCH_ROOT / "vela" / f"{name}.vl"
        output = BUILD_DIR / f"{name}.vela"
        result = run_command([str(velac), "build", str(source), "-o", str(output)], cwd=ROOT)
        if result.returncode != 0:
            print(result.stdout + result.stderr, file=sys.stderr)
            return None
        return [str(output)]
    if lang == "c":
        if not shutil.which("cc"):
            return None
        source = BENCH_ROOT / "c" / f"{name}.c"
        output = BUILD_DIR / f"{name}.c.bin"
        result = run_command(["cc", "-std=c11", "-O2", "-o", str(output), str(source)])
        if result.returncode != 0:
            print(result.stderr, file=sys.stderr)
            return None
        return [str(output)]
    if lang == "rust":
        if not shutil.which("rustc"):
            return None
        source = BENCH_ROOT / "rust" / f"{name}.rs"
        output = BUILD_DIR / f"{name}.rs.bin"
        result = run_command(["rustc", "-O", "-o", str(output), str(source)])
        if result.returncode != 0:
            print(result.stderr, file=sys.stderr)
            return None
        return [str(output)]
    if lang == "python":
        if not shutil.which("python3"):
            return None
        return ["python3", str(BENCH_ROOT / "python" / f"{name}.py")]
    raise ValueError(f"unknown language: {lang}")


def measure(command: list[str], name: str, repeats: int) -> tuple[float | None, str]:
    best = None
    for _ in range(repeats):
        start = time.perf_counter()
        try:
            result = run_command(command)
        except subprocess.TimeoutExpired:
            return None, "timeout"
        elapsed = time.perf_counter() - start
        if result.returncode != 0:
            detail = (result.stdout + result.stderr).strip()
            return None, f"exit {result.returncode}: {detail}"
        if f"{name} ok" not in result.stdout:
            return None, f"missing ok marker in {result.stdout!r}"
        best = elapsed if best is None else min(best, elapsed)
        if elapsed > 2.0:
            break
    return best, ""


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--benchmarks",
        default=",".join(BENCHMARKS),
        help="comma-separated benchmark names (default: all)",
    )
    parser.add_argument(
        "--langs",
        default=",".join(LANGUAGES),
        help="comma-separated languages (default: all)",
    )
    parser.add_argument("--repeats", type=int, default=3, help="timing repeats")
    parser.add_argument("--no-build", action="store_true", help="reuse built binaries")
    parser.add_argument("--build-velac", action="store_true", help="rebuild release velac")
    parser.add_argument("--markdown", help="write a markdown report to this path")
    return parser.parse_args()


def render(results: dict[str, dict[str, float]], markdown: bool) -> str:
    lines = []
    if markdown:
        lines.append("| Benchmark | Language | Best (ms) | Relative to C |")
        lines.append("|---|---|---:|---:|")
    else:
        lines.append(f"{'Benchmark':<12} {'Language':<8} {'Best (ms)':>12} {'vs C':>8}")
    for name in BENCHMARKS:
        if name not in results:
            continue
        baseline = results[name].get("c")
        for lang in LANGUAGES:
            if lang not in results[name]:
                continue
            ms = results[name][lang] * 1000.0
            ratio = f"{ms / (baseline * 1000.0):.2f}x" if baseline and lang != "python" else (
                f"{ms / (baseline * 1000.0):.1f}x" if baseline else "-"
            )
            if markdown:
                lines.append(f"| {name} | {lang} | {ms:.2f} | {ratio} |")
            else:
                lines.append(f"{name:<12} {lang:<8} {ms:>12.2f} {ratio:>8}")
    return "\n".join(lines)


def main() -> int:
    args = parse_args()
    names = [name.strip() for name in args.benchmarks.split(",") if name.strip()]
    langs = [lang.strip() for lang in args.langs.split(",") if lang.strip()]
    velac = ensure_velac(args.build_velac)
    results: dict[str, dict[str, float]] = {}
    failures = 0
    for name in names:
        results[name] = {}
        for lang in langs:
            if args.no_build:
                command = default_command(name, lang, velac)
            else:
                command = build_impl(name, lang, velac)
            if command is None:
                if lang != "python":
                    print(f"{name}/{lang}: skipped (unavailable)", flush=True)
                continue
            elapsed, error = measure(command, name, args.repeats)
            if elapsed is None:
                failures += 1
                print(f"{name}/{lang}: FAILED ({error})", flush=True)
                continue
            results[name][lang] = elapsed
            print(f"{name}/{lang}: {elapsed * 1000.0:.2f} ms", flush=True)
    print()
    table = render(results, markdown=False)
    print(table)
    if args.markdown:
        Path(args.markdown).write_text(render(results, markdown=True) + "\n")
        print(f"\nwrote {args.markdown}")
    return 1 if failures else 0


def default_command(name: str, lang: str, velac: Path) -> list[str] | None:
    if lang == "vela":
        return [str(BUILD_DIR / f"{name}.vela")]
    if lang == "c":
        return [str(BUILD_DIR / f"{name}.c.bin")]
    if lang == "rust":
        return [str(BUILD_DIR / f"{name}.rs.bin")]
    if lang == "python":
        return ["python3", str(BENCH_ROOT / "python" / f"{name}.py")]
    return None


if __name__ == "__main__":
    raise SystemExit(main())
