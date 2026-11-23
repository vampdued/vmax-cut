//! Single-row 3-zone Bottom Transport, Marking & Export Bar (sits directly below the Dual-Scale Timeline):
//! - Left Zone: Fixed-width Timecode / Duration + Frame badge + Timeline Zoom controls
//! - Center Zone: Prev/Next KF + Skip/Step/Play + Mark In / Out
//! - Right Zone: Keep/Cut Mode + Speed + Mute + Audio/Sub Preview Tracks + Snapshot + Export

use egui::{Align2, CornerRadius, FontId, Pos2, Sense, Stroke, Vec2};

use crate::core::models::{CutMode, MediaInfo};
use crate::core::timecode::{format_timecode, seconds_to_frame};
use crate::player::mpv_engine::PlaybackSnapshot;
use crate::theme::{self, Icon};
use crate::ui::shortcuts::ShortcutAction;

/// Read-only view snapshot for the single bottom transport & export row.
pub struct TransportView<'a> {
    pub has_media: bool,
    pub can_export: bool,
    pub checked_export_count: usize,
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
}

/// Typed actions emitted by the Bottom Transport & Export Bar.
#[derive(Debug, Clone)]
pub enum TransportAction {
    Shortcut(ShortcutAction),
    SetAudioTrack(Option<i64>),
    SetSubTrack(Option<i64>),
    SetCutMode(CutMode),
    ToggleMute,
    SetSpeed(f64),
    ZoomReset,
    ZoomBy(f32),
    QuickSnapshot,
    OpenExportModal,
}

