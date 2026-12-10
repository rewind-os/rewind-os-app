//! OneDrive files kept on this computer and not used in six months (`onedrive.list`), made
//! online-only on request (`onedrive.free`, after asking). They stay in OneDrive and download
//! again when opened; files kept on this device on purpose are never offered.

use crate::app::Shared;
use crate::charts;
use crate::glyphs::Glyph;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, card, page_header_with};
use egui::RichText;
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::onedrive::Report;
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    free_job: Option<Job>,
    report: Option<Report>,
    selected: HashSet<PathBuf>,
    /// Made online-only since the list was read.
    done: HashSet<PathBuf>,
    failed: Vec<String>,
    confirming: bool,
    started: bool,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.free_job.is_some()
    }

    fn refresh(&mut self, ctx: &egui::Context, shared: &Shared) {
        self.job = Some(Job::start(ctx, &shared.engine, Request::OneDriveList));
    }

    fn poll(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        match jobs::finished(&mut self.job, ctx) {
            Some(Ok(Response::OnedriveFiles(report))) => {
                self.selected.clear();
                self.done.clear();
                self.report = Some(report);
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.free_job, ctx) {
            Some(Ok(Response::OnedriveFreed(freed))) => {
                shared.info(trf(
                    "{n} files are online-only now; OneDrive frees {size} in a moment.",
                    &[
                        ("n", &count(freed.files.len() as u64)),
                        ("size", &bytes(freed.bytes)),
                    ],
                ));
                if !freed.failed.is_empty() {
                    shared.error(trf(
                        "{n} files stayed on this computer.",
                        &[("n", &count(freed.failed.len() as u64))],
                    ));
                }
                self.failed = freed
                    .failed
                    .iter()
                    .map(|(path, why)| {
                        format!("{}: {}", path.display(), rewind_os_i18n::tr_text(why))
                    })
                    .collect();
                for path in freed.files {
                    self.selected.remove(&path);
                    self.done.insert(path);
                }
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        if !std::mem::replace(&mut self.started, true) {
            self.refresh(&ctx, shared);
        }
        self.poll(&ctx, shared);
        let busy = self.busy();
        let mut refresh = false;
        page_header_with(
            ui,
            tr("OneDrive"),
            tr(rewind_os_engine::onedrive::ABOUT),
            |ui| {
                refresh = ui
                    .add_enabled(!busy, egui::Button::new(tr("Refresh")))
                    .clicked();
            },
        );
        if refresh {
            self.failed.clear();
            self.refresh(&ctx, shared);
        }
        for job in [&self.job, &self.free_job].into_iter().flatten() {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::job_progress(ui, job, true);
            });
            ui.add_space(t.gap);
        }
        let Some(report) = self.report.clone() else {
            return;
        };
        if report.folders.is_empty() {
            ui.label(
                RichText::new(tr("OneDrive is not set up on this computer.")).color(t.text_muted),
            );
            return;
        }
        self.summary(ui, &report);
        if !self.failed.is_empty() {
            ui.add_space(t.gap);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(tr("Left as they were"))
                        .strong()
                        .family(theme::bold()),
                );
                for line in &self.failed {
                    ui.label(RichText::new(line).small().color(t.text_muted));
                }
            });
        }
        ui.add_space(t.gap);
        if report.files.is_empty() {
            ui.label(
                RichText::new(tr(
                    "Every OneDrive file on this computer was used in the last six months, is online-only or is kept on this device.",
                ))
                .color(t.text_muted),
            );
            return;
        }
        self.list(ui, shared, &report);
        self.confirm(&ctx, shared, &report);
    }

    fn summary(&mut self, ui: &mut egui::Ui, report: &Report) {
        let busy = self.busy();
        let left: Vec<_> = report
            .files
            .iter()
            .filter(|f| !self.done.contains(&f.path))
            .collect();
        let left_bytes: u64 = left.iter().map(|f| f.bytes).sum();
        charts::grid(ui, 3, 180.0, |ui, i| match i {
            0 => charts::stat_tile(
                ui,
                tr("Unused here"),
                &bytes(left_bytes),
                &trf("{n} files", &[("n", &count(left.len() as u64))]),
                None,
            ),
            1 => charts::stat_tile(
                ui,
                tr("Kept on this device"),
                &bytes(report.kept_on_device),
                tr("Never offered"),
                None,
            ),
            _ => charts::stat_tile(
                ui,
                tr("Online-only"),
                &bytes(report.online_only),
                tr("Downloaded when opened"),
                None,
            ),
        });
        ui.add_space(8.0);
        let selected_bytes: u64 = left
            .iter()
            .filter(|f| self.selected.contains(&f.path))
            .map(|f| f.bytes)
            .sum();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !busy && !left.is_empty(),
                    egui::Button::new(tr("Select all")),
                )
                .clicked()
            {
                self.selected = left.iter().map(|f| f.path.clone()).collect();
            }
            if ui
                .add_enabled(
                    !busy && !self.selected.is_empty(),
                    egui::Button::new(tr("Clear")),
                )
                .clicked()
            {
                self.selected.clear();
            }
            let label = trf(
                "Make online-only ({size})",
                &[("size", &bytes(selected_bytes))],
            );
            if widgets::primary_button(ui, &label, !busy && !self.selected.is_empty()).clicked() {
                self.confirming = true;
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, shared: &mut Shared, report: &Report) {
        let t = theme::current(ui.ctx());
        let busy = self.busy();
        let row_height = 44.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show_rows(ui, row_height, report.files.len(), |ui, range| {
                for (index, file) in report
                    .files
                    .iter()
                    .enumerate()
                    .skip(range.start)
                    .take(range.len())
                {
                    let done = self.done.contains(&file.path);
                    let mut checked = self.selected.contains(&file.path);
                    widgets::list_row(ui, index, row_height, |ui| {
                        let response = ui.add_enabled(
                            !busy && !done,
                            egui::Checkbox::without_text(&mut checked),
                        );
                        if response.changed() {
                            if checked {
                                self.selected.insert(file.path.clone());
                            } else {
                                self.selected.remove(&file.path);
                            }
                        }
                        widgets::icon_tile(ui, Glyph::Cloud, theme::TILES[0], 32.0);
                        ui.add_sized(
                            [76.0, 20.0],
                            egui::Label::new(
                                RichText::new(bytes(file.bytes))
                                    .strong()
                                    .family(theme::bold()),
                            ),
                        );
                        ui.add_sized(
                            [110.0, 20.0],
                            egui::Label::new(
                                RichText::new(widgets::date(file.last_used))
                                    .small()
                                    .color(t.text_muted),
                            ),
                        )
                        .on_hover_text(tr("When it was last opened or changed"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if done {
                                widgets::badge(ui, tr("Online-only"), t.accent);
                            } else if widgets::row_button(ui, tr("Show"), true).clicked() {
                                shared.reveal(file.path.clone());
                            }
                            let below = below_folder(&report.folders, &file.path);
                            let mut name = RichText::new(below);
                            if done {
                                name = name.color(t.text_muted);
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(egui::Label::new(name).truncate())
                                        .on_hover_text(file.path.display().to_string());
                                },
                            );
                        });
                    });
                }
            });
    }

    fn confirm(&mut self, ctx: &egui::Context, shared: &Shared, report: &Report) {
        if !self.confirming {
            return;
        }
        let chosen: Vec<_> = report
            .files
            .iter()
            .filter(|f| self.selected.contains(&f.path) && !self.done.contains(&f.path))
            .collect();
        let size: u64 = chosen.iter().map(|f| f.bytes).sum();
        let body = trf(
            "{n} files ({size}) stay in OneDrive and in their folders, and download again when you open them, which needs the internet. OneDrive frees their space in a moment.",
            &[("n", &count(chosen.len() as u64)), ("size", &bytes(size))],
        );
        match widgets::confirm(
            ctx,
            "confirm_onedrive",
            tr("Make these files online-only?"),
            &body,
            tr("Make online-only"),
        ) {
            Choice::Open => {}
            Choice::Cancelled => self.confirming = false,
            Choice::Confirmed => {
                self.confirming = false;
                self.failed.clear();
                let paths = chosen.iter().map(|f| f.path.clone()).collect();
                self.free_job = Some(Job::start(
                    ctx,
                    &shared.engine,
                    Request::OneDriveFree { paths },
                ));
            }
        }
    }
}

/// The file's place inside its OneDrive folder, which says more than the whole path.
fn below_folder(folders: &[PathBuf], path: &Path) -> String {
    folders
        .iter()
        .find_map(|f| path.strip_prefix(f).ok())
        .unwrap_or(path)
        .display()
        .to_string()
}
