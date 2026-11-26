#!/usr/bin/env bash
# Deterministic local and CI guardrail for VMAX Cut v3 (Linux / macOS / Windows Git Bash).
# Usage: ./scripts/check.sh [--skip-fmt]
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

SKIP_FMT=0
for arg in "$@"; do
  case "$arg" in
    --skip-fmt) SKIP_FMT=1 ;;
    *) echo "Unknown argument: $arg" >&2; exit 2 ;;
  esac
done

if [ "$SKIP_FMT" -eq 0 ]; then
  echo "[1/4] Checking formatting (cargo fmt)..."
  cargo fmt --all -- --check
fi

echo "[2/4] Running Clippy on workspace targets..."
cargo clippy --workspace --all-targets -- -D warnings

echo "[3/4] Running workspace tests (--all-targets)..."
cargo test --workspace --all-targets

echo "[4/4] Running static architecture & storage guardrails..."
if command -v python3 >/dev/null 2>&1; then
  python3 scripts/static_guardrails.py
elif command -v python >/dev/null 2>&1; then
  python scripts/static_guardrails.py
else
  echo "ERROR: python3/python is required for scripts/static_guardrails.py" >&2
  exit 1
fi

echo "All checks passed."
