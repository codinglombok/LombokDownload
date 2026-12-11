//! The eframe application: toolbar, settings panel, download queue and
//! status bar — the IDM/FDM-style window over `lombokdownload-core`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use lombokdownload_core::config::DownloadConfig;
use lombokdownload_core::engine::{DownloadEngine, DownloadRequest, TaskInfo, TaskStatus};
use lombokdownload_core::i18n::AVAILABLE_LANGUAGES;

use crate::format::{format_bytes, format_speed, parse_rate_limit};
use crate::settings::Settings;
use crate::translate::GuiI18n;

/// Number of recent notices kept at the bottom of the window.
const MAX_NOTICES: usize = 6;
/// How often progress snapshots are polled (drives the repaint cadence too).
const POLL_INTERVAL: Duration = Duration::from_millis(150);
/// Minimum interval between speed samples before a new rate is computed.
const SAMPLE_INTERVAL: f64 = 0.1;

/// One live speed measurement per task id (bytes/second).
type Speeds = HashMap<u64, f64>;

/// The root application state.
pub struct LombokApp {
    settings: Settings,
    i18n: GuiI18n,
    engine: Option<DownloadEngine>,
    engine_error: Option<String>,
    runtime: tokio::runtime::Runtime,
    url_input: String,
    output_dir_input: String,
    rate_limit_input: String,
    notices: Vec<String>,
    hidden: HashSet<u64>,
    samples: HashMap<u64, (Instant, u64)>,
    speeds: Speeds,
    notice_rx: Receiver<String>,
    notice_tx: Sender<String>,
}

impl LombokApp {
    /// Builds the app: loads settings, creates the engine and a private tokio
    /// runtime for the async engine calls.
    pub fn new(_cc: &eframe::CreationContext) -> Self {
        let settings = Settings::load();
        let i18n = GuiI18n::new(&settings.language);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime must build");
        let engine = build_engine(&settings).map_err(|e| e.to_string());
        let engine_error = engine.as_ref().err().cloned();
        let engine = engine.ok();
        let output_dir_input = settings.output_dir.to_string_lossy().to_string();
        let rate_limit_input = settings
            .rate_limit_bps
            .map(|bps| bps.to_string())
            .unwrap_or_default();
        let (notice_tx, notice_rx) = mpsc::channel();
        Self {
            settings,
            i18n,
            engine,
            engine_error,
            runtime,
            url_input: String::new(),
            output_dir_input,
            rate_limit_input,
            notices: Vec::new(),
            hidden: HashSet::new(),
            samples: HashMap::new(),
            speeds: HashMap::new(),
            notice_rx,
            notice_tx,
        }
    }

    /// Latest engine snapshot (empty when the engine failed to start).
    fn snapshot(&self) -> Vec<TaskInfo> {
        self.engine
            .as_ref()
            .map(|engine| engine.task_snapshot())
            .unwrap_or_default()
    }

    /// Appends a user-visible notice, keeping only the most recent ones.
    fn push_notice(&mut self, text: String) {
        self.notices.push(text);
        if self.notices.len() > MAX_NOTICES {
            self.notices.drain(0..self.notices.len() - MAX_NOTICES);
        }
    }

    /// Spawns one download job on the private runtime.
    fn spawn_download(&mut self, url: String) {
        let Some(engine) = self.engine.clone() else {
            self.push_notice(
                self.engine_error.clone().unwrap_or_else(|| {
                    "engine unavailable; use “Apply & restart engine”".to_string()
                }),
            );
            return;
        };
        let mut req = DownloadRequest::new(url.clone(), self.settings.output_dir.clone());
        req.connections = Some(self.settings.connections);
        let tx = self.notice_tx.clone();
        self.runtime.spawn(async move {
            match engine.download(req).await {
                Ok(out) => {
                    let _ = tx.send(format!(
                        "✔ {url} → {} ({}, {:.1}s, {} segments)",
                        out.output_path,
                        format_bytes(out.bytes),
                        out.duration_secs,
                        out.segments_used
                    ));
                }
                Err(err) => {
                    let _ = tx.send(format!("✘ {url}: {err}"));
                }
            }
        });
    }

    /// Validates the URL field and starts a download from it.
    fn add_from_input(&mut self) {
        let url = self.url_input.trim().to_string();
        if url.is_empty() || !valid_http_url(&url) {
            self.push_notice(format!("⚠ {}", self.i18n.t_plain("invalid-url")));
            return;
        }
        self.spawn_download(url);
        self.url_input.clear();
    }

