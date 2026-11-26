#!/usr/bin/env python3
"""Package the vmax-cut repository (including .git, excluding target/ and dist/) into a ZIP archive.

Works identically on Linux and Windows:
    python3 scripts/pack_repo.py [output.zip]
"""

from __future__ import annotations

import os
import sys
import zipfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
EXCLUDE_TOP = {"target", "dist"}


def main() -> int:
    out = (
        Path(sys.argv[1]).resolve()
        if len(sys.argv) > 1
        else (REPO_ROOT.parent / "vmax-cut-snapshot.zip")
    )
    out.parent.mkdir(parents=True, exist_ok=True)

    count = 0
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        for root, dirs, files in os.walk(REPO_ROOT):
            rel_root = Path(root).relative_to(REPO_ROOT)
            if rel_root.parts and rel_root.parts[0] in EXCLUDE_TOP:
                dirs[:] = []
                continue
            dirs[:] = [d for d in dirs if not (rel_root == Path(".") and d in EXCLUDE_TOP)]
            for fn in files:
                full = Path(root) / fn
                arc = Path("vmax-cut") / rel_root / fn
                zf.write(full, arc)
                count += 1

    print(f"Created {out} ({count} files, {out.stat().st_size:,} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
