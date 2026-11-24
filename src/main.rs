//! VMAX Cut v3 entry point — pinned to `eframe::Renderer::Glow` for zero-copy `libmpv2` FBO compositing.

use std::path::PathBuf;

use vmax_cut::config;
use vmax_cut::ui::app::VmaxCutApp;

const ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/brand/vmax-cut-icon-512.png");

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG_BYTES).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let title = format!("{} {}", config::APP_NAME, config::APP_VERSION);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(&title)
        .with_inner_size([1360.0, 820.0])
        .with_min_inner_size([960.0, 600.0])
        .with_maximized(true)
        .with_drag_and_drop(true);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| Ok(Box::new(VmaxCutApp::new(cc, initial_path)))),
    )
}