    /// Rebuilds the engine from the current settings (rate limit, SSRF flag).
    fn rebuild_engine(&mut self) {
        match build_engine(&self.settings) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.engine_error = None;
            }
            Err(err) => {
                self.engine_error = Some(err.clone());
                self.push_notice(format!("✘ {err}"));
            }
        }
    }

    /// Persists settings quietly (failures surface as notices, never panics).
    fn save_settings(&mut self) {
        if let Err(err) = self.settings.save() {
            self.push_notice(format!("⚠ settings not saved: {err}"));
        }
    }

    /// Recomputes per-task speeds from byte deltas between frames.
    fn refresh_samples(&mut self) {
        let now = Instant::now();
        for task in self.snapshot() {
            if task.status != TaskStatus::Running {
                self.samples.remove(&task.id);
                self.speeds.remove(&task.id);
                continue;
            }
            let entry = self
                .samples
                .entry(task.id)
                .or_insert_with(|| (now, task.bytes_done));
            let dt = now.duration_since(entry.0).as_secs_f64();
            if dt < SAMPLE_INTERVAL {
                continue;
            }
            if task.bytes_done >= entry.1 {
                self.speeds
                    .insert(task.id, (task.bytes_done - entry.1) as f64 / dt);
            }
            *entry = (now, task.bytes_done);
        }
    }

    /// Hides completed/failed rows and their bookkeeping.
    fn clear_finished(&mut self) {
        for task in self.snapshot() {
            if matches!(task.status, TaskStatus::Completed | TaskStatus::Failed) {
                self.hidden.insert(task.id);
                self.samples.remove(&task.id);
                self.speeds.remove(&task.id);
            }
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let controls = 340.0;
                let width = (ui.available_width() - controls).max(200.0);
                let field = ui.add_sized(
                    [width, 28.0],
                    egui::TextEdit::singleline(&mut self.url_input)
                        .hint_text(self.i18n.t_plain("url-hint")),
                );
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(self.i18n.t_plain("add-download")).clicked() || enter {
                    self.add_from_input();
                    field.request_focus();
                }
                if ui.button(self.i18n.t_plain("clear-finished")).clicked() {
                    self.clear_finished();
                }
                if ui.button(self.i18n.t_plain("open-folder")).clicked() {
                    let _ = open::that(&self.settings.output_dir);
                }
            });
            ui.add_space(6.0);
        });
    }

    fn settings_panel(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(
            egui::RichText::new(format!("⚙ {}", self.i18n.t_plain("settings"))).strong(),
            |ui| {
                egui::Grid::new("settings_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(self.i18n.t_plain("output-dir"));
                        ui.horizontal(|ui| {
                            let changed = ui
                                .add_sized(
                                    [ui.available_width() - 250.0, 22.0],
                                    egui::TextEdit::singleline(&mut self.output_dir_input),
                                )
                                .changed();
                            if changed {
                                self.settings.output_dir =
                                    PathBuf::from(self.output_dir_input.trim());
                            }
                            for (label, dir) in [
                                ("Downloads", dirs::download_dir()),
                                ("Desktop", dirs::desktop_dir()),
                                ("Home", dirs::home_dir()),
                            ] {
                                if let Some(dir) = dir {
                                    if ui.small_button(label).clicked() {
                                        self.output_dir_input = dir.to_string_lossy().to_string();
                                        self.settings.output_dir = dir;
                                    }
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(self.i18n.t_plain("connections"));
                        let seg = ui.add(
                            egui::DragValue::new(&mut self.settings.connections).range(1..=32),
                        );
                        if seg.drag_stopped() || seg.lost_focus() {
                            self.save_settings();
                        }
                        ui.end_row();

                        ui.label(self.i18n.t_plain("concurrent-files"));
                        let conc = ui.add(
                            egui::DragValue::new(&mut self.settings.max_concurrent_files)
                                .range(1..=16),
                        );
                        if conc.changed() {
                            if let Some(engine) = self.engine.as_ref() {
                                let _ = engine
                                    .set_max_concurrent_files(self.settings.max_concurrent_files);
                            }
                        }
                        if conc.drag_stopped() || conc.lost_focus() {
                            self.save_settings();
                        }
                        ui.end_row();

                        ui.label(self.i18n.t_plain("rate-limit"));
                        ui.add_sized(
                            [180.0, 22.0],
                            egui::TextEdit::singleline(&mut self.rate_limit_input),
                        );
                        ui.end_row();

                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.checkbox(
                                &mut self.settings.allow_private_network,
                                self.i18n.t_plain("allow-private-network"),
                            );
                            if ui
                                .button(self.i18n.t_plain("apply-restart-engine"))
                                .clicked()
                            {
                                self.apply_engine_settings();
                            }
                        });
                        ui.end_row();

                        ui.label(self.i18n.t_plain("language"));
                        egui::ComboBox::from_id_salt("language_combo")
                            .selected_text(self.settings.language.clone())
                            .show_ui(ui, |ui| {
                                for lang in AVAILABLE_LANGUAGES {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.language,
                                            lang.to_string(),
                                            lang,
                                        )
                                        .changed()
                                    {
                                        self.i18n = GuiI18n::new(&self.settings.language);
                                        self.save_settings();
                                    }
                                }
                            });
                        ui.end_row();
                    });
            },
        );
    }

    /// Parses the rate-limit field, saves settings and restarts the engine.
    fn apply_engine_settings(&mut self) {
        let trimmed = self.rate_limit_input.trim().to_string();
        self.settings.rate_limit_bps = if trimmed.is_empty() {
            None
        } else {
            match parse_rate_limit(&trimmed) {
                Ok(bps) => Some(bps),
                Err(err) => {
                    self.push_notice(format!("⚠ {err}"));
                    return;
                }
            }
        };
        self.settings.output_dir = PathBuf::from(self.output_dir_input.trim());
        self.save_settings();
        self.rebuild_engine();
    }

    fn queue_panel(&mut self, ui: &mut egui::Ui) {
        let snapshot = self.snapshot();
        let engine = self.engine.clone();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let visible: Vec<&TaskInfo> = snapshot
                    .iter()
                    .filter(|task| !self.hidden.contains(&task.id))
                    .collect();
                if visible.is_empty() {
                    ui.add_space(48.0);
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(self.i18n.t_plain("url-hint"))
                                .weak()
                                .size(14.0),
                        );
                    });
                    return;
                }
                for task in visible {
                    self.task_row(ui, task, engine.as_ref());
                }
            });
    }

    fn task_row(&mut self, ui: &mut egui::Ui, task: &TaskInfo, engine: Option<&DownloadEngine>) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.monospace(format!("#{:<3}", task.id));
            let label = self.i18n.t_plain(status_label_id(task.status));
            status_chip(ui, &label, status_color(task.status));
            ui.add(egui::Label::new(egui::RichText::new(&task.url).weak()).truncate());
        });
        ui.horizontal(|ui| {
            let speed = self.speeds.get(&task.id).copied().unwrap_or(0.0);
            let fraction = task
                .total_bytes
                .map(|total| {
                    #[allow(clippy::cast_precision_loss)]
                    let frac = task.bytes_done as f32 / total.max(1) as f32;
                    frac.clamp(0.0, 1.0)
                })
                .unwrap_or(0.0);
            let mut bar = egui::ProgressBar::new(fraction)
                .desired_width((ui.available_width() - 300.0).max(160.0));
            bar = match task.total_bytes {
                Some(total) => bar.text(format!(
                    "{} / {} • {}",
                    format_bytes(task.bytes_done),
                    format_bytes(total),
                    format_speed(speed)
                )),
                None => bar.text(format!(
                    "{} • {}",
                    format_bytes(task.bytes_done),
                    format_speed(speed)
                )),
            };
            ui.add(bar);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if matches!(task.status, TaskStatus::Queued | TaskStatus::Running)
                    && ui.small_button(self.i18n.t_plain("pause")).clicked()
                {
                    if let Some(engine) = engine {
                        let _ = engine.pause_task(task.id);
                    }
                }
                if task.status == TaskStatus::Paused
                    && ui.small_button(self.i18n.t_plain("resume")).clicked()
                {
                    if let Some(engine) = engine {
                        let _ = engine.resume_task(task.id);
                    }
                }
                if task.status == TaskStatus::Failed
                    && ui.small_button(self.i18n.t_plain("retry")).clicked()
                {
                    let url = task.url.clone();
                    self.spawn_download(url);
                }
            });
        });
        if let Some(err) = &task.error {
            ui.label(
                egui::RichText::new(format!("  ⚠ {err}"))
                    .small()
                    .color(egui::Color32::from_rgb(0xE0, 0x4F, 0x4F)),
            );
        }
        ui.add_space(4.0);
        ui.separator();
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let snapshot = self.snapshot();
                let visible: Vec<&TaskInfo> = snapshot
                    .iter()
                    .filter(|task| !self.hidden.contains(&task.id))
                    .collect();
                let active = visible
                    .iter()
                    .filter(|t| matches!(t.status, TaskStatus::Queued | TaskStatus::Running))
                    .count();
                let done = visible
                    .iter()
                    .filter(|t| t.status == TaskStatus::Completed)
                    .count();
                let failed = visible
                    .iter()
                    .filter(|t| t.status == TaskStatus::Failed)
                    .count();
                let speed: f64 = visible
                    .iter()
                    .filter(|t| t.status == TaskStatus::Running)
                    .filter_map(|t| self.speeds.get(&t.id).copied())
                    .sum();
                ui.label(
                    egui::RichText::new(self.i18n.t(
                        "status-bar",
                        &[
                            ("active", &active.to_string()),
                            ("done", &done.to_string()),
                            ("failed", &failed.to_string()),
                            ("speed", &format_speed(speed)),
                        ],
                    ))
                    .weak(),
                );
            });
            ui.horizontal(|ui| {
                if let Some(err) = &self.engine_error {
                    ui.label(
                        egui::RichText::new(err)
                            .small()
                            .color(egui::Color32::from_rgb(0xE0, 0x4F, 0x4F)),
                    );
                }
                for notice in self.notices.iter().rev().take(3) {
                    ui.label(egui::RichText::new(notice).small().weak());
                }
            });
            ui.add_space(2.0);
        });
    }

    /// Drains background completion events into the notice list.
    fn drain_notices(&mut self) {
        while let Ok(msg) = self.notice_rx.try_recv() {
            self.push_notice(msg);
        }
    }
}

