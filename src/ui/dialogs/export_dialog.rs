use std::collections::HashSet;
use std::path::PathBuf;

use egui::{CornerRadius, Stroke, Vec2};

use crate::config::AppSettings;
use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, CutMode, ExportMode, MediaInfo,
    OutputDirMode, ProjectExportState, Segment, VideoEncoder,
};
use crate::core::timecode::format_timecode;
use crate::engine::export_plan::{
    DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE, FfmpegPreviewInput, build_export_preview,
    build_ffmpeg_preview_command, format_estimated_size,
};
use crate::theme::{self, Icon};
use crate::ui::track_selector::{TrackSelectorOpts, show_track_selector};

use super::meta_pill;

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

    pub fn to_project_export_state(&self) -> ProjectExportState {
        let mut selected_track_ids: Vec<usize> = self.selected_track_ids.iter().copied().collect();
        selected_track_ids.sort_unstable();
        let lang_priority: Vec<String> = self
            .lang_order_csv
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        ProjectExportState {
            video_mode: self.video_mode,
            video_encoder: self.video_encoder,
            crf: self.crf,
            export_checked_only: self.export_checked_only,
            merge: self.merge,
            autocrop: self.autocrop,
            snap_to_keyframes: self.snap_to_keyframes,
            output_template: self.output_template.clone(),
            lang_priority,
            selected_track_ids,
            container_format: self.container_format,
            avoid_negative_ts: self.avoid_negative_ts,
            mov_faststart: self.mov_faststart,
            preserve_metadata: self.preserve_metadata,
            preserve_chapters: self.preserve_chapters,
            segments_to_chapters: self.segments_to_chapters,
            conflict_policy: self.conflict_policy,
            audio_only: self.audio_only,
        }
    }

    pub fn apply_project_export_state(
        &mut self,
        state: &ProjectExportState,
        media: Option<&MediaInfo>,
    ) {
        self.video_mode = state.video_mode;
        self.video_encoder = state.video_encoder;
        self.crf = state.crf.clamp(14, 28);
        self.export_checked_only = state.export_checked_only;
        self.merge = state.merge;
        self.autocrop = state.autocrop;
        self.snap_to_keyframes = state.snap_to_keyframes;
        if !state.output_template.trim().is_empty() {
            self.output_template = state.output_template.clone();
        }
        if !state.lang_priority.is_empty() {
            self.lang_order_csv = state.lang_priority.join(",");
        }
        if !state.selected_track_ids.is_empty() {
            if let Some(m) = media {
                let valid: HashSet<usize> = m
                    .tracks
                    .iter()
                    .filter(|t| matches!(t.codec_type.as_str(), "audio" | "subtitle"))
                    .map(|t| t.stream_index)
                    .collect();
                let filtered: HashSet<usize> = state
                    .selected_track_ids
                    .iter()
                    .copied()
                    .filter(|id| valid.contains(id))
                    .collect();
                if !filtered.is_empty() {
                    self.selected_track_ids = filtered;
                }
            } else {
                self.selected_track_ids = state.selected_track_ids.iter().copied().collect();
            }
        }
        self.container_format = state.container_format;
        self.avoid_negative_ts = state.avoid_negative_ts;
        self.mov_faststart = state.mov_faststart;
        self.preserve_metadata = state.preserve_metadata;
        self.preserve_chapters = state.preserve_chapters;
        self.segments_to_chapters = state.segments_to_chapters;
        self.conflict_policy = state.conflict_policy;
        self.audio_only = state.audio_only;
    }
}

