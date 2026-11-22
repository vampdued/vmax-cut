//! Centered VMAX-styled modals: fixed-height 2-column Export Media (zero vertical jump),
//! 3-tab Preferences, Export Progress, and About with Shortcuts.

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{Align2, Color32, CornerRadius, Stroke, Vec2};

use crate::config::{AppSettings, TimelineScrollMode, reveal_in_file_manager};
use crate::core::models::{CutMode, ExportMode, MediaInfo, VideoEncoder};
use crate::core::timecode::format_timecode;
use crate::engine::export_plan::{format_output_filename, output_extension_for_mode};
use crate::theme;

#[derive(Debug, Clone)]
pub struct ExportModalState {
    pub open: bool,
    pub video_mode: ExportMode,
    pub video_encoder: VideoEncoder,
    pub crf: u8,
    pub export_checked_only: bool,
    pub merge: bool,
    pub autocrop: bool,
    pub snap_to_keyframes: bool,
    pub output_template: String,
    pub output_dir: String,
    pub lang_order_csv: String,
    pub selected_track_ids: HashSet<usize>,
}

impl ExportModalState {
    pub fn from_defaults(settings: &AppSettings, media: Option<&MediaInfo>) -> Self {
        let mut selected = HashSet::new();
        if let Some(m) = media {
            for t in &m.tracks {
                // Default audio on; subtitles off when merging (prevents trailing subtitle cue freezes)
                if t.codec_type == "audio" {
                    selected.insert(t.stream_index);
                }
            }
        }
        Self {
            open: false,
            video_mode: ExportMode::Copy,
            video_encoder: settings.default_encoder,
            crf: settings.default_crf,
            export_checked_only: true,
            merge: true,
            autocrop: false,
            snap_to_keyframes: settings.snap_keyframes,
            output_template: "{filename}_vmax_cut".to_string(),
            output_dir: settings.default_output_dir.clone(),
            lang_order_csv: settings.lang_priority.join(","),
            selected_track_ids: selected,
        }
    }
}

pub enum ExportDialogOutcome {
    None,
    StartExport,
}

fn fixed_row_label(ui: &mut egui::Ui, width: f32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), egui::Sense::hover());
    ui.painter().text(
        egui::Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(13.0),
        theme::TEXT_PRIMARY,
    );
}

fn meta_pill(ui: &mut egui::Ui, text: &str, accent: bool) {
    let fill = if accent {
        Color32::from_rgba_unmultiplied(47, 91, 255, 55)
    } else {
        theme::BG_CONTROL
    };
    let fg = if accent {
        theme::FOCUS_RING
    } else {
        theme::TEXT_SECONDARY
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .stroke(Stroke::new(
            1.0_f32,
            if accent {
                theme::ACCENT
            } else {
                theme::BORDER_SUBTLE
            },
        ))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).monospace().small().color(fg));
        });
}

fn mode_radio_row(
    ui: &mut egui::Ui,
    current: &mut ExportMode,
    value: ExportMode,
    title: &str,
    subtitle: &str,
    enabled: bool,
) {
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            let selected = *current == value;
            if ui.radio(selected, "").clicked() {
                *current = value;
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).strong().color(if enabled {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_DISABLED
                }));
                ui.label(
                    egui::RichText::new(subtitle)
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
            });
        });
    });
    ui.add_space(4.0);
}

