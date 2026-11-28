//! Standalone VMAX Cut Component Gallery & Design System Inspector.
//!
//! Launches a lightweight `eframe`/`egui` workbench showcasing every custom VMAX
//! primitive in `vmax_cut::theme`—colors, WCAG contrast ratios, buttons, icon
//! controls, form inputs, menus, dropdowns, popovers, sliders, progress bars,
//! disclosures, modals, overlays, and all 42 Phosphor icons—without initializing
//! `libmpv2` or loading media.
//!
//! Usage:
//!   cargo run --bin vmax-cut-gallery

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, Vec2};

use vmax_cut::config::APP_VERSION;
use vmax_cut::theme::{self, DropdownOpts, Icon, TextInputOpts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GallerySection {
    All,
    Colors,
    Buttons,
    Inputs,
    MenusDropdowns,
    DataAndBadges,
    ModalsOverlays,
    Icons,
}

impl GallerySection {
    const ALL: [Self; 8] = [
        Self::All,
        Self::Colors,
        Self::Buttons,
        Self::Inputs,
        Self::MenusDropdowns,
        Self::DataAndBadges,
        Self::ModalsOverlays,
        Self::Icons,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::All => "All components",
            Self::Colors => "Colors & WCAG",
            Self::Buttons => "Buttons & icons",
            Self::Inputs => "Form inputs",
            Self::MenusDropdowns => "Menus & dropdowns",
            Self::DataAndBadges => "Sliders & badges",
            Self::ModalsOverlays => "Modals & overlays",
            Self::Icons => "Phosphor icons",
        }
    }
}

struct GalleryApp {
    section: GallerySection,
    simulate_disabled: bool,
    simulate_invalid: bool,
    last_event: String,

    // Interactive state for live widget testing
    seg_pill_checked: bool,
    active_tab: usize,
    icon_toggled: bool,
    cb_checked: bool,
    switch_on: bool,
    cb_unchecked: bool,
    cb_track_1: bool,
    cb_track_2: bool,
    radio_merge: bool,
    radio_dir_custom: bool,

    text_std: String,
    text_tc: String,
    text_search: String,
    text_lang: String,

    dd_container: &'static str,
    dd_tier: &'static str,
    dd_shape: &'static str,
    dd_audio: &'static str,
    dd_sub: &'static str,
    dd_speed: &'static str,

    crf_val: u8,
    volume_val: f64,
    cut_mode_cut: bool,
    progress_pct: u8,
    progress_running: bool,

    modal_standard_open: bool,
    modal_progress_open: bool,
    show_marking_hud: bool,
}

impl Default for GalleryApp {
    fn default() -> Self {
        Self {
            section: GallerySection::All,
            simulate_disabled: false,
            simulate_invalid: false,
            last_event: "Ready — interact with any control to inspect states and events."
                .to_string(),
            seg_pill_checked: true,
            active_tab: 0,
            icon_toggled: true,
            cb_checked: true,
            switch_on: true,
            cb_unchecked: false,
            cb_track_1: true,
            cb_track_2: false,
            radio_merge: false,
            radio_dir_custom: true,
            text_std: "Segment 01".to_string(),
            text_tc: "00:00:09.240".to_string(),
            text_search: String::new(),
            text_lang: "eng, jpn".to_string(),
            dd_container: "Keep Source",
            dd_tier: "Lossless Copy",
            dd_shape: "Separate files",
            dd_audio: "Audio 1",
            dd_sub: "Sub: Off",
            dd_speed: "1.0×",
            crf_val: 18,
            volume_val: 72.0,
            cut_mode_cut: false,
            progress_pct: 64,
            progress_running: true,
            modal_standard_open: false,
            modal_progress_open: false,
            show_marking_hud: true,
        }
    }
}

impl GalleryApp {
    fn log(&mut self, msg: impl Into<String>) {
        self.last_event = msg.into();
    }

