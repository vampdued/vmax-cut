//! Centered VMAX-styled modals (ADR-0003 & ADR-0004):
//! - Progressive-disclosure Export Media modal (3-tier fidelity, Separate default, manual track checklist,
//!   collapsible Advanced remux drawer, Tier-3-only encoder/ProRes/FFV1/Auto-crop)
//! - 3-tab Settings modal (`General & Output`, `Timeline`, `Export & Tools`)
//! - Export Progress & About/Shortcuts dialogs

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{Align2, Color32, CornerRadius, Stroke, Vec2};

use crate::config::{AppSettings, reveal_in_file_manager};
use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, CutMode, ExportMode, MediaInfo,
    OutputDirMode, VideoEncoder,
};
use crate::core::timecode::format_timecode;
use crate::engine::export_plan::{
    DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE, format_segment_output_filename,
    output_extension_for_mode,
};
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
    pub container_format: ContainerFormat,
    pub avoid_negative_ts: AvoidNegativeTs,
    pub mov_faststart: bool,
    pub preserve_metadata: bool,
    pub preserve_chapters: bool,
    pub segments_to_chapters: bool,
    pub conflict_policy: ConflictPolicy,
    pub audio_only: bool,
}

impl ExportModalState {
    pub fn from_defaults(settings: &AppSettings, media: Option<&MediaInfo>) -> Self {
        let mut selected = HashSet::new();
        if let Some(m) = media {
            for t in &m.tracks {
                if matches!(t.codec_type.as_str(), "audio" | "subtitle") {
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
            merge: !settings.default_separate_export,
            autocrop: false,
            snap_to_keyframes: settings.snap_keyframes,
            output_template: if settings.default_separate_export {
                DEFAULT_SEPARATE_TEMPLATE.to_string()
            } else {
                DEFAULT_MERGED_TEMPLATE.to_string()
            },
            output_dir: settings.default_output_dir.clone(),
            lang_order_csv: settings.lang_priority.join(","),
            selected_track_ids: selected,
            container_format: settings.default_container,
            avoid_negative_ts: settings.avoid_negative_ts,
            mov_faststart: settings.mov_faststart,
            preserve_metadata: settings.preserve_metadata,
            preserve_chapters: settings.preserve_chapters,
            segments_to_chapters: false,
            conflict_policy: settings.conflict_policy,
            audio_only: false,
        }
    }
}

pub enum ExportDialogOutcome {
    None,
    StartExport,
}

fn meta_pill(ui: &mut egui::Ui, text: &str, accent: bool) {
    let fill = if accent {
        Color32::from_rgba_unmultiplied(47, 91, 255, 55)
    } else {
        theme::BG_CONTROL
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().color(if accent {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_SECONDARY
            }));
        });
}

fn format_estimated_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("~{:.2} GB", b / 1e9)
    } else {
        format!("~{} MB", (b / 1e6).round() as u64)
    }
}

fn mode_radio_row(
    ui: &mut egui::Ui,
    current: &mut ExportMode,
    target: ExportMode,
    title: &str,
    subtitle: &str,
    enabled: bool,
) {
    let selected = *current == target;
    let fill = if selected {
        Color32::from_rgba_unmultiplied(47, 91, 255, 34)
    } else {
        theme::BG_CONTROL
    };
    let stroke_col = if selected {
        theme::ACCENT
    } else {
        theme::BORDER_SUBTLE
    };
    ui.add_enabled_ui(enabled, |ui| {
        let resp = egui::Frame::new()
            .fill(fill)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .stroke(Stroke::new(1.0_f32, stroke_col))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.radio(selected, "").clicked() {
                        *current = target;
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            egui::RichText::new(subtitle)
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                });
            })
            .response;
        if resp.interact(egui::Sense::click()).clicked() {
            *current = target;
        }
    });
    ui.add_space(4.0);
}

