//! `lombokdownload-gui` — desktop front end for the `lombokdownload-core`
//! engine.
//!
//! A single window gives the familiar download-manager workflow (IDM/FDM
//! style): paste a URL, watch per-file multi-segment progress, pause, resume,
//! retry failed items, and open the output folder. All heavy lifting happens
//! inside [`lombokdownload_core::engine::DownloadEngine`]; this crate only
//! renders state and forwards user intent.
//!
//! Layout of the crate:
//!
//! * [`app`] — the eframe application (queue table, settings, status bar).
//! * [`settings`] — persisted user settings (JSON in the OS config dir).
//! * [`translate`] — 12-language UI strings embedded as Fluent resources.
//! * [`format`] — byte/speed formatting and rate-limit parsing helpers.

mod app;
mod format;
mod settings;
mod translate;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("LombokDownload {}", lombokdownload_core::VERSION))
            .with_inner_size([1020.0, 660.0])
            .with_min_inner_size([820.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "LombokDownload",
        options,
        Box::new(|cc| Ok(Box::new(app::LombokApp::new(cc)))),
    )
}
