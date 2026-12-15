#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod cards;
mod engine;
mod s7;

use app::AisleriotApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("AiSlopRiot")
        .with_inner_size([1024.0, 720.0])
        .with_min_inner_size([640.0, 480.0]);

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!(
        "../data/icons/hicolor_apps_256x256_gnome-aisleriot.png"
    )) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "AiSlopRiot",
        options,
        Box::new(|cc| Ok(Box::new(AisleriotApp::new(cc)))),
    )
}
