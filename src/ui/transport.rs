//! Proposal B Split Chrome:
//! 1. `show_viewport_player_strip` — 36 px Viewport-integrated Player Strip (flush 26 px Option B controls):
//!    - Left: Timecode + Duration (auto-hidden < 840 px) + Frame badge
//!    - Center (mathematically centered 1fr/auto/1fr): Start · -5s · -1f · Play/Pause · +1f · +5s · End
//!    - Right: Mute + Slim Volume Slider + Speed + Unified `Playback` (Audio/Sub) popover + Snapshot + Snap
//! 2. `show_lean_edit_dock` — 40 px Full-Width Lean Timeline Edit Dock (flush 28 px Option B controls):
//!    - Left: `Keep | Cut` recessed segmented switch + `Mark In` / `Mark Out`
//!    - Center (mathematically centered 1fr/auto/1fr): Split · Merge · Delete · `< KF >` · Preview All
//!    - Right: Zoom Out · Zoom Readout · Zoom In · Fit

use egui::{Pos2, Rect, Vec2};

use crate::core::models::{CutMode, MediaInfo};
use crate::core::timecode::{format_timecode, seconds_to_frame};
use crate::engine::probe::FrameType;
use crate::player::mpv_engine::PlaybackSnapshot;
use crate::theme::{self, Icon};
use crate::ui::shortcuts::ShortcutAction;

/// Read-only view snapshot shared by the Viewport Player Strip and Lean Edit Dock.
pub struct TransportView<'a> {
    pub has_media: bool,
    pub effective_t: f64,
    pub duration: f64,
    pub fps: f64,
    pub playback: &'a PlaybackSnapshot,
    pub media: Option<&'a MediaInfo>,
    pub selected_audio_track: Option<i64>,
    pub selected_sub_track: Option<i64>,
    pub has_pending_in: bool,
    pub cut_mode: CutMode,
    pub zoom: f32,
    pub snap_enabled: bool,
    pub is_lossless_copy: bool,
    pub on_keyframe: bool,
    pub preview_active: bool,
    pub has_selection: bool,
    pub can_split: bool,
    pub can_merge: bool,
    pub join_has_gap: bool,
    pub trim_focus_active: bool,
    pub current_frame_type: FrameType,
}

/// Typed actions emitted by the Viewport Player Strip and Lean Edit Dock.
#[derive(Debug, Clone)]
pub enum TransportAction {
    Shortcut(ShortcutAction),
    SetAudioTrack(Option<i64>),
    SetSubTrack(Option<i64>),
    SetCutMode(CutMode),
    SetVolume(f64),
    SetSpeed(f64),
    ZoomBy(f32),
}

