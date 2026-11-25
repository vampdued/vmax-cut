# VMAX Cut

Native, PTS-accurate lossless and smart video trimmer written in Rust, built for instant opening of multi-hour 4K/HDR movies, frame-accurate segment editing, and fast multi-track export.

## Highlights

- **Zero-Full-Scan Instant Open**: Reads only container headers, stream metadata, and embedded chapters when opening a file—opening multi-hour MKV/MP4 Blu-ray rips in milliseconds.
- **Viewport-Lazy Keyframe Intelligence**: Automatically loads local I-frame windows via `ffprobe -read_intervals` when zoomed in (`<= 90s`), rendering ruler keyframe ticks, an on-keyframe `KF` playhead indicator, magnetic `In`-edge snapping in Lossless Copy, and `< KF >` keyframe stepping without full-file scans.
- **DaVinci-Style Dual-Scale Timeline**: A permanently 100%-fit **Overview Ribbon** sits above a zoomable **Detail Timeline** with Paged Follow, cursor-anchored `Alt+Wheel` / `Ctrl+Wheel` / trackpad pinch zoom, `Shift+Z` fit/detail toggle, and live trim HUD deltas.
- **Native GPU Playback + Hybrid CLI Export Engine**: Zero-copy `libmpv2` OpenGL FBO rendering paired with `ffmpeg` / `ffprobe` through a single subprocess boundary (`src/engine/cli_tools.rs`), plus optional `smart-media-cutter` (`smartcut`) for frame-accurate Smart Cut exports.
- **Focused Segments Panel**: Virtualized responsive segment list (`ScrollArea::show_rows`), Keep/Cut mode parity, embedded chapter import, live search + `Check shown`, inline rename (`F2`), atomic `In`/`Out` timecode pinning (`Shift+I` / `Shift+O`), multi-select, and live estimated export size.
- **Keyboard-First & Accessible**: DaVinci Resolve–aligned shortcuts (`J`/`K`/`L` shuttle, `N` snap, `=`/`-` zoom, `Shift+Z` fit toggle), AAA-contrast focus rings, and AccessKit screen-reader labels across controls and timelines.

## Export Tiers

| Export Tier | How It Works | Accuracy | Speed & Quality |
| :--- | :--- | :--- | :--- |
| **Lossless Copy** *(default)* | Stream-copies packets (`-c copy`) with zero re-encoding. | Starts on nearest preceding I-frame (assisted by live Keyframe Snap `N`). | Instant · 100% bit-exact original quality. |
| **Smart Cut** | Re-encodes only the partial opening GOP to the next keyframe, then stream-copies the rest. | Frame-exact `In` and `Out`. | Very fast · near-lossless (requires `smart-media-cutter` / `smartcut`). |
| **Re-encode** | Encodes selected segments via NVENC, QSV, AMF, VAAPI, VideoToolbox, or `libx264`/`libx265`. | Frame-exact everywhere. | Supports autocrop, custom CRF/bitrate, and full filter pipelines. |
| **Archival intermediate (FFV1)** | Lossless intra-frame FFV1 encoding for mastering or downstream NLE ingest. | Frame-exact everywhere. | Mathematically lossless · large output files. |

All tiers support **Separate files** or **Merged file** output, **Keep source** or explicit container remuxing (`MKV`, `MP4`, `MOV`), multi-track **Audio & Subtitle** selection with language priority, **Audio-only extraction**, metadata/chapter preservation, and **Segments to chapters** on merged exports.

## Keyboard Shortcuts & Timeline Gestures

### Mouse & Trackpad (Timeline)

| Gesture | Action |
| :--- | :--- |
| `Alt + Wheel` or `Ctrl + Wheel` | Zoom timeline anchored to mouse cursor |
| Trackpad Pinch | Smooth cursor-anchored zoom |
| `Wheel` (when zoomed) | Pan timeline horizontally |
| `Shift + Wheel` (when zoomed) | Fast horizontal pan (2.5×) |
| Drag Ruler (when zoomed) | Hand-pan timeline |
| Click / Drag Overview Ribbon | Jump anywhere across the full video |
| Drag Segment Edge | Trim `In` / `Out` (magnetically snaps `In` to keyframes when `N` is on in Lossless Copy) |

