//! VMAX Cut v3 entry point — pinned to `eframe::Renderer::Glow` for zero-copy `libmpv2` FBO compositing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use vmax_cut::config;
use vmax_cut::ui::app::VmaxCutApp;

const ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/brand/vmax-cut-icon-48.png");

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
    let mut initial_path: Option<PathBuf> = None;
    for arg in std::env::args_os().skip(1) {
        if arg == "--portable" {
            config::enable_portable_cli_flag();
        } else if initial_path.is_none() {
            initial_path = Some(PathBuf::from(arg));
        }
    }

    // Resolve storage mode once and sweep any orphaned export temp files or update installers from prior runs.
    let _ = config::storage_mode();
    let _ = config::sweep_stale_export_temps();
    let _ = config::sweep_stale_updates();

    let title = format!("{} {}", config::APP_NAME, config::APP_VERSION);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(&title)
        .with_inner_size([1360.0, 820.0])
        .with_min_inner_size([960.0, 600.0])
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