fn format_estimated_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("~{:.2} GB", b / GB)
    } else if b >= MB {
        format!("~{:.1} MB", b / MB)
    } else {
        format!("~{:.0} KB", (b / 1024.0).max(1.0))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_export_dialog(
    ctx: &egui::Context,
    state: &mut ExportModalState,
    media: &MediaInfo,
    cut_mode: CutMode,
    checked_count: usize,
    total_clips: usize,
    range_count: usize,
    total_duration_sec: f64,
    estimated_bytes: Option<u64>,
) -> ExportDialogOutcome {
    if !state.open {
        return ExportDialogOutcome::None;
    }
    let mut outcome = ExportDialogOutcome::None;
    let mut keep_open = state.open;
    let mut close_clicked = false;

    // Fixed modal height (505 px) across all modes so toggling Copy <-> Re-encode never jumps vertically.
    egui::Window::new("Export Media")
        .open(&mut keep_open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(710.0, 505.0))
        .show(ctx, |ui| {
            // Header pills + Export Scope switcher (Checked vs All)
            ui.horizontal(|ui| {
                let mode_tag = if cut_mode == CutMode::Cut { "Cut Mode" } else { "Keep Mode" };
                ui.label(egui::RichText::new(mode_tag).small().color(theme::TEXT_SECONDARY));
                ui.separator();
                let mk_scope_btn = |lbl: String, active: bool| {
                    egui::Button::new(
                        egui::RichText::new(lbl)
                            .small()
                            .color(if active { theme::TEXT_PRIMARY } else { theme::TEXT_SECONDARY }),
                    )
                    .fill(if active { theme::ACCENT } else { theme::BG_CONTROL })
                    .corner_radius(CornerRadius::same(4))
                };
                if ui
                    .add(mk_scope_btn(format!("Checked ({checked_count})"), state.export_checked_only))
                    .on_hover_text("Export only clips with their checkbox enabled")
                    .clicked()
                {
                    state.export_checked_only = true;
                }
                if ui
                    .add(mk_scope_btn(format!("All ({total_clips})"), !state.export_checked_only))
                    .on_hover_text("Ignore checkboxes and export all clips")
                    .clicked()
                {
                    state.export_checked_only = false;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(est) = estimated_bytes.filter(|&b| b > 0 && range_count > 0) {
                        meta_pill(ui, &format_estimated_size(est), false);
                    }
                    meta_pill(ui, &format!("{} out", format_timecode(total_duration_sec, false)), false);
                    let clip_lbl = if range_count == 1 {
                        "1 clip".to_string()
                    } else {
                        format!("{range_count} clips")
                    };
                    meta_pill(ui, &clip_lbl, true);
                    meta_pill(
                        ui,
                        &format!("{} {}", media.resolution(), media.video_codec.to_ascii_uppercase()),
                        false,
                    );
                });
            });

            ui.add_space(8.0);

            ui.columns(2, |cols| {
                // LEFT CARD: FORMAT & OPTIONS (fixed 395 px height)
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .show(&mut cols[0], |ui| {
                        ui.set_min_height(395.0);
                        ui.label(egui::RichText::new("FORMAT").small().strong().color(theme::TEXT_SECONDARY));
                        ui.add_space(6.0);

                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::Copy,
                            "Lossless Copy",
                            "Instant remux · starts on nearest keyframe",
                            true,
                        );
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::SmartCut,
                            "Smart Cut",
                            "Re-encodes only cut edges · smart-media-cutter",
                            media.smart_cut_supported(),
                        );
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::ReEncode,
                            "Re-encode (H.264 / AAC)",
                            "Frame-accurate MP4 · auto-crop & GPU encoders",
                            true,
                        );
                        // Always allocate encoder controls (disabled when not Re-encode) for zero vertical shift
                        ui.indent("reencode_opts", |ui| {
                            let is_reencode = state.video_mode == ExportMode::ReEncode;
                            ui.add_enabled_ui(is_reencode, |ui| {
                                egui::ComboBox::from_id_salt("export_hw_enc")
                                    .width(210.0)
                                    .selected_text(state.video_encoder.label())
                                    .show_ui(ui, |ui| {
                                        for enc in VideoEncoder::ALL {
                                            ui.selectable_value(&mut state.video_encoder, enc, enc.label());
                                        }
                                    });
                                ui.add(egui::Slider::new(&mut state.crf, 10..=32).text("CRF / CQ"));
                            });
                        });
                        ui.add_space(4.0);
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::Ffv1,
                            "Archival FFV1 (MKV)",
                            "Lossless FFV1 video + lossless FLAC audio",
                            true,
                        );

                        ui.separator();
                        ui.label(egui::RichText::new("OPTIONS").small().strong().color(theme::TEXT_SECONDARY));
                        ui.add_space(4.0);
                        ui.checkbox(&mut state.merge, "Merge all clips into a single file");
                        ui.add_enabled(
                            state.video_mode == ExportMode::Copy,
                            egui::Checkbox::new(&mut state.snap_to_keyframes, "Snap cuts to keyframes (Lossless Copy)"),
                        );
                        ui.add_enabled(
                            matches!(state.video_mode, ExportMode::ReEncode | ExportMode::Ffv1),
                            egui::Checkbox::new(&mut state.autocrop, "Auto-crop black bars (Re-encode & FFV1)"),
                        );
                    });

                // RIGHT CARD: OUTPUT FILE & STREAMS (fixed 395 px height)
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .show(&mut cols[1], |ui| {
                        ui.set_min_height(395.0);
                        ui.label(egui::RichText::new("OUTPUT FILE").small().strong().color(theme::TEXT_SECONDARY));
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Folder:   ").color(theme::TEXT_SECONDARY));
                            let out_dir_resp = ui.add(egui::TextEdit::singleline(&mut state.output_dir).desired_width(175.0));
                            if !state.output_dir.is_empty() {
                                out_dir_resp.on_hover_text(&state.output_dir);
                            }
                            if ui.button("Browse").clicked()
                                && let Some(folder) = rfd::FileDialog::new().pick_folder()
                            {
                                state.output_dir = folder.to_string_lossy().into_owned();
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Template:").color(theme::TEXT_SECONDARY));
                            ui.add(egui::TextEdit::singleline(&mut state.output_template).desired_width(f32::INFINITY));
                        });

                        let stem = media.path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
                        let ext = media
                            .path
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(|e| format!(".{e}"))
                            .unwrap_or_default();
                        let out_ext = output_extension_for_mode(state.video_mode, &ext);
                        let preview = format_output_filename(&state.output_template, stem, 1)
                            .map(|s| format!("{s}{out_ext}"))
                            .unwrap_or_else(|e| e);
                        let short_preview = theme::truncate_middle(&preview, 32);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Output:  ").color(theme::TEXT_SECONDARY));
                            egui::Frame::new()
                                .fill(theme::BG_CANVAS)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(6, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(&short_preview)
                                            .monospace()
                                            .small()
                                            .color(theme::FOCUS_RING),
                                    )
                                    .on_hover_text(&preview);
                                });
                        });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("STREAMS").small().strong().color(theme::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add(egui::TextEdit::singleline(&mut state.lang_order_csv).desired_width(84.0));
                                ui.label(egui::RichText::new("Language order:").small().color(theme::TEXT_SECONDARY));
                            });
                        });
                        ui.add_space(4.0);

                        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                            ui.label(egui::RichText::new("Audio").small().color(theme::FOCUS_RING));
                            for t in media.tracks.iter().filter(|t| t.codec_type == "audio") {
                                let mut checked = state.selected_track_ids.contains(&t.stream_index);
                                let lbl = format!("#{} {} [{}] · {}", t.track_id, t.title, t.language, t.codec_name);
                                if ui.checkbox(&mut checked, lbl).changed() {
                                    if checked {
                                        state.selected_track_ids.insert(t.stream_index);
                                    } else {
                                        state.selected_track_ids.remove(&t.stream_index);
                                    }
                                }
                            }
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new("Subtitles").small().color(theme::FOCUS_RING));
                            for t in media.tracks.iter().filter(|t| t.codec_type == "subtitle") {
                                let mut checked = state.selected_track_ids.contains(&t.stream_index);
                                let lbl = format!("#{} {} [{}] · {}", t.track_id, t.title, t.language, t.codec_name);
                                if ui.checkbox(&mut checked, lbl).changed() {
                                    if checked {
                                        state.selected_track_ids.insert(t.stream_index);
                                    } else {
                                        state.selected_track_ids.remove(&t.stream_index);
                                    }
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "Subtitles are off by default when merging clips; check any track above to include it.",
                                )
                                .small()
                                .color(theme::TEXT_DISABLED),
                            )
                            .wrap(),
                        );
                    });
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let audio_count = media
                    .tracks
                    .iter()
                    .filter(|t| t.codec_type == "audio" && state.selected_track_ids.contains(&t.stream_index))
                    .count();
                let clip_summary = if range_count == 1 {
                    "1 clip".to_string()
                } else {
                    format!("{range_count} clips")
                };
                let footer_summary = format!(
                    "{clip_summary} · {} · {audio_count} audio",
                    format_timecode(total_duration_sec, false),
                );
                ui.label(egui::RichText::new(footer_summary).small().color(theme::TEXT_SECONDARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_start = range_count > 0;
                    ui.add_enabled_ui(can_start, |ui| {
                        let start_resp = theme::primary_button(ui, "Start Export");
                        let start_resp = if can_start {
                            start_resp
                        } else {
                            start_resp.on_disabled_hover_text(
                                "Check at least one clip or switch scope to All to export",
                            )
                        };
                        if start_resp.clicked() {
                            outcome = ExportDialogOutcome::StartExport;
                        }
                    });
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked || matches!(outcome, ExportDialogOutcome::StartExport) {
        keep_open = false;
    }
    state.open = keep_open;
    outcome
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrefsTab {
    #[default]
    Export,
    Snapshots,
    Timeline,
}

pub struct PreferencesModalState {
    pub open: bool,
    pub tab: PrefsTab,
    pub draft: AppSettings,
    pub lang_csv: String,
}

impl PreferencesModalState {
    pub fn new(settings: &AppSettings) -> Self {
        Self {
            open: false,
            tab: PrefsTab::Export,
            draft: settings.clone(),
            lang_csv: settings.lang_priority.join(", "),
        }
    }

    pub fn open_with(&mut self, settings: &AppSettings) {
        self.draft = settings.clone();
        self.lang_csv = settings.lang_priority.join(", ");
        self.tab = PrefsTab::Export;
        self.open = true;
    }
}

/// Centered 3-tab Preferences modal; returns `Some(updated_settings)` on Save.
pub fn show_preferences_dialog(
    ctx: &egui::Context,
    state: &mut PreferencesModalState,
) -> Option<AppSettings> {
    if !state.open {
        return None;
    }
    let mut saved = None;
    let mut keep_open = state.open;
    let mut close_clicked = false;

    egui::Window::new("Preferences")
        .open(&mut keep_open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(540.0, 320.0))
        .show(ctx, |ui| {
            ui.set_width(512.0);
            // 3-tab header bar
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (PrefsTab::Export, "Export"),
                    (PrefsTab::Snapshots, "Snapshots"),
                    (PrefsTab::Timeline, "Timeline & Playback"),
                ] {
                    let active = state.tab == tab;
                    let btn = egui::Button::new(
                        egui::RichText::new(label).color(if active {
                            theme::TEXT_PRIMARY
                        } else {
                            theme::TEXT_SECONDARY
                        }),
                    )
                    .fill(if active { theme::ACCENT } else { theme::BG_ELEVATED })
                    .corner_radius(CornerRadius::same(6));
                    if ui.add(btn).clicked() {
                        state.tab = tab;
                    }
                }
            });

            ui.add_space(8.0);

            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .show(ui, |ui| {
                    ui.set_width(484.0);
                    ui.set_min_height(195.0);
                    match state.tab {
                        PrefsTab::Export => {
                            ui.horizontal(|ui| {
                                fixed_row_label(ui, 146.0, "Output folder:");
                                let dir_resp = ui.add(
                                    egui::TextEdit::singleline(&mut state.draft.default_output_dir).desired_width(250.0),
                                );
                                if !state.draft.default_output_dir.is_empty() {
                                    dir_resp.on_hover_text(&state.draft.default_output_dir);
                                }
                                if ui.add_sized(Vec2::new(72.0, 24.0), egui::Button::new("Browse...")).clicked()
                                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                                {
                                    state.draft.default_output_dir = folder.to_string_lossy().into_owned();
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                fixed_row_label(ui, 146.0, "Default encoder:");
                                egui::ComboBox::from_id_salt("prefs_default_encoder")
                                    .width(250.0)
                                    .selected_text(state.draft.default_encoder.label())
                                    .show_ui(ui, |ui| {
                                        for enc in VideoEncoder::ALL {
                                            ui.selectable_value(&mut state.draft.default_encoder, enc, enc.label());
                                        }
                                    });
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                fixed_row_label(ui, 146.0, "Default CRF / CQ:");
                                ui.add(egui::Slider::new(&mut state.draft.default_crf, 10..=32));
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                fixed_row_label(ui, 146.0, "Language order:");
                                ui.add(egui::TextEdit::singleline(&mut state.lang_csv).desired_width(250.0));
                            });
                        }
                        PrefsTab::Snapshots => {
                            ui.horizontal(|ui| {
                                fixed_row_label(ui, 146.0, "Quick snapshot folder:");
                                let snap_resp = ui.add(
                                    egui::TextEdit::singleline(&mut state.draft.quick_snapshot_dir).desired_width(250.0),
                                );
                                if !state.draft.quick_snapshot_dir.is_empty() {
                                    snap_resp.on_hover_text(&state.draft.quick_snapshot_dir);
                                }
                                if ui.add_sized(Vec2::new(72.0, 24.0), egui::Button::new("Browse...")).clicked()
                                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                                {
                                    state.draft.quick_snapshot_dir = folder.to_string_lossy().into_owned();
                                }
                            });
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("Press F12 or click the Camera button in the workspace bar to capture a lossless PNG frame.")
                                        .small()
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .wrap(),
                            );
                        }
                        PrefsTab::Timeline => {
                            ui.horizontal(|ui| {
                                fixed_row_label(ui, 168.0, "Timeline follow mode:");
                                egui::ComboBox::from_id_salt("prefs_timeline_scroll_mode")
                                    .width(175.0)
                                    .selected_text(state.draft.timeline_scroll_mode.label())
                                    .show_ui(ui, |ui| {
                                        for mode in TimelineScrollMode::ALL {
                                            ui.selectable_value(
                                                &mut state.draft.timeline_scroll_mode,
                                                mode,
                                                mode.label(),
                                            );
                                        }
                                    });
                            });
                            ui.add_space(6.0);
                            ui.checkbox(
                                &mut state.draft.hover_scrub,
                                "Scrub timeline on hover (no click)",
                            );
                            ui.checkbox(
                                &mut state.draft.snap_keyframes,
                                "Snap In points to keyframes by default",
                            );
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("Thumbnail and waveform caches are stored in your OS cache folder with a 256 MB LRU cap.")
                                        .small()
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .wrap(),
                            );
                        }
                    }
                });

            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    close_clicked = true;
                }
                if theme::primary_button(ui, "Save Preferences").clicked() {
                    state.draft.lang_priority = state
                        .lang_csv
                        .split(',')
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect();
                    saved = Some(state.draft.clone());
                    close_clicked = true;
                }
            });
        });

    if close_clicked {
        keep_open = false;
    }
    state.open = keep_open;
    saved
}

