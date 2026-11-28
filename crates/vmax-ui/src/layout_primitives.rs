//! Pre-allocated rect partitioning, fixed-width badges, dividers, and section frames.

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::tokens::*;

/// Middle-truncate long filenames so both title prefix and segment/extension suffix stay readable.
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 7 {
        return text.to_string();
    }
    let keep = max_chars - 3;
    let head = (keep * 3) / 5;
    let tail = keep - head;
    let prefix: String = chars[..head].iter().collect();
    let suffix: String = chars[chars.len() - tail..].iter().collect();
    format!("{prefix}...{suffix}")
}

/// Draw a fixed-width pill box with centered tabular monospace text (zero layout shift).
pub fn fixed_mono_badge(
    ui: &mut Ui,
    text: &str,
    width: f32,
    height: f32,
    fill: Color32,
    text_color: Color32,
    bold: bool,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    let font = if bold {
        FontId::monospace(12.5)
    } else {
        FontId::monospace(11.5)
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, text_color);
    rect
}

/// Draw a pro NLE Frame badge (`Frame N`) with fixed width.
pub fn fixed_frame_badge(ui: &mut Ui, frame_num: u64, width: f32, height: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), BG_ELEVATED);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("Frame {frame_num}"),
        FontId::monospace(11.5),
        TEXT_SECONDARY,
    );
    rect
}

/// Paint a mathematically locked elevated panel directly on `rect` and spawn a clipped child `Ui`
/// inside `rect.shrink(pad)` so inner widgets can never widen or heighten the parent container.
pub fn locked_panel(ui: &mut Ui, rect: Rect, pad: f32, add_contents: impl FnOnce(&mut Ui)) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), BG_ELEVATED);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(pad);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    child.set_clip_rect(inner);
    add_contents(&mut child);
}

/// Split `rect` horizontally into `N` exact sub-rects with `gap` between columns.
/// Pass a negative width (e.g. `-1.0`) for flex columns that share remaining width.
pub fn split_h<const N: usize>(rect: Rect, widths: [f32; N], gap: f32) -> [Rect; N] {
    let total_gap = gap * (N.saturating_sub(1) as f32);
    let fixed_sum: f32 = widths.iter().copied().filter(|&w| w >= 0.0).sum();
    let flex_count = widths.iter().filter(|&&w| w < 0.0).count();
    let flex_w = if flex_count > 0 {
        ((rect.width() - total_gap - fixed_sum) / (flex_count as f32)).max(0.0)
    } else {
        0.0
    };
    let mut x = rect.left();
    core::array::from_fn(|i| {
        let w = if widths[i] < 0.0 {
            flex_w
        } else {
            widths[i].max(0.0)
        };
        let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
        x += w + gap;
        r
    })
}

/// Split `rect` vertically into `N` exact sub-rects with `gap` between rows.
/// Pass a negative height (e.g. `-1.0`) for flex rows that share remaining height.
pub fn split_v<const N: usize>(rect: Rect, heights: [f32; N], gap: f32) -> [Rect; N] {
    let total_gap = gap * (N.saturating_sub(1) as f32);
    let fixed_sum: f32 = heights.iter().copied().filter(|&h| h >= 0.0).sum();
    let flex_count = heights.iter().filter(|&&h| h < 0.0).count();
    let flex_h = if flex_count > 0 {
        ((rect.height() - total_gap - fixed_sum) / (flex_count as f32)).max(0.0)
    } else {
        0.0
    };
    let mut y = rect.top();
    core::array::from_fn(|i| {
        let h = if heights[i] < 0.0 {
            flex_h
        } else {
            heights[i].max(0.0)
        };
        let r = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), h));
        y += h + gap;
        r
    })
}

/// Crisp `1 px` VMAX horizontal hairline divider (`BORDER_SUBTLE`).
pub fn divider_h(ui: &mut Ui) {
    let w = ui.available_width().max(16.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 7.0), Sense::hover());
    let y = rect.center().y.round();
    ui.painter().line_segment(
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
}

/// Centered `1 px` VMAX vertical toolbar tick divider (`BORDER_SUBTLE`).
pub fn divider_v(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(7.0, height), Sense::hover());
    let x = rect.center().x.round();
    let tick_h = (height - 8.0).clamp(10.0, 18.0);
    let half = tick_h * 0.5;
    ui.painter().line_segment(
        [
            Pos2::new(x, rect.center().y - half),
            Pos2::new(x, rect.center().y + half),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
}

/// Semantic tone for [`status_badge`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Info,
    Success,
    Danger,
}

/// Compact pill status badge with WCAG-compliant contrast (`Neutral`, `Info`, `Success`, `Danger`).
pub fn status_badge(ui: &mut Ui, label: &str, tone: BadgeTone) -> Response {
    let (bg, border, fg) = match tone {
        BadgeTone::Neutral => (BG_RECESSED, BORDER_SUBTLE, TEXT_SECONDARY),
        BadgeTone::Info => (INFO_BANNER_BG, INFO_BANNER_BORDER, INFO_BANNER_TEXT),
        BadgeTone::Success => (STATUS_TEAL_BG, STATUS_TEAL_BORDER, STATUS_TEAL_TEXT),
        BadgeTone::Danger => (BG_ERROR_BANNER, CUT_DANGER, TEXT_PRIMARY),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(11.5), fg);
    let w = (galley.size().x + 16.0).max(48.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_SM), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let pos = Pos2::new(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(pos, galley, Color32::TRANSPARENT);
    resp
}

/// Caller-populated elevated section frame with an optional heading (inspired by `craft-ui::layout::Section`).
pub fn section_frame(ui: &mut Ui, title: Option<&str>, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(BG_ELEVATED)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(heading) = title
                && !heading.is_empty()
            {
                ui.label(
                    egui::RichText::new(heading)
                        .size(13.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
            }
            add_contents(ui);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_middle_preserves_prefix_and_suffix() {
        let short = "clip.mkv";
        assert_eq!(truncate_middle(short, 32), "clip.mkv");

        let long = "Saaho.(Tamil).2019.2160p.AMZN.WEB-DL.DD+5.1.H.265-JeRil-01.43.24.625-01.48.36.667-seg4.mkv";
        let out = truncate_middle(long, 36);
        assert_eq!(out.chars().count(), 36);
        assert!(out.starts_with("Saaho."));
        assert!(out.contains("..."));
        assert!(out.ends_with("-seg4.mkv"));
    }
}