/// Render the 36 px Viewport-Integrated Player Strip (docked inside `CentralPanel` directly
/// below the video frame so `Play/Pause` is mathematically centered under the video).
pub fn show_viewport_player_strip(
    ui: &mut egui::Ui,
    view: &TransportView<'_>,
) -> Vec<TransportAction> {
    let mut actions = Vec::new();
    let has_media = view.has_media;
    let total_w = ui.available_width().max(520.0);
    let row_h = theme::BTN_H_MD; // 26 px flush Option B controls
    let compact = total_w < 840.0;
    let ultra_compact = total_w < 700.0;

    // Reserve full strip rect and divide into exact 3-zone bilateral symmetry (1fr / auto / 1fr)
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, row_h), egui::Sense::hover());
    let center_cluster_w = if ultra_compact { 222.0_f32 } else { 306.0_f32 };
    let (left_rect, center_rect, right_rect) = if ultra_compact {
        // Hide < KF > pill below 700 px (Alt+Left/Right stay active) to guarantee zero overlap
        let right_min_w = 244.0_f32.min((total_w - center_cluster_w - 104.0).max(180.0));
        let [l, c, r] = theme::split_h(bar_rect, [-1.0, center_cluster_w, right_min_w], 8.0);
        (l, c, r)
    } else {
        let wing_w = ((total_w - center_cluster_w) * 0.5).max(120.0);
        (
            Rect::from_min_size(bar_rect.min, Vec2::new(wing_w, row_h)),
            Rect::from_center_size(bar_rect.center(), Vec2::new(center_cluster_w, row_h)),
            Rect::from_min_size(
                Pos2::new(bar_rect.right() - wing_w, bar_rect.top()),
                Vec2::new(wing_w, row_h),
            ),
        )
    };

    // LEFT ZONE: Timecode + (optional Duration) + Frame badge
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.spacing_mut().interact_size.y = row_h;

            theme::fixed_mono_badge(
                ui,
                &format_timecode(view.effective_t, true),
                theme::TIMECODE_BOX_W,
                row_h,
                theme::BG_CANVAS,
                theme::TEXT_PRIMARY,
                true,
            );
            if !compact {
                ui.add_sized(
                    Vec2::new(66.0, row_h),
                    egui::Label::new(
                        egui::RichText::new(format!("/ {}", format_timecode(view.duration, false)))
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    ),
                );
            }
            if !ultra_compact {
                let frame_w = if compact { 60.0 } else { theme::FRAME_BADGE_W };
                theme::fixed_frame_badge(
                    ui,
                    seconds_to_frame(view.effective_t, view.fps),
                    frame_w,
                    row_h,
                );
                if view.has_media
                    && (view.on_keyframe || view.current_frame_type != FrameType::Unknown)
                {
                    let (badge_txt, badge_col, badge_w, badge_tip) = match view.current_frame_type {
                        FrameType::I => (
                            "I-FRM",
                            theme::KEYFRAME,
                            46.0_f32,
                            "Keyframe — exact Lossless Copy cut boundary",
                        ),
                        FrameType::P => (
                            "P-FRM",
                            theme::CHAPTER_AMBER,
                            46.0_f32,
                            "Predicted frame — Lossless Copy snaps to preceding keyframe; Smart Cut re-encodes the cut boundary",
                        ),
                        FrameType::B => (
                            "B-FRM",
                            theme::TEXT_SECONDARY,
                            46.0_f32,
                            "Bi-directional frame — Lossless Copy snaps to preceding keyframe; Smart Cut re-encodes the cut boundary",
                        ),
                        FrameType::Unknown => (
                            "KF",
                            theme::KEYFRAME,
                            26.0_f32,
                            "Playhead is on a keyframe (ideal start for Lossless Copy)",
                        ),
                    };
                    let (kf_rect, kf_resp) =
                        ui.allocate_exact_size(Vec2::new(badge_w, row_h), egui::Sense::hover());
                    ui.painter().rect_filled(
                        kf_rect,
                        egui::CornerRadius::same(theme::RADIUS_SM),
                        egui::Color32::from_rgba_unmultiplied(
                            badge_col.r(),
                            badge_col.g(),
                            badge_col.b(),
                            36,
                        ),
                    );
                    ui.painter().rect_stroke(
                        kf_rect,
                        egui::CornerRadius::same(theme::RADIUS_SM),
                        egui::Stroke::new(1.0_f32, badge_col),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        kf_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        badge_txt,
                        egui::FontId::monospace(10.5),
                        badge_col,
                    );
                    kf_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, badge_tip)
                    });
                    theme::tooltip(kf_resp, badge_tip, None);
                }
            }
        },
    );

    // CENTER ZONE: 7-button Playback Transport mathematically centered under the video frame
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(center_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().interact_size.y = row_h;

            if theme::toggle_icon_button(
                ui,
                Icon::PrevCut,
                Vec2::splat(row_h),
                false,
                has_media,
                "Jump to start",
                Some("Home"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::JumpStart));
            }
            if theme::toggle_icon_button(
                ui,
                Icon::SkipBack,
                Vec2::splat(row_h),
                false,
                has_media,
                "Seek −5s",
                Some("Left"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::SeekRelative(-5)));
            }
            if theme::toggle_icon_button(
                ui,
                Icon::StepBack,
                Vec2::splat(row_h),
                false,
                has_media,
                "Previous frame",
                Some(","),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::StepBackward));
            }
            let play_icon = if !has_media || view.playback.paused {
                Icon::Play
            } else {
                Icon::Pause
            };
            if theme::icon_button(
                ui,
                play_icon,
                Vec2::new(34.0, row_h),
                has_media,
                has_media,
                "Play / pause",
                Some("Space"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::TogglePlay));
            }
            if theme::toggle_icon_button(
                ui,
                Icon::StepFwd,
                Vec2::splat(row_h),
                false,
                has_media,
                "Next frame",
                Some("."),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::StepForward));
            }
            if theme::toggle_icon_button(
                ui,
                Icon::SkipFwd,
                Vec2::splat(row_h),
                false,
                has_media,
                "Seek +5s",
                Some("Right"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::SeekRelative(5)));
            }
            if theme::toggle_icon_button(
                ui,
                Icon::NextCut,
                Vec2::splat(row_h),
                false,
                has_media,
                "Jump to end",
                Some("End"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::JumpEnd));
            }

            if !ultra_compact {
                theme::divider_v(ui, row_h);

                let (prev_kf, next_kf) = theme::keyframe_stepper_pill(ui, row_h, has_media);
                if prev_kf {
                    actions.push(TransportAction::Shortcut(ShortcutAction::PrevKeyframe));
                }
                if next_kf {
                    actions.push(TransportAction::Shortcut(ShortcutAction::NextKeyframe));
                }
            }
        },
    );

    // RIGHT ZONE: Snap · Snapshot · Playback (Audio/Sub) · Speed · Volume · Mute (RTL layout)
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.spacing_mut().interact_size.y = row_h;

            // Keyframe Snap toggle (applies to Lossless Copy only; dimmed in frame-exact modes)
            let snap_applicable = has_media && view.is_lossless_copy;
            let snap_active = snap_applicable && view.snap_enabled;
            let snap_tip = if has_media && !view.is_lossless_copy {
                "Keyframe snap applies to Lossless Copy only — current export mode is frame-exact"
            } else if view.snap_enabled {
                "Keyframe snap: on — snaps In points to keyframes for Lossless Copy"
            } else {
                "Keyframe snap: off"
            };
            if theme::toggle_icon_button(
                ui,
                Icon::Snap,
                Vec2::splat(row_h),
                snap_active,
                snap_applicable,
                snap_tip,
                Some("N"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::ToggleSnap));
            }

            // Save frame snapshot
            if theme::toggle_icon_button(
                ui,
                Icon::Camera,
                Vec2::splat(row_h),
                false,
                has_media,
                "Save frame snapshot",
                Some("F12"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::QuickSnapshot));
            }

            // Unified Playback Audio & Subtitle Popover (Option 2A — distinct from Top Bar Export tracks)
            let pb_label = if ultra_compact { "AV" } else { "Playback" };
            let pb_resp = theme::popover_button_above(
                ui,
                "vmax_playback_tracks_popover",
                pb_label,
                view.media.is_some(),
                210.0,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("vmax_playback_popover_scroll")
                        .max_height(320.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new("Audio preview track")
                                    .small()
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(3.0);
                            let aud_sel = view.selected_audio_track;
                            if let Some(media) = view.media {
                                let mut audio_count = 0usize;
                                for (idx, t) in media
                                    .tracks
                                    .iter()
                                    .filter(|t| t.codec_type == "audio")
                                    .enumerate()
                                {
                                    audio_count += 1;
                                    let id = Some(t.track_id as i64);
                                    let lbl =
                                        format!("#{} {} ({})", idx + 1, t.language, t.codec_name);
                                    if theme::dropdown_option(ui, &lbl, aud_sel == id) {
                                        actions.push(TransportAction::SetAudioTrack(id));
                                    }
                                }
                                if audio_count == 0 {
                                    ui.label(
                                        egui::RichText::new("No audio tracks")
                                            .small()
                                            .color(theme::TEXT_DISABLED),
                                    );
                                }
                            }

                            theme::divider_h(ui);

                            ui.label(
                                egui::RichText::new("Subtitle preview track")
                                    .small()
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(3.0);
                            let sub_sel = view.selected_sub_track;
                            if theme::dropdown_option(ui, "Off", sub_sel.is_none()) {
                                actions.push(TransportAction::SetSubTrack(None));
                            }
                            if let Some(media) = view.media {
                                for (idx, t) in media
                                    .tracks
                                    .iter()
                                    .filter(|t| t.codec_type == "subtitle")
                                    .enumerate()
                                {
                                    let id = Some(t.track_id as i64);
                                    let lbl =
                                        format!("#{} {} ({})", idx + 1, t.language, t.codec_name);
                                    if theme::dropdown_option(ui, &lbl, sub_sel == id) {
                                        actions.push(TransportAction::SetSubTrack(id));
                                    }
                                }
                            }
                        });
                },
            );
            theme::tooltip(
                pb_resp,
                "Live playback audio & subtitle tracks (does not change exported tracks)",
                None,
            );

            // Playback Speed dropdown
            let spd = view.playback.speed;
            let spd_lbl = format!("{spd:.1}×");
            let spd_resp = theme::select_dropdown(
                ui,
                theme::DropdownOpts::new("vmax_play_speed", 52.0, &spd_lbl)
                    .height(row_h)
                    .popup_min_w(92.0)
                    .enabled(has_media)
                    .open_above(true),
                |ui| {
                    for s in [0.5_f64, 1.0, 1.5, 2.0] {
                        let lbl = format!("{s:.1}×");
                        if theme::dropdown_option(ui, &lbl, (spd - s).abs() < 0.01) {
                            actions.push(TransportAction::SetSpeed(s));
                        }
                    }
                },
            );
            theme::tooltip(spd_resp, "Playback speed", None);

            // Slim Volume Slider (auto-hidden below 700 px)
            if !ultra_compact {
                let mut vol = if view.playback.muted {
                    0.0
                } else {
                    view.playback.volume.clamp(0.0, 100.0)
                };
                let vol_resp = theme::slider_f64(ui, &mut vol, 0.0..=100.0, 56.0, row_h, has_media);
                if vol_resp.changed() {
                    actions.push(TransportAction::SetVolume(vol));
                }
                theme::tooltip(
                    vol_resp,
                    &format!(
                        "Playback volume ({:.0}%)",
                        view.playback.volume.clamp(0.0, 100.0)
                    ),
                    None,
                );
            }

            // Mute toggle button
            let vol_icon = if view.playback.muted || view.playback.volume <= 0.1 {
                Icon::Mute
            } else {
                Icon::Speaker
            };
            if theme::toggle_icon_button(
                ui,
                vol_icon,
                Vec2::splat(row_h),
                view.playback.muted,
                has_media,
                "Mute / unmute",
                Some("Shift+M"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::ToggleMute));
            }
        },
    );

    actions
}

