//! Standardized, Zero-Shift VMAX-styled modals:
//! - Shared modal backdrop scrim (`show_modal_backdrop`) for visual focus isolation
//! - Zero-shift Export Media modal (`768×592`, bounded scrollable right column, disabled-not-unmounted CRF)
//! - Zero-shift 3-tab Settings modal (`580×410`, full-width segmented tab strip, exact locked `552×252` body,
//!   always-mounted Custom folder row so tab & radio switches move 0.0 px)
//! - Standardized Export Progress (`480×205`), About VMAX Cut (`480×430`), and Unsaved Changes (`420×164`)

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{Color32, CornerRadius, Stroke, Vec2};

use crate::config::{
    AppSettings, StorageMode, default_output_dir, default_snapshot_dir, reveal_in_file_manager,
    settings_path, storage_mode, ui_state_path,
};
use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, CutMode, ExportMode, MediaInfo,
    OutputDirMode, Segment, VideoEncoder,
};
use crate::core::timecode::format_timecode;
use crate::engine::export_plan::{
    DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE, build_export_preview, format_estimated_size,
};
use crate::theme::{self, Icon};
use crate::ui::track_selector::{TrackSelectorOpts, show_track_selector};

/// Paint a soft full-viewport backdrop scrim behind any open modal window.
pub fn show_modal_backdrop(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("vmax_modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportTab {
    #[default]
    OutputFormat,
    Tracks,
    Advanced,
}

#[derive(Debug, Clone)]
pub struct ExportModalState {
    pub open: bool,
    pub active_tab: ExportTab,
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
            active_tab: ExportTab::OutputFormat,
            video_mode: settings.default_export_mode,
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
            output_dir: match settings.output_dir_mode {
                OutputDirMode::SameAsSource => String::new(),
                OutputDirMode::Custom => settings
                    .resolved_output_dir()
                    .to_string_lossy()
                    .into_owned(),
            },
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

    /// Synchronize persistent `AppSettings` changes into the active workspace export profile.
    pub fn apply_settings(&mut self, settings: &AppSettings) {
        let prev_merge = self.merge;
        self.video_mode = settings.default_export_mode;
        self.merge = !settings.default_separate_export;
        if self.merge != prev_merge {
            if self.merge && self.output_template == DEFAULT_SEPARATE_TEMPLATE {
                self.output_template = DEFAULT_MERGED_TEMPLATE.to_string();
            } else if !self.merge && self.output_template == DEFAULT_MERGED_TEMPLATE {
                self.output_template = DEFAULT_SEPARATE_TEMPLATE.to_string();
            }
        }
        self.snap_to_keyframes = settings.snap_keyframes;
        self.video_encoder = settings.default_encoder;
        self.crf = settings.default_crf;
        self.output_dir = match settings.output_dir_mode {
            OutputDirMode::SameAsSource => String::new(),
            OutputDirMode::Custom => settings
                .resolved_output_dir()
                .to_string_lossy()
                .into_owned(),
        };
        self.lang_order_csv = settings.lang_priority.join(",");
        self.container_format = settings.default_container;
        self.avoid_negative_ts = settings.avoid_negative_ts;
        self.mov_faststart = settings.mov_faststart;
        self.preserve_metadata = settings.preserve_metadata;
        self.preserve_chapters = settings.preserve_chapters;
        self.conflict_policy = settings.conflict_policy;
    }
}

pub enum ExportDialogOutcome {
    None,
    StartExport,
    SetOutputDir(PathBuf),
    UseSourceDir,
    ResetDefaults,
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

fn mode_radio_row(
    ui: &mut egui::Ui,
    current: &mut ExportMode,
    target: ExportMode,
    title: &str,
    badge: &str,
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
        let row_w = ui.available_width().max(180.0);
        let resp = egui::Frame::new()
            .fill(fill)
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(9, 7))
            .stroke(Stroke::new(1.0_f32, stroke_col))
            .show(ui, |ui| {
                ui.set_min_width((row_w - 20.0).max(150.0));
                ui.horizontal(|ui| {
                    let radio_resp = theme::radio_button(ui, selected, "");
                    radio_resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::RadioButton,
                            enabled,
                            selected,
                            title,
                        )
                    });
                    if radio_resp.clicked() {
                        *current = target;
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::Frame::new()
                                        .fill(theme::BG_PANEL)
                                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                        .inner_margin(egui::Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(badge)
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(theme::FOCUS_RING),
                                            );
                                        });
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(title)
                                                        .strong()
                                                        .color(theme::TEXT_PRIMARY),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                },
                            );
                        });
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
    ui.add_space(5.0);
}

fn spec_kv_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .small()
                .color(theme::TEXT_SECONDARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(value)
                        .small()
                        .color(theme::TEXT_PRIMARY),
                )
                .truncate(),
            );
        });
    });
}

