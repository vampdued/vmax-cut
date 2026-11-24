//! Shared Track Selection checklist & Language Priority input used by both
//! the Top Bar Tracks popover and the Export Media modal.

use std::collections::HashSet;

use crate::core::models::MediaInfo;
use crate::theme;

/// Layout and copy options for [`show_track_selector`].
pub struct TrackSelectorOpts<'a> {
    pub heading: &'a str,
    pub scroll_id: &'a str,
    pub max_height: f32,
    pub audio_only: bool,
    pub show_rule_subtext: bool,
    pub compact_lang_input: bool,
}

/// Render the unified Track Selection header (`Check all` / `Uncheck all`),
/// per-stream checkboxes, and `Language priority` input.
pub fn show_track_selector(
    ui: &mut egui::Ui,
    media: &MediaInfo,
    selected_track_ids: &mut HashSet<usize>,
    lang_order_csv: &mut String,
    opts: &TrackSelectorOpts<'_>,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(opts.heading)
                .small()
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::tonal_button(ui, "Uncheck all", theme::BTN_H_SM).clicked() {
                selected_track_ids.clear();
            }
            if theme::tonal_button(ui, "Check all", theme::BTN_H_SM).clicked() {
                for t in &media.tracks {
                    if matches!(t.codec_type.as_str(), "audio" | "subtitle") {
                        selected_track_ids.insert(t.stream_index);
                    }
                }
            }
        });
    });

    if opts.compact_lang_input {
        theme::divider_h(ui);
    } else {
        ui.add_space(6.0);
    }

    egui::ScrollArea::vertical()
        .id_salt(opts.scroll_id)
        .max_height(opts.max_height)
        .auto_shrink([false, opts.compact_lang_input])
        .show(ui, |ui| {
            for t in &media.tracks {
                if t.codec_type == "video" {
                    let mut vid_on = !opts.audio_only;
                    let vid_lbl = format!(
                        "#{} {} · video (required)",
                        t.stream_index,
                        t.codec_name.to_ascii_uppercase()
                    );
                    let cb = theme::checkbox(ui, &mut vid_on, &vid_lbl, false);
                    theme::tooltip(cb, "Video is included unless Audio-only is checked", None);
                    continue;
                }
                let mut checked = selected_track_ids.contains(&t.stream_index);
                let title_part = if t.title.is_empty() {
                    String::new()
                } else {
                    format!(" {}", t.title)
                };
                let lbl = format!(
                    "#{} [{}]{} · {} ({})",
                    t.stream_index, t.language, title_part, t.codec_name, t.codec_type
                );
                if theme::checkbox(ui, &mut checked, &lbl, true).changed() {
                    if checked {
                        selected_track_ids.insert(t.stream_index);
                    } else {
                        selected_track_ids.remove(&t.stream_index);
                    }
                }
            }

            if opts.show_rule_subtext {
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
                        egui::RichText::new("Language priority")
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    let lang_w = ui.available_width().max(120.0);
                    theme::text_input(
                        ui,
                        lang_order_csv,
                        theme::TextInputOpts::new(lang_w)
                            .monospace()
                            .hint("eng, jpn (3-letter ISO codes)"),
                    );
                });
            }
        });

    if !opts.show_rule_subtext {
        theme::divider_h(ui);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Language priority")
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            theme::text_input(
                ui,
                lang_order_csv,
                theme::TextInputOpts::new(148.0)
                    .height(theme::BTN_H_SM)
                    .monospace()
                    .hint("eng, jpn (3-letter ISO codes)"),
            );
        });
    }
}
