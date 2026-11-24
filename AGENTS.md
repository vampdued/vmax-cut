# VMAX Cut v3 — Agent Guide

Run `.\scripts\check.ps1` after every change (enforces `cargo fmt`, `cargo clippy --all-targets -D warnings`, `cargo test --all-targets`, `src/core/` purity, and FFmpeg FFI locality).

## Context Pointers

- **Module layout, rendering, or media workers**: read [`ARCHITECTURE.md`](ARCHITECTURE.md).
- **Domain terms and naming**: read [`GLOSSARY.md`](GLOSSARY.md).
- **Visual tokens, components, accessibility & UX copy**: read [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md).
- **Code review judgement rules** (zero-shift UI, NLE timeline semantics, SmartCut invariants): read [`CODING_STANDARDS.md`](CODING_STANDARDS.md).
- **Active roadmap & open gates**: read [`TODO.md`](TODO.md).
