//! Zero-Shift 3-Column Transport Deck + Timeline Editing & Zoom Bar module.
//! Emits typed `TransportAction`s matching the `SidebarAction` / `TimelineAction` seam.

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Vec2};

use crate::config::TimelineScrollMode;
use crate::core::models::{CutMode, MediaInfo};
use crate::core::timecode::{format_timecode, seconds_to_frame};
use crate::player::mpv_engine::PlaybackSnapshot;
use crate::theme::{self, Icon};
use crate::ui::shortcuts::ShortcutAction;
use crate::ui::timeline::TimelineState;

/// Read-only view snapshot required to render Row 1 (Transport) and Row 2 (Edit & Zoom).
pub struct TransportView<'a> {
    pub has_media: bool,
    pub effective_t: f64,
    pub duration: f64,
    pub fps: f64,
    pub playback: &'a PlaybackSnapshot,
    pub media: Option<&'a MediaInfo>,
    pub loop_clip: bool,
    pub selected_audio_track: Option<i64>,
    pub selected_sub_track: Option<i64>,
    pub has_pending_in: bool,
    pub selected_count: usize,
    pub snap_keyframes: bool,
    pub cut_mode: CutMode,
    pub scroll_mode: TimelineScrollMode,
    pub zoom: f32,
}

/// Typed actions emitted by the Transport Deck and Timeline Editing & Zoom Bar.
#[derive(Debug, Clone)]
pub enum TransportAction {
    Shortcut(ShortcutAction),
    ToggleLoop,
    SetSpeed(f64),
    SetVolume(f64),
    ToggleMute,
    SetAudioTrack(Option<i64>),
    SetSubTrack(Option<i64>),
    SplitSelected,
    MergeSelected,
    DeleteSelected,
    ToggleSnap,
    SetCutMode(CutMode),
    CycleScrollMode,
    ZoomReset,
    ZoomBy(f32),
    SetZoom(f32),
}