impl eframe::App for LombokApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_notices();
        self.refresh_samples();
        self.top_bar(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            self.settings_panel(ui);
            self.queue_panel(ui);
        });
        self.status_bar(ctx);
        ctx.request_repaint_after(POLL_INTERVAL);
    }
}

/// Engine configuration from current settings; errors become strings for the
/// UI notice line.
fn build_engine(settings: &Settings) -> Result<DownloadEngine, String> {
    let cfg = DownloadConfig {
        max_concurrent_files: settings.max_concurrent_files,
        global_rate_limit_bps: settings.rate_limit_bps,
        allow_private_network: settings.allow_private_network,
        ..DownloadConfig::default()
    };
    DownloadEngine::new(cfg).map_err(|e| e.to_string())
}

fn status_label_id(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Queued => "st-queued",
        TaskStatus::Running => "st-running",
        TaskStatus::Paused => "st-paused",
        TaskStatus::Completed => "st-completed",
        TaskStatus::Failed => "st-failed",
    }
}

fn status_color(status: TaskStatus) -> egui::Color32 {
    match status {
        TaskStatus::Queued => egui::Color32::GRAY,
        TaskStatus::Running => egui::Color32::from_rgb(0x2E, 0x8B, 0x57),
        TaskStatus::Paused => egui::Color32::from_rgb(0xD9, 0x8E, 0x04),
        TaskStatus::Completed => egui::Color32::from_rgb(0x22, 0x71, 0xE3),
        TaskStatus::Failed => egui::Color32::from_rgb(0xE0, 0x4F, 0x4F),
    }
}

fn status_chip(ui: &mut egui::Ui, label: &str, color: egui::Color32) {
    ui.label(
        egui::RichText::new(format!(" {label} "))
            .small()
            .strong()
            .color(color)
            .background_color(color.gamma_multiply(0.18)),
    );
}

/// `true` when `s` parses as an absolute http/https URL.
fn valid_http_url(s: &str) -> bool {
    url::Url::parse(s)
        .map(|u| matches!(u.scheme(), "http" | "https"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_matches_engine_scope() {
        assert!(valid_http_url("https://example.com/file.zip"));
        assert!(valid_http_url("http://localhost:8080/x"));
        assert!(!valid_http_url("ftp://example.com/f"));
        assert!(!valid_http_url("file:///etc/passwd"));
        assert!(!valid_http_url("not a url"));
        assert!(!valid_http_url(""));
    }

    #[test]
    fn statuses_map_to_translated_labels() {
        for status in [
            TaskStatus::Queued,
            TaskStatus::Running,
            TaskStatus::Paused,
            TaskStatus::Completed,
            TaskStatus::Failed,
        ] {
            let id = status_label_id(status);
            assert!(id.starts_with("st-"));
        }
    }
}
