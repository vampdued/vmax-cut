//! Standardized, Zero-Shift VMAX-styled modals:
//! - Shared modal backdrop scrim (`show_modal_backdrop`) for visual focus isolation
//! - Zero-shift Export Media modal (`768×592`, bounded scrollable right column, disabled-not-unmounted CRF)
//! - Zero-shift 3-tab Settings modal (`580×410`, full-width segmented tab strip, exact locked `552×252` body,
//!   always-mounted Custom folder row so tab & radio switches move 0.0 px)
//! - Standardized Export Progress (`480×205`), About VMAX Cut (`480×430`), and Unsaved Changes (`420×164`)

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{Color32, CornerRadius, Stroke, Vec2};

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
use crate::theme::{self, Icon};

/// Paint a soft full-viewport backdrop scrim behind any open modal window.
pub fn show_modal_backdrop(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("vmax_modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, 150),
            );
        });
}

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
        theme::accent_soft()
    } else {
        theme::BG_CONTROL
    };
    let stroke = if accent {
        theme::ACCENT
    } else {
        theme::BORDER_SUBTLE
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .stroke(Stroke::new(1.0_f32, stroke))
        .inner_margin(egui::Margin::symmetric(8, 3))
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
        theme::accent_soft()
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
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(9, 6))
            .stroke(Stroke::new(1.0_f32, stroke_col))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if theme::radio_button(ui, selected, "").clicked() {
                        *current = target;
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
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

    theme::modal_window(
        ctx,
        "vmax_export_modal",
        "Export Media",
        Vec2::new(768.0, 608.0),
        true,
        &mut keep_open,
        |ui| {
            // Header: Export Scope + Consolidated Summary Pill
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Export:")
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                if theme::segmented_pill_button(
                    ui,
                    &format!("Checked ({checked_count})"),
                    state.export_checked_only,
                    theme::BTN_H_SM,
                )
                .clicked()
                {
                    state.export_checked_only = true;
                }
                if theme::segmented_pill_button(
                    ui,
                    &format!("All ({total_segments})"),
                    !state.export_checked_only,
                    theme::BTN_H_SM,
                )
                .clicked()
                {
                    state.export_checked_only = false;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let files_out = if state.merge { 1 } else { range_count };
                    let file_word = if files_out == 1 { "file" } else { "files" };
                    let seg_word = if range_count == 1 {
                        "segment"
                    } else {
                        "segments"
                    };
                    let est_part = estimated_bytes
                        .filter(|&b| b > 0 && range_count > 0)
                        .map(|b| format!(" · {}", format_estimated_size(b)))
                        .unwrap_or_default();
                    let summary = format!(
                        "{range_count} {seg_word} · {} total · {files_out} {file_word}{est_part}",
                        format_timecode(total_duration_sec, false)
                    );
                    meta_pill(ui, &summary, true);
                });
            });
            ui.add_space(4.0);
            let mode_desc = if cut_mode == CutMode::Cut {
                format!(
                    "Mode: Cut (remove) — marked segments will be removed; the remaining {} will be exported.",
                    format_timecode(total_duration_sec, false)
                )
            } else {
                format!(
                    "Mode: Keep — {range_count} {} ({}) will be exported.",
                    if range_count == 1 { "segment" } else { "segments" },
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
                // LEFT COLUMN: Export Tier, Fixed-Height Tier Options, Shape, Container, Filename
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                    .inner_margin(egui::Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .show(&mut cols[0], |ui| {
                        ui.set_min_size(Vec2::new(346.0, 456.0));
                        ui.label(
                            egui::RichText::new("Export tier")
                                .small()
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.add_space(5.0);

                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::Copy,
                            "Lossless Copy (default)",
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
                            "Most compatible. Re-encodes video (H.264, NVENC, or ProRes) for editing or sharing.",
                            true,
                        );
                        mode_radio_row(
                            ui,
                            &mut state.video_mode,
                            ExportMode::Ffv1,
                            "Archival Master",
                            "Archival Master: lossless FFV1 video and FLAC audio in Matroska (.mkv).",
                            true,
                        );

                        // Fixed-height tier-specific options slot (zero shift when switching tiers or encoders)
                        ui.add_space(4.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), 74.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                match state.video_mode {
                                    ExportMode::Copy => {
                                        theme::checkbox(
                                            ui,
                                            &mut state.snap_to_keyframes,
                                            "Snap Lossless Copy starts to nearest keyframe",
                                            true,
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                "Cuts may start slightly earlier to avoid frozen leading frames.",
                                            )
                                            .small()
                                            .color(theme::TEXT_DISABLED),
                                        );
                                    }
                                    ExportMode::SmartCut => {
                                        ui.label(
                                            egui::RichText::new(
                                                "Only the cut edges are re-encoded; everything in between stays lossless.",
                                            )
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                        );
                                    }
                                    ExportMode::ReEncode => {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Encoder")
                                                    .small()
                                                    .color(theme::TEXT_SECONDARY),
                                            );
                                            theme::select_dropdown(
                                                ui,
                                                theme::DropdownOpts::new(
                                                    "exp_enc_combo",
                                                    210.0,
                                                    state.video_encoder.label(),
                                                )
                                                .popup_min_w(220.0),
                                                |ui| {
                                                    for enc in VideoEncoder::ALL {
                                                        if theme::dropdown_option(
                                                            ui,
                                                            enc.label(),
                                                            state.video_encoder == enc,
                                                        ) {
                                                            state.video_encoder = enc;
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                        // Always mounted, disabled for ProRes (zero vertical shift)
                                        ui.add_enabled_ui(
                                            state.video_encoder != VideoEncoder::ProRes422Hq,
                                            |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new("Quality (CRF)")
                                                            .small()
                                                            .color(theme::TEXT_SECONDARY),
                                                    );
                                                    theme::slider_u8(
                                                        ui,
                                                        &mut state.crf,
                                                        14..=28,
                                                    );
                                                });
                                            },
                                        );
                                        theme::checkbox(
                                            ui,
                                            &mut state.autocrop,
                                            "Auto-crop letterbox black bars",
                                            true,
                                        );
                                    }
                                    ExportMode::Ffv1 => {
                                        theme::checkbox(
                                            ui,
                                            &mut state.autocrop,
                                            "Auto-crop letterbox black bars",
                                            true,
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                "Outputs Matroska (.mkv) with FFV1 video and FLAC audio.",
                                            )
                                            .small()
                                            .color(theme::TEXT_DISABLED),
                                        );
                                    }
                                }
                            },
                        );

                        ui.add_space(4.0);
                        theme::divider_h(ui);
                        ui.add_space(6.0);

                        // Separate vs Merged + Container
                        ui.horizontal(|ui| {
                            if theme::radio_button(ui, !state.merge, "Separate files").clicked() {
                                state.merge = false;
                                if state.output_template == DEFAULT_MERGED_TEMPLATE {
                                    state.output_template = DEFAULT_SEPARATE_TEMPLATE.to_string();
                                }
                            }
                            if theme::radio_button(ui, state.merge, "Merge into 1 file").clicked() {
                                state.merge = true;
                                if state.output_template == DEFAULT_SEPARATE_TEMPLATE {
                                    state.output_template = DEFAULT_MERGED_TEMPLATE.to_string();
                                }
                            }
                        });

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Container")
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            theme::select_dropdown(
                                ui,
                                theme::DropdownOpts::new(
                                    "exp_container_combo",
                                    135.0,
                                    state.container_format.label(),
                                )
                                .popup_min_w(156.0),
                                |ui| {
                                    for c in ContainerFormat::ALL {
                                        if theme::dropdown_option(
                                            ui,
                                            c.label(),
                                            state.container_format == c,
                                        ) {
                                            state.container_format = c;
                                        }
                                    }
                                },
                            );
                            theme::checkbox(ui, &mut state.audio_only, "Audio-only", true);
                        });

                        ui.add_space(6.0);
                        let tpl_w = ui.available_width().max(180.0);
                        theme::text_input(
                            ui,
                            &mut state.output_template,
                            theme::TextInputOpts::new(tpl_w)
                                .monospace()
                                .hint(DEFAULT_SEPARATE_TEMPLATE),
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
                        let (prev_seg_name, prev_s, prev_e) =
                            first_segment.unwrap_or(("Segment 01", 0.0, 10.0));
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
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(preview_name)
                                    .monospace()
                                    .small()
                                    .color(theme::FOCUS_RING),
                            )
                            .truncate(),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Times use dots because colons are illegal in Windows filenames.",
                            )
                            .small()
                            .color(theme::TEXT_DISABLED),
                        );
                    });

                // RIGHT COLUMN: Bounded ScrollArea so expanding Advanced remux never stretches modal
                egui::Frame::new()
                    .fill(theme::BG_ELEVATED)
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                    .inner_margin(egui::Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .show(&mut cols[1], |ui| {
                        ui.set_min_size(Vec2::new(346.0, 456.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Tracks")
                                    .small()
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::tonal_button(ui, "Uncheck all", theme::BTN_H_SM)
                                        .clicked()
                                    {
                                        state.selected_track_ids.clear();
                                    }
                                    if theme::tonal_button(ui, "Check all", theme::BTN_H_SM)
                                        .clicked()
                                    {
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
                        ui.add_space(6.0);

                        egui::ScrollArea::vertical()
                            .id_salt("exp_right_col_scroll")
                            .max_height(424.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for t in &media.tracks {
                                    if t.codec_type == "video" {
                                        let mut vid_on = !state.audio_only;
                                        let vid_lbl = format!(
                                            "#{} {} · video (required)",
                                            t.stream_index,
                                            t.codec_name.to_ascii_uppercase()
                                        );
                                        let cb = theme::checkbox(ui, &mut vid_on, &vid_lbl, false);
                                        theme::tooltip(
                                            cb,
                                            "Video is required unless Audio-only is checked.",
                                            None,
                                        );
                                        continue;
                                    }
                                    let mut checked =
                                        state.selected_track_ids.contains(&t.stream_index);
                                    let title_part = if t.title.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" {}", t.title)
                                    };
                                    let lbl = format!(
                                        "#{} [{}]{} · {} ({})",
                                        t.stream_index,
                                        t.language,
                                        title_part,
                                        t.codec_name,
                                        t.codec_type
                                    );
                                    if theme::checkbox(ui, &mut checked, &lbl, true).changed() {
                                        if checked {
                                            state.selected_track_ids.insert(t.stream_index);
                                        } else {
                                            state.selected_track_ids.remove(&t.stream_index);
                                        }
                                    }
                                }

                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Checked tracks are included. Language priority sets track order.",
                                    )
                                    .small()
                                    .color(theme::TEXT_DISABLED),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Lang priority")
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    let lang_w = ui.available_width().max(120.0);
                                    theme::text_input(
                                        ui,
                                        &mut state.lang_order_csv,
                                        theme::TextInputOpts::new(lang_w)
                                            .monospace()
                                            .hint("eng, jpn (3-letter ISO codes)"),
                                    );
                                });

                                ui.add_space(10.0);
                                theme::divider_h(ui);
                                ui.add_space(6.0);

                                let adv_changed = usize::from(
                                    state.avoid_negative_ts != AvoidNegativeTs::MakeZero,
                                ) + usize::from(!state.mov_faststart)
                                    + usize::from(!state.preserve_metadata)
                                    + usize::from(!state.preserve_chapters)
                                    + usize::from(state.segments_to_chapters)
                                    + usize::from(
                                        state.conflict_policy == ConflictPolicy::Overwrite,
                                    );
                                let adv_hdr = if adv_changed > 0 {
                                    format!("Advanced remux options · {adv_changed} non-default")
                                } else {
                                    "Advanced remux options".to_string()
                                };

                                theme::disclosure_section(
                                    ui,
                                    "exp_adv_remux",
                                    &adv_hdr,
                                    false,
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Fix timestamp offset")
                                                    .small()
                                                    .color(theme::TEXT_SECONDARY),
                                            );
                                            theme::select_dropdown(
                                                ui,
                                                theme::DropdownOpts::new(
                                                    "exp_avoid_neg_ts",
                                                    135.0,
                                                    state.avoid_negative_ts.label(),
                                                )
                                                .popup_min_w(160.0),
                                                |ui| {
                                                    for opt in [
                                                        AvoidNegativeTs::MakeZero,
                                                        AvoidNegativeTs::Auto,
                                                        AvoidNegativeTs::Disabled,
                                                    ] {
                                                        if theme::dropdown_option(
                                                            ui,
                                                            opt.label(),
                                                            state.avoid_negative_ts == opt,
                                                        ) {
                                                            state.avoid_negative_ts = opt;
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                        theme::checkbox(
                                            ui,
                                            &mut state.mov_faststart,
                                            "Optimize MP4 for web streaming (faststart)",
                                            true,
                                        );
                                        theme::checkbox(
                                            ui,
                                            &mut state.preserve_metadata,
                                            "Preserve source metadata",
                                            true,
                                        );
                                        theme::checkbox(
                                            ui,
                                            &mut state.preserve_chapters,
                                            "Preserve source chapters",
                                            true,
                                        );
                                        theme::checkbox(
                                            ui,
                                            &mut state.segments_to_chapters,
                                            "Create chapters from merged segments",
                                            state.merge,
                                        );
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("If file exists")
                                                    .small()
                                                    .color(theme::TEXT_SECONDARY),
                                            );
                                            let mut overwrite =
                                                state.conflict_policy == ConflictPolicy::Overwrite;
                                            if theme::checkbox(
                                                ui,
                                                &mut overwrite,
                                                "Overwrite existing files",
                                                true,
                                            )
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
            });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(
                        "Outputs to selected folder without modifying the source file.",
                    )
                    .small()
                    .color(theme::TEXT_DISABLED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_start = range_count > 0;
                    ui.add_enabled_ui(can_start, |ui| {
                        if theme::icon_label_button_h(
                            ui,
                            Icon::Export,
                            "Start export",
                            theme::BTN_H_LG,
                            false,
                            true,
                            can_start,
                        )
                        .clicked()
                        {
                            outcome = ExportDialogOutcome::StartExport;
                        }
                    });
                    if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                        close_clicked = true;
                    }
                });
            });
        },
    );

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

    const BODY_W: f32 = 552.0;
    const BODY_H: f32 = 248.0;

    theme::modal_window(
        ctx,
        "vmax_settings_modal",
        "Settings",
        Vec2::new(580.0, 418.0),
        true,
        &mut keep_open,
        |ui| {
            // Full-width segmented tab strip aligned flush with body container
            egui::Frame::new()
                .fill(theme::BG_RECESSED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    ui.set_width(BODY_W - 6.0);
                    let tab_w = ((BODY_W - 14.0) / 3.0).floor();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (tab_val, tab_lbl) in [
                            (PrefsTab::GeneralOutput, "General & output"),
                            (PrefsTab::Timeline, "Timeline"),
                            (PrefsTab::ExportTools, "Export & tools"),
                        ] {
                            let active = state.tab == tab_val;
                            if theme::tab_button(ui, tab_lbl, active, tab_w).clicked() {
                                state.tab = tab_val;
                            }
                        }
                    });
                });

            ui.add_space(8.0);

            // Exact locked body frame: set_min_size + set_max_size enforces 0.0 px delta across all 3 tabs
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    let exact = Vec2::new(BODY_W - 28.0, BODY_H - 28.0);
                    ui.set_min_size(exact);
                    ui.set_max_size(exact);
                    ui.vertical(|ui| {
                        ui.set_min_size(exact);
                        match state.tab {
                            PrefsTab::GeneralOutput => {
                                egui::Grid::new("prefs_general_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 10.0])
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("Default output folder")
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.horizontal(|ui| {
                                            if theme::radio_button(
                                                ui,
                                                state.draft.output_dir_mode
                                                    == OutputDirMode::SameAsSource,
                                                "Same as source",
                                            )
                                            .clicked()
                                            {
                                                state.draft.output_dir_mode =
                                                    OutputDirMode::SameAsSource;
                                            }
                                            if theme::radio_button(
                                                ui,
                                                state.draft.output_dir_mode == OutputDirMode::Custom,
                                                "Custom",
                                            )
                                            .clicked()
                                            {
                                                state.draft.output_dir_mode = OutputDirMode::Custom;
                                            }
                                        });
                                        ui.end_row();

                                        // Always mounted, disabled when SameAsSource (zero shift!)
                                        ui.label(
                                            egui::RichText::new("Custom path").color(
                                                if state.draft.output_dir_mode == OutputDirMode::Custom {
                                                    theme::TEXT_SECONDARY
                                                } else {
                                                    theme::TEXT_DISABLED
                                                },
                                            ),
                                        );
                                        ui.add_enabled_ui(
                                            state.draft.output_dir_mode == OutputDirMode::Custom,
                                            |ui| {
                                                ui.horizontal(|ui| {
                                                    theme::text_input(
                                                        ui,
                                                        &mut state.draft.default_output_dir,
                                                        theme::TextInputOpts::new(296.0)
                                                            .height(theme::BTN_H_MD)
                                                            .monospace()
                                                            .enabled(
                                                                state.draft.output_dir_mode
                                                                    == OutputDirMode::Custom,
                                                            )
                                                            .hint("Select output folder..."),
                                                    );
                                                    if theme::tonal_button(
                                                        ui,
                                                        "Browse...",
                                                        theme::BTN_H_MD,
                                                    )
                                                    .clicked()
                                                        && let Some(dir) =
                                                            rfd::FileDialog::new().pick_folder()
                                                    {
                                                        state.draft.default_output_dir =
                                                            dir.to_string_lossy().into_owned();
                                                    }
                                                });
                                            },
                                        );
                                        ui.end_row();

                                        ui.label(
                                            egui::RichText::new("Default container")
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        theme::select_dropdown(
                                            ui,
                                            theme::DropdownOpts::new(
                                                "prefs_container",
                                                170.0,
                                                state.draft.default_container.label(),
                                            )
                                            .popup_min_w(176.0),
                                            |ui| {
                                                for c in ContainerFormat::ALL {
                                                    if theme::dropdown_option(
                                                        ui,
                                                        c.label(),
                                                        state.draft.default_container == c,
                                                    ) {
                                                        state.draft.default_container = c;
                                                    }
                                                }
                                            },
                                        );
                                        ui.end_row();

                                        ui.label(
                                            egui::RichText::new("Language priority")
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.horizontal(|ui| {
                                            theme::text_input(
                                                ui,
                                                &mut state.lang_csv,
                                                theme::TextInputOpts::new(150.0)
                                                    .monospace()
                                                    .hint("eng, jpn"),
                                            );
                                            ui.label(
                                                egui::RichText::new("ISO 639-2 codes")
                                                    .small()
                                                    .color(theme::TEXT_DISABLED),
                                            );
                                        });
                                        ui.end_row();
                                    });

                                ui.add_space(10.0);
                                theme::checkbox(
                                    ui,
                                    &mut state.draft.default_separate_export,
                                    "Export each segment as a separate file",
                                    true,
                                );
                                ui.add_space(4.0);
                                let mut overwrite =
                                    state.draft.conflict_policy == ConflictPolicy::Overwrite;
                                if theme::checkbox(
                                    ui,
                                    &mut overwrite,
                                    "Overwrite existing files",
                                    true,
                                )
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
                                theme::checkbox(
                                    ui,
                                    &mut state.draft.snap_keyframes,
                                    "Snap Lossless Copy starts to nearest keyframe",
                                    true,
                                );
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Large videos open instantly from container headers without full-file scans. The timeline follows playback page by page and pauses auto-follow whenever you pan manually.",
                                    )
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                                );
                            }
                            PrefsTab::ExportTools => {
                                egui::Grid::new("prefs_export_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 10.0])
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("Default encoder (Re-encode)")
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        theme::select_dropdown(
                                            ui,
                                            theme::DropdownOpts::new(
                                                "prefs_enc",
                                                240.0,
                                                state.draft.default_encoder.label(),
                                            )
                                            .popup_min_w(240.0),
                                            |ui| {
                                                for enc in VideoEncoder::ALL {
                                                    if theme::dropdown_option(
                                                        ui,
                                                        enc.label(),
                                                        state.draft.default_encoder == enc,
                                                    ) {
                                                        state.draft.default_encoder = enc;
                                                    }
                                                }
                                            },
                                        );
                                        ui.end_row();

                                        ui.label(
                                            egui::RichText::new("Default quality (CRF)")
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        theme::slider_u8(
                                            ui,
                                            &mut state.draft.default_crf,
                                            14..=28,
                                        );
                                        ui.end_row();
                                    });
                                ui.add_space(10.0);
                                theme::checkbox(
                                    ui,
                                    &mut state.draft.mov_faststart,
                                    "Optimize MP4 for web streaming (faststart)",
                                    true,
                                );
                                theme::checkbox(
                                    ui,
                                    &mut state.draft.preserve_metadata,
                                    "Preserve source metadata by default",
                                    true,
                                );
                                theme::checkbox(
                                    ui,
                                    &mut state.draft.preserve_chapters,
                                    "Preserve source chapters by default",
                                    true,
                                );
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Export tools (FFmpeg, FFprobe, and smart-media-cutter) are detected automatically from bin/ or your system PATH.",
                                    )
                                    .small()
                                    .color(theme::TEXT_DISABLED),
                                );
                            }
                        }
                    });
                });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::tonal_button(ui, "Reset defaults", theme::BTN_H_LG).clicked() {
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
                    if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                        cancel_clicked = true;
                    }
                });
            });
        },
    );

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

    theme::modal_window(
        ctx,
        "vmax_export_progress_modal",
        "Export Progress",
        Vec2::new(480.0, 220.0),
        !state.running,
        &mut keep_open,
        |ui| {
        egui::Frame::new()
            .fill(theme::BG_ELEVATED)
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_size(Vec2::new(426.0, 92.0));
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
                ui.add_space(8.0);
                theme::progress_bar(ui, state.fraction, state.running);
                if state.running {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Finished segments are kept; the current file is discarded if canceled.",
                        )
                        .small()
                        .color(theme::TEXT_DISABLED),
                    );
                }
                if let Some(err) = &state.error {
                    ui.add_space(6.0);
                    ui.colored_label(theme::CUT_DANGER, err);
                }
            });

        ui.add_space(8.0);
        theme::divider_h(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !state.running
                && let Some(first) = state.outputs.first()
                && theme::icon_label_button_h(
                    ui,
                    Icon::Folder,
                    "Reveal output folder",
                    theme::BTN_H_LG,
                    false,
                    false,
                    true,
                )
                .clicked()
            {
                let _ = reveal_in_file_manager(first);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state.running {
                    if theme::icon_label_button_h(
                        ui,
                        Icon::Close,
                        "Cancel export",
                        theme::BTN_H_LG,
                        false,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        cancel_requested = true;
                    }
                } else if theme::primary_button(ui, "Close").clicked() {
                    state.open = false;
                }
            });
        });
    },
    );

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
    let mut close_clicked = false;
    theme::modal_window(
        ctx,
        "vmax_about_modal",
        "About VMAX Cut",
        Vec2::new(480.0, 488.0),
        true,
        open,
        |ui| {
            ui.horizontal(|ui| {
                if let Some(tex) = brand_lockup {
                    ui.image((tex.id(), Vec2::splat(44.0)));
                    ui.add_space(10.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("VMAX Cut")
                            .strong()
                            .size(18.0)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Version {} — Instant, frame-accurate video trimmer",
                            crate::config::APP_VERSION
                        ))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                });
            });
            ui.add_space(8.0);

            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_min_width(428.0);
                    ui.label(
                        egui::RichText::new("Keyboard shortcuts")
                            .small()
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("vmax_shortcuts_grid")
                        .num_columns(2)
                        .spacing([20.0, 5.0])
                        .show(ui, |ui| {
                            for (k, d) in [
                                ("Space", "Play / pause"),
                                (", / .", "Step back / forward 1 frame"),
                                ("Left / Right", "Seek -5s / +5s"),
                                ("Alt+Left / Alt+Right", "Previous / next keyframe"),
                                ("I / O / Esc", "Mark In / Mark Out / cancel"),
                                ("S / M / Del", "Split / merge / delete segment"),
                                ("X / Ctrl+A", "Toggle check / select all"),
                                ("Ctrl+B", "Show / hide Segments panel"),
                                ("Ctrl+Wheel / Ctrl+0", "Playhead zoom / reset fit"),
                                ("Shift+P / Shift+K", "Preview all segments / toggle keyframe snap"),
                                ("Ctrl+S / Ctrl+E / F12", "Save project / export / snapshot"),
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

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary_button(ui, "Close").clicked() {
                    close_clicked = true;
                }
            });
        },
    );
    if close_clicked {
        *open = false;
    }
}