#[allow(clippy::too_many_arguments)]
pub fn show_export_dialog(
    ctx: &egui::Context,
    state: &mut ExportModalState,
    media: &MediaInfo,
    cut_mode: CutMode,
    checked_count: usize,
    total_segments: usize,
    range_count: usize,
    total_duration_sec: f64,
    estimated_bytes: Option<u64>,
    first_segment: Option<(&str, f64, f64)>,
) -> ExportDialogOutcome {
    if !state.open {
        return ExportDialogOutcome::None;
    }
    let mut outcome = ExportDialogOutcome::None;
    let mut keep_open = state.open;
    let mut close_clicked = false;

    egui::Window::new("Export Media")
        .open(&mut keep_open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(760.0, 560.0))
        .show(ctx, |ui| {
            // Header: Plain-language Mode + Export Scope + single consolidated summary (UI-17, UX-01)
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Export:")
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                let mk_scope_btn = |lbl: String, active: bool| {
                    egui::Button::new(egui::RichText::new(lbl).small().color(if active {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_SECONDARY
                    }))
                    .fill(if active {
                        theme::ACCENT
                    } else {
                        theme::BG_CONTROL
                    })
                    .corner_radius(CornerRadius::same(4))
                };
                if ui
                    .add(mk_scope_btn(
                        format!("Checked ({checked_count})"),
                        state.export_checked_only,
                    ))
                    .clicked()
                {
                    state.export_checked_only = true;
                }
                if ui
                    .add(mk_scope_btn(
                        format!("All ({total_segments})"),
                        !state.export_checked_only,
                    ))
                    .clicked()
                {
                    state.export_checked_only = false;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let files_out = if state.merge { 1 } else { range_count };
                    let file_word = if files_out == 1 { "file" } else { "files" };
                    let est_part = estimated_bytes
                        .filter(|&b| b > 0 && range_count > 0)
                        .map(|b| format!(" · {}", format_estimated_size(b)))
                        .unwrap_or_default();
                    let summary = format!(
                        "{range_count} segments · {} total · {files_out} {file_word}{est_part}",
                        format_timecode(total_duration_sec, false)
                    );
                    meta_pill(ui, &summary, true);
                });
            });
            ui.add_space(4.0);
            let mode_desc = if cut_mode == CutMode::Cut {
                format!(
                    "Mode: Cut (Remove) — marked segments will be removed; the remaining {} will be exported.",
                    format_timecode(total_duration_sec, false)
                )
            } else {
                format!(
                    "Mode: Keep — these {range_count} segments ({}) will be exported.",
                    format_timecode(total_duration_sec, false)
                )
            };
            ui.label(
                egui::RichText::new(mode_desc)
                    .small()
                    .color(if cut_mode == CutMode::Cut {
                        theme::CUT_DANGER
                    } else {
                        theme::TEXT_SECONDARY
                    }),
            );

            ui.add_space(8.0);

            ui.columns(2, |cols| {
                // LEFT COLUMN: Export Tier, Shape, Container, Filename
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .show(&mut cols[0], |ui| {
                        ui.set_min_height(430.0);
                        ui.label(
                            egui::RichText::new("Export Tier")
                                .small()
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);

                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::Copy,
                            "Lossless Copy (Default)",
                            "Fastest. No re-encoding; cuts start on nearest keyframe.",
                            true,
                        );
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::SmartCut,
                            "Smart Cut",
                            "Frame-exact. Only frames around each cut are re-encoded.",
                            media.smart_cut_supported(),
                        );
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::ReEncode,
                            "Re-encode",
                            "Most compatible. Re-encodes video (H.264, NVENC, or ProRes).",
                            true,
                        );
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::Ffv1,
                            "Archival Master",
                            "Bit-exact lossless FFV1 video + FLAC audio in Matroska (.mkv).",
                            true,
                        );

                        if state.video_mode == ExportMode::Copy {
                            ui.checkbox(
                                &mut state.snap_to_keyframes,
                                "Snap cuts to nearest keyframe (may start slightly earlier)",
                            );
                        }

                        // Tier 3 progressive controls (visible ONLY when Tier 3 is selected)
                        if matches!(state.video_mode, ExportMode::ReEncode | ExportMode::Ffv1) {
                            ui.add_space(4.0);
                            if state.video_mode == ExportMode::ReEncode {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Encoder")
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    egui::ComboBox::from_id_salt("exp_enc_combo")
                                        .width(210.0)
                                        .selected_text(state.video_encoder.label())
                                        .show_ui(ui, |ui| {
                                            for enc in VideoEncoder::ALL {
                                                ui.selectable_value(
                                                    &mut state.video_encoder,
                                                    enc,
                                                    enc.label(),
                                                );
                                            }
                                        });
                                });
                                if state.video_encoder != VideoEncoder::ProRes422Hq {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("CRF")
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.add(egui::Slider::new(&mut state.crf, 14..=28));
                                    });
                                }
                            }
                            ui.checkbox(
                                &mut state.autocrop,
                                "Auto-crop letterbox black bars (Tier 3 only)",
                            );
                        }

                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // Separate vs Merged + Container
                        ui.horizontal(|ui| {
                            if ui.radio(!state.merge, "Separate files").clicked() {
                                state.merge = false;
                                if state.output_template == DEFAULT_MERGED_TEMPLATE {
                                    state.output_template = DEFAULT_SEPARATE_TEMPLATE.to_string();
                                }
                            }
                            if ui.radio(state.merge, "Merge into 1 file").clicked() {
                                state.merge = true;
                                if state.output_template == DEFAULT_SEPARATE_TEMPLATE {
                                    state.output_template = DEFAULT_MERGED_TEMPLATE.to_string();
                                }
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Container")
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            egui::ComboBox::from_id_salt("exp_container_combo")
                                .width(135.0)
                                .selected_text(state.container_format.label())
                                .show_ui(ui, |ui| {
                                    for c in ContainerFormat::ALL {
                                        ui.selectable_value(
                                            &mut state.container_format,
                                            c,
                                            c.label(),
                                        );
                                    }
                                });
                            ui.checkbox(&mut state.audio_only, "Audio-only");
                        });

                        ui.add_space(4.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut state.output_template)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .hint_text(DEFAULT_SEPARATE_TEMPLATE),
                        );
                        let stem = media
                            .path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("video");
                        let in_ext = media
                            .path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| format!(".{e}"))
                            .unwrap_or_else(|| ".mkv".to_string());
                        let preview_ext = state
                            .container_format
                            .extension()
                            .map(str::to_string)
                            .unwrap_or_else(|| output_extension_for_mode(state.video_mode, &in_ext));
                        let (prev_seg_name, prev_s, prev_e) = first_segment.unwrap_or(("Segment 01", 0.0, 10.0));
                        let preview_name = format_segment_output_filename(
                            &state.output_template,
                            stem,
                            1,
                            prev_seg_name,
                            prev_s,
                            prev_e,
                        )
                        .map(|n| format!("{n}{preview_ext}"))
                        .unwrap_or_else(|e| e);
                        ui.label(
                            egui::RichText::new(preview_name)
                                .monospace()
                                .small()
                                .color(theme::FOCUS_RING),
                        );
                        ui.label(
                            egui::RichText::new("Times use dots because colons are illegal in Windows filenames.")
                                .small()
                                .color(theme::TEXT_DISABLED),
                        );
                    });

                // RIGHT COLUMN: Manual Track Selection + Collapsible Advanced Remux Drawer
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(10))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .show(&mut cols[1], |ui| {
                        ui.set_min_height(430.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Tracks — Manual selection")
                                    .small()
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("None").clicked() {
                                        state.selected_track_ids.clear();
                                    }
                                    if ui.small_button("All").clicked() {
                                        for t in &media.tracks {
                                            if matches!(t.codec_type.as_str(), "audio" | "subtitle")
                                            {
                                                state.selected_track_ids.insert(t.stream_index);
                                            }
                                        }
                                    }
                                },
                            );
                        });
                        ui.add_space(4.0);

                        egui::ScrollArea::vertical().max_height(195.0).show(ui, |ui| {
                            for t in &media.tracks {
                                if t.codec_type == "video" {
                                    let mut vid_on = !state.audio_only;
                                    ui.add_enabled(
                                        false,
                                        egui::Checkbox::new(
                                            &mut vid_on,
                                            format!(
                                                "#{} {} · video (required)",
                                                t.stream_index,
                                                t.codec_name.to_ascii_uppercase()
                                            ),
                                        ),
                                    )
                                    .on_disabled_hover_text(
                                        "Video is required unless Audio-only is checked.",
                                    );
                                    continue;
                                }
                                let mut checked = state.selected_track_ids.contains(&t.stream_index);
                                let lbl = format!(
                                    "#{} [{}] {} · {} ({})",
                                    t.stream_index, t.language, t.title, t.codec_name, t.codec_type
                                );
                                if ui.checkbox(&mut checked, lbl).changed() {
                                    if checked {
                                        state.selected_track_ids.insert(t.stream_index);
                                    } else {
                                        state.selected_track_ids.remove(&t.stream_index);
                                    }
                                }
                            }
                        });

                        ui.label(
                            egui::RichText::new(
                                "Checked tracks are included. Language priority sets track order.",
                            )
                            .small()
                            .color(theme::TEXT_DISABLED),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Lang priority")
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut state.lang_order_csv)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("eng, jpn (3-letter ISO codes)"),
                            );
                        });

                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);

                        let adv_changed = usize::from(state.avoid_negative_ts != AvoidNegativeTs::MakeZero)
                            + usize::from(!state.mov_faststart)
                            + usize::from(!state.preserve_metadata)
                            + usize::from(!state.preserve_chapters)
                            + usize::from(state.segments_to_chapters)
                            + usize::from(state.conflict_policy == ConflictPolicy::Overwrite);
                        let adv_hdr = if adv_changed > 0 {
                            format!("Advanced remux options · {adv_changed} non-default")
                        } else {
                            "Advanced remux options".to_string()
                        };

                        // Collapsible Advanced Remux Options Drawer (ADR-0003)
                        egui::CollapsingHeader::new(adv_hdr)
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Avoid negative TS")
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    egui::ComboBox::from_id_salt("exp_avoid_neg_ts")
                                        .width(135.0)
                                        .selected_text(state.avoid_negative_ts.label())
                                        .show_ui(ui, |ui| {
                                            for opt in [
                                                AvoidNegativeTs::MakeZero,
                                                AvoidNegativeTs::Auto,
                                                AvoidNegativeTs::Disabled,
                                            ] {
                                                ui.selectable_value(
                                                    &mut state.avoid_negative_ts,
                                                    opt,
                                                    opt.label(),
                                                );
                                            }
                                        });
                                });
                                ui.checkbox(&mut state.mov_faststart, "MP4 Faststart (+faststart)");
                                ui.checkbox(
                                    &mut state.preserve_metadata,
                                    "Preserve source metadata",
                                );
                                ui.checkbox(
                                    &mut state.preserve_chapters,
                                    "Preserve source chapters",
                                );
                                ui.add_enabled(
                                    state.merge,
                                    egui::Checkbox::new(
                                        &mut state.segments_to_chapters,
                                        "Create chapters from merged segments",
                                    ),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("If file exists")
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    let mut overwrite =
                                        state.conflict_policy == ConflictPolicy::Overwrite;
                                    if ui
                                        .checkbox(&mut overwrite, "Overwrite existing")
                                        .changed()
                                    {
                                        state.conflict_policy = if overwrite {
                                            ConflictPolicy::Overwrite
                                        } else {
                                            ConflictPolicy::AutoRename
                                        };
                                    }
                                });
                            });
                    });
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Outputs to selected folder without modifying the source file.")
                        .small()
                        .color(theme::TEXT_DISABLED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_start = range_count > 0;
                    ui.add_enabled_ui(can_start, |ui| {
                        if theme::primary_button(ui, "Start Export").clicked() {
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
    GeneralOutput,
    Timeline,
    ExportTools,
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
            tab: PrefsTab::GeneralOutput,
            draft: settings.clone(),
            lang_csv: settings.lang_priority.join(", "),
        }
    }

    pub fn open_with(&mut self, settings: &AppSettings) {
        self.draft = settings.clone();
        self.lang_csv = settings.lang_priority.join(", ");
        self.open = true;
    }
}

pub fn show_preferences_dialog(
    ctx: &egui::Context,
    state: &mut PreferencesModalState,
) -> Option<AppSettings> {
    if !state.open {
        return None;
    }
    let mut saved: Option<AppSettings> = None;
    let mut keep_open = state.open;
    let mut cancel_clicked = false;

    egui::Window::new("Settings")
        .open(&mut keep_open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(560.0, 316.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (tab_val, tab_lbl) in [
                    (PrefsTab::GeneralOutput, "General & Output"),
                    (PrefsTab::Timeline, "Timeline"),
                    (PrefsTab::ExportTools, "Export & Tools"),
                ] {
                    let active = state.tab == tab_val;
                    let btn = egui::Button::new(egui::RichText::new(tab_lbl).small().color(
                        if active {
                            theme::TEXT_PRIMARY
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    ))
                    .fill(if active {
                        theme::ACCENT
                    } else {
                        theme::BG_CONTROL
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if active {
                            theme::ACCENT
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ))
                    .corner_radius(CornerRadius::same(5));
                    if ui.add(btn).clicked() {
                        state.tab = tab_val;
                    }
                }
            });
            ui.separator();
            ui.add_space(6.0);

            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_min_height(185.0);
                    match state.tab {
                        PrefsTab::GeneralOutput => {
                            ui.horizontal(|ui| {
                                ui.label("Default Output Folder:");
                                ui.radio_value(
                                    &mut state.draft.output_dir_mode,
                                    OutputDirMode::SameAsSource,
                                    "Same as Source",
                                );
                                ui.radio_value(
                                    &mut state.draft.output_dir_mode,
                                    OutputDirMode::Custom,
                                    "Custom",
                                );
                            });
                            if state.draft.output_dir_mode == OutputDirMode::Custom {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut state.draft.default_output_dir,
                                        )
                                        .desired_width(340.0),
                                    );
                                    if ui.button("Browse...").clicked()
                                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                                    {
                                        state.draft.default_output_dir =
                                            dir.to_string_lossy().into_owned();
                                    }
                                });
                            }
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label("Default Container:");
                                egui::ComboBox::from_id_salt("prefs_container")
                                    .width(160.0)
                                    .selected_text(state.draft.default_container.label())
                                    .show_ui(ui, |ui| {
                                        for c in ContainerFormat::ALL {
                                            ui.selectable_value(
                                                &mut state.draft.default_container,
                                                c,
                                                c.label(),
                                            );
                                        }
                                    });
                            });
                            ui.checkbox(
                                &mut state.draft.default_separate_export,
                                "Default to Separate files (one file per Segment)",
                            );
                            ui.horizontal(|ui| {
                                ui.label("Language Priority:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.lang_csv)
                                        .desired_width(180.0)
                                        .hint_text("eng, jpn"),
                                );
                                ui.label(
                                    egui::RichText::new("3-letter ISO 639-2 codes")
                                        .small()
                                        .color(theme::TEXT_DISABLED),
                                );
                            });
                            let mut overwrite =
                                state.draft.conflict_policy == ConflictPolicy::Overwrite;
                            if ui
                                .checkbox(&mut overwrite, "Overwrite existing files")
                                .changed()
                            {
                                state.draft.conflict_policy = if overwrite {
                                    ConflictPolicy::Overwrite
                                } else {
                                    ConflictPolicy::AutoRename
                                };
                            }
                            ui.label(
                                egui::RichText::new(
                                    "When off, existing files are kept and new files get _1, _2.",
                                )
                                .small()
                                .color(theme::TEXT_DISABLED),
                            );
                        }
                        PrefsTab::Timeline => {
                            ui.checkbox(
                                &mut state.draft.snap_keyframes,
                                "Auto-snap Lossless Copy cut starts to preceding keyframe",
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(
                                    "Zero-Full-Scan reads only container headers and chapters on open so 20 GB remote movies stay instant. Timeline uses Paged Follow and click-to-seek / drag-to-scrub.",
                                )
                                .small()
                                .color(theme::TEXT_SECONDARY),
                            );
                        }
                        PrefsTab::ExportTools => {
                            ui.horizontal(|ui| {
                                ui.label("Tier 3 Default Encoder:");
                                egui::ComboBox::from_id_salt("prefs_enc")
                                    .width(240.0)
                                    .selected_text(state.draft.default_encoder.label())
                                    .show_ui(ui, |ui| {
                                        for enc in VideoEncoder::ALL {
                                            ui.selectable_value(
                                                &mut state.draft.default_encoder,
                                                enc,
                                                enc.label(),
                                            );
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                ui.label("Tier 3 Default CRF:");
                                ui.add(egui::Slider::new(&mut state.draft.default_crf, 14..=28));
                            });
                            ui.checkbox(&mut state.draft.mov_faststart, "MP4 Faststart (+faststart)");
                            ui.checkbox(
                                &mut state.draft.preserve_metadata,
                                "Preserve source metadata by default",
                            );
                            ui.checkbox(
                                &mut state.draft.preserve_chapters,
                                "Preserve source chapters by default",
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(
                                    "CLI Engine: ffmpeg, ffprobe, and smart-media-cutter are resolved automatically from bin/ or PATH.",
                                )
                                .small()
                                .color(theme::TEXT_SECONDARY),
                            );
                        }
                    }
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Reset defaults").clicked() {
                    state.draft = AppSettings::default();
                    state.lang_csv = state.draft.lang_priority.join(", ");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "Save settings").clicked() {
                        state.draft.lang_priority = state
                            .lang_csv
                            .split(',')
                            .map(|s| s.trim().to_ascii_lowercase())
                            .filter(|s| !s.is_empty())
                            .collect();
                        saved = Some(state.draft.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                    }
                });
            });
        });

    if cancel_clicked || saved.is_some() {
        keep_open = false;
    }
    state.open = keep_open;
    saved
}