    fn section_card(
        ui: &mut egui::Ui,
        title: &str,
        subtitle: &str,
        body: impl FnOnce(&mut egui::Ui),
    ) {
        egui::Frame::new()
            .fill(theme::BG_ELEVATED)
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 4.0).max(300.0));
                ui.label(
                    egui::RichText::new(title)
                        .size(14.5)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.label(
                    egui::RichText::new(subtitle)
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                theme::divider_h(ui);
                ui.add_space(4.0);
                body(ui);
            });
        ui.add_space(12.0);
    }

    fn show_colors(&mut self, ui: &mut egui::Ui) {
        Self::section_card(
            ui,
            "Color Palette & Live WCAG 2.1 Contrast",
            "All VMAX Brand Kit Graphite surfaces, borders, text tokens, and computed contrast ratios.",
            |ui| {
                let swatches: [(&str, Color32, &str); 16] = [
                    ("BG_CANVAS", theme::BG_CANVAS, "#000000"),
                    ("BG_PANEL", theme::BG_PANEL, "#17181B"),
                    ("BG_ELEVATED", theme::BG_ELEVATED, "#1E2026"),
                    ("BG_CONTROL", theme::BG_CONTROL, "#252830"),
                    ("BG_CONTROL_HOVER", theme::BG_CONTROL_HOVER, "#2F333E"),
                    ("BG_CONTROL_ACTIVE", theme::BG_CONTROL_ACTIVE, "#393E4B"),
                    ("BG_RECESSED", theme::BG_RECESSED, "#0E1014"),
                    ("BORDER_SUBTLE", theme::BORDER_SUBTLE, "#2A2E38"),
                    ("BORDER_STRONG", theme::BORDER_STRONG, "#626B80"),
                    ("FOCUS_RING", theme::FOCUS_RING, "#8FA8FF"),
                    ("TEXT_PRIMARY", theme::TEXT_PRIMARY, "#FFFFFF"),
                    ("TEXT_SECONDARY", theme::TEXT_SECONDARY, "#C3C9D1"),
                    ("TEXT_DISABLED", theme::TEXT_DISABLED, "#8C94A3"),
                    ("ACCENT", theme::ACCENT, "#2F5BFF"),
                    ("CUT_DANGER", theme::CUT_DANGER, "#FF453A"),
                    ("CHAPTER_AMBER", theme::CHAPTER_AMBER, "#F59E0B"),
                ];

                egui::Grid::new("gallery_swatches_grid")
                    .num_columns(4)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        for (idx, (name, col, hex)) in swatches.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::new(26.0, 26.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(theme::RADIUS_SM),
                                    *col,
                                );
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(theme::RADIUS_SM),
                                    Stroke::new(1.0_f32, theme::BORDER_STRONG),
                                    egui::StrokeKind::Inside,
                                );
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(
                                        egui::RichText::new(*name)
                                            .monospace()
                                            .size(11.0)
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                    ui.label(
                                        egui::RichText::new(*hex)
                                            .monospace()
                                            .size(10.5)
                                            .color(theme::TEXT_DISABLED),
                                    );
                                });
                            });
                            if (idx + 1) % 4 == 0 {
                                ui.end_row();
                            }
                        }
                    });

                ui.add_space(10.0);
                theme::divider_h(ui);
                ui.label(
                    egui::RichText::new("Live WCAG 2.1 Contrast Verification")
                        .small()
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(4.0);
                let checks: [(&str, Color32, Color32, f64); 6] = [
                    (
                        "TEXT_PRIMARY on BG_PANEL",
                        theme::TEXT_PRIMARY,
                        theme::BG_PANEL,
                        7.0,
                    ),
                    (
                        "TEXT_SECONDARY on BG_PANEL",
                        theme::TEXT_SECONDARY,
                        theme::BG_PANEL,
                        6.5,
                    ),
                    (
                        "TEXT_DISABLED on BG_PANEL",
                        theme::TEXT_DISABLED,
                        theme::BG_PANEL,
                        4.5,
                    ),
                    (
                        "TEXT_PRIMARY on ACCENT",
                        theme::TEXT_PRIMARY,
                        theme::ACCENT,
                        4.5,
                    ),
                    (
                        "FOCUS_RING on BG_PANEL",
                        theme::FOCUS_RING,
                        theme::BG_PANEL,
                        7.0,
                    ),
                    (
                        "BORDER_STRONG on BG_PANEL (1.4.11)",
                        theme::BORDER_STRONG,
                        theme::BG_PANEL,
                        3.0,
                    ),
                ];
                egui::Grid::new("gallery_wcag_grid")
                    .num_columns(3)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        for (desc, fg, bg, req) in checks {
                            let ratio = theme::contrast_ratio(fg, bg);
                            let pass = ratio >= req;
                            ui.label(
                                egui::RichText::new(desc)
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.label(
                                egui::RichText::new(format!("{ratio:.2}:1 (req >= {req:.1}:1)"))
                                    .monospace()
                                    .small()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(
                                egui::RichText::new(if pass { "PASS" } else { "FAIL" })
                                    .monospace()
                                    .small()
                                    .strong()
                                    .color(if pass {
                                        theme::STATUS_TEAL_TEXT
                                    } else {
                                        theme::CUT_DANGER
                                    }),
                            );
                            ui.end_row();
                        }
                    });
            },
        );
    }

    fn show_buttons(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.simulate_disabled;
        Self::section_card(
            ui,
            "Buttons, Icon Controls & Segmented Strips",
            "Strict 24 / 26 / 28 px heights, 1:1 square icons, horizontal text minimums, and matched sibling widths.",
            |ui| {
                ui.label(
                    egui::RichText::new("Primary, Tonal, Danger & Matched Sibling Pairs")
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Save settings").clicked() {
                        self.log("Clicked: primary_button (Save settings)");
                    }
                    if theme::tonal_button_enabled(ui, "Cancel", theme::BTN_H_LG, enabled).clicked()
                    {
                        self.log("Clicked: tonal_button_enabled (Cancel)");
                    }
                    if theme::tonal_button_enabled(ui, "Fit", theme::BTN_H_MD, enabled).clicked() {
                        self.log("Clicked: tonal_button_enabled (Fit)");
                    }
                    if theme::danger_tonal_button(ui, "Discard & close", theme::BTN_H_LG).clicked()
                    {
                        self.log("Clicked: danger_tonal_button (Discard & close)");
                    }
                    theme::divider_v(ui, theme::BTN_H_LG);
                    if theme::tonal_button_fixed(ui, "Check all", 78.0, theme::BTN_H_SM, enabled)
                        .clicked()
                    {
                        self.log("Clicked: tonal_button_fixed 78×24 (Check all)");
                    }
                    if theme::tonal_button_fixed(ui, "Uncheck all", 78.0, theme::BTN_H_SM, enabled)
                        .clicked()
                    {
                        self.log("Clicked: tonal_button_fixed 78×24 (Uncheck all)");
                    }
                });

                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(
                        "Icon + Label Buttons (Matched 60×28 In/Out + Primary Export CTA)",
                    )
                    .small()
                    .color(theme::TEXT_SECONDARY),
                );
                ui.horizontal(|ui| {
                    if theme::icon_label_button_fixed_h(
                        ui,
                        Icon::MarkIn,
                        "In",
                        60.0,
                        theme::BTN_H_LG,
                        self.icon_toggled,
                        enabled,
                    )
                    .clicked()
                    {
                        self.icon_toggled = !self.icon_toggled;
                        self.log("Toggled: In (60×28)");
                    }
                    if theme::icon_label_button_fixed_h(
                        ui,
                        Icon::MarkOut,
                        "Out",
                        60.0,
                        theme::BTN_H_LG,
                        false,
                        enabled,
                    )
                    .clicked()
                    {
                        self.log("Clicked: Out (60×28)");
                    }
                    theme::divider_v(ui, theme::BTN_H_LG);
                    if theme::icon_label_button_h(
                        ui,
                        Icon::Export,
                        "Export 2",
                        theme::BTN_H_LG,
                        false,
                        true,
                        enabled,
                    )
                    .clicked()
                    {
                        self.log("Clicked: Export 2 (Primary CTA)");
                    }
                    if theme::icon_label_button_fixed(
                        ui,
                        Icon::Split,
                        "Split",
                        84.0,
                        false,
                        enabled,
                    )
                    .clicked()
                    {
                        self.log("Clicked: Split (84×26)");
                    }
                    if theme::icon_label_button_fixed(
                        ui,
                        Icon::Merge,
                        "Merge",
                        84.0,
                        false,
                        enabled,
                    )
                    .clicked()
                    {
                        self.log("Clicked: Merge (84×26)");
                    }
                });

                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Square Icon Buttons (24 / 26 / 28 px) & Segmented Tabs")
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.horizontal(|ui| {
                    if theme::icon_button(
                        ui,
                        Icon::Play,
                        Vec2::splat(theme::BTN_H_LG),
                        true,
                        enabled,
                        "Play / pause",
                        Some("Space"),
                    )
                    .clicked()
                    {
                        self.log("Clicked: icon_button (Play)");
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Sidebar,
                        Vec2::splat(theme::BTN_H_LG),
                        self.icon_toggled,
                        enabled,
                        "Toggle Segments Panel",
                        Some("Ctrl+B"),
                    )
                    .clicked()
                    {
                        self.icon_toggled = !self.icon_toggled;
                        self.log("Toggled: toggle_icon_button (Sidebar)");
                    }
                    if theme::danger_icon_button(
                        ui,
                        Icon::Trash,
                        Vec2::splat(theme::BTN_H_LG),
                        enabled,
                        "Delete selected",
                        Some("Del"),
                    )
                    .clicked()
                    {
                        self.log("Clicked: danger_icon_button (Trash)");
                    }
                    theme::divider_v(ui, theme::BTN_H_LG);
                    if theme::segmented_pill_button(
                        ui,
                        "Checked (2)",
                        self.seg_pill_checked,
                        theme::BTN_H_SM,
                    )
                    .clicked()
                    {
                        self.seg_pill_checked = true;
                        self.log("Selected: Checked (2)");
                    }
                    if theme::segmented_pill_button(
                        ui,
                        "All (4)",
                        !self.seg_pill_checked,
                        theme::BTN_H_SM,
                    )
                    .clicked()
                    {
                        self.seg_pill_checked = false;
                        self.log("Selected: All (4)");
                    }
                });

                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(theme::BG_RECESSED)
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (idx, lbl) in ["General & output", "Timeline", "Export & tools"]
                                .iter()
                                .enumerate()
                            {
                                if theme::tab_button(ui, lbl, self.active_tab == idx, 140.0)
                                    .clicked()
                                {
                                    self.active_tab = idx;
                                    self.log(format!("Switched tab -> {lbl}"));
                                }
                            }
                        });
                    });
            },
        );
    }

    fn show_inputs(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.simulate_disabled;
        let invalid = self.simulate_invalid;
        Self::section_card(
            ui,
            "Form Inputs: Checkboxes, Radios & Recessed Text Inputs",
            "Custom 16×16 painted checkboxes & radios + frameless recessed TextEdits with focus and error states.",
            |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("theme::checkbox")
                                .monospace()
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                        if theme::checkbox(
                            ui,
                            &mut self.cb_checked,
                            "Snap Lossless Copy to keyframe",
                            enabled,
                        )
                        .changed()
                        {
                            self.log(format!("Checkbox -> {}", self.cb_checked));
                        }
                        if theme::checkbox(
                            ui,
                            &mut self.cb_unchecked,
                            "Auto-crop letterbox black bars",
                            enabled,
                        )
                        .changed()
                        {
                            self.log(format!("Checkbox -> {}", self.cb_unchecked));
                        }
                        let mut locked = true;
                        theme::checkbox(ui, &mut locked, "#0 H264 · video (required)", false);
                    });
                    ui.add_space(28.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("theme::radio_button")
                                .monospace()
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                        ui.horizontal(|ui| {
                            if theme::radio_button(ui, !self.radio_merge, "Separate files")
                                .clicked()
                            {
                                self.radio_merge = false;
                                self.log("Radio -> Separate files");
                            }
                            if theme::radio_button(ui, self.radio_merge, "Merge into 1 file")
                                .clicked()
                            {
                                self.radio_merge = true;
                                self.log("Radio -> Merge into 1 file");
                            }
                        });
                        ui.horizontal(|ui| {
                            if theme::radio_button(ui, !self.radio_dir_custom, "Same as source")
                                .clicked()
                            {
                                self.radio_dir_custom = false;
                                self.log("Radio -> Same as source");
                            }
                            if theme::radio_button(ui, self.radio_dir_custom, "Custom").clicked() {
                                self.radio_dir_custom = true;
                                self.log("Radio -> Custom");
                            }
                        });
                    });
                });

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("theme::text_input (standard, monospace timecode, leading icon, invalid/disabled)")
                        .monospace()
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    theme::text_input(
                        ui,
                        &mut self.text_std,
                        TextInputOpts::new(170.0)
                            .enabled(enabled)
                            .invalid(invalid)
                            .hint("Segment name..."),
                    );
                    theme::text_input(
                        ui,
                        &mut self.text_tc,
                        TextInputOpts::new(124.0)
                            .height(theme::BTN_H_SM)
                            .monospace()
                            .enabled(enabled)
                            .invalid(invalid)
                            .hint("--:--:--.---"),
                    );
                    theme::text_input(
                        ui,
                        &mut self.text_search,
                        TextInputOpts::new(200.0)
                            .leading_icon(Icon::Search)
                            .enabled(enabled)
                            .hint("Filter segments..."),
                    );
                });
            },
        );
    }

    fn show_menus_and_dropdowns(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.simulate_disabled;
        Self::section_card(
            ui,
            "Menus, Select Dropdowns & Popovers",
            "Fixed-width flat BG_ELEVATED popups, two-column shortcut menus, and downward/upward select triggers.",
            |ui| {
                ui.label(
                    egui::RichText::new("Menu Bar Triggers + Two-Column Menu Items")
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            theme::menu_bar_trigger(ui, "gal_menu_file", "File", |ui| {
                                if theme::menu_item(ui, "Open video / project...", "Ctrl+O", true) {
                                    self.log("Menu: Open video / project");
                                }
                                if theme::menu_item(ui, "Save project", "Ctrl+S", enabled) {
                                    self.log("Menu: Save project");
                                }
                                theme::divider_h(ui);
                                if theme::menu_item(ui, "Export media...", "Ctrl+E", enabled) {
                                    self.log("Menu: Export media");
                                }
                            });
                            theme::menu_bar_trigger(ui, "gal_menu_segments", "Segments", |ui| {
                                if theme::menu_item(ui, "Mark In", "I", enabled) {
                                    self.log("Menu: Mark In");
                                }
                                if theme::menu_item(ui, "Mark Out", "O", enabled) {
                                    self.log("Menu: Mark Out");
                                }
                                theme::divider_h(ui);
                                if theme::menu_item(ui, "Split at playhead", "S", enabled) {
                                    self.log("Menu: Split at playhead");
                                }
                            });
                        });
                    });

                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Top-Bar Dropdowns (114×26, open below) + Popover Button")
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.horizontal(|ui| {
                    theme::select_dropdown(
                        ui,
                        DropdownOpts::new("gal_dd_cont", 114.0, self.dd_container)
                            .popup_min_w(156.0)
                            .enabled(enabled),
                        |ui| {
                            for opt in [
                                "Keep Source",
                                "Matroska (.mkv)",
                                "MP4 (.mp4)",
                                "QuickTime (.mov)",
                            ] {
                                if theme::dropdown_option(ui, opt, self.dd_container == opt) {
                                    self.dd_container = opt;
                                    self.log(format!("Container -> {opt}"));
                                }
                            }
                        },
                    );
                    theme::select_dropdown(
                        ui,
                        DropdownOpts::new("gal_dd_tier", 114.0, self.dd_tier)
                            .popup_min_w(160.0)
                            .enabled(enabled),
                        |ui| {
                            for opt in
                                ["Lossless Copy", "Smart Cut", "Re-encode", "Archival Master"]
                            {
                                if theme::dropdown_option(ui, opt, self.dd_tier == opt) {
                                    self.dd_tier = opt;
                                    self.log(format!("Export tier -> {opt}"));
                                }
                            }
                        },
                    );
                    theme::select_dropdown(
                        ui,
                        DropdownOpts::new("gal_dd_shape", 114.0, self.dd_shape)
                            .popup_min_w(210.0)
                            .enabled(enabled),
                        |ui| {
                            for opt in ["Separate files", "Merge into 1 file"] {
                                if theme::dropdown_option(ui, opt, self.dd_shape == opt) {
                                    self.dd_shape = opt;
                                    self.log(format!("Output shape -> {opt}"));
                                }
                            }
                        },
                    );
                    theme::divider_v(ui, theme::BTN_H_MD);
                    theme::popover_button(
                        ui,
                        "gal_tracks_pop",
                        "2 of 2 tracks",
                        enabled,
                        280.0,
                        |ui| {
                            ui.label(
                                egui::RichText::new("Tracks & Streams")
                                    .small()
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            theme::divider_h(ui);
                            theme::checkbox(
                                ui,
                                &mut self.cb_track_1,
                                "#1 [eng] · aac (audio)",
                                true,
                            );
                            theme::checkbox(
                                ui,
                                &mut self.cb_track_2,
                                "#2 [jpn] · srt (subtitle)",
                                true,
                            );
                            theme::divider_h(ui);
                            theme::text_input(
                                ui,
                                &mut self.text_lang,
                                TextInputOpts::new(256.0)
                                    .height(theme::BTN_H_SM)
                                    .monospace()
                                    .hint("eng, jpn"),
                            );
                        },
                    );
                });

                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(
                        "Transport Dropdowns (28 px height, open_above = true, compact widths)",
                    )
                    .small()
                    .color(theme::TEXT_SECONDARY),
                );
                ui.horizontal(|ui| {
                    theme::select_dropdown(
                        ui,
                        DropdownOpts::new("gal_dd_speed", 54.0, self.dd_speed)
                            .height(theme::BTN_H_LG)
                            .popup_min_w(92.0)
                            .enabled(enabled)
                            .open_above(true),
                        |ui| {
                            for opt in ["0.5×", "1.0×", "1.5×", "2.0×"] {
                                if theme::dropdown_option(ui, opt, self.dd_speed == opt) {
                                    self.dd_speed = opt;
                                    self.log(format!("Speed -> {opt}"));
                                }
                            }
                        },
                    );
                    theme::select_dropdown(
                        ui,
                        DropdownOpts::new("gal_dd_audio", 76.0, self.dd_audio)
                            .height(theme::BTN_H_LG)
                            .popup_min_w(156.0)
                            .enabled(enabled)
                            .open_above(true),
                        |ui| {
                            for opt in ["Off", "Audio 1", "Audio 2"] {
                                if theme::dropdown_option(ui, opt, self.dd_audio == opt) {
                                    self.dd_audio = opt;
                                    self.log(format!("Audio -> {opt}"));
                                }
                            }
                        },
                    );
                    theme::select_dropdown(
                        ui,
                        DropdownOpts::new("gal_dd_sub", 76.0, self.dd_sub)
                            .height(theme::BTN_H_LG)
                            .popup_min_w(156.0)
                            .enabled(enabled)
                            .open_above(true),
                        |ui| {
                            for opt in ["Sub: Off", "Sub 1", "Sub 2"] {
                                if theme::dropdown_option(ui, opt, self.dd_sub == opt) {
                                    self.dd_sub = opt;
                                    self.log(format!("Subtitle -> {opt}"));
                                }
                            }
                        },
                    );
                });
            },
        );
    }

    fn show_data_and_badges(&mut self, ui: &mut egui::Ui) {
        Self::section_card(
            ui,
            "Sliders, Progress Bar, Disclosures, Badges & Tooltips",
            "Precision NLE data controls, tabular-numeral badges, and keycap tooltips.",
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Quality (CRF)")
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    if theme::slider_u8(ui, &mut self.crf_val, 14..=28).changed() {
                        self.log(format!("CRF slider -> {}", self.crf_val));
                    }
                    theme::divider_v(ui, theme::BTN_H_LG);
                    ui.label(
                        egui::RichText::new("Volume")
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    let en = !self.simulate_disabled;
                    if theme::slider_f64(
                        ui,
                        &mut self.volume_val,
                        0.0..=100.0,
                        64.0,
                        theme::BTN_H_MD,
                        en,
                    )
                    .changed()
                    {
                        self.log(format!("Volume slider -> {:.0}%", self.volume_val));
                    }
                    theme::divider_v(ui, theme::BTN_H_LG);
                    if let Some(next_cut) =
                        theme::segmented_mode_toggle(ui, self.cut_mode_cut, theme::BTN_H_LG, en)
                    {
                        self.cut_mode_cut = next_cut;
                        self.log(format!(
                            "Mode toggle -> {}",
                            if next_cut { "Cut" } else { "Keep" }
                        ));
                    }
                    let (pk, nk) = theme::keyframe_stepper_pill(ui, theme::BTN_H_LG, en);
                    if pk {
                        self.log("Keyframe stepper -> Prev KF".to_string());
                    }
                    if nk {
                        self.log("Keyframe stepper -> Next KF".to_string());
                    }
                    theme::divider_v(ui, theme::BTN_H_LG);
                    theme::fixed_mono_badge(
                        ui,
                        "00:00:09.240",
                        theme::TIMECODE_BOX_W,
                        theme::BTN_H_LG,
                        theme::BG_RECESSED,
                        theme::TEXT_PRIMARY,
                        true,
                    );
                    theme::fixed_frame_badge(ui, 231, theme::FRAME_BADGE_W, theme::BTN_H_LG);
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Progress")
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    theme::slider_u8(ui, &mut self.progress_pct, 0..=100);
                    theme::checkbox(ui, &mut self.progress_running, "Running pulse", true);
                });
                ui.add_space(4.0);
                theme::progress_bar(
                    ui,
                    f32::from(self.progress_pct) / 100.0,
                    self.progress_running,
                );

                ui.add_space(10.0);
                theme::disclosure_section(
                    ui,
                    "gal_disclosure_adv",
                    "Advanced remux options",
                    false,
                    |ui| {
                        ui.label(
                            egui::RichText::new(
                                "Expanded content inside theme::disclosure_section.",
                            )
                            .small()
                            .color(theme::TEXT_SECONDARY),
                        );
                    },
                );

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let t1 = theme::tonal_button(ui, "Hover for keycap tooltip", theme::BTN_H_MD);
                    theme::tooltip(t1, "Export checked segments", Some("Ctrl+E"));
                    let t2 = theme::tonal_button(ui, "Hover for plain tooltip", theme::BTN_H_MD);
                    theme::tooltip(
                        t2,
                        "Overview Ribbon: click or drag to jump across the video",
                        None,
                    );
                    theme::divider_v(ui, theme::BTN_H_MD);
                    if theme::toggle_switch(
                        ui,
                        &mut self.switch_on,
                        "Auto-save",
                        !self.simulate_disabled,
                    )
                    .changed()
                    {
                        self.log(format!("Toggle switch -> {}", self.switch_on));
                    }
                    theme::status_badge(ui, "Neutral", theme::BadgeTone::Neutral);
                    theme::status_badge(ui, "Info", theme::BadgeTone::Info);
                    theme::status_badge(ui, "Success", theme::BadgeTone::Success);
                    theme::status_badge(ui, "Danger", theme::BadgeTone::Danger);
                });
            },
        );
    }

    fn show_modals_and_overlays(&mut self, ui: &mut egui::Ui) {
        Self::section_card(
            ui,
            "Modals & Viewport HUD Overlays",
            "Frameless custom VMAX modal headers with Phosphor close button + zero-shift viewport Marking pill.",
            |ui| {
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Open standard modal").clicked() {
                        self.modal_standard_open = true;
                        self.log("Opened: standard VMAX modal_window");
                    }
                    if theme::tonal_button(ui, "Open progress modal", theme::BTN_H_LG).clicked() {
                        self.modal_progress_open = true;
                        self.log("Opened: non-closable progress modal_window");
                    }
                    theme::checkbox(
                        ui,
                        &mut self.show_marking_hud,
                        "Show Marking HUD preview",
                        true,
                    );
                });

                if self.show_marking_hud {
                    ui.add_space(10.0);
                    let (box_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().min(540.0), 74.0),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter_at(box_rect);
                    p.rect_filled(
                        box_rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        theme::BG_CANVAS,
                    );
                    p.rect_stroke(
                        box_rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                        egui::StrokeKind::Inside,
                    );
                    let label = "Marking… In 00:00:09.240  ·  Press O for Out, Esc to cancel";
                    let galley = p.layout_no_wrap(
                        label.to_string(),
                        FontId::monospace(11.5),
                        theme::INFO_BANNER_TEXT,
                    );
                    let pill_w = (galley.size().x + 24.0).min(box_rect.width() - 16.0);
                    let pill_rect = Rect::from_center_size(
                        Pos2::new(box_rect.center().x, box_rect.bottom() - 22.0),
                        Vec2::new(pill_w, 26.0),
                    );
                    p.rect_filled(
                        pill_rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        Color32::from_rgba_unmultiplied(18, 22, 34, 228),
                    );
                    p.rect_stroke(
                        pill_rect,
                        CornerRadius::same(theme::RADIUS_MD),
                        Stroke::new(1.0_f32, theme::ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    p.galley(
                        Pos2::new(
                            pill_rect.center().x - galley.size().x * 0.5,
                            pill_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        Color32::TRANSPARENT,
                    );
                }
            },
        );
    }

    fn show_icons(&mut self, ui: &mut egui::Ui) {
        Self::section_card(
            ui,
            "Phosphor Regular Icon Catalog (42 Glyphs)",
            "Isolated FontFamily::Name(\"phosphor\") glyphs available via theme::Icon.",
            |ui| {
                let icons: [(&str, Icon); 42] = [
                    ("Menu", Icon::Menu),
                    ("Open", Icon::Open),
                    ("Folder", Icon::Folder),
                    ("Save", Icon::Save),
                    ("Undo", Icon::Undo),
                    ("Redo", Icon::Redo),
                    ("Sidebar", Icon::Sidebar),
                    ("Camera", Icon::Camera),
                    ("Settings", Icon::Settings),
                    ("Help", Icon::Help),
                    ("Close", Icon::Close),
                    ("Check", Icon::Check),
                    ("CheckCircle", Icon::CheckCircle),
                    ("Prohibit", Icon::Prohibit),
                    ("Sliders", Icon::Sliders),
                    ("Export", Icon::Export),
                    ("PrevCut", Icon::PrevCut),
                    ("SkipBack", Icon::SkipBack),
                    ("StepBack", Icon::StepBack),
                    ("Play", Icon::Play),
                    ("Pause", Icon::Pause),
                    ("StepFwd", Icon::StepFwd),
                    ("SkipFwd", Icon::SkipFwd),
                    ("NextCut", Icon::NextCut),
                    ("Loop", Icon::Loop),
                    ("Speaker", Icon::Speaker),
                    ("Mute", Icon::Mute),
                    ("MarkIn", Icon::MarkIn),
                    ("MarkOut", Icon::MarkOut),
                    ("Split", Icon::Split),
                    ("Merge", Icon::Merge),
                    ("Trash", Icon::Trash),
                    ("Snap", Icon::Snap),
                    ("Pin", Icon::Pin),
                    ("Jump", Icon::Jump),
                    ("ZoomOut", Icon::ZoomOut),
                    ("ZoomIn", Icon::ZoomIn),
                    ("Search", Icon::Search),
                    ("PreviewAll", Icon::PreviewAll),
                    ("AutoScroll", Icon::AutoScroll),
                    ("CaretDown", Icon::CaretDown),
                    ("CaretRight", Icon::CaretRight),
                ];

                egui::Grid::new("gallery_icons_grid")
                    .num_columns(7)
                    .spacing([10.0, 10.0])
                    .show(ui, |ui| {
                        for (idx, (name, ic)) in icons.iter().enumerate() {
                            let (rect, resp) = ui
                                .allocate_exact_size(Vec2::new(104.0, 48.0), egui::Sense::click());
                            let fill = if resp.hovered() {
                                theme::BG_CONTROL_HOVER
                            } else {
                                theme::BG_PANEL
                            };
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                fill,
                            );
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(theme::RADIUS_SM),
                                Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.top() + 18.0),
                                Align2::CENTER_CENTER,
                                ic.glyph(),
                                theme::phosphor_font(16.0),
                                theme::TEXT_PRIMARY,
                            );
                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 10.0),
                                Align2::CENTER_CENTER,
                                *name,
                                FontId::monospace(10.0),
                                theme::TEXT_SECONDARY,
                            );
                            if resp.clicked() {
                                self.log(format!("Icon::{name}"));
                            }
                            if (idx + 1) % 7 == 0 {
                                ui.end_row();
                            }
                        }
                    });
            },
        );
    }
}

