# VMAX Cut v3 — Coding Standards (Review Guide)

Mechanical rules (`cargo fmt`, `cargo clippy --workspace -D warnings`, `src/core/` purity, zero `unsafe` in `src/engine/`, single subprocess seam in `src/engine/cli_tools.rs`, and `env::temp_dir`/`dirs::` confinement to `src/config.rs`) are enforced deterministically by `.\scripts\check.ps1` (Windows) and `./scripts/check.sh` (Linux / Git Bash). Use this file during review for judgement calls no linter can catch.

## 1. Zero-Shift UI Layout & Design System (`crates/vmax-ui/`, `src/theme.rs`, `src/ui/`)

- Follow [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md) and [`ADR-0005`](docs/adr/0005-design-system-and-ui-standards.md) for all tokens, 3-tier heights/radii, VMAX dropdowns, accessibility floors, and sentence-case UX copy.
- Keep modal heights fixed across tabs and radio-mode switches (`Export Media`: `768×592`, `Settings`: `580×410`). Disable inactive controls instead of conditionally unmounting them.
- Keep transport readouts fixed-width with tabular monospace (`Timecode`, `Duration`, `F | N` badge) so playback digits never jitter neighboring buttons.
- Reserve permanent space for dynamic chrome (timeline scrollbar rail, Inspector validation error row) so showing/hiding them never shifts siblings.
- Isolate Phosphor icons in `FontFamily::Name("phosphor")` so `Inter-Regular.otf` never hijacks Private Use Area glyphs.

## 2. Pro NLE Timeline & Seeking Semantics (`src/ui/timeline.rs`, `src/player/mpv_engine.rs`)

- Anchor timeline zoom on the effective playhead/cursor position and preserve Paged Follow across playback, keyboard steps, and sidebar jumps.
- Fire `seek_exact` immediately on timeline click press; switch to throttled `seek_scrub_throttled` only after dragging `>= 3 px`, settling with `seek_exact` on release (prevents single-click keyframe flash).
- Cull keyframe diamonds by pixel density (`>= 7 px` spacing).
- Coalesce backward frame steps and relative seeks as single-flight requests so 4K HEVC GOP decoding never piles up.

## 3. Smart Cut & Export Track Selection (`src/engine/`)

- For Smart Cut, delegate frame-accurate GOP cutting to `smart-media-cutter` (falling back to `smartcut`) and run a lossless `ffmpeg -c copy -map` post-pass only when track selection, metadata/chapters, or language order differs from the source.
- Key export track selection (`selected_track_ids`) on globally unique `TrackInfo::stream_index`, never per-type `track_id`.
- Stage every exported media file to a sibling `.part` path and commit atomically on success so canceling or failing in `Overwrite` mode never destroys an existing target file.

## 4. Persistence, Projects & Portable Mode (`src/config.rs`, `src/core/`, `src/ui/app.rs`)

- Gate every destructive state transition (window close, Open File, Drag-and-Drop) behind `session.is_dirty()` and require `save_project() -> bool` to return `true` before proceeding on "Save & continue".
- Never serialize absolute default output/snapshot paths into portable `settings.json`; resolve empty defaults dynamically against `app_root()` so USB drive-letter changes never break settings.
- Keep all JSON writes (settings, UI state, project files) crash-safe via `config::atomic_write_string`, and wrap intermediate export temp files/directories in RAII `Drop` guards.

## 5. UX Copy

- Use concise American English (`Canceling export...`), unified segment/join terminology (`Segment`, `Join`), and accurate singular/plural counts (`1 segment` vs `2 segments`).
