#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

MAX_FILE_LINES=400

echo "==> cargo fmt --all -- --check"
cargo fmt --all -- --check

echo "==> source files must be <= ${MAX_FILE_LINES} lines"
violations=0
while IFS= read -r -d '' file; do
    lines=$(wc -l < "$file")
    if (( lines > MAX_FILE_LINES )); then
        printf '%s: %d lines (limit %d)\n' "$file" "$lines" "$MAX_FILE_LINES" >&2
        violations=1
    fi
done < <(find crates editors/zed-vela/src -name '*.rs' -not -path '*/target/*' -print0)
if (( violations != 0 )); then
    echo "Style check failed: split oversized files into modules." >&2
    exit 1
fi

echo "==> cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> cargo test --workspace --exclude zed-vela"
cargo test --workspace --exclude zed-vela
