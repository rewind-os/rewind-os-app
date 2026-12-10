//! iPhone and iPad backups (`backups.list`): each with its device, date and size, the newest of
//! each device marked. Removing one (`backups.remove`) asks first and moves it to the recycle bin.

use crate::app::Shared;
use crate::charts;
use crate::glyphs::Glyph;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, page_header_with};
use egui::RichText;
use rewind_os_engine::backups::{self, Backup, Report};
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    remove_job: Option<Job>,
    report: Option<Report>,
    confirm: Option<Backup>,
    started: bool,
}

/// `iOS 17.4.1 · iPhone15,2 · 2024-05-01`, with what the backup says.
pub fn details(backup: &Backup) -> String {
    let mut parts = Vec::new();
    if let Some(version) = &backup.version {
        parts.push(trf("iOS {version}", &[("version", version)]));
    }
    if let Some(model) = &backup.model {
        parts.push(model.clone());
    }
    if backup.date.is_some() {
        parts.push(widgets::date(backup.date));
    }
    parts.join(" · ")
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.remove_job.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        if !self.started {
            self.started = true;
            self.job = Some(Job::start(&ctx, &shared.engine, Request::BackupsList));
        }
        match jobs::finished(&mut self.job, &ctx) {
            Some(Ok(Response::Backups(report))) => self.report = Some(report),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.remove_job, &ctx) {
            Some(Ok(Response::Trashed(results))) => {
                let mut moved = 0;
                let mut failed = Vec::new();
                for r in results {
                    match r.error {
                        None => moved += r.bytes,
                        Some(err) => {
                            failed.push(format!("{}: {}", r.path.display(), widgets::reason(&err)))
                        }
                    }
                }
                let text = trf(
                    "Moved {size} to the recycle bin. Space is freed when the recycle bin is emptied.",
                    &[("size", &bytes(moved))],
                );
                if failed.is_empty() {
                    shared.info(text);
                } else {
                    shared.error(format!("{text} {}", failed.join("; ")));
                }
                self.job = Some(Job::start(&ctx, &shared.engine, Request::BackupsList));
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        let mut refresh = false;
        let busy = self.busy();
        page_header_with(ui, tr("Device backups"), tr(backups::ABOUT), |ui| {
            refresh = ui
                .add_enabled(!busy, egui::Button::new(tr("Refresh")))
                .clicked();
        });
        if refresh {
            self.job = Some(Job::start(&ctx, &shared.engine, Request::BackupsList));
        }
        let Some(report) = &self.report else {
            ui.spinner();
            return;
        };
        if !report.unreadable.is_empty() {
            ui.label(RichText::new(tr(backups::UNREADABLE)).color(t.warn));
            ui.add_space(t.gap * 0.5);
        }
        if report.backups.is_empty() {
            ui.label(
                RichText::new(tr("No iPhone or iPad backups were found on this computer."))
                    .color(t.text_muted),
            );
            return;
        }
        figures(ui, report);
        ui.add_space(t.gap * 0.75);
        let mut ask = None;
        let idle = !busy;
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (index, backup) in report.backups.iter().enumerate() {
                    widgets::list_row(ui, index, 60.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::row_button(ui, tr("Move to recycle bin…"), idle).clicked()
                            {
                                ask = Some(backup.clone());
                            }
                            ui.label(RichText::new(bytes(backup.bytes)).family(theme::bold()));
                            if backup.newest {
                                widgets::badge(ui, tr("Newest of this device"), t.accent);
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    widgets::icon_tile(ui, Glyph::Phone, theme::TILES[6], 36.0);
                                    widgets::card_text(ui, &backup.device, &details(backup));
                                },
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        if ask.is_some() {
            self.confirm = ask;
        }
        if let Some(backup) = &self.confirm {
            let body = if backup.newest {
                trf(
                    "This is the newest backup of {device}: without it, the device cannot be restored from this computer. It moves to the recycle bin ({size}).",
                    &[("device", &backup.device), ("size", &bytes(backup.bytes))],
                )
            } else {
                trf(
                    "A newer backup of {device} stays. This one moves to the recycle bin ({size}).",
                    &[("device", &backup.device), ("size", &bytes(backup.bytes))],
                )
            };
            match widgets::confirm(
                &ctx,
                "confirm_backup_remove",
                &trf(
                    "Move the backup of {device} to the recycle bin?",
                    &[("device", &backup.device)],
                ),
                &body,
                tr("Move to recycle bin"),
            ) {
                Choice::Open => {}
                Choice::Cancelled => self.confirm = None,
                Choice::Confirmed => {
                    let request = Request::BackupsRemove {
                        paths: vec![backup.path.clone()],
                    };
                    self.confirm = None;
                    self.remove_job = Some(Job::start(&ctx, &shared.engine, request));
                }
            }
        }
    }
}

/// How many backups, what they take and the largest.
fn figures(ui: &mut egui::Ui, report: &Report) {
    let largest = report.backups.first();
    charts::grid(ui, 3, 180.0, |ui, i| match i {
        0 => charts::stat_tile(
            ui,
            tr("Backups"),
            &count(report.backups.len() as u64),
            "",
            None,
        ),
        1 => charts::stat_tile(ui, tr("Space they take"), &bytes(report.bytes), "", None),
        _ => charts::stat_tile(
            ui,
            tr("Largest backup"),
            &largest.map(|b| bytes(b.bytes)).unwrap_or_default(),
            largest.map(|b| b.device.as_str()).unwrap_or(""),
            None,
        ),
    });
}
