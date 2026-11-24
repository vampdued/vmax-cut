# VMAX Cut v3 — Coding Standards (Review Guide)

Mechanical rules (`cargo fmt`, `cargo clippy -D warnings`, `src/core/` purity, zero `unsafe` in `src/engine/`, and single subprocess seam in `src/engine/cli_tools.rs`) are enforced by `.\scripts\check.ps1`. Use this file during review for judgement calls no linter can catch.

## 1. Zero-Shift UI Layout & Design System (`src/theme.rs`, `src/ui/`)

- Follow [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md) and [`ADR-0005`](docs/adr/0005-design-system-and-ui-standards.md) for all tokens, 3-tier heights/radii, VMAX dropdowns, accessibility floors, and sentence-case UX copy.

- Keep modal heights fixed across tabs and radio-mode switches (`Export Media`: `710×505px`, `Preferences`: `540×320px`). Disable inactive controls instead of conditionally unmounting them.
- Keep transport readouts fixed-width with tabular monospace (`Timecode`, `Duration`, `F | N` badge) so playback digits never jitter neighboring buttons.
- Reserve permanent space for dynamic chrome (timeline scrollbar rail, Inspector validation error row) so showing/hiding them never shifts siblings.
- Isolate Phosphor icons in `FontFamily::Name("phosphor")` so `Inter-Regular.otf` never hijacks Private Use Area glyphs.

## 2. Pro NLE Timeline & Seeking Semantics (`src/ui/timeline.rs`, `src/player/mpv_engine.rs`)

- Anchor timeline zoom on the effective playhead/cursor position and honor `TimelineScrollMode` (`Paged`, `Smooth`, `Off`) across playback, keyboard steps, and sidebar jumps.
- Fire `seek_exact` immediately on timeline click press; switch to throttled `seek_scrub_throttled` only after dragging `>= 3 px`, settling with `seek_exact` on release (prevents single-click keyframe flash).
- Render filmstrip `V1` tiles aspect-locked and un-stretched (`O(visible_tiles * log N)`), and cull keyframe diamonds by pixel density (`>= 7 px` spacing).
- Coalesce backward frame steps and relative seeks as single-flight requests so 4K HEVC GOP decoding never piles up.

## 3. Hybrid CLI Engine & Subprocess Seam (`src/engine/`)

- Route every external process spawn (`ffmpeg`, `ffprobe`, `smart-media-cutter`/`smartcut`, external `mpv`) through `src/engine/cli_tools.rs` so Windows `CREATE_NO_WINDOW`, `AtomicBool` cancellation, and `stderr` diagnostics stay localized.
- Keep `src/engine/` 100% safe Rust (zero `unsafe` blocks).
- For Smart Cut, delegate frame-accurate GOP cutting to `smart-media-cutter` (falling back to `smartcut`) and run a lossless `ffmpeg -c copy -map` post-pass only when track selection or language order differs from the source.

## 4. Track Selection & UX Copy

- Key export track selection (`selected_track_ids`) on globally unique `TrackInfo::stream_index`, never per-type `track_id`.
- Use concise American English (`Canceling export...`), consistent mode labels (`Paged` / `Smooth` / `Off`), and accurate singular/plural counts (`1 clip` vs `2 clips`).