/// Render the 40 px Full-Width Lean Timeline Edit Dock directly below the Dual-Scale Timeline
/// (flush 28 px Option B controls with `Keep | Cut`, `Mark In/Out`, `Split/Merge/Delete`,
/// `< KF >`, `Preview All`, and Timeline Zoom).
pub fn show_lean_edit_dock(ui: &mut egui::Ui, view: &TransportView<'_>) -> Vec<TransportAction> {
    let mut actions = Vec::new();
    let has_media = view.has_media;
    let total_w = ui.available_width().max(760.0);
    let row_h = theme::BTN_H_LG; // 28 px flush Option B controls

    let compact = total_w < 1080.0;
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, row_h), egui::Sense::hover());
    let center_cluster_w = if compact { 342.0_f32 } else { 404.0_f32 };
    let wing_w = ((total_w - center_cluster_w) * 0.5).max(160.0);

    let left_rect = Rect::from_min_size(bar_rect.min, Vec2::new(wing_w, row_h));
    let center_rect = Rect::from_center_size(bar_rect.center(), Vec2::new(center_cluster_w, row_h));
    let right_rect = Rect::from_min_size(
        Pos2::new(bar_rect.right() - wing_w, bar_rect.top()),
        Vec2::new(wing_w, row_h),
    );

    // LEFT ZONE: Keep | Cut Segmented Switch + Mark In / Mark Out
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(left_rect));
            ui.spacing_mut().item_spacing.x = if compact { 4.0 } else { 6.0 };
            ui.spacing_mut().interact_size.y = row_h;

            let is_cut = view.cut_mode == CutMode::Cut;
            if let Some(new_is_cut) = theme::segmented_mode_toggle(ui, is_cut, row_h, has_media) {
                let next_mode = if new_is_cut {
                    CutMode::Cut
                } else {
                    CutMode::Keep
                };
                actions.push(TransportAction::SetCutMode(next_mode));
            }

            theme::divider_v(ui, row_h);

            let (in_lbl, in_w) = if compact {
                ("In", 56.0)
            } else {
                ("Mark In", 84.0)
            };
            let in_r = theme::icon_label_button_fixed_h(
                ui,
                Icon::MarkIn,
                in_lbl,
                in_w,
                row_h,
                view.has_pending_in,
                has_media,
            );
            if theme::tooltip(in_r, "Mark In", Some("I")).clicked() {
                actions.push(TransportAction::Shortcut(ShortcutAction::MarkIn));
            }

            let (out_lbl, out_w) = if compact {
                ("Out", 62.0)
            } else {
                ("Mark Out", 88.0)
            };
            let out_r = theme::icon_label_button_fixed_h(
                ui,
                Icon::MarkOut,
                out_lbl,
                out_w,
                row_h,
                false,
                has_media && view.has_pending_in,
            );
            if theme::tooltip(out_r, "Mark Out", Some("O")).clicked() {
                actions.push(TransportAction::Shortcut(ShortcutAction::MarkOut));
            }
        },
    );

    // CENTER ZONE: Split · Join · Delete · Trim Focus · Preview all
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(center_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(center_rect));
            ui.spacing_mut().item_spacing.x = if compact { 4.0 } else { 5.0 };
            ui.spacing_mut().interact_size.y = row_h;

            let split_r = theme::icon_label_button_h(
                ui,
                Icon::Split,
                "Split",
                row_h,
                false,
                false,
                has_media && view.can_split,
            );
            if theme::tooltip(split_r, "Split at playhead", Some("S")).clicked() {
                actions.push(TransportAction::Shortcut(ShortcutAction::SplitAtPlayhead));
            }

            let join_tip = if view.join_has_gap {
                "Join selected segments (bridges gap)"
            } else {
                "Join selected segments"
            };
            let merge_r = theme::icon_label_button_h(
                ui,
                Icon::Merge,
                "Join",
                row_h,
                false,
                false,
                has_media && view.can_merge,
            );
            if theme::tooltip(merge_r, join_tip, Some("M")).clicked() {
                actions.push(TransportAction::Shortcut(ShortcutAction::MergeSelected));
            }

            if theme::toggle_icon_button(
                ui,
                Icon::Trash,
                Vec2::splat(row_h),
                false,
                has_media && view.has_selection,
                "Delete selected segments",
                Some("Del"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::DeleteSelected));
            }

            theme::divider_v(ui, row_h);

            let trim_lbl = if compact { "Trim" } else { "Trim Focus" };
            let trim_r = theme::icon_label_button_h(
                ui,
                Icon::Columns,
                trim_lbl,
                row_h,
                view.trim_focus_active,
                false,
                has_media,
            );
            if theme::tooltip(
                trim_r,
                "Toggle 2-Up Outgoing/Incoming Trim Focus viewer",
                Some("T"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::ToggleTrimFocus));
            }

            let preview_lbl = if view.preview_active {
                "Previewing"
            } else if compact {
                "Preview"
            } else {
                "Preview all"
            };
            let prev_r = theme::icon_label_button_h(
                ui,
                Icon::PreviewAll,
                preview_lbl,
                row_h,
                view.preview_active,
                false,
                has_media,
            );
            if theme::tooltip(
                prev_r,
                "Preview all active export segments in sequence",
                Some("F5"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::PreviewAll));
            }
        },
    );

    // RIGHT ZONE: Zoom Out · Zoom Level · Zoom In · Fit (RTL layout)
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(right_rect));
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.spacing_mut().interact_size.y = row_h;

            let fit_r = theme::tonal_button_enabled(ui, "Fit", row_h, has_media);
            if theme::tooltip(
                fit_r,
                "Reset zoom / fit (Shift+Z to toggle)",
                Some("Ctrl+0"),
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::ZoomReset));
            }

            if theme::toggle_icon_button(
                ui,
                Icon::ZoomIn,
                Vec2::splat(row_h),
                false,
                has_media,
                "Zoom in",
                Some("="),
            )
            .clicked()
            {
                actions.push(TransportAction::ZoomBy(1.35));
            }

            let zoom_lbl = ui.add_sized(
                Vec2::new(40.0, row_h),
                egui::Label::new(
                    egui::RichText::new(format!("{:.1}×", view.zoom))
                        .monospace()
                        .small()
                        .color(theme::TEXT_SECONDARY),
                ),
            );
            theme::tooltip(zoom_lbl, "Timeline zoom level", None);

            if theme::toggle_icon_button(
                ui,
                Icon::ZoomOut,
                Vec2::splat(row_h),
                false,
                has_media,
                "Zoom out",
                Some("-"),
            )
            .clicked()
            {
                actions.push(TransportAction::ZoomBy(0.75));
            }
        },
    );

    actions
}
