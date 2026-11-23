# ADR-0004: Zero-Full-Scan Media Loading and Minimal 2-Pane UX

* **Status**: Accepted

* **Date**: 2026-11-23

## Decision

We scrap the multi-track NLE shell (3 workspace modes, always-on filmstrip thumbnails, always-on full-file waveforms, full-file keyframe pre-scan, 3 timeline scroll modes, hover-scrub, and bulky collapsible Inspector) in favor of a **Zero-Full-Scan** loading policy and a **LosslessCut-simple 2-pane UX** designed for instant work on large local and cloud-mounted movies (e.g., 20 GB files on Google Drive for Desktop).

1. **Zero-Full-Scan on Open**: Opening a Source Video runs only a fast container header probe (`ffprobe` format, streams, and chapters — a few KB) and starts `libmpv`. Full-file keyframe indexing, waveforms, and filmstrip thumbnails are never run automatically on open. Keyframes are queried on demand in a narrow window around the playhead or cut start; windowed waveforms and windowed thumbnails are strictly **OFF by default** and opt-in via Settings.

2. **One Polished Timeline Model**: Click to seek exactly, drag to scrub (no hover-scrub), `Ctrl + Wheel` playhead-anchored zoom, `Wheel` / `Shift + Wheel` pan, and **Paged Follow** (timeline stays still while playing and flips one page near \~92% of the right edge, yielding when the user pans manually).

3. **Minimal 2-Pane Workspace**:

   * **Minimal Top Bar**: `Open`, source filename + resolution/codec pill, `Save Project`, `Settings`, and primary `Export (N)`.

   * **2-Pane Center**: Large Video Player + generous, resizable **Segments Panel** (with a single `Ctrl+B` collapse/expand toggle) featuring header (`Segments (checked/total)`, `Import Chapters`, `All/None/Invert`), scannable multi-select list with inline rename, and a compact 1-row active-segment & batch-action footer.

   * **Slim Bottom Dock**: One balanced Transport & Marking strip (`Timecode/Duration + Frame`, playback + keyframe step cluster, `Mark In/Out`, `Keep/Cut`, `Audio/Sub` preview pickers, `Volume`) above a slim single-bar timeline (timecode ruler, colored Segment bars, passive Chapter ticks, playhead, and inline Zoom/Fit).

4. **Progressive-Disclosure Modals**: Export dialog surfaces Tier 1 Lossless Copy, Separate/Merged, Keyframe Snap, Container, Output Folder, Filename Template preview, and manual per-track checklist upfront, tucking FFmpeg remux knobs (`avoid_negative_ts`, `+faststart`, metadata/chapters, merged chapters, overwrite) under a collapsible `Advanced` drawer (and Tier 3 encoder/CRF/ProRes/FFV1/Auto-crop only when Tier 3 is chosen). Settings stay to 3 compact sections (`General & Output`, `Timeline & Optional Visuals`, `Export & Tools`).

## Consequences

* Opening a 20 GB remote movie stays instant with negligible network reads.

* Dropping always-on filmstrip/waveform tracks and the 3-mode workspace chrome significantly shrinks UI state and frees vertical and horizontal room for Segment triage.

* Existing full-file `thumbnails.rs` and `waveform.rs` background workers will be refactored into opt-in, zoom-windowed workers (or removed from the default load path), and `probe.rs` will split fast header/chapter probing from on-demand local keyframe queries.