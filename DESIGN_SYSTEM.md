# VMAX Cut v3 — Design System & UI Guidelines

Canonical visual, interaction, accessibility, and UX copy standards for VMAX Cut v3. All tokens live in `src/theme.rs` and are derived from the official VMAX Brand Kit (`assets/brand/colors.json`).

## 1. Theme Polarity & Surface Hierarchy

VMAX Cut v3 is a **dark-only NLE application**. Light (`daylight`) and promotional (`max-blue`) themes in `assets/brand/release-themes.json` are marketing-only and are never rendered inside the desktop editor.

| Token | Hex | Role |
| --- | --- | --- |
| `BG_CANVAS` | `#000000` | Pure Black — video viewport, timeline gutter, timecode readout |
| `BG_PANEL` | `#17181B` | Official VMAX Graphite — primary panels, top bar, transport dock, modal shells |
| `BG_ELEVATED` | `#1E2026` | Elevated cards, context strip, modal body containers, dropdown popups |
| `BG_CONTROL` | `#262930` | Interactive controls idle (tonal buttons, inputs, dropdown triggers) |
| `BG_CONTROL_HOVER` | `#30343E` | Interactive controls hover |
| `BG_CONTROL_ACTIVE` | `#3B404D` | Interactive controls pressed |

## 2. Semantic Palette & Accent Restraint