/// Render Row 1 (3-column zero-shift transport) and Row 2 (editing & zoom bar) inside the bottom dock.
pub fn show_transport_and_edit_bar(
    ui: &mut egui::Ui,
    view: &TransportView<'_>,
) -> Vec<TransportAction> {
    let mut actions = Vec::new();
    let has_media = view.has_media;

    // ROW 1: True 3-Column Centered Transport Deck (Zero Layout Shift)
    let (row_rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(200.0), 32.0),
        Sense::hover(),
    );
    let left_w = 308.0_f32.min(row_rect.width() * 0.35);
    let right_w = 296.0_f32.min(row_rect.width() * 0.34);
    let center_w = 344.0_f32;

    let left_rect = Rect::from_min_size(row_rect.min, Vec2::new(left_w, row_rect.height()));
    let right_rect = Rect::from_min_size(
        Pos2::new(row_rect.right() - right_w, row_rect.top()),
        Vec2::new(right_w, row_rect.height()),
    );
    let center_x_min = (row_rect.center().x - center_w * 0.5).max(left_rect.right() + 4.0);
    let center_x_max = (center_x_min + center_w).min(right_rect.left() - 4.0);
    let center_rect = Rect::from_min_max(
        Pos2::new(center_x_min, row_rect.top()),
        Pos2::new(center_x_max.max(center_x_min + 40.0), row_rect.bottom()),
    );

    // Left Zone: Fixed-width Timecode + Fixed-width Duration + Fixed-width Frame badge
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            theme::fixed_mono_badge(
                ui,
                &format_timecode(view.effective_t, true),
                theme::TIMECODE_BOX_W,
                28.0,
                theme::BG_CANVAS,
                theme::TEXT_PRIMARY,
                true,
            );
            let (dur_rect, _) =
                ui.allocate_exact_size(Vec2::new(theme::DURATION_TEXT_W, 28.0), Sense::hover());
            ui.painter().text(
                Pos2::new(dur_rect.left() + 2.0, dur_rect.center().y),
                Align2::LEFT_CENTER,
                format!("/ {}", format_timecode(view.duration, true)),
                FontId::monospace(11.5),
                theme::TEXT_SECONDARY,
            );
            theme::fixed_frame_badge(
                ui,
                seconds_to_frame(view.effective_t, view.fps),
                theme::FRAME_BADGE_W,
                28.0,
            );
        },
    );

    // Center Zone: Pinned Play/Transport cluster
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(center_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if theme::icon_button(
                ui,
                Icon::PrevCut,
                Vec2::splat(30.0),
                false,
                has_media,
                "Prev Boundary (Ctrl+Left)",
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::PrevBoundary));
            }
            if theme::icon_button(
                ui,
                Icon::SkipBack,
                Vec2::splat(30.0),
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
                Vec2::splat(30.0),
                false,
                has_media,
                "Step Back 1 Frame (,)",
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
                Vec2::new(42.0, 30.0),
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
                Vec2::splat(30.0),
                false,
                has_media,
                "Step Forward 1 Frame (.)",
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::StepForward));
            }
            if theme::icon_button(
                ui,
                Icon::SkipFwd,
                Vec2::splat(30.0),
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
                Vec2::splat(30.0),
                false,
                has_media,
                "Next Boundary (Ctrl+Right)",
            )
            .clicked()
            {
                actions.push(TransportAction::Shortcut(ShortcutAction::NextBoundary));
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);

            let loop_tip = if view.loop_clip {
                "Loop Selected Clip: On"
            } else {
                "Loop Selected Clip: Off"
            };
            if theme::toggle_icon_button(
                ui,
                Icon::Loop,
                Vec2::splat(30.0),
                view.loop_clip,
                has_media,
                loop_tip,
            )
            .clicked()
            {
                actions.push(TransportAction::ToggleLoop);
            }
            let speed_label = format!("{:.1}x", view.playback.speed);
            ui.add_enabled_ui(has_media, |ui| {
                egui::ComboBox::from_id_salt("vmax_shuttle_speed")
                    .width(theme::SPEED_COMBO_W)
                    .selected_text(speed_label)
                    .show_ui(ui, |ui| {
                        for spd in [0.5_f64, 1.0, 1.5, 2.0, 4.0] {
                            let selected = (view.playback.speed - spd).abs() < 0.05;
                            if ui
                                .selectable_label(selected, format!("{spd:.1}x"))
                                .clicked()
                            {
                                actions.push(TransportAction::SetSpeed(spd));
                            }
                        }
                    });
            });
        },
    );

    // Right Zone: Always-present Audio/Sub track selectors + Speaker + Volume slider
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().slider_width = 72.0;
            let mut vol = view.playback.volume as f32;
            if ui
                .add_enabled(
                    has_media,
                    egui::Slider::new(&mut vol, 0.0..=150.0).show_value(false),
                )
                .changed()
            {
                actions.push(TransportAction::SetVolume(f64::from(vol)));
            }
            let spk = if view.playback.muted || view.playback.volume <= 0.1 {
                Icon::Mute
            } else {
                Icon::Speaker
            };
            let mute_tip = if view.playback.muted {
                "Unmute"
            } else {
                "Mute"
            };
            if theme::toggle_icon_button(
                ui,
                spk,
                Vec2::splat(30.0),
                view.playback.muted,
                has_media,
                mute_tip,
            )
            .clicked()
            {
                actions.push(TransportAction::ToggleMute);
            }

            let mut sub_sel = view.selected_sub_track;
            let sub_label = if view.media.is_none() {
                "Sub: --".to_string()
            } else {
                sub_sel
                    .map(|id| format!("Sub #{id}"))
                    .unwrap_or_else(|| "Sub: Off".to_string())
            };
            ui.add_enabled_ui(view.media.is_some(), |ui| {
                egui::ComboBox::from_id_salt("vmax_sub_track")
                    .width(theme::TRACK_COMBO_W)
                    .selected_text(sub_label)
                    .show_ui(ui, |ui| {
                        if ui.selectable_value(&mut sub_sel, None, "Off").changed() {
                            actions.push(TransportAction::SetSubTrack(None));
                        }
                        if let Some(media) = view.media {
                            for t in media.tracks.iter().filter(|t| t.codec_type == "subtitle") {
                                let id = Some(t.track_id as i64);
                                let lbl =
                                    format!("#{} {} ({})", t.track_id, t.language, t.codec_name);
                                if ui.selectable_value(&mut sub_sel, id, lbl).changed() {
                                    actions.push(TransportAction::SetSubTrack(id));
                                }
                            }
                        }
                    });
            });

            let mut aud_sel = view.selected_audio_track;
            let audio_label = if view.media.is_none() {
                "Aud: --".to_string()
            } else {
                aud_sel
                    .map(|id| format!("Aud #{id}"))
                    .unwrap_or_else(|| "Aud: Off".to_string())
            };
            ui.add_enabled_ui(view.media.is_some(), |ui| {
                egui::ComboBox::from_id_salt("vmax_audio_track")
                    .width(theme::TRACK_COMBO_W)
                    .selected_text(audio_label)
                    .show_ui(ui, |ui| {
                        if ui.selectable_value(&mut aud_sel, None, "Off").changed() {
                            actions.push(TransportAction::SetAudioTrack(None));
                        }
                        if let Some(media) = view.media {
                            for t in media.tracks.iter().filter(|t| t.codec_type == "audio") {
                                let id = Some(t.track_id as i64);
                                let lbl =
                                    format!("#{} {} ({})", t.track_id, t.language, t.codec_name);
                                if ui.selectable_value(&mut aud_sel, id, lbl).changed() {
                                    actions.push(TransportAction::SetAudioTrack(id));
                                }
                            }
                        }
                    });
            });
        },
    );

    ui.add_space(4.0);

    // ROW 2: Dedicated Timeline Editing & Zoom Bar
    ui.horizontal(|ui| {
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
        if theme::icon_label_button(
            ui,
            Icon::Split,
            "Split",
            false,
            false,
            view.selected_count == 1,
        )
        .on_hover_text("Split Clip at Playhead (S)")
        .clicked()
        {
            actions.push(TransportAction::SplitSelected);
        }
        if theme::icon_label_button(
            ui,
            Icon::Merge,
            "Merge",
            false,
            false,
            view.selected_count >= 2,
        )
        .on_hover_text("Merge Selected Clips (M)")
        .clicked()
        {
            actions.push(TransportAction::MergeSelected);
        }
        if theme::icon_button(
            ui,
            Icon::Trash,
            Vec2::splat(30.0),
            false,
            view.selected_count > 0,
            "Delete Selected Clip (Del)",
        )
        .clicked()
        {
            actions.push(TransportAction::DeleteSelected);
        }

        ui.separator();

        let snap_tip = if view.snap_keyframes {
            "Snap In to Keyframes: On (K)"
        } else {
            "Snap In to Keyframes: Off (K)"
        };
        if theme::icon_label_button(
            ui,
            Icon::Snap,
            "Snap",
            view.snap_keyframes,
            false,
            has_media,
        )
        .on_hover_text(snap_tip)
        .clicked()
        {
            actions.push(TransportAction::ToggleSnap);
        }

        let is_cut = view.cut_mode == CutMode::Cut;
        let mode_btn = egui::Button::new(
            egui::RichText::new(if is_cut { "Cut Mode" } else { "Keep Mode" })
                .color(theme::TEXT_PRIMARY),
        )
        .fill(if is_cut {
            theme::CUT_DANGER_FILL
        } else {
            theme::BG_CONTROL
        })
        .corner_radius(CornerRadius::same(6));
        if ui
            .add_sized(Vec2::new(theme::MODE_TOGGLE_W, 30.0), mode_btn)
            .on_hover_text("Toggle Keep Mode vs. Cut Mode")
            .clicked()
        {
            actions.push(TransportAction::SetCutMode(if is_cut {
                CutMode::Keep
            } else {
                CutMode::Cut
            }));
        }

        ui.separator();

        let sm = view.scroll_mode;
        let scroll_tip = format!(
            "Timeline Follow: {} (click to cycle Paged / Smooth / Off)",
            sm.label()
        );
        if theme::icon_label_button_fixed(
            ui,
            Icon::AutoScroll,
            sm.short_label(),
            theme::SCROLL_MODE_W,
            sm != TimelineScrollMode::Off,
            has_media,
        )
        .on_hover_text(scroll_tip)
        .clicked()
        {
            actions.push(TransportAction::CycleScrollMode);
        }

        let max_zoom = TimelineState::max_zoom_for(view.duration);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_sized(Vec2::new(38.0, 30.0), egui::Button::new("Fit"))
                .on_hover_text("Reset Zoom (Ctrl+0)")
                .clicked()
            {
                actions.push(TransportAction::ZoomReset);
            }
            if theme::icon_button(
                ui,
                Icon::ZoomIn,
                Vec2::splat(30.0),
                false,
                has_media,
                "Zoom In on Playhead (Ctrl++)",
            )
            .clicked()
            {
                actions.push(TransportAction::ZoomBy(1.25));
            }
            let mut zoom_val = view.zoom.clamp(1.0, max_zoom);
            if ui
                .add_enabled(
                    has_media,
                    egui::Slider::new(&mut zoom_val, 1.0..=max_zoom)
                        .logarithmic(true)
                        .show_value(false),
                )
                .changed()
            {
                actions.push(TransportAction::SetZoom(zoom_val));
            }
            if theme::icon_button(
                ui,
                Icon::ZoomOut,
                Vec2::splat(30.0),
                false,
                has_media,
                "Zoom Out on Playhead (Ctrl+-)",
            )
            .clicked()
            {
                actions.push(TransportAction::ZoomBy(0.8));
            }
        });
    });

    actions
}
