//! Video viewport: VMAX Brand Kit dropzone, optional synthetic demo preview (for `vmax-cut-shots`),
//! full-viewport zero-copy `libmpv2` OpenGL FBO, or Layout A Contextual 2-Up Trim & Split Viewer.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};

use crate::core::timecode::{format_timecode, seconds_to_frame};
use crate::engine::probe::FrameType;
use crate::player::gl_renderer::MpvGlRenderer;
use crate::theme::{self, Icon};

/// Which side of the 2-Up Trim & Split viewer is currently driven live by `libmpv2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrimFocusSide {
    #[default]
    Outgoing,
    Incoming,
}

/// Read-only view model for Layout A Contextual 2-Up Trim & Split Viewer.
pub struct TrimFocusView<'a> {
    pub active_side: TrimFocusSide,
    pub context_label: &'a str,
    pub outgoing_sec: f64,
    pub incoming_sec: f64,
    pub fps: f64,
    pub delta_frames: i64,
    pub outgoing_type: FrameType,
    pub incoming_type: FrameType,
    pub is_lossless_copy: bool,
    pub snap_enabled: bool,
    pub play_around_active: bool,
    pub live_texture: Option<&'a egui::TextureHandle>,
    pub anchor_texture: Option<&'a egui::TextureHandle>,
    pub anchor_gl_renderer: Option<&'a Arc<Mutex<MpvGlRenderer>>>,
    pub next_keyframe_sec: Option<f64>,
}

pub enum ViewportAction {
    None,
    OpenVideoDialog,
    OpenRecent(PathBuf),
    TogglePlay,
    TrimNudge(i32),
    PlayAroundCut,
    SnapToKeyframe,
    FlipTrimSide,
    ExitTrimFocus,
}