pub enum UnsavedChangesOutcome {
    None,
    SaveAndClose,
    DiscardAndClose,
    Cancel,
}

pub fn show_unsaved_changes_dialog(
    ctx: &egui::Context,
    open: &mut bool,
) -> UnsavedChangesOutcome {
    if !*open {
        return UnsavedChangesOutcome::None;
    }
    let mut outcome = UnsavedChangesOutcome::None;
    let mut keep_open = *open;

    theme::modal_window(
        ctx,
        "vmax_unsaved_modal",
        "Unsaved Changes",
        Vec2::new(420.0, 178.0),
        true,
        &mut keep_open,
        |ui| {
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(366.0);
                    ui.label(
                        egui::RichText::new("You have unsaved segment edits.")
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Save your project before closing VMAX Cut?")
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::danger_tonal_button(ui, "Discard & close", theme::BTN_H_LG).clicked() {
                    outcome = UnsavedChangesOutcome::DiscardAndClose;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "Save & close").clicked() {
                        outcome = UnsavedChangesOutcome::SaveAndClose;
                    }
                    if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                        outcome = UnsavedChangesOutcome::Cancel;
                    }
                });
            });
        },
    );

    if !keep_open && matches!(outcome, UnsavedChangesOutcome::None) {
        outcome = UnsavedChangesOutcome::Cancel;
    }
    if !matches!(outcome, UnsavedChangesOutcome::None) {
        *open = false;
    }
    outcome
}