#[derive(Default)]
pub struct ExportProgressModal {
    pub open: bool,
    pub running: bool,
    pub fraction: f32,
    pub status: String,
    pub outputs: Vec<PathBuf>,
    pub error: Option<String>,
}

pub fn show_export_progress_dialog(ctx: &egui::Context, state: &mut ExportProgressModal) -> bool {
    if !state.open {
        return false;
    }
    let mut cancel_requested = false;
    let mut keep_open = state.open;

    let mut win = egui::Window::new("Export Progress")
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(480.0, 185.0));
    if !state.running {
        win = win.open(&mut keep_open);
    }
    win.show(ctx, |ui| {
        let pct = (state.fraction.clamp(0.0, 1.0) * 100.0).round() as u32;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&state.status).color(theme::TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{pct}%"))
                        .monospace()
                        .strong()
                        .color(theme::FOCUS_RING),
                );
            });
        });
        ui.add_space(6.0);
        ui.add(egui::ProgressBar::new(state.fraction.clamp(0.0, 1.0)).animate(state.running));
        if state.running {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Finished segments are kept; the current file is discarded if cancelled.",
                )
                .small()
                .color(theme::TEXT_DISABLED),
            );
        }
        if let Some(err) = &state.error {
            ui.add_space(6.0);
            ui.colored_label(theme::CUT_DANGER, err);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if !state.running
                && let Some(first) = state.outputs.first()
                && ui.button("Reveal Output Folder").clicked()
            {
                let _ = reveal_in_file_manager(first);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state.running {
                    if ui.button("Cancel Export").clicked() {
                        cancel_requested = true;
                    }
                } else if theme::primary_button(ui, "Close").clicked() {
                    state.open = false;
                }
            });
        });
    });

    if !keep_open && !state.running {
        state.open = false;
    }
    cancel_requested
}