fn paint_video_in_rect(
    painter: &egui::Painter,
    rect: Rect,
    gl_renderer: Option<&Arc<Mutex<MpvGlRenderer>>>,
    demo_frame: Option<&egui::TextureHandle>,
) {
    if let Some(demo_tex) = demo_frame {
        let aspect = 16.0_f32 / 9.0_f32;
        let avail_w = rect.width().max(16.0);
        let avail_h = rect.height().max(16.0);
        let (draw_w, draw_h) = if avail_w / avail_h > aspect {
            (avail_h * aspect, avail_h)
        } else {
            (avail_w, avail_w / aspect)
        };
        let draw_rect = Rect::from_center_size(rect.center(), Vec2::new(draw_w, draw_h));
        painter.image(
            demo_tex.id(),
            draw_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else if let Some(renderer) = gl_renderer {
        let renderer_cb = Arc::clone(renderer);
        let cb = egui::PaintCallback {
            rect,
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
}

fn paint_anchor_in_rect(
    painter: &egui::Painter,
    rect: Rect,
    anchor: Option<&egui::TextureHandle>,
    placeholder: &str,
) {
    painter.rect_filled(rect, 0.0, theme::BG_CANVAS);
    if let Some(tex) = anchor {
        let sz = tex.size_vec2();
        let aspect = if sz.y > 0.0 { sz.x / sz.y } else { 16.0 / 9.0 };
        let avail_w = rect.width().max(16.0);
        let avail_h = rect.height().max(16.0);
        let (draw_w, draw_h) = if avail_w / avail_h > aspect {
            (avail_h * aspect, avail_h)
        } else {
            (avail_w, avail_w / aspect)
        };
        let draw_rect = Rect::from_center_size(rect.center(), Vec2::new(draw_w, draw_h));
        painter.image(
            tex.id(),
            draw_rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            placeholder,
            egui::FontId::monospace(12.0),
            theme::TEXT_DISABLED,
        );
    }
}

fn frame_type_style(ft: FrameType) -> (&'static str, Color32) {
    match ft {
        FrameType::I => ("I-FRM (KF)", theme::KEYFRAME),
        FrameType::P => ("P-FRM", theme::CHAPTER_AMBER),
        FrameType::B => ("B-FRM", theme::TEXT_SECONDARY),
        FrameType::Unknown => ("FRM", theme::TEXT_DISABLED),
    }
}

fn paint_frame_badge(painter: &egui::Painter, right_x: f32, center_y: f32, ft: FrameType) {
    let (label, color) = frame_type_style(ft);
    let badge_w = if ft == FrameType::I { 82.0 } else { 58.0 };
    let rect = Rect::from_min_size(
        Pos2::new(right_x - badge_w, center_y - 10.0),
        Vec2::new(badge_w, 20.0),
    );
    painter.rect_filled(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        Stroke::new(1.0_f32, color),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::monospace(11.0),
        color,
    );
}

fn show_trim_focus_2up(
    ui: &mut egui::Ui,
    available: Rect,
    gl_renderer: Option<&Arc<Mutex<MpvGlRenderer>>>,
    demo_frame: Option<&egui::TextureHandle>,
    tf: &TrimFocusView<'_>,
) -> ViewportAction {
    let mut action = ViewportAction::None;
    let painter = ui.painter_at(available);

    // Aspect-aware vertically centered 2-Up layout (eliminates ~40% dead letterbox height)
    let pad = 12.0_f32;
    let pill_h = 24.0_f32;
    let strip_h = 48.0_f32;
    let gap_v = 10.0_f32;
    let header_h = 30.0_f32;
    let footer_h = 54.0_f32;
    let seam_gap = 42.0_f32;
    let pane_w = ((available.width() - pad * 2.0 - seam_gap) * 0.5).max(160.0);
    let max_panes_h = (available.height() - pad * 2.0 - pill_h - strip_h - gap_v * 2.0).max(140.0);
    let ideal_panes_h = (pane_w - 16.0) * (9.0 / 16.0) + header_h + footer_h + 12.0;
    let panes_h = ideal_panes_h.min(max_panes_h).max(140.0);
    let block_h = pill_h + gap_v + panes_h + gap_v + strip_h;
    let block_top = (available.center().y - block_h * 0.5).max(available.top() + pad);

    // Top mode pill (24 px)
    let pill_w = (available.width() - 32.0).clamp(260.0, 440.0);
    let pill_rect = Rect::from_center_size(
        Pos2::new(available.center().x, block_top + pill_h * 0.5),
        Vec2::new(pill_w, pill_h),
    );
    painter.rect_filled(
        pill_rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::INFO_BANNER_BG,
    );
    painter.rect_stroke(
        pill_rect,
        CornerRadius::same(theme::RADIUS_LG),
        Stroke::new(1.0_f32, theme::ACCENT),
        egui::StrokeKind::Inside,
    );
    painter.text(
        pill_rect.center(),
        egui::Align2::CENTER_CENTER,
        tf.context_label,
        egui::FontId::monospace(11.5),
        theme::INFO_BANNER_TEXT,
    );

    // Dual-pane geometry between pill and Cut Control Strip (42 px gutter clears 34 px CUT badge)
    let panes_top = pill_rect.bottom() + gap_v;
    let panes_bottom = panes_top + panes_h;
    let left_pane = Rect::from_min_max(
        Pos2::new(available.left() + pad, panes_top),
        Pos2::new(available.left() + pad + pane_w, panes_bottom),
    );
    let right_pane = Rect::from_min_max(
        Pos2::new(left_pane.right() + seam_gap, panes_top),
        Pos2::new(available.right() - pad, panes_bottom),
    );

    // Bottom 48 px Cut Control Strip anchored cleanly below the panes
    let strip_rect = Rect::from_min_max(
        Pos2::new(available.left() + pad, panes_bottom + gap_v),
        Pos2::new(available.right() - pad, panes_bottom + gap_v + strip_h),
    );
    painter.rect_filled(
        strip_rect,
        CornerRadius::same(theme::RADIUS_MD),
        theme::BG_PANEL,
    );
    painter.rect_stroke(
        strip_rect,
        CornerRadius::same(theme::RADIUS_MD),
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    // Paint Left Pane (LAST KEPT FRAME [In..Out))
    let left_active = tf.active_side == TrimFocusSide::Outgoing;
    let left_border = if left_active {
        Stroke::new(2.0_f32, theme::ACCENT)
    } else {
        Stroke::new(1.0_f32, theme::CUT_DANGER)
    };
    painter.rect_filled(
        left_pane,
        CornerRadius::same(theme::RADIUS_MD),
        theme::BG_TIMELINE_RULER,
    );
    painter.rect_stroke(
        left_pane,
        CornerRadius::same(theme::RADIUS_MD),
        left_border,
        egui::StrokeKind::Inside,
    );

    let left_vid = Rect::from_min_max(
        Pos2::new(left_pane.left() + 8.0, left_pane.top() + header_h),
        Pos2::new(
            left_pane.right() - 8.0,
            (left_pane.bottom() - footer_h).max(left_pane.top() + header_h + 40.0),
        ),
    );
    painter.text(
        Pos2::new(left_pane.left() + 10.0, left_pane.top() + 15.0),
        egui::Align2::LEFT_CENTER,
        if left_active {
            "LAST KEPT FRAME · LIVE"
        } else {
            "LAST CUT FRAME (-1f)"
        },
        egui::FontId::proportional(12.0),
        if left_active {
            theme::TEXT_PRIMARY
        } else {
            theme::DANGER_TEXT_SOFT
        },
    );
    paint_frame_badge(
        &painter,
        left_pane.right() - 10.0,
        left_pane.top() + 15.0,
        tf.outgoing_type,
    );
    if left_active {
        if let Some(cached) = tf.live_texture {
            paint_anchor_in_rect(&painter, left_vid, Some(cached), "");
        } else {
            paint_video_in_rect(&painter, left_vid, gl_renderer, demo_frame);
        }
    } else if demo_frame.is_some() && tf.anchor_texture.is_some() {
        paint_anchor_in_rect(
            &painter,
            left_vid,
            tf.anchor_texture,
            "Decoding outgoing frame...",
        );
    } else if tf.anchor_gl_renderer.is_some() {
        paint_video_in_rect(&painter, left_vid, tf.anchor_gl_renderer, demo_frame);
    } else if tf.anchor_texture.is_some() {
        paint_anchor_in_rect(
            &painter,
            left_vid,
            tf.anchor_texture,
            "Decoding outgoing frame...",
        );
    } else if demo_frame.is_some() {
        paint_video_in_rect(&painter, left_vid, None, demo_frame);
    } else {
        paint_anchor_in_rect(&painter, left_vid, None, "Decoding outgoing frame...");
    }
    let out_frame = seconds_to_frame(tf.outgoing_sec, tf.fps);
    let delta_str = if tf.delta_frames >= 0 {
        format!("DELTA +{}f", tf.delta_frames)
    } else {
        format!("DELTA {}f", tf.delta_frames)
    };
    painter.text(
        Pos2::new(left_pane.left() + 10.0, left_vid.bottom() + 16.0),
        egui::Align2::LEFT_CENTER,
        format!(
            "{}   ·   Frame {}",
            format_timecode(tf.outgoing_sec, true),
            out_frame
        ),
        egui::FontId::monospace(12.5),
        theme::TEXT_PRIMARY,
    );
    painter.text(
        Pos2::new(left_pane.right() - 10.0, left_vid.bottom() + 16.0),
        egui::Align2::RIGHT_CENTER,
        delta_str,
        egui::FontId::monospace(11.5),
        theme::STATUS_TEAL_TEXT,
    );
    let left_status = if tf.outgoing_type == FrameType::I {
        "Lossless Copy safe — exact keyframe boundary"
    } else if tf.is_lossless_copy {
        "Non-keyframe — Lossless Copy snaps start to preceding keyframe"
    } else {
        "Smart Cut / Re-encode — frame-exact boundary"
    };
    painter.text(
        Pos2::new(left_pane.left() + 10.0, left_vid.bottom() + 38.0),
        egui::Align2::LEFT_CENTER,
        left_status,
        egui::FontId::proportional(11.5),
        if tf.outgoing_type == FrameType::I {
            theme::STATUS_TEAL_TEXT
        } else {
            theme::TEXT_SECONDARY
        },
    );

    // Center red CUT divider seam
    let seam_x = (left_pane.right() + right_pane.left()) * 0.5;
    painter.line_segment(
        [
            Pos2::new(seam_x, panes_top),
            Pos2::new(seam_x, panes_bottom),
        ],
        Stroke::new(2.0_f32, theme::PLAYHEAD),
    );
    let cut_badge = Rect::from_center_size(
        Pos2::new(seam_x, (panes_top + panes_bottom) * 0.5),
        Vec2::new(34.0, 20.0),
    );
    painter.rect_filled(
        cut_badge,
        CornerRadius::same(theme::RADIUS_SM),
        theme::CUT_DANGER_FILL,
    );
    painter.text(
        cut_badge.center(),
        egui::Align2::CENTER_CENTER,
        "CUT",
        egui::FontId::monospace(10.5),
        theme::TEXT_PRIMARY,
    );

    // Paint Right Pane (FIRST EXCLUDED / NEXT FRAME +1f)
    let right_active = tf.active_side == TrimFocusSide::Incoming;
    let right_border = if right_active {
        Stroke::new(2.0_f32, theme::ACCENT)
    } else {
        Stroke::new(1.0_f32, theme::CUT_DANGER)
    };
    painter.rect_filled(
        right_pane,
        CornerRadius::same(theme::RADIUS_MD),
        theme::BG_TIMELINE_RULER,
    );
    painter.rect_stroke(
        right_pane,
        CornerRadius::same(theme::RADIUS_MD),
        right_border,
        egui::StrokeKind::Inside,
    );
    let right_vid = Rect::from_min_max(
        Pos2::new(right_pane.left() + 8.0, right_pane.top() + header_h),
        Pos2::new(
            right_pane.right() - 8.0,
            (right_pane.bottom() - footer_h).max(right_pane.top() + header_h + 40.0),
        ),
    );
    painter.text(
        Pos2::new(right_pane.left() + 10.0, right_pane.top() + 15.0),
        egui::Align2::LEFT_CENTER,
        if right_active {
            "FIRST KEPT FRAME · LIVE"
        } else {
            "FIRST CUT FRAME (+1f)"
        },
        egui::FontId::proportional(12.0),
        if right_active {
            theme::TEXT_PRIMARY
        } else {
            theme::DANGER_TEXT_SOFT
        },
    );
    paint_frame_badge(
        &painter,
        right_pane.right() - 10.0,
        right_pane.top() + 15.0,
        tf.incoming_type,
    );
    if right_active {
        if let Some(cached) = tf.live_texture {
            paint_anchor_in_rect(&painter, right_vid, Some(cached), "");
        } else {
            paint_video_in_rect(&painter, right_vid, gl_renderer, demo_frame);
        }
    } else if demo_frame.is_some() && tf.anchor_texture.is_some() {
        paint_anchor_in_rect(
            &painter,
            right_vid,
            tf.anchor_texture,
            "Decoding next frame (+1f)...",
        );
    } else if tf.anchor_gl_renderer.is_some() {
        paint_video_in_rect(&painter, right_vid, tf.anchor_gl_renderer, demo_frame);
    } else if tf.anchor_texture.is_some() {
        paint_anchor_in_rect(
            &painter,
            right_vid,
            tf.anchor_texture,
            "Decoding next frame (+1f)...",
        );
    } else if demo_frame.is_some() {
        paint_video_in_rect(&painter, right_vid, None, demo_frame);
    } else {
        paint_anchor_in_rect(&painter, right_vid, None, "Decoding next frame (+1f)...");
    }
    let in_frame = seconds_to_frame(tf.incoming_sec, tf.fps);
    let dt_ms = ((tf.incoming_sec - tf.outgoing_sec).max(0.0) * 1000.0).round();
    painter.text(
        Pos2::new(right_pane.left() + 10.0, right_vid.bottom() + 16.0),
        egui::Align2::LEFT_CENTER,
        format!(
            "{}   ·   Frame {}",
            format_timecode(tf.incoming_sec, true),
            in_frame
        ),
        egui::FontId::monospace(12.5),
        theme::TEXT_PRIMARY,
    );
    painter.text(
        Pos2::new(right_pane.right() - 10.0, right_vid.bottom() + 16.0),
        egui::Align2::RIGHT_CENTER,
        format!("+{dt_ms:.0} ms"),
        egui::FontId::monospace(11.5),
        theme::TEXT_SECONDARY,
    );
    let right_base = if right_active {
        "First included frame of segment"
    } else {
        "First excluded frame after cut"
    };
    let right_status = if let Some(next_kf) = tf.next_keyframe_sec {
        let delta_kf = (next_kf - tf.outgoing_sec).max(0.0);
        format!("{right_base} · Next keyframe in +{delta_kf:.2}s")
    } else {
        right_base.to_string()
    };
    painter.text(
        Pos2::new(right_pane.left() + 10.0, right_vid.bottom() + 38.0),
        egui::Align2::LEFT_CENTER,
        right_status,
        egui::FontId::proportional(11.5),
        theme::TEXT_SECONDARY,
    );

    // Click either inactive pane to flip active trim side
    let left_resp = ui.interact(left_pane, ui.id().with("tf_left_pane"), Sense::click());
    if !left_active && left_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !left_active && left_resp.clicked() {
        action = ViewportAction::FlipTrimSide;
    }
    let right_resp = ui.interact(right_pane, ui.id().with("tf_right_pane"), Sense::click());
    if !right_active && right_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !right_active && right_resp.clicked() {
        action = ViewportAction::FlipTrimSide;
    }

    // Interactive Cut Control Strip controls
    let inner_strip = strip_rect.shrink2(Vec2::new(10.0, 8.0));
    let compact_strip = inner_strip.width() < 680.0;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner_strip)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(inner_strip));
            ui.spacing_mut().item_spacing.x = if compact_strip { 4.0 } else { 6.0 };
            let btn_h = theme::BTN_H_LG;

            if theme::tooltip(
                theme::tonal_button(ui, "-5f", btn_h),
                "Nudge trim back 5 frames",
                Some("Shift+,"),
            )
            .clicked()
            {
                action = ViewportAction::TrimNudge(-5);
            }
            if theme::tooltip(
                theme::tonal_button(ui, "-1f", btn_h),
                "Nudge trim back 1 frame",
                Some(","),
            )
            .clicked()
            {
                action = ViewportAction::TrimNudge(-1);
            }

            let play_lbl = if tf.play_around_active {
                "Stop loop"
            } else if compact_strip {
                "Play around"
            } else {
                "Play around (2s · Loop)"
            };
            if theme::tooltip(
                theme::icon_label_button_h(
                    ui,
                    if tf.play_around_active {
                        Icon::Pause
                    } else {
                        Icon::Play
                    },
                    play_lbl,
                    btn_h,
                    tf.play_around_active,
                    tf.play_around_active,
                    true,
                ),
                "Loop 2s before and 2s after the cut with 0.4s intermission",
                Some("Shift+K / Space"),
            )
            .clicked()
            {
                action = ViewportAction::PlayAroundCut;
            }

            if theme::tooltip(
                theme::tonal_button(ui, "+1f", btn_h),
                "Nudge trim forward 1 frame",
                Some("."),
            )
            .clicked()
            {
                action = ViewportAction::TrimNudge(1);
            }
            if theme::tooltip(
                theme::tonal_button(ui, "+5f", btn_h),
                "Nudge trim forward 5 frames",
                Some("Shift+."),
            )
            .clicked()
            {
                action = ViewportAction::TrimNudge(5);
            }

            theme::divider_v(ui, btn_h);

            let kf_lbl = if compact_strip {
                "Prev KF"
            } else {
                "Prev keyframe"
            };
            if theme::tooltip(
                theme::tonal_button(ui, kf_lbl, btn_h),
                "Jump to preceding keyframe",
                Some("Alt+Left"),
            )
            .clicked()
            {
                action = ViewportAction::SnapToKeyframe;
            }

            let flip_lbl = if compact_strip {
                "Flip"
            } else {
                "Switch In/Out"
            };
            if theme::tooltip(
                theme::tonal_button(ui, flip_lbl, btn_h),
                "Switch live playback between Outgoing and Incoming frame",
                Some("U"),
            )
            .clicked()
            {
                action = ViewportAction::FlipTrimSide;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::tooltip(
                    theme::tonal_button(ui, "Done", btn_h),
                    "Exit 2-Up Trim Focus",
                    Some("T / Esc"),
                )
                .clicked()
                {
                    action = ViewportAction::ExitTrimFocus;
                }
            });
        },
    );

    action
}

