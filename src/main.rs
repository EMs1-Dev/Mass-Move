//! Mass Move: moves files, chosen by type or by a word in the name, out of a folder and its
//! subfolders into another folder.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod formats;
mod icons;
mod lang;
mod motion;
mod mover;
mod store;
mod theme;
mod update;
mod widgets;

use eframe::egui;

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

fn main() -> eframe::Result {
    let icon = app_icon();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Mass Move")
        .with_app_id("mass-move")
        .with_inner_size([1020.0, 700.0])
        .with_min_inner_size([780.0, 520.0])
        .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    let native = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    eframe::run_native("Mass Move", native, Box::new(|cc| Ok(Box::new(app::App::start(&cc.egui_ctx)))))
}

fn app_icon() -> image::RgbaImage {
    image::load_from_memory(ICON_PNG).expect("the icon is a PNG").into_rgba8()
}