impl eframe::App for GalleryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.modal_standard_open = false;
            self.modal_progress_open = false;
        }

        // Top header bar
        egui::TopBottomPanel::top("gallery_top")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("VMAX Cut Component Gallery")
                            .size(15.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(
                        egui::RichText::new(format!("v{APP_VERSION}"))
                            .monospace()
                            .small()
                            .color(theme::FOCUS_RING),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::checkbox(ui, &mut self.simulate_invalid, "Invalid inputs", true);
                        ui.add_space(8.0);
                        theme::checkbox(ui, &mut self.simulate_disabled, "Disabled state", true);
                    });
                });
            });

        // Bottom live event log
        egui::TopBottomPanel::bottom("gallery_status")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Event:")
                            .monospace()
                            .small()
                            .color(theme::TEXT_DISABLED),
                    );
                    ui.label(
                        egui::RichText::new(&self.last_event)
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                });
            });

        // Left category navigation rail
        egui::SidePanel::left("gallery_nav")
            .exact_width(184.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::same(10))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Sections")
                        .small()
                        .strong()
                        .color(theme::TEXT_DISABLED),
                );
                ui.add_space(6.0);
                for sec in GallerySection::ALL {
                    let active = self.section == sec;
                    if theme::tab_button(ui, sec.label(), active, 162.0).clicked() {
                        self.section = sec;
                    }
                    ui.add_space(3.0);
                }
            });

        // Main scrollable showcase
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.section {
                        GallerySection::All => {
                            self.show_colors(ui);
                            self.show_buttons(ui);
                            self.show_inputs(ui);
                            self.show_menus_and_dropdowns(ui);
                            self.show_data_and_badges(ui);
                            self.show_modals_and_overlays(ui);
                            self.show_icons(ui);
                        }
                        GallerySection::Colors => self.show_colors(ui),
                        GallerySection::Buttons => self.show_buttons(ui),
                        GallerySection::Inputs => self.show_inputs(ui),
                        GallerySection::MenusDropdowns => self.show_menus_and_dropdowns(ui),
                        GallerySection::DataAndBadges => self.show_data_and_badges(ui),
                        GallerySection::ModalsOverlays => self.show_modals_and_overlays(ui),
                        GallerySection::Icons => self.show_icons(ui),
                    });
            });

        // Live modal previews
        if self.modal_standard_open || self.modal_progress_open {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("gallery_modal_scrim"))
                .order(egui::Order::Middle)
                .fixed_pos(screen.min)
                .interactable(true)
                .show(ctx, |ui| {
                    let (r, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                    ui.painter()
                        .rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
                });
        }

        if self.modal_standard_open {
            let mut open = self.modal_standard_open;
            let mut close_clicked = false;
            theme::modal_window(
                ctx,
                "gallery_std_modal",
                "Sample VMAX Modal",
                Vec2::new(420.0, 176.0),
                true,
                &mut open,
                |ui| {
                    ui.label(
                        egui::RichText::new(
                            "This modal uses theme::modal_window with a custom 32 px VMAX header and Phosphor close button.",
                        )
                        .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(12.0);
                    theme::divider_h(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::primary_button(ui, "Confirm").clicked() {
                            close_clicked = true;
                            self.log("Confirmed sample modal");
                        }
                        if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                            close_clicked = true;
                        }
                    });
                },
            );
            self.modal_standard_open = open && !close_clicked;
        }

        if self.modal_progress_open {
            let mut open = self.modal_progress_open;
            let mut close_clicked = false;
            theme::modal_window(
                ctx,
                "gallery_prog_modal",
                "Export Progress Preview",
                Vec2::new(440.0, 170.0),
                true,
                &mut open,
                |ui| {
                    ui.label(
                        egui::RichText::new("Exporting segment 1 of 2…").color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(8.0);
                    theme::progress_bar(ui, f32::from(self.progress_pct) / 100.0, true);
                    ui.add_space(12.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::danger_tonal_button(ui, "Cancel export", theme::BTN_H_LG)
                            .clicked()
                        {
                            close_clicked = true;
                            self.log("Canceled progress modal");
                        }
                    });
                },
            );
            self.modal_progress_open = open && !close_clicked;
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("VMAX Cut Component Gallery — v{APP_VERSION}"))
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([920.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "VMAX Cut Component Gallery",
        options,
        Box::new(|cc| {
            theme::apply_theme(&cc.egui_ctx);
            Ok(Box::new(GalleryApp::default()))
        }),
    )
}