pub enum ExportDialogOutcome {
    None,
    StartExport,
    BrowseOutputDir,
    SetOutputDir(PathBuf),
    UseSourceDir,
    ResetDefaults,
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
    {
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
                    if enabled && radio_resp.clicked() {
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
                                                    .color(if enabled {
                                                        theme::FOCUS_RING
                                                    } else {
                                                        theme::TEXT_DISABLED
                                                    }),
                                            );
                                        });
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(title).strong().color(
                                                        if enabled {
                                                            theme::TEXT_PRIMARY
                                                        } else {
                                                            theme::TEXT_DISABLED
                                                        },
                                                    ),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                },
                            );
                        });
                        ui.label(egui::RichText::new(subtitle).small().color(if enabled {
                            theme::TEXT_SECONDARY
                        } else {
                            theme::TEXT_DISABLED
                        }));
                    });
                });
            })
            .response;
        if enabled && resp.interact(egui::Sense::click()).clicked() {
            *current = target;
        }
    }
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
    let modal_h = (screen.height() - 48.0).clamp(540.0, 672.0);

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
                    egui::RichText::new(if cut_mode == CutMode::Cut {
                        "Remove:"
                    } else {
                        "Export:"
                    })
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
            let compact_modal = modal_w < 1040.0;
            let left_w = if compact_modal { 224.0_f32 } else { 268.0_f32 };
            let right_w = if compact_modal { 276.0_f32 } else { 324.0_f32 };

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
                    "No re-encoding. Starts on preceding keyframe.",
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
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match state.active_tab {
                        ExportTab::OutputFormat => {
                            // Output folder
                            let is_source_dir = output_dir_mode == OutputDirMode::SameAsSource;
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
                                        if theme::tonal_button_enabled(
                                            ui,
                                            "Use source",
                                            theme::BTN_H_SM,
                                            !is_source_dir,
                                        )
                                        .clicked()
                                        {
                                            outcome = ExportDialogOutcome::UseSourceDir;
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
                                match media.path.parent().filter(|p| !p.as_os_str().is_empty()) {
                                    Some(p) => (p.to_string_lossy().into_owned(), false),
                                    None => ("Same folder as source video".to_string(), true),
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
                                {
                                    outcome = ExportDialogOutcome::BrowseOutputDir;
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
                                    if state.output_template == DEFAULT_MERGED_TEMPLATE {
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
                                    if state.output_template == DEFAULT_SEPARATE_TEMPLATE {
                                        state.output_template = DEFAULT_MERGED_TEMPLATE.to_string();
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            theme::checkbox(
                                ui,
                                &mut state.audio_only,
                                "Audio-only extraction",
                                true,
                            );

                            ui.add_space(6.0);
                            let (pair_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 44.0),
                                egui::Sense::hover(),
                            );
                            let [c_left, c_right] = theme::split_h(pair_rect, [-1.0, -1.0], 10.0);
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
                            let is_ffv1 = state.video_mode == ExportMode::Ffv1 && !state.audio_only;
                            let container_lbl = if is_ffv1 {
                                ContainerFormat::Mkv.label()
                            } else {
                                state.container_format.label()
                            };
                            theme::select_dropdown(
                                &mut left_col,
                                theme::DropdownOpts::new(
                                    "exp_container_combo",
                                    c_left.width().max(110.0),
                                    container_lbl,
                                )
                                .enabled(!is_ffv1)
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
                                Vec2::new(ui.available_width(), 116.0),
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
                                            let enc_w = ui.available_width().clamp(140.0, 260.0);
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
                                        let crf_enabled =
                                            state.video_encoder != VideoEncoder::ProRes422Hq;
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Quality (CRF)")
                                                    .small()
                                                    .color(if crf_enabled {
                                                        theme::TEXT_SECONDARY
                                                    } else {
                                                        theme::TEXT_DISABLED
                                                    }),
                                            );
                                            theme::slider_u8_enabled(
                                                ui,
                                                &mut state.crf,
                                                14..=28,
                                                crf_enabled,
                                            );
                                        });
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
                                },
                            );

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
                                            egui::RichText::new("Colons become dots on Windows")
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
                                    let resp =
                                        theme::tonal_button_enabled(ui, tok, theme::BTN_H_SM, enabled);
                                    let resp = if !enabled {
                                        theme::tooltip(
                                            resp,
                                            "Applies to separate-file exports only",
                                            None,
                                        )
                                    } else {
                                        resp
                                    };
                                    if enabled && resp.clicked() {
                                        state.output_template.push_str(tok);
                                    }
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
                                "Shifts output timestamps so trimmed files start cleanly at 00:00:00",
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
                                "Moves MP4/MOV index data to the start for faster web playback",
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
                                "Copies title, date, and container tags from the source file",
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
                                "Copies existing chapter markers from the source file",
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
                                let empty_msg = if cut_mode == CutMode::Cut {
                                    "Nothing left to export — marked cuts cover the entire video."
                                } else {
                                    "No segments selected to export."
                                };
                                ui.label(
                                    egui::RichText::new(empty_msg)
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
                                        ExportMode::ReEncode => state.video_encoder.label(),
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
                                    let rem = range_count - preview_files.len();
                                    let noun = if rem == 1 { "file" } else { "files" };
                                    ui.label(
                                        egui::RichText::new(format!("+ {rem} more {noun}"))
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
                            ExportMode::ReEncode => state.video_encoder.label(),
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
                    let cmd_preview = build_ffmpeg_preview_command(FfmpegPreviewInput {
                        media,
                        ranges,
                        sample_out_name,
                        video_mode: state.video_mode,
                        video_encoder: state.video_encoder,
                        crf: state.crf,
                        merge: state.merge,
                        autocrop: state.autocrop,
                        audio_only: state.audio_only,
                        avoid_negative_ts: state.avoid_negative_ts,
                        mov_faststart: state.mov_faststart,
                        preserve_metadata: state.preserve_metadata,
                        preserve_chapters: state.preserve_chapters,
                    });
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
