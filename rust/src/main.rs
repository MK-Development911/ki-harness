//! KI-Harness – lokaler Analysten-Client. Startet das Fenster; der Harness läuft im selben Prozess.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gui;

use std::sync::Arc;

use harness::dienst::{finde_root, Harness, Konfig};

fn main() -> eframe::Result<()> {
    let cfg = Konfig::laden(finde_root());
    let h = match Harness::neu(cfg) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("KI-Harness")
                .set_description(format!("Der Harness konnte nicht starten:\n{e}"))
                .show();
            std::process::exit(1);
        }
    };
    let opt = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("KI-Harness")
            .with_inner_size([1440.0, 920.0])
            .with_min_inner_size([1060.0, 680.0])
            .with_icon(gui::stil::icon()),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native("KI-Harness", opt, Box::new(move |cc| Ok(Box::new(gui::App::neu(cc, h)))))
}