### Playback & Navigation

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / pause |
| `J` / `K` / `L` | Shuttle slower (or `-2s` when paused) · Pause · Play / shuttle faster (`1.0x → 4.0x`) |
| `[` / `]` / `\` | Playback speed slower / faster / reset to `1.0x` |
| `Shift + M` | Mute / unmute audio |
| `,` / `.` | Step backward / forward 1 frame |
| `Shift + Left` / `Shift + Right` | Fine seek `-1s` / `+1s` |
| `Left` / `Right` | Seek `-5s` / `+5s` |
| `Up` / `Down` | Seek `+60s` / `-60s` |
| `Alt + Left` / `Alt + Right` | Jump to previous / next keyframe |
| `Ctrl + Left` / `Ctrl + Right` | Jump to previous / next segment boundary |
| `Home` / `End` | Jump to start / end of video |

### Timeline Zoom & Segments

| Shortcut | Action |
| :--- | :--- |
| `=` or `Ctrl + =` | Zoom in |
| `-` or `Ctrl + -` | Zoom out |
| `Shift + Z` | Toggle between 100% Fit and previous detail zoom |
| `Ctrl + 0` | Reset zoom to 100% Fit |
| `I` / `O` / `Esc` | Mark In / Mark Out / cancel pending In (or blur focused input) |
| `Shift + I` / `Shift + O` | Pin selected segment's In / Out to playhead |
| `S` / `M` / `Del` | Split at playhead / merge selected / delete selected segments |
| `F2` | Rename selected segment |
| `Alt + Up` / `Alt + Down` | Select previous / next segment and jump to its start |
| `C` | Toggle **Keep** / **Cut** mode |
| `N` | Toggle **Keyframe snap** (Lossless Copy only) |
| `X` / `Ctrl + A` | Toggle export checkbox on selected / select all segments |
| `Enter` / `F5` (or `Ctrl + Enter`) | Play selected segment / preview all checked segments in sequence |

### Application & Project

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + O` / `Ctrl + S` | Open video or project / save project (`.json`) |
| `Ctrl + E` | Open Export dialog |
| `Ctrl + Z` / `Ctrl + Y` (`Ctrl + Shift + Z`) | Undo / Redo (up to 200 steps) |
| `Ctrl + B` | Show / hide Segments Panel |
| `Ctrl + ,` | Open Preferences |
| `F1` or `?` | Open About & Keyboard Shortcuts |
| `F12` | Save quick PNG snapshot of current frame |
| `Ctrl + Q` | Quit VMAX Cut |

## Building & Development

### Requirements

- **Rust 1.85+** (Edition 2024)
- **libmpv** development libraries (`D:/libs/mpv` on Windows, or system `libmpv` on Linux/macOS)
- **FFmpeg & FFprobe** in `PATH` (or bundled under `bin/`)
- *Optional*: **`smart-media-cutter`** (or `smartcut`) in `PATH` or `bin/` for Smart Cut exports

### Commands

```powershell
# Format all crates
cargo fmt --all

# Run the full 5-step guardrail suite:
# 1. cargo fmt --all -- --check
# 2. cargo clippy --all-targets -- -D warnings
# 3. cargo test --all-targets
# 4. src/core/ purity check (no egui / libmpv2 / rsmpeg)
# 5. Zero unsafe in src/engine/ and Command::new() restricted to cli_tools.rs
.\scripts\check.ps1

# Run the desktop application
cargo run --bin vmax-cut

# Run the component gallery / automated screenshot harness
cargo run --bin vmax-cut-gallery
cargo run --bin vmax-cut-shots
```

## Architecture & Documentation

- **`crates/vmax-ui/`** — Reusable dark-only `egui` component kit (`core_ui.rs`, `palette.rs`, Phosphor icons, AccessKit labels, zero `unwrap`/`expect`/`panic`).
- **`src/core/`** — Pure-Rust domain layer (`models.rs`, `segment_store.rs`, `session.rs`, `timecode.rs`, `undo.rs`) with zero UI or media-backend dependencies.
- **`src/engine/`** — Background media orchestration (`coordinator.rs`, `probe.rs`, `export_plan.rs`, `export_runner.rs`, `smart_cut.rs`, `cli_tools.rs`).
- **`src/player/`** — Native `libmpv2` playback & OpenGL FBO renderer (`mpv_engine.rs`, `gl_renderer.rs`).
- **`src/ui/`** — Desktop shell (`app.rs`, `top_bar.rs`, `viewport.rs`, `transport.rs`, `timeline.rs`, `sidebar.rs`, `dialogs.rs`, `shortcuts.rs`, `track_selector.rs`).

For deeper design records, see [`ARCHITECTURE.md`](ARCHITECTURE.md), [`GLOSSARY.md`](GLOSSARY.md), [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md), and [`CODING_STANDARDS.md`](CODING_STANDARDS.md).

## License

MIT