pub struct ExportProgressModal {
    pub open: bool,
    pub running: bool,
    pub fraction: f32,
    pub status: String,
    pub outputs: Vec<PathBuf>,
    pub error: Option<String>,
}

impl Default for ExportProgressModal {
    fn default() -> Self {
        Self {
            open: false,
            running: false,
            fraction: 0.0,
            status: String::new(),
            outputs: Vec::new(),
            error: None,
        }
    }
}

/// Centered Export Progress modal; returns `true` if the user clicked Cancel.
pub fn show_export_progress_dialog(ctx: &egui::Context, state: &mut ExportProgressModal) -> bool {
    if !state.open {
        return false;
    }
    let mut canceled = false;
    let mut keep_open = state.open;
    let mut close_clicked = false;

    egui::Window::new("Export Progress")
        .open(&mut keep_open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(460.0, 150.0))
        .show(ctx, |ui| {
            ui.set_width(432.0);
            ui.add(
                egui::Label::new(egui::RichText::new(&state.status).color(theme::TEXT_PRIMARY))
                    .wrap(),
            );
            ui.add_space(6.0);
            ui.add(egui::ProgressBar::new(state.fraction).show_percentage());
            if let Some(err) = &state.error {
                ui.add_space(4.0);
                ui.add(egui::Label::new(egui::RichText::new(err).color(theme::CUT_DANGER)).wrap());
            }
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state.running {
                    if ui.button("Cancel Export").clicked() {
                        canceled = true;
                    }
                } else {
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                    if let Some(first) = state.outputs.first()
                        && theme::primary_button(ui, "Reveal Output Folder").clicked()
                    {
                        let _ = reveal_in_file_manager(first);
                    }
                }
            });
        });

    if close_clicked {
        keep_open = false;
    }
    state.open = keep_open || state.running;
    canceled
}

