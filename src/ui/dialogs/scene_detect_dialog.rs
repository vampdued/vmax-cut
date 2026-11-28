//! Compact, zero-shift "Detect Scene Cuts" modal (ADR-0004 & ADR-0005).
//! Exposes Preset, Sensitivity, Min shot length, and Replace/Append upfront,
//! tucking flash suppression, fade/dissolve detection, keyframe snapping, and
//! default persistence inside a collapsible Advanced section.

use egui::Vec2;

use crate::config::{SceneDetectPreset, SceneDetectSettings};
use crate::theme::{self, DropdownOpts};

#[derive(Debug, Clone)]
pub struct SceneDetectModalState {
    pub open: bool,
    pub settings: SceneDetectSettings,
    pub remember_defaults: bool,
    pub advanced_open: bool,
}

impl SceneDetectModalState {
    pub fn from_defaults(defaults: &SceneDetectSettings, snap_keyframes: bool) -> Self {
        let mut settings = defaults.clone();
        settings.snap_to_keyframes = snap_keyframes;
        Self {
            open: false,
            settings,
            remember_defaults: false,
            advanced_open: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum SceneDetectDialogOutcome {
    None,
    Run {
        settings: SceneDetectSettings,
        remember_defaults: bool,
    },
}

pub fn show_scene_detect_dialog(
    ctx: &egui::Context,
    state: &mut SceneDetectModalState,
) -> SceneDetectDialogOutcome {
    if !state.open {
        return SceneDetectDialogOutcome::None;
    }

    let mut outcome = SceneDetectDialogOutcome::None;
    let mut keep_open = state.open;
    let mut cancel_clicked = false;
    let mut run_clicked = false;

    const MODAL_W: f32 = 468.0;
    const MODAL_H: f32 = 358.0;

    theme::modal_window(
        ctx,
        "vmax_scene_detect_modal",
        "Detect scene cuts",
        Vec2::new(MODAL_W, MODAL_H),
        true,
        &mut keep_open,
        |ui| {
            let body_w = MODAL_W - 28.0;
            let body_h = MODAL_H - 102.0;

            egui::ScrollArea::vertical()
                .max_height(body_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(body_w);
                    ui.spacing_mut().item_spacing.y = 10.0;

                    // 1. Preset
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            Vec2::new(136.0, theme::BTN_H_MD),
                            egui::Label::new(
                                egui::RichText::new("Preset")
                                    .size(13.0)
                                    .color(theme::TEXT_SECONDARY),
                            ),
                        );
                        let cur_label = state.settings.preset.label();
                        theme::select_dropdown(
                            ui,
                            DropdownOpts::new("vmax_scene_preset_dd", 220.0, cur_label),
                            |ui| {
                                for preset in [
                                    SceneDetectPreset::Balanced,
                                    SceneDetectPreset::Sensitive,
                                    SceneDetectPreset::Strict,
                                    SceneDetectPreset::Custom,
                                ] {
                                    let selected = state.settings.preset == preset;
                                    if theme::dropdown_option(ui, preset.label(), selected) {
                                        state.settings.apply_preset(preset);
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                }
                            },
                        );
                    });

                    // 2. Sensitivity (1..=100)
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            Vec2::new(136.0, theme::BTN_H_MD),
                            egui::Label::new(
                                egui::RichText::new("Sensitivity")
                                    .size(13.0)
                                    .color(theme::TEXT_SECONDARY),
                            ),
                        );
                        let prev = state.settings.sensitivity;
                        theme::slider_u8(ui, &mut state.settings.sensitivity, 1..=100);
                        if state.settings.sensitivity != prev {
                            state.settings.preset = SceneDetectPreset::Custom;
                        }
                    });

                    // 3. Min shot length (0.25s..=5.0s)
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            Vec2::new(136.0, theme::BTN_H_MD),
                            egui::Label::new(
                                egui::RichText::new("Min shot length")
                                    .size(13.0)
                                    .color(theme::TEXT_SECONDARY),
                            ),
                        );
                        let prev = state.settings.min_shot_sec;
                        theme::slider_f64(
                            ui,
                            &mut state.settings.min_shot_sec,
                            0.25..=5.0,
                            148.0,
                            theme::BTN_H_MD,
                            true,
                        );
                        state.settings.min_shot_sec =
                            (state.settings.min_shot_sec * 20.0).round() / 20.0;
                        if (state.settings.min_shot_sec - prev).abs() > 1e-4 {
                            state.settings.preset = SceneDetectPreset::Custom;
                        }
                        ui.label(
                            egui::RichText::new(format!("{:.2}s", state.settings.min_shot_sec))
                                .monospace()
                                .size(12.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                    });

                    // 4. Existing segments policy
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            Vec2::new(136.0, theme::BTN_H_MD),
                            egui::Label::new(
                                egui::RichText::new("Existing segments")
                                    .size(13.0)
                                    .color(theme::TEXT_SECONDARY),
                            ),
                        );
                        if theme::radio_button(
                            ui,
                            state.settings.replace_previous,
                            "Replace detected",
                        )
                        .clicked()
                        {
                            state.settings.replace_previous = true;
                        }
                        ui.add_space(10.0);
                        if theme::radio_button(ui, !state.settings.replace_previous, "Append")
                            .clicked()
                        {
                            state.settings.replace_previous = false;
                        }
                    });

                    // 5. Collapsible Advanced options
                    theme::divider_h(ui);
                    let adv_label = if state.advanced_open {
                        "Hide advanced options"
                    } else {
                        "Advanced options"
                    };
                    if theme::tonal_button(ui, adv_label, theme::BTN_H_SM).clicked() {
                        state.advanced_open = !state.advanced_open;
                    }
                    if state.advanced_open {
                        ui.add_space(2.0);
                        let prev_fl = state.settings.suppress_flashes;
                        theme::checkbox(
                            ui,
                            &mut state.settings.suppress_flashes,
                            "Suppress camera flashes (1–3 frames)",
                            true,
                        );
                        if state.settings.suppress_flashes != prev_fl {
                            state.settings.preset = SceneDetectPreset::Custom;
                        }

                        let prev_fd = state.settings.detect_fades;
                        theme::checkbox(
                            ui,
                            &mut state.settings.detect_fades,
                            "Detect fades & cross-dissolves",
                            true,
                        );
                        if state.settings.detect_fades != prev_fd {
                            state.settings.preset = SceneDetectPreset::Custom;
                        }

                        theme::checkbox(
                            ui,
                            &mut state.settings.snap_to_keyframes,
                            "Snap boundaries to keyframes (for Lossless Copy)",
                            true,
                        );
                        theme::checkbox(
                            ui,
                            &mut state.remember_defaults,
                            "Remember as defaults",
                            true,
                        );
                    }
                });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "Detect scenes").clicked() {
                        run_clicked = true;
                    }
                    ui.add_space(6.0);
                    if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                        cancel_clicked = true;
                    }
                });
            });
        },
    );

    if run_clicked {
        outcome = SceneDetectDialogOutcome::Run {
            settings: state.settings.clone(),
            remember_defaults: state.remember_defaults,
        };
        state.open = false;
    } else if cancel_clicked || !keep_open {
        state.open = false;
    }

    outcome
}