- **One Primary CTA per Zone:** Solid **Max Blue (`#2F5BFF`)** is reserved strictly for primary CTAs (`Play`, `Export N`, a modal's primary commit button) and active tab indicators.
- **Tonal Selections & Toggles:** Selected Segments, toggled icon buttons, and active dropdown items use `accent_soft()` (`rgba(47, 91, 255, 0.14)`) with `ACCENT` (`#2F5BFF`) hairline stroke and `FOCUS_RING` (`#8FA8FF`) icons/checkmarks.
- **Borders & Focus:**
  - `BORDER_SUBTLE` (`#2A2E38`) — passive panel dividers and card edges only.
  - `BORDER_STRONG` (`#626B80`) — interactive form controls (checkboxes, radio circles, text inputs, dropdown popups), meeting WCAG 2.1 Non-Text Contrast (`>= 3.0:1`).
  - `FOCUS_RING` (`#8FA8FF`) — `2 px` inside stroke on every keyboard-focused control.
- **Semantic Indicators:** `PLAYHEAD` / `CUT_DANGER` (`#FF453A`), `CUT_DANGER_FILL` (`#C81E1E`, WCAG AA `>= 4.5:1` with white text), `STATUS_TEAL` (`#162428` / `#2A4A50` / `#7DD3C0`).

## 3. Typography & Fixed-Width Numerics

- **Bundled Fonts:** `Inter` (`FontFamily::Proportional`) for UI text; `Roboto Mono` (`FontFamily::Monospace`) for timecodes, frame numbers, durations, zoom, filenames, and keyboard shortcuts.
- **Type Scale:**
  - `Heading`: `16.0 px`
  - `Body`: `13.0 px`
  - `Button`: `12.5 px`
  - `Small`: `11.5 px`
  - `Monospace`: `11.5–12.5 px`
  - `Micro / Index`: `10.5 px` floor (segment row index & ruler ticks only)
- **Zero-Jitter Numeric Readouts:** Every dynamic numeric readout (`Timecode`, `Duration`, `Frame N`, `Zoom X.X×`, `Segment count`) must sit inside a fixed-width container so playback or zooming never shifts neighboring controls.

## 4. Strict Geometry Scale

All spacing follows a **`4 px` base grid** with zero arbitrary one-off dimensions:

- **Control Heights:** `BTN_H_SM = 24 px` (dense inline/header), `BTN_H_MD = 26 px` (toolbars, inputs, batch actions), `BTN_H_LG = 28 px` (primary & modal footer CTAs).
- **Corner Radii:** `RADIUS_SM = 4 px` (badges, pills, segment rows, dropdown items), `RADIUS_MD = 6 px` (buttons, inputs, modal inner frames), `RADIUS_LG = 10 px` (modal windows, hero cards).
- **Window & Panel Bounds:** Responsive window/panel bounds are intentionally deferred and will be locked in a dedicated pass.

## 5. Iconography

- Use **Phosphor Regular** (`egui-phosphor`) exclusively, isolated in `FontFamily::Name("phosphor")` so `Inter` never hijacks Private Use Area glyphs.
- Never use raw Unicode/ASCII characters (`×`, `?`, `✓`, `▾`) as icon buttons.
- Glyph size scales cleanly between `13–15 px` inside `24–28 px` controls.
- Every icon-only button must provide both a hover tooltip and an AccessKit `WidgetInfo` label.

## 6. Standardized Components & Zero-Shift Modal Shell

- **Zero-Shift Modals (`src/ui/dialogs.rs`):** Every modal (`Export Media`, `Settings`, `Export Progress`, `About VMAX Cut`, `Unsaved Changes`) must:
  1. Render over the shared full-viewport backdrop scrim (`show_modal_backdrop`, ~60% black).
  2. Suppress background editor shortcuts (`!any_modal_open()`) and close on `Esc` when not running an active export.
  3. Lock tab/body frames with both `ui.set_min_size(...)` and `ui.set_max_size(...)` so switching tabs or radio modes causes `0.0 px` shift.
  4. Disable conditional controls in place rather than unmounting them.
- **Unified VMAX Dropdown (`theme::dropdown_option`):** Every `ComboBox` uses `6 px` popup margin, `4 px` item spacing, `6 px` (`RADIUS_MD`) popup radius, and `dropdown_option` rows (`26 px` tall, `accent_soft()` + Phosphor `Icon::Check` for the active item—never solid Max Blue selection blocks).
- **No Double-Dimmed Disabled Controls:** Disabled tonal buttons use `theme::tonal_button_enabled(..., false)` with explicit `TEXT_DISABLED` (`#8C94A3`) rather than stacking `egui` opacity reduction over muted text.

## 7. Accessibility & Cut Mode Redundancy

- **CI-Enforced WCAG 2.1 Contrast (`src/theme.rs` unit tests):**
  - Primary text (`#FFFFFF`) on `BG_PANEL` / `BG_ELEVATED`: `>= 7.0:1` (AAA)
  - Secondary text (`#C3C9D1`) on `BG_PANEL` / `BG_CANVAS`: `>= 6.5:1`
  - Disabled text (`#8C94A3`) on `BG_PANEL`: `>= 4.5:1` (AA)
  - White text on `ACCENT` (`#2F5BFF`) and `CUT_DANGER_FILL` (`#C81E1E`): `>= 4.5:1` (AA)
  - Interactive control borders (`BORDER_STRONG`, `#626B80`) on `BG_PANEL`: `>= 3.0:1` (WCAG 1.4.11)
- **Non-Color Cut Mode Redundancy:** In **Cut Mode**, marked Segments display both danger-red styling and non-color cues—diagonal danger hatch + `×` prefix on the Detail Timeline, and `×` index prefix + danger stripe + explicit removal summary (`N segments to cut`) in the **Segments Panel**.

## 8. Dual-Scale Timeline & Live Trim-Sync Contract

- **Input-Before-Paint (0-Frame Lag):** Process all pointer input on both the **Overview Ribbon** and Detail Timeline before painting so `scroll_x` and `eff_time` stay synced on the same frame.
- **Jitter-Free Scrubbing:** Snap `scroll_x` to integer pixels (`.round()`), deduplicate single-flight keyframe scrubs, and hold final `SeekExact` targets for `220 ms` (`SETTLE_HOLD_MS`) to eliminate post-release snap-back.
- **Live Edge Trimming:** Grabbing a Segment handle pauses playback, locks the playhead and video frame to the moving handle, paints a live timecode + signed delta HUD (`00:00:08.280 (+1.40s)`), auto-pans near zoomed edges (`18 px` threshold), and settles on the exact boundary frame on release.

## 9. UX Copy & Terminology

- Enforce `GLOSSARY.md` terms strictly (**Segment**, never *Clip*; **Segments Panel**; **Overview Ribbon**; **Cut Mode**).
- Use **sentence case** on all buttons, labels, and tooltips (`Save settings`, `Start export`, `Open video...`, `Discard & close`).
- Use concise **American English** (`Canceling export...`, `canceled`).
- Use parallel bulk-selection verbs (**`Check all`** / **`Uncheck all`**) consistently across the Segments Panel, Top Bar Tracks popover, and Export Media modal.
- Never expose internal tier numbers (`Tier 1`, `Tier 3`, `3b.`) in user-facing copy.