fn build_ffmpeg_preview_cmd(
    state: &ExportModalState,
    media: &MediaInfo,
    ranges: &[(f64, f64)],
    sample_out_name: &str,
) -> String {
    let in_name = media
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("input.mkv");
    let out_ext = std::path::Path::new(sample_out_name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_mp4_mov = matches!(out_ext.as_str(), "mp4" | "mov" | "m4v" | "m4a");
    let mut parts = if state.merge && ranges.len() > 1 {
        vec![
            format!("# Cut {} segments from \"{in_name}\" &&", ranges.len()),
            "ffmpeg".to_string(),
            "-f".to_string(),
            "concat".to_string(),
            "-safe".to_string(),
            "0".to_string(),
            "-i".to_string(),
            "concat_list.txt".to_string(),
        ]
    } else {
        let (s, e) = ranges
            .first()
            .copied()
            .unwrap_or((0.0, media.duration.min(10.0)));
        let dur = (e - s).max(0.01);
        vec![
            "ffmpeg".to_string(),
            "-ss".to_string(),
            format!("{s:.2}"),
            "-i".to_string(),
            format!("\"{in_name}\""),
            "-t".to_string(),
            format!("{dur:.2}"),
        ]
    };
    if state.audio_only {
        parts.push("-vn".to_string());
    } else {
        match state.video_mode {
            ExportMode::Copy => parts.extend(["-c".to_string(), "copy".to_string()]),
            ExportMode::SmartCut => parts.push("[smartcut boundary + -c copy]".to_string()),
            ExportMode::ReEncode => {
                parts.extend([
                    "-c:v".to_string(),
                    state.video_encoder.ffmpeg_name().to_string(),
                ]);
                if state.video_encoder != VideoEncoder::ProRes422Hq {
                    parts.extend(["-crf".to_string(), state.crf.to_string()]);
                }
                if state.autocrop {
                    parts.extend(["-vf".to_string(), "crop=...".to_string()]);
                }
            }
            ExportMode::Ffv1 => {
                parts.extend([
                    "-c:v".to_string(),
                    "ffv1".to_string(),
                    "-c:a".to_string(),
                    "flac".to_string(),
                ]);
            }
        }
    }
    if state.mov_faststart && !state.audio_only && is_mp4_mov {
        parts.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }
    if state.avoid_negative_ts != AvoidNegativeTs::Disabled {
        parts.extend([
            "-avoid_negative_ts".to_string(),
            state.avoid_negative_ts.ffmpeg_arg().to_string(),
        ]);
    }
    parts.push(format!("\"{sample_out_name}\""));
    parts.join(" ")
}

#[allow(clippy::too_many_arguments)]
pub fn show_export_dialog(
    ctx: &egui::Context,
    state: &mut ExportModalState,
    media: &MediaInfo,
    cut_mode: CutMode,
    output_dir_mode: OutputDirMode,
    checked_count: usize,
    total_segments: usize,
    ranges: &[(f64, f64)],
    segments: &[Segment],
    total_duration_sec: f64,
    estimated_bytes: Option<u64>,
) -> ExportDialogOutcome {
    if !state.open {
        return ExportDialogOutcome::None;
    }
    let mut outcome = ExportDialogOutcome::None;
    let mut keep_open = state.open;
    let mut close_clicked = false;
    let range_count = ranges.len();

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() - 48.0).clamp(880.0, 1120.0);
    let modal_h = (screen.height() - 48.0).clamp(560.0, 672.0);

    theme::modal_window(
        ctx,
        "vmax_export_modal",
        "Export media",
        Vec2::new(modal_w, modal_h),
        true,
        &mut keep_open,
        |ui| {
            // Header: Scope pills + Mode badge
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

                let mode_pill_txt = if cut_mode == CutMode::Cut {
                    "Mode: Cut"
                } else {
                    "Mode: Keep"
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::new()
                        .fill(if cut_mode == CutMode::Cut {
                            theme::cut_danger_soft()
                        } else {
                            theme::BG_ELEVATED
                        })
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .stroke(Stroke::new(
                            1.0_f32,
                            if cut_mode == CutMode::Cut {
                                theme::CUT_DANGER
                            } else {
                                theme::BORDER_STRONG
                            },
                        ))
                        .inner_margin(egui::Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(mode_pill_txt)
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                });
            });

            ui.add_space(10.0);

            // 3-Column Studio Layout: Pre-allocated exact body_rect partitioned into 3 flush Rects.
            // Derived strictly from modal_w / modal_h (never ui.available_width()) -> 0.0 px drift.
            let inner_w = (modal_w - 28.0).max(820.0);
            let body_h = (modal_h - 122.0).max(400.0);
            let col_gap = 12.0_f32;
            let left_w = 268.0_f32;
            let right_w = 324.0_f32;

            // Precompute preview filenames for both Right Column and FFmpeg command preview
            let mut sorted_active: Vec<&Segment> = segments
                .iter()
                .filter(|s| !state.export_checked_only || s.enabled)
                .collect();
            sorted_active.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
            let paired_ranges: Vec<(f64, f64, String)> = ranges
                .iter()
                .enumerate()
                .map(|(i, &(s, e))| {
                    let name = if cut_mode == CutMode::Keep {
                        sorted_active
                            .get(i)
                            .map(|seg| seg.name.clone())
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    (s, e, name)
                })
                .collect();
            let selected_ids: Vec<usize> = state.selected_track_ids.iter().copied().collect();
            let preview = build_export_preview(
                media,
                &paired_ranges,
                state.video_mode,
                state.container_format,
                state.video_encoder,
                state.audio_only,
                state.merge,
                &state.output_template,
                &selected_ids,
                &state.lang_order_csv,
                total_duration_sec,
                estimated_bytes,
                24,
            );
            let preview_ext = preview.extension;
            let preview_files = preview.files;
            let sample_out_name = preview_files
                .first()
                .map(|(n, _, _)| n.as_str())
                .unwrap_or("output.mkv");

            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(inner_w, body_h), egui::Sense::hover());
            let [left_rect, center_rect, right_rect] =
                theme::split_h(body_rect, [left_w, -1.0, right_w], col_gap);

            // ------------------------------------------------------------
            // 1. LEFT RAIL: Export Tier Cards + Reset
            // ------------------------------------------------------------
            theme::locked_panel(ui, left_rect, 12.0, |ui| {
                ui.label(
                    egui::RichText::new("Export tier")
                        .small()
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);

                mode_radio_row(
                    ui,
                    &mut state.video_mode,
                    ExportMode::Copy,
                    "Lossless Copy",
                    "Fastest",
                    "No re-encoding. Starts on nearest keyframe.",
                    true,
                );
                let sc_sub = if media.smart_cut_supported() {
                    "Re-encodes only cut edges; interior stays lossless."
                } else {
                    "Not supported for VP9 Profile 2/3 videos."
                };
                mode_radio_row(
                    ui,
                    &mut state.video_mode,
                    ExportMode::SmartCut,
                    "Smart Cut",
                    "Exact",
                    sc_sub,
                    media.smart_cut_supported(),
                );
                mode_radio_row(
                    ui,
                    &mut state.video_mode,
                    ExportMode::ReEncode,
                    "Re-encode",
                    "Compatible",
                    "Full encode using H.264, NVENC, or ProRes.",
                    true,
                );
                mode_radio_row(
                    ui,
                    &mut state.video_mode,
                    ExportMode::Ffv1,
                    "Archival FFV1",
                    "FFV1",
                    "FFV1 video and FLAC audio in Matroska (.mkv).",
                    true,
                );

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Matches Settings")
                                .small()
                                .color(theme::TEXT_DISABLED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let reset_r =
                                theme::tonal_button(ui, "Reset to Settings", theme::BTN_H_SM);
                            if theme::tooltip(reset_r, "Reload saved defaults from Settings", None)
                                .clicked()
                            {
                                outcome = ExportDialogOutcome::ResetDefaults;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    theme::divider_h(ui);
                });
            });

            // ------------------------------------------------------------
            // 2. CENTER INSPECTOR: Tabbed Output & Format | Tracks | Advanced
            // ------------------------------------------------------------
            theme::locked_panel(ui, center_rect, 12.0, |ui| {
                // Track badge count
                let selectable_tracks = media
                    .tracks
                    .iter()
                    .filter(|t| matches!(t.codec_type.as_str(), "audio" | "subtitle"))
                    .count();
                let chosen_tracks = media
                    .tracks
                    .iter()
                    .filter(|t| {
                        matches!(t.codec_type.as_str(), "audio" | "subtitle")
                            && state.selected_track_ids.contains(&t.stream_index)
                    })
                    .count();
                let vid_tracks = usize::from(
                    !state.audio_only && media.tracks.iter().any(|t| t.codec_type == "video"),
                );
                let tracks_tab_lbl = format!(
                    "Tracks ({}/{})",
                    chosen_tracks + vid_tracks,
                    selectable_tracks + vid_tracks
                );

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if theme::segmented_pill_button(
                        ui,
                        "Output & format",
                        state.active_tab == ExportTab::OutputFormat,
                        theme::BTN_H_SM,
                    )
                    .clicked()
                    {
                        state.active_tab = ExportTab::OutputFormat;
                    }
                    if theme::segmented_pill_button(
                        ui,
                        &tracks_tab_lbl,
                        state.active_tab == ExportTab::Tracks,
                        theme::BTN_H_SM,
                    )
                    .clicked()
                    {
                        state.active_tab = ExportTab::Tracks;
                    }
                    if theme::segmented_pill_button(
                        ui,
                        "Advanced",
                        state.active_tab == ExportTab::Advanced,
                        theme::BTN_H_SM,
                    )
                    .clicked()
                    {
                        state.active_tab = ExportTab::Advanced;
                    }
                });
                ui.add_space(6.0);
                theme::divider_h(ui);
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                                .id_salt("exp_center_scroll")
                                .max_height((body_h - 62.0).max(240.0))
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                                )
                                .auto_shrink([false, false])
                                .show(ui, |ui| match state.active_tab {
                                    ExportTab::OutputFormat => {
                                        // Output folder
                                        let is_source_dir =
                                            output_dir_mode == OutputDirMode::SameAsSource;
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Output folder")
                                                    .small()
                                                    .strong()
                                                    .color(theme::TEXT_PRIMARY),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if !is_source_dir
                                                        && theme::tonal_button(
                                                            ui,
                                                            "Use source",
                                                            theme::BTN_H_SM,
                                                        )
                                                        .clicked()
                                                    {
                                                        outcome =
                                                            ExportDialogOutcome::UseSourceDir;
                                                    }
                                                    ui.label(
                                                        egui::RichText::new(if is_source_dir {
                                                            "Same as source"
                                                        } else {
                                                            "Custom"
                                                        })
                                                        .small()
                                                        .color(theme::TEXT_DISABLED),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(4.0);
                                        let (shown_dir, dir_is_placeholder) = if is_source_dir {
                                            match media
                                                .path
                                                .parent()
                                                .filter(|p| !p.as_os_str().is_empty())
                                            {
                                                Some(p) => (p.to_string_lossy().into_owned(), false),
                                                None => (
                                                    "Same folder as source video".to_string(),
                                                    true,
                                                ),
                                            }
                                        } else if state.output_dir.trim().is_empty() {
                                            ("Select output folder...".to_string(), true)
                                        } else {
                                            (state.output_dir.clone(), false)
                                        };
                                        ui.horizontal(|ui| {
                                            let box_w = (ui.available_width() - 80.0).max(120.0);
                                            egui::Frame::new()
                                                .fill(theme::BG_CANVAS)
                                                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                                .stroke(Stroke::new(1.0_f32, theme::BORDER_STRONG))
                                                .inner_margin(egui::Margin::symmetric(8, 4))
                                                .show(ui, |ui| {
                                                    ui.set_width(box_w - 18.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&shown_dir)
                                                                .monospace()
                                                                .small()
                                                                .color(if dir_is_placeholder {
                                                                    theme::TEXT_DISABLED
                                                                } else {
                                                                    theme::TEXT_PRIMARY
                                                                }),
                                                        )
                                                        .truncate(),
                                                    );
                                                });
                                            if theme::tonal_button_fixed(
                                                ui,
                                                "Browse...",
                                                74.0,
                                                theme::BTN_H_SM,
                                                true,
                                            )
                                            .clicked()
                                                && let Some(dir) =
                                                    rfd::FileDialog::new().pick_folder()
                                            {
                                                outcome = ExportDialogOutcome::SetOutputDir(dir);
                                            }
                                        });

                                        ui.add_space(6.0);
                                        ui.label(
                                            egui::RichText::new("Output")
                                                .small()
                                                .strong()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            let sep_lbl = if state.merge {
                                                "Separate files".to_string()
                                            } else {
                                                format!("Separate files ({range_count})")
                                            };
                                            if theme::segmented_pill_button(
                                                ui,
                                                &sep_lbl,
                                                !state.merge,
                                                theme::BTN_H_SM,
                                            )
                                            .clicked()
                                            {
                                                state.merge = false;
                                                if state.output_template == DEFAULT_MERGED_TEMPLATE
                                                {
                                                    state.output_template =
                                                        DEFAULT_SEPARATE_TEMPLATE.to_string();
                                                }
                                            }
                                            if theme::segmented_pill_button(
                                                ui,
                                                "Merged file (1)",
                                                state.merge,
                                                theme::BTN_H_SM,
                                            )
                                            .clicked()
                                            {
                                                state.merge = true;
                                                if state.output_template
                                                    == DEFAULT_SEPARATE_TEMPLATE
                                                {
                                                    state.output_template =
                                                        DEFAULT_MERGED_TEMPLATE.to_string();
                                                }
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    theme::checkbox(
                                                        ui,
                                                        &mut state.audio_only,
                                                        "Audio-only",
                                                        true,
                                                    );
                                                },
                                            );
                                        });

                                        ui.add_space(6.0);
                                        let (pair_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 44.0),
                                            egui::Sense::hover(),
                                        );
                                        let [c_left, c_right] =
                                            theme::split_h(pair_rect, [-1.0, -1.0], 10.0);
                                        let mut left_col = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(c_left)
                                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                                        );
                                        left_col.label(
                                            egui::RichText::new("Container")
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        left_col.add_space(3.0);
                                        let is_ffv1 = state.video_mode == ExportMode::Ffv1
                                            && !state.audio_only;
                                        let container_lbl = if is_ffv1 {
                                            ContainerFormat::Mkv.label()
                                        } else {
                                            state.container_format.label()
                                        };
                                        left_col.add_enabled_ui(!is_ffv1, |ui| {
                                            theme::select_dropdown(
                                                ui,
                                                theme::DropdownOpts::new(
                                                    "exp_container_combo",
                                                    c_left.width().max(110.0),
                                                    container_lbl,
                                                )
                                                .popup_min_w(160.0),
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
                                        });
                                        let mut right_col = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(c_right)
                                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                                        );
                                        right_col.label(
                                            egui::RichText::new("When output file exists")
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        right_col.add_space(3.0);
                                        theme::select_dropdown(
                                            &mut right_col,
                                            theme::DropdownOpts::new(
                                                "exp_conflict_combo",
                                                c_right.width().max(110.0),
                                                state.conflict_policy.label(),
                                            )
                                            .popup_min_w(190.0),
                                            |ui| {
                                                for cp in ConflictPolicy::ALL {
                                                    if theme::dropdown_option(
                                                        ui,
                                                        cp.label(),
                                                        state.conflict_policy == cp,
                                                    ) {
                                                        state.conflict_policy = cp;
                                                    }
                                                }
                                            },
                                        );

                                        ui.add_space(6.0);
                                        theme::divider_h(ui);
                                        ui.add_space(6.0);

                                        ui.allocate_ui_with_layout(
                                            Vec2::new(ui.available_width(), 92.0),
                                            egui::Layout::top_down(egui::Align::LEFT),
                                            |ui| match state.video_mode {
                                            ExportMode::Copy => {
                                                ui.label(
                                                    egui::RichText::new("Lossless Copy options")
                                                        .small()
                                                        .strong()
                                                        .color(theme::TEXT_PRIMARY),
                                                );
                                                ui.add_space(4.0);
                                                theme::checkbox(
                                                    ui,
                                                    &mut state.snap_to_keyframes,
                                                    "Snap starts to nearest preceding keyframe",
                                                    !state.audio_only,
                                                );
                                                ui.label(
                                                    egui::RichText::new(if state.audio_only {
                                                        "Video keyframe snapping is not needed for audio-only extraction."
                                                    } else {
                                                        "Avoids frozen leading frames during stream copy."
                                                    })
                                                    .small()
                                                    .color(theme::TEXT_DISABLED),
                                                );
                                            }
                                            ExportMode::SmartCut => {
                                                ui.label(
                                                    egui::RichText::new("Smart Cut options")
                                                        .small()
                                                        .strong()
                                                        .color(theme::TEXT_PRIMARY),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    egui::RichText::new(
                                                        "Only the cut edges are re-encoded; everything in between stays lossless.",
                                                    )
                                                    .small()
                                                    .color(theme::TEXT_SECONDARY),
                                                );
                                            }
                                            ExportMode::ReEncode => {
                                                ui.label(
                                                    egui::RichText::new("Re-encode options")
                                                        .small()
                                                        .strong()
                                                        .color(theme::TEXT_PRIMARY),
                                                );
                                                ui.add_space(4.0);
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new("Encoder")
                                                            .small()
                                                            .color(theme::TEXT_SECONDARY),
                                                    );
                                                    let enc_w = ui.available_width().max(220.0);
                                                    theme::select_dropdown(
                                                        ui,
                                                        theme::DropdownOpts::new(
                                                            "exp_enc_combo",
                                                            enc_w,
                                                            state.video_encoder.label(),
                                                        )
                                                        .popup_min_w(enc_w.max(296.0)),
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
                                                ui.add_enabled_ui(
                                                    state.video_encoder != VideoEncoder::ProRes422Hq,
                                                    |ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                egui::RichText::new(
                                                                    "Quality (CRF)",
                                                                )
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
                                                ui.label(
                                                    egui::RichText::new("Archival FFV1 options")
                                                        .small()
                                                        .strong()
                                                        .color(theme::TEXT_PRIMARY),
                                                );
                                                ui.add_space(4.0);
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
                                        });

                                        ui.add_space(6.0);
                                        theme::divider_h(ui);
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Filename template")
                                                    .small()
                                                    .strong()
                                                    .color(theme::TEXT_PRIMARY),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "Colons become dots on Windows",
                                                        )
                                                        .small()
                                                        .color(theme::TEXT_DISABLED),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(4.0);
                                        let tpl_w = ui.available_width().max(180.0);
                                        theme::text_input(
                                            ui,
                                            &mut state.output_template,
                                            theme::TextInputOpts::new(tpl_w)
                                                .monospace()
                                                .hint(DEFAULT_SEPARATE_TEMPLATE),
                                        );
                                        ui.add_space(5.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                            for tok in [
                                                "{filename}",
                                                "{segment_name}",
                                                "{index}",
                                                "{start}",
                                                "{end}",
                                            ] {
                                                let enabled = !(state.merge && tok != "{filename}");
                                                ui.add_enabled_ui(enabled, |ui| {
                                                    let resp = theme::tonal_button(
                                                        ui,
                                                        tok,
                                                        theme::BTN_H_SM,
                                                    );
                                                    let resp = if !enabled {
                                                        theme::tooltip(
                                                            resp,
                                                            "Applies to separate-file exports only",
                                                            None,
                                                        )
                                                    } else {
                                                        resp
                                                    };
                                                    if resp.clicked() {
                                                        state.output_template.push_str(tok);
                                                    }
                                                });
                                            }
                                        });
                                    }
                                    ExportTab::Tracks => {
                                        show_track_selector(
                                            ui,
                                            media,
                                            &mut state.selected_track_ids,
                                            &mut state.lang_order_csv,
                                            &TrackSelectorOpts {
                                                heading: "Included tracks",
                                                scroll_id: "exp_tracks_scroll",
                                                max_height: (body_h - 190.0).max(160.0),
                                                audio_only: state.audio_only,
                                                show_rule_subtext: true,
                                                compact_lang_input: false,
                                            },
                                        );
                                    }
                                    ExportTab::Advanced => {
                                        ui.label(
                                            egui::RichText::new("Remux & timestamps")
                                                .small()
                                                .strong()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                        ui.add_space(6.0);
                                        let ts_lbl = ui.label(
                                            egui::RichText::new("Timestamp offset")
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        theme::tooltip(
                                            ts_lbl,
                                            "FFmpeg flag: -avoid_negative_ts",
                                            None,
                                        );
                                        ui.add_space(3.0);
                                        theme::select_dropdown(
                                            ui,
                                            theme::DropdownOpts::new(
                                                "exp_avoid_neg_ts",
                                                240.0,
                                                state.avoid_negative_ts.label(),
                                            )
                                            .popup_min_w(240.0),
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
                                        ui.add_space(6.0);
                                        let fs_r = theme::checkbox(
                                            ui,
                                            &mut state.mov_faststart,
                                            "Optimize MP4 for web streaming (faststart)",
                                            true,
                                        );
                                        theme::tooltip(
                                            fs_r,
                                            "FFmpeg flag: -movflags +faststart (MP4/MOV only)",
                                            None,
                                        );

                                        ui.add_space(10.0);
                                        theme::divider_h(ui);
                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new("Metadata & chapters")
                                                .small()
                                                .strong()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                        ui.add_space(4.0);
                                        let meta_r = theme::checkbox(
                                            ui,
                                            &mut state.preserve_metadata,
                                            "Keep file metadata tags",
                                            true,
                                        );
                                        theme::tooltip(
                                            meta_r,
                                            "FFmpeg flag: -map_metadata 0",
                                            None,
                                        );
                                        let chap_r = theme::checkbox(
                                            ui,
                                            &mut state.preserve_chapters,
                                            "Keep source chapters",
                                            true,
                                        );
                                        theme::tooltip(
                                            chap_r,
                                            "FFmpeg flag: -map_chapters 0",
                                            None,
                                        );
                                        theme::checkbox(
                                            ui,
                                            &mut state.segments_to_chapters,
                                            "Write segments as chapters (merged only)",
                                            state.merge,
                                        );
                                    }
                                });
            });

            // ------------------------------------------------------------
            // 3. RIGHT COLUMN: Files to write + Export summary + FFmpeg command
            // ------------------------------------------------------------
            theme::locked_panel(ui, right_rect, 12.0, |ui| {
                let [files_zone, summary_zone, cmd_zone] =
                    theme::split_v(ui.max_rect(), [-1.0, 124.0, 138.0], 8.0);
                let mut files_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(files_zone)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                files_ui.set_clip_rect(files_zone);
                {
                    let ui = &mut files_ui;
                    let files_out = if state.merge {
                        usize::from(!ranges.is_empty())
                    } else {
                        range_count
                    };
                    let file_word = if files_out == 1 { "file" } else { "files" };
                    let est_part = if state.audio_only {
                        " · Audio only".to_string()
                    } else if state.video_mode == ExportMode::Ffv1 {
                        " · Lossless FFV1".to_string()
                    } else if state.video_mode == ExportMode::ReEncode {
                        if state.video_encoder == VideoEncoder::ProRes422Hq {
                            " · ProRes 422 HQ".to_string()
                        } else {
                            format!(" · CRF {}", state.crf)
                        }
                    } else {
                        estimated_bytes
                            .filter(|&b| b > 0 && range_count > 0)
                            .map(|b| format!(" · {}", format_estimated_size(b)))
                            .unwrap_or_default()
                    };
                    let summary_pill = format!(
                        "{files_out} {file_word} · {}{est_part}",
                        format_timecode(total_duration_sec, false)
                    );

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Files to write")
                                .small()
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            meta_pill(ui, &summary_pill, true);
                        });
                    });
                    ui.add_space(6.0);

                    let files_scroll_h = (files_zone.height() - 28.0).max(80.0);
                    egui::ScrollArea::vertical()
                        .id_salt("exp_manifest_scroll")
                        .max_height(files_scroll_h)
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if preview_files.is_empty() {
                                ui.label(
                                    egui::RichText::new("No segments selected to export.")
                                        .small()
                                        .color(theme::TEXT_DISABLED),
                                );
                            } else {
                                let mode_tag = if state.audio_only {
                                    "Audio stream copy"
                                } else {
                                    match state.video_mode {
                                        ExportMode::Copy => "Lossless Copy",
                                        ExportMode::SmartCut => "Smart Cut",
                                        ExportMode::ReEncode => state.video_encoder.ffmpeg_name(),
                                        ExportMode::Ffv1 => "FFV1 + FLAC",
                                    }
                                };
                                for (fname, dur_s, est_b) in &preview_files {
                                    egui::Frame::new()
                                        .fill(theme::BG_PANEL)
                                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                        .inner_margin(egui::Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.set_min_width(
                                                (ui.available_width() - 18.0).max(120.0),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(fname)
                                                        .monospace()
                                                        .small()
                                                        .color(theme::FOCUS_RING),
                                                )
                                                .wrap(),
                                            );
                                            let b_txt = if state.audio_only {
                                                String::new()
                                            } else {
                                                match state.video_mode {
                                                    ExportMode::Ffv1 => {
                                                        " · Size varies".to_string()
                                                    }
                                                    ExportMode::ReEncode
                                                        if state.video_encoder
                                                            == VideoEncoder::ProRes422Hq =>
                                                    {
                                                        " · Re-encoded".to_string()
                                                    }
                                                    ExportMode::ReEncode => {
                                                        format!(" · CRF {}", state.crf)
                                                    }
                                                    ExportMode::Copy | ExportMode::SmartCut => {
                                                        est_b
                                                            .filter(|&b| b > 0)
                                                            .map(|b| {
                                                                format!(
                                                                    " · {}",
                                                                    format_estimated_size(b)
                                                                )
                                                            })
                                                            .unwrap_or_default()
                                                    }
                                                }
                                            };
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{}{b_txt} · {mode_tag}",
                                                    format_timecode(*dur_s, false)
                                                ))
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                            );
                                        });
                                    ui.add_space(5.0);
                                }
                                if !state.merge && range_count > preview_files.len() {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "+ {} more files",
                                            range_count - preview_files.len()
                                        ))
                                        .small()
                                        .color(theme::TEXT_DISABLED),
                                    );
                                }
                            }
                        });
                }
                let mut summary_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(summary_zone)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                summary_ui.set_clip_rect(summary_zone);
                {
                    let ui = &mut summary_ui;
                    theme::divider_h(ui);
                    ui.add_space(5.0);
                    ui.label(
                        egui::RichText::new("Export summary")
                            .small()
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    let v_spec = if state.audio_only {
                        "Disabled (audio-only)".to_string()
                    } else {
                        let res = if media.width > 0 && media.height > 0 {
                            let codec = media.video_codec.to_uppercase();
                            if codec.is_empty() {
                                format!("{}×{}", media.width, media.height)
                            } else {
                                format!("{codec} {}×{}", media.width, media.height)
                            }
                        } else {
                            "Video".to_string()
                        };
                        let op = match state.video_mode {
                            ExportMode::Copy => "Lossless Copy",
                            ExportMode::SmartCut => "Smart Cut",
                            ExportMode::ReEncode => state.video_encoder.ffmpeg_name(),
                            ExportMode::Ffv1 => "FFV1",
                        };
                        format!("{res} → {op}")
                    };
                    let tot_audio = media
                        .tracks
                        .iter()
                        .filter(|t| t.codec_type == "audio")
                        .count();
                    let sel_audio = media
                        .tracks
                        .iter()
                        .filter(|t| {
                            t.codec_type == "audio"
                                && state.selected_track_ids.contains(&t.stream_index)
                        })
                        .count();
                    let a_spec = format!("{sel_audio} of {tot_audio}");
                    let c_spec = if state.mov_faststart && preview_ext.eq_ignore_ascii_case(".mp4")
                    {
                        "MP4 · Faststart".to_string()
                    } else {
                        preview_ext.trim_start_matches('.').to_ascii_uppercase()
                    };
                    let m_spec = match (state.preserve_metadata, state.preserve_chapters) {
                        (true, true) => "Keep tags & chapters",
                        (true, false) => "Keep tags only",
                        (false, true) => "Keep chapters only",
                        (false, false) => "Strip tags & chapters",
                    };
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.spacing_mut().interact_size.y = 16.0;
                        spec_kv_row(ui, "Video", &v_spec);
                        spec_kv_row(ui, "Audio tracks", &a_spec);
                        spec_kv_row(ui, "Container", &c_spec);
                        spec_kv_row(ui, "Metadata", m_spec);
                    });
                }
                let mut cmd_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(cmd_zone)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                cmd_ui.set_clip_rect(cmd_zone);
                {
                    let ui = &mut cmd_ui;
                    theme::divider_h(ui);
                    ui.add_space(5.0);
                    let cmd_preview =
                        build_ffmpeg_preview_cmd(state, media, ranges, sample_out_name);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("FFmpeg command")
                                .small()
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::tonal_button(ui, "Copy", theme::BTN_H_SM).clicked() {
                                ctx.copy_text(cmd_preview.clone());
                            }
                        });
                    });
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(theme::BG_CANVAS)
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 18.0).max(120.0));
                            let cmd_h = (cmd_zone.height() - 34.0).max(74.0);
                            egui::ScrollArea::vertical()
                                .id_salt("exp_ffmpeg_cmd_scroll")
                                .max_height(cmd_h)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                                )
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&cmd_preview)
                                                .monospace()
                                                .size(10.5)
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(4.0);
                                });
                        });
                }
            });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Original file is never modified.")
                        .small()
                        .color(theme::TEXT_DISABLED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_start = range_count > 0;
                    let files_out = if state.merge {
                        usize::from(!ranges.is_empty())
                    } else {
                        range_count
                    };
                    let start_lbl = if files_out > 0 {
                        format!(
                            "Start export ({files_out} {})",
                            if files_out == 1 { "file" } else { "files" }
                        )
                    } else {
                        "Start export".to_string()
                    };
                    ui.add_enabled_ui(can_start, |ui| {
                        if theme::icon_label_button_h(
                            ui,
                            Icon::Export,
                            &start_lbl,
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
    DefaultsOutput,
    ExportRemux,
    EditingStorage,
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
            tab: PrefsTab::DefaultsOutput,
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

    const BODY_W: f32 = 612.0;
    const BODY_H: f32 = 326.0;

    theme::modal_window(
        ctx,
        "vmax_settings_modal",
        "Settings",
        Vec2::new(640.0, 496.0),
        true,
        &mut keep_open,
        |ui| {
            // Full-width segmented tab strip aligned flush with locked body panel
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
                            (PrefsTab::DefaultsOutput, "Defaults & output"),
                            (PrefsTab::ExportRemux, "Export & remux"),
                            (PrefsTab::EditingStorage, "Editing & storage"),
                        ] {
                            let active = state.tab == tab_val;
                            if theme::tab_button(ui, tab_lbl, active, tab_w).clicked() {
                                state.tab = tab_val;
                            }
                        }
                    });
                });

            ui.add_space(8.0);

            // Pre-allocated exact locked body rect: 0.0 px jump across all 3 tabs
            let (prefs_body_rect, _) =
                ui.allocate_exact_size(Vec2::new(BODY_W, BODY_H), egui::Sense::hover());
            theme::locked_panel(ui, prefs_body_rect, 14.0, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("vmax_prefs_body_scroll")
                    .max_height((BODY_H - 28.0).max(160.0))
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .auto_shrink([false, false])
                    .show(ui, |ui| match state.tab {
                        PrefsTab::DefaultsOutput => {
                            egui::Grid::new("prefs_defaults_grid")
                                .num_columns(2)
                                .spacing([16.0, 10.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new("Default export tier")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    egui::Frame::new()
                                        .fill(theme::BG_RECESSED)
                                        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                        .inner_margin(egui::Margin::same(3))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                for (mode, lbl) in [
                                                    (ExportMode::Copy, "Lossless Copy"),
                                                    (ExportMode::SmartCut, "Smart Cut"),
                                                    (ExportMode::ReEncode, "Re-encode"),
                                                ] {
                                                    let active =
                                                        state.draft.default_export_mode == mode;
                                                    if theme::tab_button(ui, lbl, active, 120.0)
                                                        .clicked()
                                                    {
                                                        state.draft.default_export_mode = mode;
                                                    }
                                                }
                                            });
                                        });
                                    ui.end_row();

                                    ui.label(
                                        egui::RichText::new("Output folder")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    ui.horizontal(|ui| {
                                        if theme::radio_button(
                                            ui,
                                            state.draft.output_dir_mode
                                                == OutputDirMode::SameAsSource,
                                            "Same folder as source",
                                        )
                                        .clicked()
                                        {
                                            state.draft.output_dir_mode =
                                                OutputDirMode::SameAsSource;
                                        }
                                        if theme::radio_button(
                                            ui,
                                            state.draft.output_dir_mode == OutputDirMode::Custom,
                                            "Custom folder",
                                        )
                                        .clicked()
                                        {
                                            state.draft.output_dir_mode = OutputDirMode::Custom;
                                        }
                                    });
                                    ui.end_row();

                                    // Always mounted, disabled when SameAsSource (zero layout shift)
                                    ui.label(
                                        egui::RichText::new("Custom folder path").color(
                                            if state.draft.output_dir_mode == OutputDirMode::Custom
                                            {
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
                                                let default_out_hint = default_output_dir()
                                                    .to_string_lossy()
                                                    .into_owned();
                                                theme::text_input(
                                                    ui,
                                                    &mut state.draft.default_output_dir,
                                                    theme::TextInputOpts::new(306.0)
                                                        .height(theme::BTN_H_MD)
                                                        .monospace()
                                                        .enabled(
                                                            state.draft.output_dir_mode
                                                                == OutputDirMode::Custom,
                                                        )
                                                        .hint(&default_out_hint),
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
                                        egui::RichText::new("Snapshot folder")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    ui.horizontal(|ui| {
                                        let default_snap_hint = default_snapshot_dir()
                                            .to_string_lossy()
                                            .into_owned();
                                        theme::text_input(
                                            ui,
                                            &mut state.draft.quick_snapshot_dir,
                                            theme::TextInputOpts::new(306.0)
                                                .height(theme::BTN_H_MD)
                                                .monospace()
                                                .hint(&default_snap_hint),
                                        );
                                        if theme::tonal_button(ui, "Browse...", theme::BTN_H_MD)
                                            .clicked()
                                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                                        {
                                            state.draft.quick_snapshot_dir =
                                                dir.to_string_lossy().into_owned();
                                        }
                                    });
                                    ui.end_row();

                                    ui.label(
                                        egui::RichText::new("Default container")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    theme::select_dropdown(
                                        ui,
                                        theme::DropdownOpts::new(
                                            "prefs_container",
                                            210.0,
                                            state.draft.default_container.label(),
                                        )
                                        .popup_min_w(210.0),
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
                                        egui::RichText::new("When output file exists")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    theme::select_dropdown(
                                        ui,
                                        theme::DropdownOpts::new(
                                            "prefs_conflict_policy",
                                            210.0,
                                            state.draft.conflict_policy.label(),
                                        )
                                        .popup_min_w(210.0),
                                        |ui| {
                                            for cp in ConflictPolicy::ALL {
                                                if theme::dropdown_option(
                                                    ui,
                                                    cp.label(),
                                                    state.draft.conflict_policy == cp,
                                                ) {
                                                    state.draft.conflict_policy = cp;
                                                }
                                            }
                                        },
                                    );
                                    ui.end_row();
                                });

                            if state.draft.conflict_policy == ConflictPolicy::Overwrite {
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Overwrite replaces existing files with the same name without prompting.",
                                    )
                                    .small()
                                    .color(Color32::from_rgb(0xF5, 0xB0, 0x41)),
                                );
                            }

                            ui.add_space(10.0);
                            theme::divider_h(ui);
                            ui.add_space(8.0);
                            theme::checkbox(
                                ui,
                                &mut state.draft.default_separate_export,
                                "Export segments as separate files by default",
                                true,
                            );
                        }
                        PrefsTab::ExportRemux => {
                            egui::Grid::new("prefs_export_grid")
                                .num_columns(2)
                                .spacing([16.0, 10.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new("Default video encoder")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    theme::select_dropdown(
                                        ui,
                                        theme::DropdownOpts::new(
                                            "prefs_enc",
                                            296.0,
                                            state.draft.default_encoder.label(),
                                        )
                                        .popup_min_w(296.0),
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
                                    ui.vertical(|ui| {
                                        theme::slider_u8(ui, &mut state.draft.default_crf, 14..=28);
                                        ui.label(
                                            egui::RichText::new(
                                                "Lower = higher quality (14–28; 18 = visually lossless)",
                                            )
                                            .small()
                                            .color(theme::TEXT_DISABLED),
                                        );
                                    });
                                    ui.end_row();

                                    ui.label(
                                        egui::RichText::new("Language priority (ISO 639-2)")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    ui.horizontal(|ui| {
                                        theme::text_input(
                                            ui,
                                            &mut state.lang_csv,
                                            theme::TextInputOpts::new(180.0)
                                                .monospace()
                                                .hint("eng, jpn"),
                                        );
                                        ui.label(
                                            egui::RichText::new("Audio & subtitle sort order")
                                                .small()
                                                .color(theme::TEXT_DISABLED),
                                        );
                                    });
                                    ui.end_row();

                                    let ts_lbl = ui.label(
                                        egui::RichText::new("Timestamp offset")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    theme::tooltip(ts_lbl, "FFmpeg flag: -avoid_negative_ts", None);
                                    theme::select_dropdown(
                                        ui,
                                        theme::DropdownOpts::new(
                                            "prefs_avoid_neg_ts",
                                            240.0,
                                            state.draft.avoid_negative_ts.label(),
                                        )
                                        .popup_min_w(240.0),
                                        |ui| {
                                            for opt in [
                                                AvoidNegativeTs::MakeZero,
                                                AvoidNegativeTs::Auto,
                                                AvoidNegativeTs::Disabled,
                                            ] {
                                                if theme::dropdown_option(
                                                    ui,
                                                    opt.label(),
                                                    state.draft.avoid_negative_ts == opt,
                                                ) {
                                                    state.draft.avoid_negative_ts = opt;
                                                }
                                            }
                                        },
                                    );
                                    ui.end_row();
                                });

                            ui.add_space(10.0);
                            theme::divider_h(ui);
                            ui.add_space(8.0);
                            let fs_r = theme::checkbox(
                                ui,
                                &mut state.draft.mov_faststart,
                                "Optimize MP4 for web streaming (faststart)",
                                true,
                            );
                            theme::tooltip(
                                fs_r,
                                "FFmpeg flag: -movflags +faststart (MP4/MOV only)",
                                None,
                            );
                            let meta_r = theme::checkbox(
                                ui,
                                &mut state.draft.preserve_metadata,
                                "Keep file metadata tags",
                                true,
                            );
                            theme::tooltip(meta_r, "FFmpeg flag: -map_metadata 0", None);
                            let chap_r = theme::checkbox(
                                ui,
                                &mut state.draft.preserve_chapters,
                                "Keep source chapters",
                                true,
                            );
                            theme::tooltip(chap_r, "FFmpeg flag: -map_chapters 0", None);
                        }
                        PrefsTab::EditingStorage => {
                            theme::checkbox(
                                ui,
                                &mut state.draft.snap_keyframes,
                                "Snap Lossless Copy trim starts to nearest keyframe (N toggles during editing)",
                                true,
                            );

                            ui.add_space(10.0);
                            theme::divider_h(ui);
                            ui.add_space(10.0);

                            let cfg_path = settings_path();
                            let ui_path = ui_state_path();
                            let mode_lbl = match storage_mode() {
                                StorageMode::Portable { .. } => "Portable mode (data/)",
                                StorageMode::PortableFallback { .. } => "OS config (portable read-only fallback)",
                                StorageMode::Installed => "Standard OS config",
                            };

                            egui::Grid::new("prefs_storage_grid")
                                .num_columns(2)
                                .spacing([16.0, 10.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new("Storage mode")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    ui.horizontal(|ui| {
                                        meta_pill(ui, mode_lbl, true);
                                    });
                                    ui.end_row();

                                    ui.label(
                                        egui::RichText::new("Settings file")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    ui.horizontal(|ui| {
                                        let full_cfg = cfg_path.to_string_lossy().into_owned();
                                        let mut path_str = theme::truncate_middle(&full_cfg, 34);
                                        let r = theme::text_input(
                                            ui,
                                            &mut path_str,
                                            theme::TextInputOpts::new(306.0)
                                                .height(theme::BTN_H_MD)
                                                .monospace()
                                                .enabled(false),
                                        );
                                        theme::tooltip(r, &full_cfg, None);
                                        if theme::tonal_button(ui, "Open folder", theme::BTN_H_MD)
                                            .clicked()
                                        {
                                            let _ = reveal_in_file_manager(&cfg_path);
                                        }
                                    });
                                    ui.end_row();

                                    ui.label(
                                        egui::RichText::new("UI session state")
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    let full_ui = ui_path.to_string_lossy().into_owned();
                                    let mut ui_path_str = theme::truncate_middle(&full_ui, 34);
                                    let ui_r = theme::text_input(
                                        ui,
                                        &mut ui_path_str,
                                        theme::TextInputOpts::new(306.0)
                                            .height(theme::BTN_H_MD)
                                            .monospace()
                                            .enabled(false),
                                    );
                                    theme::tooltip(ui_r, &full_ui, None);
                                    ui.end_row();
                                });

                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(
                                    "Portable mode: create a data/ folder next to vmax-cut.exe (or pass --portable / set VMAX_CUT_PORTABLE=1) to keep settings and caches beside the app.",
                                )
                                .small()
                                .color(theme::TEXT_DISABLED),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(
                                    "Export tools (FFmpeg, FFprobe, smart-media-cutter) are detected automatically from bin/ or PATH.",
                                )
                                .small()
                                .color(theme::TEXT_DISABLED),
                            );
                        }
                    });
            });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::tonal_button(ui, "Reset to factory defaults", theme::BTN_H_LG).clicked() {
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

    let show_outputs = !state.running && state.error.is_none() && !state.outputs.is_empty();
    let modal_h = if show_outputs { 252.0 } else { 224.0 };
    let panel_h = if show_outputs { 146.0 } else { 118.0 };

    theme::modal_window(
        ctx,
        "vmax_export_progress_modal",
        "Export progress",
        Vec2::new(480.0, modal_h),
        !state.running,
        &mut keep_open,
        |ui| {
            let (prog_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width().max(320.0), panel_h),
                egui::Sense::hover(),
            );
            theme::locked_panel(ui, prog_rect, 12.0, |ui| {
                let pct = (state.fraction.clamp(0.0, 1.0) * 100.0).round() as u32;
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{pct}%"))
                                .monospace()
                                .strong()
                                .color(theme::FOCUS_RING),
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&state.status).color(theme::TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
                ui.add_space(8.0);
                if state.running {
                    theme::progress_bar(ui, state.fraction, true);
                } else {
                    let bar_col = if state.error.is_some() {
                        theme::CUT_DANGER
                    } else {
                        theme::STATUS_TEAL_TEXT
                    };
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(80.0), 7.0),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter();
                    p.rect_filled(bar_rect, CornerRadius::same(4), theme::BG_RECESSED);
                    let frac = state.fraction.clamp(0.0, 1.0);
                    if frac > 0.0 {
                        let fill_rect = egui::Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new((bar_rect.width() * frac).max(6.0), bar_rect.height()),
                        );
                        p.rect_filled(fill_rect, CornerRadius::same(4), bar_col);
                    }
                }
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
                if show_outputs {
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("Written files")
                            .small()
                            .strong()
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(3.0);
                    egui::ScrollArea::vertical()
                        .id_salt("vmax_export_outputs_scroll")
                        .max_height(56.0)
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .show(ui, |ui| {
                            for path in &state.outputs {
                                let name = path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("output");
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("• {name}"))
                                            .monospace()
                                            .small()
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .truncate(),
                                );
                            }
                        });
                }
                if let Some(err) = &state.error {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("vmax_export_err_scroll")
                        .max_height(40.0)
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .show(ui, |ui| {
                            ui.colored_label(Color32::from_rgb(0xFF, 0x6B, 0x6B), err);
                        });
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
        Vec2::new(560.0, 496.0),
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

            let (sc_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width().max(360.0), 354.0),
                egui::Sense::hover(),
            );
            theme::locked_panel(ui, sc_rect, 12.0, |ui| {
                ui.label(
                    egui::RichText::new("Keyboard shortcuts")
                        .small()
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt("vmax_shortcuts_scroll")
                    .max_height(302.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("vmax_shortcuts_grid")
                            .num_columns(2)
                            .spacing([20.0, 6.0])
                            .show(ui, |ui| {
                                for (k, d) in [
                                    (
                                        "Space / J / K / L",
                                        "Play / pause · shuttle slower / pause / faster",
                                    ),
                                    ("[ / ] / \\", "Playback speed slower / faster / 1.0×"),
                                    ("Shift+M", "Mute / unmute audio"),
                                    (
                                        ", / . / Shift+, / .",
                                        "Step ±1 frame · nudge trim edge ±5 frames",
                                    ),
                                    (
                                        "T / U / Shift+K",
                                        "2-Up Trim Focus · switch In/Out · play around",
                                    ),
                                    ("Shift+Left / Right", "Fine seek ±1s"),
                                    ("Left / Right / Up / Down", "Seek ±5s / ±60s"),
                                    ("Alt+Left / Alt+Right", "Previous / next keyframe"),
                                    (
                                        "Ctrl+Left / Right / Home / End",
                                        "Previous / next boundary · start / end",
                                    ),
                                    (
                                        "= / - / Shift+Z / Ctrl+0",
                                        "Zoom in / out · toggle fit / reset fit",
                                    ),
                                    (
                                        "Alt or Ctrl+Wheel / Shift+Wheel",
                                        "Cursor zoom · fast horizontal pan",
                                    ),
                                    (
                                        "I / O / Shift+I / Shift+O",
                                        "Mark In / Out · pin In / Out to playhead",
                                    ),
                                    ("S / M / F2 / Del", "Split / join / rename / delete segment"),
                                    (
                                        "C / N / X / Ctrl+A",
                                        "Keep / Cut · keyframe snap · check · select all",
                                    ),
                                    (
                                        "Alt+Up / Down / Enter / F5",
                                        "Select previous / next · play segment / preview all",
                                    ),
                                    (
                                        "Ctrl+O / S / E / Z / Y",
                                        "Open / save / export / undo / redo",
                                    ),
                                    (
                                        "Ctrl+B / Ctrl+, / F1 / F12",
                                        "Segments Panel / settings / shortcuts / snapshot",
                                    ),
                                ] {
                                    ui.label(
                                        egui::RichText::new(k)
                                            .monospace()
                                            .small()
                                            .color(Color32::from_rgb(0x7A, 0xA2, 0xFF)),
                                    );
                                    ui.label(
                                        egui::RichText::new(d).small().color(theme::TEXT_PRIMARY),
                                    );
                                    ui.end_row();
                                }
                            });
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
    pending_action_label: &str,
) -> UnsavedChangesOutcome {
    if !*open {
        return UnsavedChangesOutcome::None;
    }
    let mut outcome = UnsavedChangesOutcome::None;
    let mut keep_open = *open;

    theme::modal_window(
        ctx,
        "vmax_unsaved_modal",
        "Unsaved changes",
        Vec2::new(420.0, 178.0),
        true,
        &mut keep_open,
        |ui| {
            let panel_w = (ui.available_width() - 26.0).max(260.0);
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(panel_w);
                    ui.label(
                        egui::RichText::new("You have unsaved segment edits.")
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Save your project before {pending_action_label}?"
                        ))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::danger_tonal_button(ui, "Discard changes", theme::BTN_H_LG).clicked() {
                    outcome = UnsavedChangesOutcome::DiscardAndClose;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save_lbl = if pending_action_label.contains("closing") {
                        "Save & close"
                    } else {
                        "Save & open"
                    };
                    if theme::primary_button(ui, save_lbl).clicked() {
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
