use egui::{CornerRadius, Stroke, Vec2};

use crate::config::{
    AppSettings, StorageMode, default_output_dir, default_snapshot_dir, reveal_in_file_manager,
    settings_path, storage_mode, ui_state_path,
};
use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, ExportMode, OutputDirMode, VideoEncoder,
};
use crate::theme;

use super::meta_pill;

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

pub enum PreferencesDialogOutcome {
    None,
    Save(AppSettings),
    BrowseDefaultOutputDir,
    BrowseSnapshotDir,
}

pub fn show_preferences_dialog(
    ctx: &egui::Context,
    state: &mut PreferencesModalState,
) -> PreferencesDialogOutcome {
    if !state.open {
        return PreferencesDialogOutcome::None;
    }
    let mut outcome = PreferencesDialogOutcome::None;
    let mut keep_open = state.open;
    let mut cancel_clicked = false;

    const BODY_W: f32 = 640.0;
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
                                    let is_custom =
                                        state.draft.output_dir_mode == OutputDirMode::Custom;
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
                                                .enabled(is_custom)
                                                .hint(&default_out_hint),
                                        );
                                        if theme::tonal_button_enabled(
                                            ui,
                                            "Browse...",
                                            theme::BTN_H_MD,
                                            is_custom,
                                        )
                                        .clicked()
                                        {
                                            outcome =
                                                PreferencesDialogOutcome::BrowseDefaultOutputDir;
                                        }
                                    });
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
                                        {
                                            outcome = PreferencesDialogOutcome::BrowseSnapshotDir;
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

                            ui.add_space(6.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), 18.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    if state.draft.conflict_policy == ConflictPolicy::Overwrite {
                                        ui.label(
                                            egui::RichText::new(
                                                "Overwrite replaces existing files with the same name without prompting.",
                                            )
                                            .small()
                                            .color(theme::WARNING_AMBER),
                                        );
                                    }
                                },
                            );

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
                                    theme::tooltip(
                                        ts_lbl,
                                        "Shifts output timestamps so trimmed files start cleanly at 00:00:00",
                                        None,
                                    );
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
                                "Moves MP4/MOV index data to the start for faster web playback",
                                None,
                            );
                            let meta_r = theme::checkbox(
                                ui,
                                &mut state.draft.preserve_metadata,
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
                                &mut state.draft.preserve_chapters,
                                "Keep source chapters",
                                true,
                            );
                            theme::tooltip(
                                chap_r,
                                "Copies existing chapter markers from the source file",
                                None,
                            );
                        }
                        PrefsTab::EditingStorage => {
                            theme::checkbox(
                                ui,
                                &mut state.draft.snap_keyframes,
                                "Snap Lossless Copy trim starts to nearest keyframe (N toggles during editing)",
                                true,
                            );
                            ui.add_space(4.0);
                            theme::checkbox(
                                ui,
                                &mut state.draft.show_waveform,
                                "Show audio waveform lane in timeline (zoom <= 3 min)",
                                true,
                            );
                            ui.add_space(4.0);
                            theme::checkbox(
                                ui,
                                &mut state.draft.auto_check_updates,
                                "Automatically check for updates on startup (once per 24 hours)",
                                true,
                            );
                            ui.add_space(4.0);
                            theme::checkbox(
                                ui,
                                &mut state.draft.auto_save_project,
                                "Auto-save project file alongside video (<name>.vmaxcut)",
                                true,
                            );

                            ui.add_space(10.0);
                            theme::divider_h(ui);
                            ui.add_space(10.0);

                            let cfg_path = settings_path();
                            let ui_path = ui_state_path();
                            let mode_lbl = match storage_mode() {
                                StorageMode::Portable { .. } => "Portable mode (data/)",
                                StorageMode::PortableFallback { .. } => {
                                    "OS config (portable read-only fallback)"
                                }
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
                        outcome = PreferencesDialogOutcome::Save(state.draft.clone());
                    }
                    if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                        cancel_clicked = true;
                    }
                });
            });
        },
    );

    if cancel_clicked || matches!(outcome, PreferencesDialogOutcome::Save(_)) {
        keep_open = false;
    }
    state.open = keep_open;
    outcome
}