/// Render the balanced, collision-free bottom transport, marking, preview-track, and Export bar.
pub fn show_transport_and_edit_bar(
    ui: &mut egui::Ui,
    view: &TransportView<'_>,
) -> Vec<TransportAction> {
    let mut actions = Vec::new();
    let has_media = view.has_media;
    let total_w = ui.available_width().max(800.0);
    let row_h = theme::BTN_H_LG;

    // Allocate non-overlapping exact widths strictly summing to <= total_w so Export never clips
    let left_w = 368.0_f32.min(total_w * 0.31);
    let target_right_w = 472.0_f32.min(total_w * 0.41);
    let center_w = (total_w - left_w - target_right_w).max(268.0);
    let right_w = (total_w - left_w - center_w).max(220.0);

    ui.allocate_ui_with_layout(
        Vec2::new(total_w, row_h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = theme::BTN_H_LG;
            ui.spacing_mut().button_padding = Vec2::new(6.0, 3.0);

            // LEFT ZONE: Timecode / Duration + Frame + Zoom
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(left_w);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.spacing_mut().interact_size.y = theme::BTN_H_LG;
                    theme::fixed_mono_badge(
                        ui,
                        &format_timecode(view.effective_t, true),
                        theme::TIMECODE_BOX_W,
                        theme::BTN_H_LG,
                        theme::BG_CANVAS,
                        theme::TEXT_PRIMARY,
                        true,
                    );
                    ui.label(
                        egui::RichText::new(format!("/ {}", format_timecode(view.duration, false)))
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    theme::fixed_frame_badge(
                        ui,
                        seconds_to_frame(view.effective_t, view.fps),
                        theme::FRAME_BADGE_W,
                        theme::BTN_H_LG,
                    );

                    ui.separator();

                    if theme::toggle_icon_button(
                        ui,
                        Icon::ZoomOut,
                        Vec2::splat(theme::BTN_H_MD),
                        false,
                        has_media,
                        "Zoom Out (Ctrl+-)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::ZoomBy(0.75));
                    }
                    ui.add_sized(
                        Vec2::new(44.0, theme::BTN_H_MD),
                        egui::Label::new(
                            egui::RichText::new(format!("{:.1}×", view.zoom))
                                .monospace()
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        ),
                    )
                    .on_hover_text("Timeline zoom level");
                    if theme::toggle_icon_button(
                        ui,
                        Icon::ZoomIn,
                        Vec2::splat(theme::BTN_H_MD),
                        false,
                        has_media,
                        "Zoom In on Playhead (Ctrl++)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::ZoomBy(1.35));
                    }
                    if ui
                        .add_enabled_ui(has_media, |ui| {
                            theme::tonal_button(ui, "Fit", theme::BTN_H_MD)
                        })
                        .inner
                        .on_hover_text("Reset Zoom / Fit (Ctrl+0)")
                        .clicked()
                    {
                        actions.push(TransportAction::ZoomReset);
                    }
                },
            );

            // CENTER ZONE: Centered Playback + Mark In / Out
            ui.allocate_ui_with_layout(
                Vec2::new(center_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(center_w);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().interact_size.y = theme::BTN_H_LG;
                    let cluster_w = 326.0_f32;
                    let pad = ((center_w - cluster_w) * 0.5).max(4.0);
                    ui.add_space(pad);

                    if theme::toggle_icon_button(
                        ui,
                        Icon::PrevCut,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Prev Keyframe (Alt+Left · on-demand local query)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::PrevKeyframe));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::SkipBack,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Seek -5s (Left)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::SeekRelative(-5)));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::StepBack,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Prev Frame (,)",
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
                        Vec2::new(38.0, theme::BTN_H_LG),
                        has_media,
                        has_media,
                        "Play / Pause (Space)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::TogglePlay));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::StepFwd,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Next Frame (.)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::StepForward));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::SkipFwd,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Seek +5s (Right)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::SeekRelative(5)));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::NextCut,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Next Keyframe (Alt+Right · on-demand local query)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::NextKeyframe));
                    }

                    ui.separator();

                    if theme::icon_label_button_h(
                        ui,
                        Icon::MarkIn,
                        "In",
                        theme::BTN_H_LG,
                        view.has_pending_in,
                        false,
                        has_media,
                    )
                    .on_hover_text("Mark In (I)")
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::MarkIn));
                    }
                    if theme::icon_label_button_h(
                        ui,
                        Icon::MarkOut,
                        "Out",
                        theme::BTN_H_LG,
                        false,
                        false,
                        has_media && view.has_pending_in,
                    )
                    .on_hover_text("Mark Out (O)")
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::MarkOut));
                    }
                },
            );

            // RIGHT ZONE: Pinned flush to right window edge
            let rem_w = ui.available_width().min(right_w).max(200.0);
            ui.allocate_ui_with_layout(
                Vec2::new(rem_w, row_h),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(rem_w);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.spacing_mut().interact_size.y = theme::BTN_H_LG;
                    ui.spacing_mut().button_padding = Vec2::new(6.0, 3.0);

                    let export_lbl = if view.checked_export_count > 0 {
                        format!("Export {}", view.checked_export_count)
                    } else {
                        "Export".to_string()
                    };
                    let exp_tip = if view.can_export {
                        "Export Media (Ctrl+E)".to_string()
                    } else {
                        "Select at least one segment to export".to_string()
                    };
                    if theme::icon_label_button_h(
                        ui,
                        Icon::Export,
                        &export_lbl,
                        theme::BTN_H_LG,
                        false,
                        true,
                        view.can_export,
                    )
                    .on_hover_text(exp_tip.clone())
                    .on_disabled_hover_text(exp_tip)
                    .clicked()
                    {
                        actions.push(TransportAction::OpenExportModal);
                    }

                    if theme::toggle_icon_button(
                        ui,
                        Icon::Camera,
                        Vec2::splat(theme::BTN_H_LG),
                        false,
                        has_media,
                        "Quick Snapshot (F12)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::QuickSnapshot);
                    }

                    let sub_sel = view.selected_sub_track;
                    let sub_label = if let Some(media) = view.media {
                        if let Some(sel_id) = sub_sel {
                            let disp = media
                                .tracks
                                .iter()
                                .filter(|t| t.codec_type == "subtitle")
                                .position(|t| t.track_id as i64 == sel_id)
                                .map(|i| i + 1)
                                .unwrap_or(1);
                            format!("Sub {disp}")
                        } else {
                            "Sub: Off".to_string()
                        }
                    } else {
                        "Sub: None".to_string()
                    };
                    ui.add_enabled_ui(view.media.is_some(), |ui| {
                        egui::ComboBox::from_id_salt("vmax_sub_track")
                            .width(72.0)
                            .selected_text(sub_label)
                            .show_ui(ui, |ui| {
                                ui.set_min_width(156.0);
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
                                        let lbl = format!(
                                            "#{} {} ({})",
                                            idx + 1,
                                            t.language,
                                            t.codec_name
                                        );
                                        if theme::dropdown_option(ui, &lbl, sub_sel == id) {
                                            actions.push(TransportAction::SetSubTrack(id));
                                        }
                                    }
                                }
                            });
                    });

                    let aud_sel = view.selected_audio_track;
                    let audio_label = if let Some(media) = view.media {
                        if let Some(sel_id) = aud_sel {
                            let disp = media
                                .tracks
                                .iter()
                                .filter(|t| t.codec_type == "audio")
                                .position(|t| t.track_id as i64 == sel_id)
                                .map(|i| i + 1)
                                .unwrap_or(1);
                            format!("Audio {disp}")
                        } else {
                            "Audio: Off".to_string()
                        }
                    } else {
                        "Audio: None".to_string()
                    };
                    ui.add_enabled_ui(view.media.is_some(), |ui| {
                        egui::ComboBox::from_id_salt("vmax_audio_track")
                            .width(76.0)
                            .selected_text(audio_label)
                            .show_ui(ui, |ui| {
                                ui.set_min_width(156.0);
                                if theme::dropdown_option(ui, "Off", aud_sel.is_none()) {
                                    actions.push(TransportAction::SetAudioTrack(None));
                                }
                                if let Some(media) = view.media {
                                    for (idx, t) in media
                                        .tracks
                                        .iter()
                                        .filter(|t| t.codec_type == "audio")
                                        .enumerate()
                                    {
                                        let id = Some(t.track_id as i64);
                                        let lbl = format!(
                                            "#{} {} ({})",
                                            idx + 1,
                                            t.language,
                                            t.codec_name
                                        );
                                        if theme::dropdown_option(ui, &lbl, aud_sel == id) {
                                            actions.push(TransportAction::SetAudioTrack(id));
                                        }
                                    }
                                }
                            });
                    });

                    let vol_icon = if view.playback.muted || view.playback.volume <= 0.1 {
                        Icon::Mute
                    } else {
                        Icon::Speaker
                    };
                    if theme::toggle_icon_button(
                        ui,
                        vol_icon,
                        Vec2::splat(theme::BTN_H_LG),
                        view.playback.muted,
                        has_media,
                        "Toggle Mute",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::ToggleMute);
                    }

                    let spd = view.playback.speed;
                    ui.add_enabled_ui(has_media, |ui| {
                        egui::ComboBox::from_id_salt("vmax_play_speed")
                            .width(54.0)
                            .selected_text(format!("{spd:.1}×"))
                            .show_ui(ui, |ui| {
                                ui.set_min_width(92.0);
                                for s in [0.5_f64, 1.0, 1.5, 2.0] {
                                    let lbl = format!("{s:.1}×");
                                    if theme::dropdown_option(ui, &lbl, (spd - s).abs() < 0.01) {
                                        actions.push(TransportAction::SetSpeed(s));
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Playback speed");
                    });

                    // Keep / Cut mode toggle with crisp Phosphor icon
                    let is_cut = view.cut_mode == CutMode::Cut;
                    let (mode_rect, mode_resp) =
                        ui.allocate_exact_size(Vec2::new(68.0, theme::BTN_H_LG), Sense::click());
                    let mode_fill = if is_cut {
                        theme::CUT_DANGER_FILL
                    } else if mode_resp.hovered() {
                        theme::BG_CONTROL_HOVER
                    } else {
                        theme::BG_CONTROL
                    };
                    let mode_stroke = if is_cut {
                        theme::CUT_DANGER
                    } else if mode_resp.hovered() {
                        theme::BORDER_STRONG
                    } else {
                        theme::BORDER_SUBTLE
                    };
                    ui.painter().rect_filled(
                        mode_rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        mode_fill,
                    );
                    ui.painter().rect_stroke(
                        mode_rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        Stroke::new(1.0_f32, mode_stroke),
                        egui::StrokeKind::Inside,
                    );
                    let mode_icon = if is_cut { Icon::Prohibit } else { Icon::Check };
                    let mode_lbl = if is_cut { "Cut" } else { "Keep" };
                    ui.painter().text(
                        Pos2::new(mode_rect.left() + 15.0, mode_rect.center().y),
                        Align2::CENTER_CENTER,
                        mode_icon.glyph(),
                        theme::phosphor_font(13.5),
                        theme::TEXT_PRIMARY,
                    );
                    ui.painter().text(
                        Pos2::new(mode_rect.left() + 26.0, mode_rect.center().y),
                        Align2::LEFT_CENTER,
                        mode_lbl,
                        FontId::proportional(12.0),
                        theme::TEXT_PRIMARY,
                    );
                    if mode_resp
                        .on_hover_text("Toggle Keep Mode vs. Cut Mode")
                        .clicked()
                    {
                        actions.push(TransportAction::SetCutMode(if is_cut {
                            CutMode::Keep
                        } else {
                            CutMode::Cut
                        }));
                    }
                },
            );
        },
    );

    actions
}
