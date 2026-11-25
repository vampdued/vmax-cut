//! Video viewport: VMAX Brand Kit dropzone, optional synthetic demo preview (for `vmax-cut-shots`),
//! or full-viewport zero-copy `libmpv2` OpenGL FBO.

use std::sync::{Arc, Mutex};

use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};

use crate::core::timecode::format_timecode;
use crate::player::gl_renderer::MpvGlRenderer;
use crate::theme::{self, Icon};

pub enum ViewportAction {
    None,
    OpenVideoDialog,
    TogglePlay,
}

#[allow(clippy::too_many_arguments)]
pub fn show_viewport(
    ui: &mut egui::Ui,
    has_video: bool,
    gl_renderer: Option<&Arc<Mutex<MpvGlRenderer>>>,
    brand_lockup: Option<&egui::TextureHandle>,
    demo_frame: Option<&egui::TextureHandle>,
    pending_in: Option<f64>,
    is_dragging_file: bool,
) -> ViewportAction {
    let available = ui.available_rect_before_wrap();
    let painter = ui.painter_at(available);
    painter.rect_filled(available, 0.0, theme::BG_CANVAS);

    if is_dragging_file {
        painter.rect_filled(
            available,
            0.0,
            Color32::from_rgba_unmultiplied(10, 14, 24, 175),
        );
        painter.rect_stroke(
            available.shrink(12.0),
            CornerRadius::same(theme::RADIUS_LG),
            Stroke::new(2.0_f32, theme::FOCUS_RING),
            egui::StrokeKind::Inside,
        );
        let badge_rect = Rect::from_center_size(available.center(), Vec2::new(290.0, 44.0));
        painter.rect_filled(
            badge_rect,
            CornerRadius::same(theme::RADIUS_MD),
            theme::BG_ELEVATED,
        );
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(theme::RADIUS_MD),
            Stroke::new(1.0_f32, theme::FOCUS_RING),
            egui::StrokeKind::Inside,
        );
        painter.text(
            badge_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Drop video or project file to open",
            egui::FontId::proportional(13.5),
            theme::TEXT_PRIMARY,
        );
    }

    if !has_video {
        let mut action = ViewportAction::None;
        let card_size = Vec2::new(444.0, 252.0);
        let card_rect = Rect::from_center_size(available.center(), card_size);
        painter.rect_filled(
            card_rect,
            CornerRadius::same(theme::RADIUS_LG),
            theme::BG_PANEL,
        );
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(theme::RADIUS_LG),
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        ui.scope_builder(
            egui::UiBuilder::new().max_rect(card_rect.shrink(24.0)),
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(2.0);
                    if let Some(tex) = brand_lockup {
                        ui.image((tex.id(), Vec2::splat(56.0)));
                        ui.add_space(8.0);
                    }
                    ui.label(
                        egui::RichText::new("VMAX Cut")
                            .strong()
                            .size(20.0)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("Drop a video or project file here to start trimming")
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Instant lossless trimming  ·  Lossless Copy, Smart Cut & Archival intermediate",
                        )
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(18.0);
                    if theme::icon_label_button_h(
                        ui,
                        Icon::Open,
                        "Open video...",
                        theme::BTN_H_LG,
                        false,
                        true,
                        true,
                    )
                    .clicked()
                    {
                        action = ViewportAction::OpenVideoDialog;
                    }
                });
            },
        );

        return action;
    }

    // If running in synthetic demo mode (`vmax-cut-shots`), render the deterministic 16:9 preview texture.
    if let Some(demo_tex) = demo_frame {
        let aspect = 16.0_f32 / 9.0_f32;
        let avail_w = available.width().max(16.0);
        let avail_h = available.height().max(16.0);
        let (draw_w, draw_h) = if avail_w / avail_h > aspect {
            (avail_h * aspect, avail_h)
        } else {
            (avail_w, avail_w / aspect)
        };
        let draw_rect = Rect::from_center_size(available.center(), Vec2::new(draw_w, draw_h));
        painter.image(
            demo_tex.id(),
            draw_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else if let Some(renderer) = gl_renderer {
        let renderer_cb = Arc::clone(renderer);
        let cb = egui::PaintCallback {
            rect: available,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(mut guard) = renderer_cb.lock() {
                    let vp = info.viewport_in_pixels();
                    guard.render_and_blit(
                        painter.gl(),
                        vp.left_px,
                        vp.from_bottom_px,
                        vp.width_px,
                        vp.height_px,
                        false,
                    );
                }
            })),
        };
        painter.add(cb);
    }

    // Floating zero-shift Marking HUD overlay anchored inside bottom-center of video frame
    if let Some(in_sec) = pending_in {
        let hud_painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("vmax_viewport_marking_hud"),
        ));
        let label = format!(
            "Marking... In {}  ·  Press O for Out, Esc to cancel",
            format_timecode(in_sec, true)
        );
        let galley = hud_painter.layout_no_wrap(
            label,
            egui::FontId::monospace(11.5),
            theme::INFO_BANNER_TEXT,
        );
        let pill_w = (galley.size().x + 24.0).min((available.width() - 24.0).max(160.0));
        let pill_h = 26.0_f32;
        let pill_center = egui::Pos2::new(available.center().x, available.bottom() - 24.0);
        let pill_rect = egui::Rect::from_center_size(pill_center, egui::Vec2::new(pill_w, pill_h));
        hud_painter.rect_filled(
            pill_rect,
            CornerRadius::same(theme::RADIUS_MD),
            Color32::from_rgba_unmultiplied(18, 22, 34, 228),
        );
        hud_painter.rect_stroke(
            pill_rect,
            CornerRadius::same(theme::RADIUS_MD),
            Stroke::new(1.0_f32, theme::ACCENT),
            egui::StrokeKind::Inside,
        );
        let text_pos = egui::Pos2::new(
            pill_rect.center().x - galley.size().x * 0.5,
            pill_rect.center().y - galley.size().y * 0.5,
        );
        hud_painter.galley(text_pos, galley, Color32::TRANSPARENT);
    }

    let resp = ui.allocate_rect(available, egui::Sense::click());
    if resp.clicked() {
        return ViewportAction::TogglePlay;
    }
    ViewportAction::None
}
