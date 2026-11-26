#!/usr/bin/env python3
"""Cross-platform mechanical guardrails for VMAX Cut (Linux & Windows).

Checks enforced without requiring `cargo`:
  1. `src/core/` purity: zero `egui`, `libmpv2`, or `rsmpeg` references.
  2. Engine safety & subprocess seam: zero `rsmpeg` repo-wide, zero `unsafe` in `src/engine/`,
     and `Command::new(` confined exclusively to `src/engine/cli_tools.rs`.
  3. Portable storage boundary: `env::temp_dir(` and `dirs::` confined exclusively to
     `src/config.rs` in production code (ignores `#[cfg(test)]` sections).
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_DIR = REPO_ROOT / "src"

RE_CORE_BANNED = re.compile(r"\b(egui|libmpv2|rsmpeg)\b")
RE_RSMPEG = re.compile(r"\brsmpeg\b")
RE_UNSAFE = re.compile(r"\bunsafe\b")
RE_CMD_NEW = re.compile(r"Command::new\(")
RE_STORAGE_LEAK = re.compile(r"\b(env::temp_dir\(|dirs::)")


def strip_test_section(lines: list[str]) -> list[tuple[int, str]]:
    """Return `(1-based line_no, text)` for production code preceding `#[cfg(test)]`."""
    prod: list[tuple[int, str]] = []
    for idx, line in enumerate(lines, start=1):
        if line.strip().startswith("#[cfg(test)]"):
            break
        prod.append((idx, line))
    return prod


def main() -> int:
    violations: list[str] = []

    for rs_file in sorted(SRC_DIR.rglob("*.rs")):
        rel = rs_file.relative_to(REPO_ROOT).as_posix()
        in_core = rel.startswith("src/core/")
        in_engine = rel.startswith("src/engine/")
        is_cli_tools = rel == "src/engine/cli_tools.rs"
        is_config = rel == "src/config.rs"

        lines = rs_file.read_text(encoding="utf-8").splitlines()

        # Full-file checks (core purity, engine safety, subprocess seam)
        for line_no, line in enumerate(lines, start=1):
            trimmed = line.strip()
            if trimmed.startswith("//"):
                continue
            if in_core and RE_CORE_BANNED.search(trimmed):
                violations.append(f"[core-purity] {rel}:{line_no}: {trimmed}")
            if RE_RSMPEG.search(trimmed):
                violations.append(f"[no-rsmpeg] {rel}:{line_no}: {trimmed}")
            if in_engine and RE_UNSAFE.search(trimmed):
                violations.append(f"[engine-safe] {rel}:{line_no}: {trimmed}")
            if not is_cli_tools and RE_CMD_NEW.search(trimmed):
                violations.append(
                    f"[subprocess-seam] {rel}:{line_no}: Command::new must live in src/engine/cli_tools.rs"
                )

        # Production-code-only check: portable storage & temp isolation
        if not is_config:
            for line_no, line in strip_test_section(lines):
                trimmed = line.strip()
                if trimmed.startswith("//"):
                    continue
                if RE_STORAGE_LEAK.search(trimmed):
                    violations.append(
                        f"[storage-boundary] {rel}:{line_no}: route temp/OS dirs through src/config.rs ({trimmed})"
                    )

    if violations:
        for v in violations:
            print(f"ERROR: {v}", file=sys.stderr)
        return 1

    print("Static guardrails passed (core purity, engine safety/seam, portable storage boundary).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
