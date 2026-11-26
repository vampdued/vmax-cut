# VMAX Cut v3 — Agent Guide

Run `.\scripts\check.ps1` (Windows) or `./scripts/check.sh` (Linux / Git Bash) after every change. Both enforce `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace --all-targets`, `src/core/` purity, the `cli_tools.rs` subprocess seam, and the `src/config.rs` portable storage boundary. Enable the local pre-commit hook once per clone: `git config core.hooksPath .githooks`.

## Context Pointers

- **Workspace layout (`vmax-cut` + `crates/vmax-ui`), rendering, or media workers**: read [`ARCHITECTURE.md`](ARCHITECTURE.md).
- **Persistence, atomic writes, and unified `data/` Portable Mode**: read [`src/config.rs`](src/config.rs).
- **Domain terms and naming**: read [`GLOSSARY.md`](GLOSSARY.md).
- **Visual tokens, components, accessibility & UX copy**: read [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md).
- **Code review judgement rules** (zero-shift UI, NLE timeline semantics, SmartCut, persistence): read [`CODING_STANDARDS.md`](CODING_STANDARDS.md).
- **Active roadmap & open gates**: read [`TODO.md`](TODO.md).