pub fn show_about_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    brand_lockup: Option<&egui::TextureHandle>,
) {
    if !*open {
        return;
    }
    let mut close_clicked = false;
    egui::Window::new("About VMAX Cut")
        .open(open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(620.0, 355.0))
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                if let Some(tex) = brand_lockup {
                    let sz = tex.size_vec2();
                    let w = 200.0_f32;
                    let h = if sz.x > 0.0 { w * (sz.y / sz.x) } else { 38.0 };
                    ui.image((tex.id(), Vec2::new(w, h)));
                }
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("VMAX Cut v3.0.0 — Precision at Speed")
                        .strong()
                        .size(16.0)
                        .color(theme::TEXT_PRIMARY),
                );
            });

            ui.add_space(12.0);

            egui::Grid::new("about_shortcuts_grid")
                .num_columns(2)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    for (cat, desc) in [
                        ("Playback", "Space (Play/Pause) · , / . (Frame Step) · Speed & Loop in toolbar"),
                        ("Seeking", "Left/Right (±5s) · Up/Down (±1m) · Ctrl+Left/Right (Cut Boundaries) · Home / End"),
                        ("Trimming", "I (Mark In) · O (Mark Out) · Esc (Cancel) · S (Split) · M (Merge) · K (Snap) · Del (Delete)"),
                        ("Timeline", "Click (Exact Seek) · Drag (Scrub) · Drag clip edges to trim · Ctrl+Wheel / Ctrl+± / Ctrl+0 (Zoom)"),
                        ("Workspace", "Tab (Std/Focus/Triage) · Ctrl+B (Sidebar) · Ctrl+A (Select All) · X (Export Check) · Ctrl+S/E · F12"),
                    ] {
                        ui.label(egui::RichText::new(cat).strong().color(theme::FOCUS_RING));
                        ui.label(egui::RichText::new(desc).color(theme::TEXT_PRIMARY));
                        ui.end_row();
                    }
                });

            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close_clicked = true;
                }
            });
        });
    if close_clicked {
        *open = false;
    }
}
