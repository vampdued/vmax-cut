# VMAX Cut v3 — UI/UX Audit Fix Tracker (`VMAX-Cut-UI-UX-Audit-2026-11-23`)

Tracks every defect from the 40-issue UI/UX/Copy & Accessibility audit and its resolution status.

## P0 — Critical Ship-Blockers
- [x] **[UI-01] Right-panel footer clipping**: Fixed `sidebar.rs` with bounded `fixed_row()` + reserved footer height so `Export total` is always visible.
- [x] **[UX-01 / UI-06] Keep vs Cut color-only & selection collision**: Kept segment identity colors in both modes; added `✓` vs diagonal danger hatch + `✕` on timeline bars, `Keep ✓` / `Cut ✕` transport button, and explicit mode summary in `Export Media`.
- [x] **[UI-02] Transport timecode vs playhead mismatch**: Guarded `mpv.poll_snapshot()` with `self.demo_frame.is_none()` in `app.rs` so demo playhead (`78.420s`) is never overwritten to `0.0`.
- [x] **[UI-05] Timeline ruler `00:00:00` left-edge clipping**: Inset first ruler tick label by `6 px` in `timeline.rs`.
- [x] **[UX-11] Two cancel paths on Export Progress**: Removed title-bar `×` while running and added explicit partial-file consequence note.

## P1 — Major UI, UX & Copy Fixes
- [x] **[UI-03] Dead timeline void in empty state**: Collapsed timeline to a clean `32 px` placeholder strip when `duration <= 0.0`.
- [x] **[UI-04] Segments list scroll cue**: Enabled `ScrollBarVisibility::AlwaysVisible` on `ScrollArea`.
- [x] **[UI-07] Top-bar export controls active when empty**: Disabled Tracks (`No tracks`) and export cluster when `!has_media` with `"Open a video first"` tooltip.
- [x] **[UI-08 / CP-02] Segments header ambiguity**: Replaced `3/3`, `Chapters (3)`, `All/None` with `{checked} of {total}`, `From chapters · {n}`, and explicit `All` / `Clear` buttons.
- [x] **[UI-09 / CP-08 / CP-09] Top bar & Export tier numbering**: Removed `1.`/`3b.` numbers, added outcome-first subtitles, grouped top-bar controls with `24 px` uniform height.
- [x] **[UI-10 / CP-04] Footer honesty banner**: Raised text contrast to WCAG AA, used plain-language keyframe copy, and renamed action button to `Use Smart Cut`.
- [x] **[UI-11] Segment card action hierarchy**: Made Play `26×26` prominent tonal button and Delete `×` a muted `24×24` ghost button.
- [x] **[UI-12] Unexplained blue rectangle in demo preview**: Removed synthetic safe-area border from `make_synthetic_frame()` in `vmax-cut-shots.rs`.
- [x] **[UI-14 / UI-15 / CP-07] Settings dialog empty space & tabs**: Compacted height to `560×316`, styled all 3 tabs as buttons, added `Reset defaults`, `Save settings`, ISO hint, and plain overwrite copy.
- [x] **[UI-16] Filename preview mismatch**: Bound `Export Media` preview to the first enabled segment's real name/times + Windows dot-time explanation.
- [x] **[UI-17] Duplicate counts in Export Media**: Consolidated header summary to `{n} segments · {dur} · {files}` and cleaned footer.
- [x] **[UI-18 / UX-07 / CP-10] Export Progress**: Moved percentage outside bar (`{pct}%`) and added cancel-consequence line.
- [x] **[UX-03 / CP-03] Transport bar labels**: Renamed `F 0` → `Frame 0`, `1.0x` → `Zoom 1.0×` & `Spd 1.0×`, `Aud #1` → `Audio #1`, `Export (N)` → `Export N`, centered Play cluster.
- [x] **[UX-04] Marking toast overlapping ruler**: Moved `Marking… In ...` into a dedicated `22 px` strip above the Overview Ribbon.
- [x] **[UX-06] Visible Undo / Redo / Save**: Added `24×24` Undo, Redo, and Save buttons to the Context Strip.
- [x] **[UX-09 / UX-10] Track selection & Advanced remux badge**: Unified video checkbox, added rule subtext, and added `· N non-default` count to `Advanced remux options`.
- [x] **[UX-12] Empty filter state**: Added `"No segments match ..."` + `"Clear filter"` button in `sidebar.rs`.
- [x] **[CP-01 / CP-05 / CP-06] Copy rewrites**: `Toggle` → `Keep / Cut`, `Header only` → `Header probed`, `Tracks (0/0)` → `No tracks` / `{n} of {m} tracks`.
- [x] **[§7 Accessibility]**: Raised `TEXT_SECONDARY` to `#C3C9D1` and `TEXT_DISABLED` to `#8C94A3` in `theme.rs`; enlarged card Play/Delete targets to `24–26 px`.

## Deferred / Post-Audit Enhancements
- [ ] **[UX-02] Empty-state Recent Files list**: Add persisted MRU list below `"Open Video File..."` card.
- [ ] **[UX-08] Structured Language Priority picker**: Replace comma-separated ISO text input with up/down language list picker.