fn recent_file_display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.display().to_string())
}

fn recent_file_parent_hint(path: &Path) -> String {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn paint_recent_files_panel(
    ui: &mut egui::Ui,
    panel_rect: Rect,
    visible_recent: &[PathBuf],
) -> Option<PathBuf> {
    let painter = ui.painter_at(panel_rect);
    painter.rect_filled(
        panel_rect,
        CornerRadius::same(theme::RADIUS_LG),
        theme::BG_PANEL,
    );
    painter.rect_stroke(
        panel_rect,
        CornerRadius::same(theme::RADIUS_LG),
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let mut opened = None;
    let inner_rect = panel_rect.shrink2(Vec2::new(16.0, 12.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner_rect), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(
            egui::RichText::new("Recent files")
                .size(12.0)
                .color(theme::TEXT_SECONDARY),
        );
        let row_w = ui.available_width().max(120.0);
        for path in visible_recent {
            let (row_rect, resp) =
                ui.allocate_exact_size(Vec2::new(row_w, 28.0), egui::Sense::click());
            let fill = if resp.hovered() {
                theme::BG_CONTROL_HOVER
            } else {
                theme::BG_CONTROL
            };
            ui.painter()
                .rect_filled(row_rect, CornerRadius::same(theme::RADIUS_SM), fill);
            let stroke = if resp.has_focus() {
                Stroke::new(2.0_f32, theme::FOCUS_RING)
            } else {
                Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
            };
            ui.painter().rect_stroke(
                row_rect,
                CornerRadius::same(theme::RADIUS_SM),
                stroke,
                egui::StrokeKind::Inside,
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }

            let file_name = recent_file_display_name(path);
            let display_name = theme::truncate_middle(&file_name, 48);
            ui.painter().text(
                Pos2::new(row_rect.left() + 10.0, row_rect.center().y),
                egui::Align2::LEFT_CENTER,
                display_name,
                egui::FontId::proportional(12.5),
                theme::TEXT_PRIMARY,
            );

            let accessible_name = file_name.clone();
            let row_enabled = ui.is_enabled();
            resp.widget_info(move || {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    row_enabled,
                    accessible_name.clone(),
                )
            });

            let parent_hint = recent_file_parent_hint(path);
            if theme::tooltip(resp, &parent_hint, None).clicked() {
                opened = Some(path.clone());
            }
        }
    });
    opened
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
    trim_focus: Option<&TrimFocusView<'_>>,
    recent_files: &[PathBuf],
) -> ViewportAction {
    let available = ui.available_rect_before_wrap();
    let painter = ui.painter_at(available);
    painter.rect_filled(available, 0.0, theme::BG_CANVAS);

    if !has_video {
        let mut action = ViewportAction::None;
        let card_w = 444.0_f32;
        let drop_h = 252.0_f32;
        let row_h = 28.0_f32;
        let row_gap = 4.0_f32;
        let list_chrome_h = 46.0_f32;
        let gap_cards = 12.0_f32;
        let max_rows = if !recent_files.is_empty()
            && available.height() > drop_h + gap_cards + list_chrome_h + row_h + 16.0
        {
            (((available.height() - drop_h - gap_cards - list_chrome_h - 16.0 + row_gap)
                / (row_h + row_gap))
                .floor() as usize)
                .min(6)
        } else {
            0
        };
        let visible_recent = &recent_files[..recent_files.len().min(max_rows)];

        let (card_rect, recent_rect) = if visible_recent.is_empty() {
            (
                Rect::from_center_size(available.center(), Vec2::new(card_w, drop_h)),
                None,
            )
        } else {
            let recent_h = list_chrome_h
                + (visible_recent.len() as f32) * row_h
                + (visible_recent.len().saturating_sub(1) as f32) * row_gap;
            let stack_h = drop_h + gap_cards + recent_h;
            let stack_top = (available.center().y - stack_h * 0.5).max(available.top() + 12.0);
            let card_rect = Rect::from_min_size(
                Pos2::new(available.center().x - card_w * 0.5, stack_top),
                Vec2::new(card_w, drop_h),
            );
            let recent_rect = Rect::from_min_size(
                Pos2::new(
                    available.center().x - card_w * 0.5,
                    card_rect.bottom() + gap_cards,
                ),
                Vec2::new(card_w, recent_h),
            );
            (card_rect, Some(recent_rect))
        };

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
                            "Instant lossless trimming  ·  Lossless Copy, Smart Cut & FFV1",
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

        if let Some(panel_rect) = recent_rect
            && let Some(path) = paint_recent_files_panel(ui, panel_rect, visible_recent)
        {
            action = ViewportAction::OpenRecent(path);
        }

        if is_dragging_file {
            paint_drag_overlay(ui, available);
        }
        return action;
    }

    // Layout A: Contextual 2-Up Trim & Split Viewer when Trim Focus is active
    if let Some(tf) = trim_focus {
        let action = show_trim_focus_2up(ui, available, gl_renderer, demo_frame, tf);
        if is_dragging_file {
            paint_drag_overlay(ui, available);
        }
        return action;
    }

    paint_video_in_rect(&painter, available, gl_renderer, demo_frame);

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
    if is_dragging_file {
        paint_drag_overlay(ui, available);
    }

    ViewportAction::None
}

fn paint_drag_overlay(ui: &egui::Ui, available: Rect) {
    let fg_painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("vmax_viewport_drag_overlay"),
    ));
    fg_painter.rect_filled(
        available,
        0.0,
        Color32::from_rgba_unmultiplied(10, 14, 24, 175),
    );
    fg_painter.rect_stroke(
        available.shrink(12.0),
        CornerRadius::same(theme::RADIUS_LG),
        Stroke::new(2.0_f32, theme::FOCUS_RING),
        egui::StrokeKind::Inside,
    );
    let badge_rect = Rect::from_center_size(available.center(), Vec2::new(290.0, 44.0));
    fg_painter.rect_filled(
        badge_rect,
        CornerRadius::same(theme::RADIUS_MD),
        theme::BG_ELEVATED,
    );
    fg_painter.rect_stroke(
        badge_rect,
        CornerRadius::same(theme::RADIUS_MD),
        Stroke::new(1.0_f32, theme::FOCUS_RING),
        egui::StrokeKind::Inside,
    );
    fg_painter.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        "Drop video or project file to open",
        egui::FontId::proportional(13.5),
        theme::TEXT_PRIMARY,
    );
}