pub fn show_about_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    brand_lockup: Option<&egui::TextureHandle>,
) {
    if !*open {
        return;
    }
    egui::Window::new("About VMAX Cut")
        .open(open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(Vec2::new(480.0, 390.0))
        .show(ctx, |ui| {
            if let Some(tex) = brand_lockup {
                let sz = tex.size_vec2();
                let target_w = 180.0_f32;
                let target_h = target_w * (sz.y / sz.x.max(1.0));
                ui.image((tex.id(), Vec2::new(target_w, target_h)));
            }
            ui.label(
                egui::RichText::new("VMAX Cut 3.0.0 — Lossless and smart video trimmer")
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            ui.separator();
            ui.add_space(4.0);
            egui::Grid::new("vmax_shortcuts_grid")
                .num_columns(2)
                .spacing([20.0, 4.0])
                .show(ui, |ui| {
                    for (k, d) in [
                        ("Space", "Play / Pause"),
                        (", / .", "Step Back / Forward 1 Frame"),
                        ("Left / Right", "Seek -5s / +5s"),
                        ("Alt+Left / Alt+Right", "Prev / Next Keyframe (on-demand)"),
                        ("I / O / Esc", "Mark In / Mark Out / Cancel In"),
                        ("S / M / Del", "Split / Merge / Delete Segment"),
                        ("X / Ctrl+A", "Toggle Export Checkbox / Select All"),
                        ("Ctrl+B", "Show / Hide Segments Panel"),
                        ("Ctrl+Wheel / Ctrl+0", "Playhead Zoom / Reset Fit"),
                        ("Ctrl+S / Ctrl+E / F12", "Save Project / Export / Snapshot"),
                    ] {
                        ui.label(
                            egui::RichText::new(k)
                                .monospace()
                                .small()
                                .color(theme::FOCUS_RING),
                        );
                        ui.label(egui::RichText::new(d).small().color(theme::TEXT_PRIMARY));
                        ui.end_row();
                    }
                });
        });
}
