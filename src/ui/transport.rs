//! Single-row 3-zone Bottom Transport, Marking & Export Bar (sits directly below the Dual-Scale Timeline):
//! - Left Zone: Fixed-width Timecode / Duration + Frame badge + Timeline Zoom controls
//! - Center Zone: Prev/Next KF + Skip/Step/Play + Mark In / Out
//! - Right Zone: Keep/Cut Mode + Speed + Mute + Audio/Sub Preview Tracks + Snapshot + Export

use egui::{CornerRadius, Stroke, Vec2};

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
    let row_h = 28.0;

    // Allocate non-overlapping exact widths so Left, Center, and Right never collide at 1280px+
    let left_w = 374.0_f32.min(total_w * 0.31);
    let right_w = 486.0_f32.min(total_w * 0.40);
    let center_w = (total_w - left_w - right_w).max(280.0);

    ui.allocate_ui_with_layout(
        Vec2::new(total_w, row_h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = 26.0;
            ui.spacing_mut().button_padding = Vec2::new(6.0, 3.0);

            // LEFT ZONE: Timecode / Duration + Frame + Zoom
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(left_w);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.spacing_mut().interact_size.y = 26.0;
                    theme::fixed_mono_badge(
                        ui,
                        &format_timecode(view.effective_t, true),
                        98.0,
                        26.0,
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
                        26.0,
                    );

                    ui.separator();

                    if theme::icon_button(
                        ui,
                        Icon::ZoomOut,
                        Vec2::splat(24.0),
                        false,
                        has_media,
                        "Zoom Out (Ctrl+-)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::ZoomBy(0.75));
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.1}×", view.zoom))
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    )
                    .on_hover_text("Timeline zoom level");
                    if theme::icon_button(
                        ui,
                        Icon::ZoomIn,
                        Vec2::splat(24.0),
                        false,
                        has_media,
                        "Zoom In on Playhead (Ctrl++)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::ZoomBy(1.35));
                    }
                    if ui
                        .add_enabled(
                            has_media,
                            egui::Button::new(egui::RichText::new("Fit").small())
                                .min_size(Vec2::new(30.0, 26.0)),
                        )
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
                    ui.spacing_mut().interact_size.y = 26.0;
                    let cluster_w = 320.0_f32;
                    let pad = ((center_w - cluster_w) * 0.5).max(4.0);
                    ui.add_space(pad);

                    if theme::icon_button(
                        ui,
                        Icon::PrevCut,
                        Vec2::splat(26.0),
                        false,
                        has_media,
                        "Prev Keyframe (Alt+Left · on-demand local query)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::PrevKeyframe));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::SkipBack,
                        Vec2::splat(26.0),
                        false,
                        has_media,
                        "Seek -5s (Left)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::SeekRelative(-5)));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::StepBack,
                        Vec2::splat(26.0),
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
                        Vec2::new(36.0, 26.0),
                        has_media,
                        has_media,
                        "Play / Pause (Space)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::TogglePlay));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::StepFwd,
                        Vec2::splat(26.0),
                        false,
                        has_media,
                        "Next Frame (.)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::StepForward));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::SkipFwd,
                        Vec2::splat(26.0),
                        false,
                        has_media,
                        "Seek +5s (Right)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::SeekRelative(5)));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::NextCut,
                        Vec2::splat(26.0),
                        false,
                        has_media,
                        "Next Keyframe (Alt+Right · on-demand local query)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::NextKeyframe));
                    }

                    ui.separator();

                    if theme::icon_label_button(
                        ui,
                        Icon::MarkIn,
                        "In",
                        view.has_pending_in,
                        false,
                        has_media,
                    )
                    .on_hover_text("Mark In (I)")
                    .clicked()
                    {
                        actions.push(TransportAction::Shortcut(ShortcutAction::MarkIn));
                    }
                    if theme::icon_label_button(
                        ui,
                        Icon::MarkOut,
                        "Out",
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

            // RIGHT ZONE: Pinned flush to right window edge (zero unused dead space)
            let rem_w = ui.available_width().max(right_w);
            ui.allocate_ui_with_layout(
                Vec2::new(rem_w, row_h),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.set_min_width(rem_w);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.spacing_mut().interact_size.y = 26.0;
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
                    if theme::icon_label_button(
                        ui,
                        Icon::Export,
                        &export_lbl,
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
                        Vec2::splat(26.0),
                        false,
                        has_media,
                        "Quick Snapshot (F12)",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::QuickSnapshot);
                    }

                    let mut sub_sel = view.selected_sub_track;
                    let sub_label = if view.media.is_none() {
                        "Sub: None".to_string()
                    } else {
                        sub_sel
                            .map(|id| format!("Sub #{id}"))
                            .unwrap_or_else(|| "Sub: Off".to_string())
                    };
                    ui.add_enabled_ui(view.media.is_some(), |ui| {
                        egui::ComboBox::from_id_salt("vmax_sub_track")
                            .width(74.0)
                            .selected_text(sub_label)
                            .show_ui(ui, |ui| {
                                if ui.selectable_value(&mut sub_sel, None, "Off").changed() {
                                    actions.push(TransportAction::SetSubTrack(None));
                                }
                                if let Some(media) = view.media {
                                    for t in
                                        media.tracks.iter().filter(|t| t.codec_type == "subtitle")
                                    {
                                        let id = Some(t.track_id as i64);
                                        let lbl = format!(
                                            "#{} {} ({})",
                                            t.track_id, t.language, t.codec_name
                                        );
                                        if ui.selectable_value(&mut sub_sel, id, lbl).changed() {
                                            actions.push(TransportAction::SetSubTrack(id));
                                        }
                                    }
                                }
                            });
                    });

                    let mut aud_sel = view.selected_audio_track;
                    let audio_label = if view.media.is_none() {
                        "Aud: None".to_string()
                    } else {
                        aud_sel
                            .map(|id| format!("Aud #{id}"))
                            .unwrap_or_else(|| "Aud: Off".to_string())
                    };
                    ui.add_enabled_ui(view.media.is_some(), |ui| {
                        egui::ComboBox::from_id_salt("vmax_audio_track")
                            .width(74.0)
                            .selected_text(audio_label)
                            .show_ui(ui, |ui| {
                                if ui.selectable_value(&mut aud_sel, None, "Off").changed() {
                                    actions.push(TransportAction::SetAudioTrack(None));
                                }
                                if let Some(media) = view.media {
                                    for t in media.tracks.iter().filter(|t| t.codec_type == "audio")
                                    {
                                        let id = Some(t.track_id as i64);
                                        let lbl = format!(
                                            "#{} {} ({})",
                                            t.track_id, t.language, t.codec_name
                                        );
                                        if ui.selectable_value(&mut aud_sel, id, lbl).changed() {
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
                        Vec2::splat(26.0),
                        view.playback.muted,
                        has_media,
                        "Toggle Mute",
                    )
                    .clicked()
                    {
                        actions.push(TransportAction::ToggleMute);
                    }

                    let mut spd = view.playback.speed;
                    ui.add_enabled_ui(has_media, |ui| {
                        egui::ComboBox::from_id_salt("vmax_play_speed")
                            .width(70.0)
                            .selected_text(format!("Spd {spd:.1}×"))
                            .show_ui(ui, |ui| {
                                for s in [0.5_f64, 1.0, 1.5, 2.0] {
                                    let lbl = format!("{s:.1}×");
                                    if ui.selectable_value(&mut spd, s, lbl).changed() {
                                        actions.push(TransportAction::SetSpeed(s));
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Playback speed");
                    });

                    let is_cut = view.cut_mode == CutMode::Cut;
                    let mode_btn = egui::Button::new(
                        egui::RichText::new(if is_cut { "Cut ×" } else { "Keep" })
                            .small()
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(if is_cut {
                        theme::CUT_DANGER_FILL
                    } else {
                        theme::BG_CONTROL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if is_cut {
                            theme::CUT_DANGER
                        } else {
                            theme::BORDER_STRONG
                        },
                    ))
                    .corner_radius(CornerRadius::same(5));
                    if ui
                        .add_sized(Vec2::new(66.0, 26.0), mode_btn)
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
