//! Older versions of developer tools (`devtools.list`): Rust toolchains, Node.js versions of nvm,
//! Python versions of pyenv, conda environments, Android system images and Xcode simulators. Removing one (`devtools.remove`) asks
//! first and runs the tool's own command; the version in use is shown and never offered.

use crate::app::Shared;
use crate::charts;
use crate::glyphs::Glyph;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, page_header_with};
use egui::RichText;
use rewind_os_engine::devtools::{self, Kind, Report, Version};
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    remove_job: Option<Job>,
    report: Option<Report>,
    confirm: Option<Version>,
    started: bool,
}

fn tile(kind: Kind) -> egui::Color32 {
    match kind {
        Kind::Rustup => theme::TILES[3],
        Kind::Nvm => theme::TILES[2],
        Kind::Pyenv => theme::TILES[0],
        Kind::Conda => theme::TILES[4],
        Kind::Android => theme::TILES[1],
        Kind::Simulator => theme::TILES[5],
    }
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
            self.job = Some(Job::start(&ctx, &shared.engine, Request::DevtoolsList));
        }
        match jobs::finished(&mut self.job, &ctx) {
            Some(Ok(Response::Devtools(report))) => self.report = Some(report),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.remove_job, &ctx) {
            Some(Ok(Response::DevtoolRemoved(done))) => {
                shared.info(trf(
                    "{name} was removed: {size} freed",
                    &[("name", &done.name), ("size", &bytes(done.bytes))],
                ));
                self.job = Some(Job::start(&ctx, &shared.engine, Request::DevtoolsList));
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => {
                shared.error(err);
                self.job = Some(Job::start(&ctx, &shared.engine, Request::DevtoolsList));
            }
            None => {}
        }
        let mut refresh = false;
        let busy = self.busy();
        page_header_with(ui, tr("SDKs and toolchains"), tr(devtools::ABOUT), |ui| {
            refresh = ui
                .add_enabled(!busy, egui::Button::new(tr("Refresh")))
                .clicked();
        });
        if refresh {
            self.job = Some(Job::start(&ctx, &shared.engine, Request::DevtoolsList));
        }
        let Some(report) = &self.report else {
            ui.spinner();
            return;
        };
        if report.versions.is_empty() {
            ui.label(
                RichText::new(tr(
                    "No other versions of rustup, nvm, pyenv, conda, the Android SDK or Xcode were found on this computer.",
                ))
                .color(t.text_muted),
            );
            return;
        }
        figures(ui, report);
        ui.add_space(t.gap * 0.75);
        let mut ask = None;
        let idle = self.remove_job.is_none() && self.job.is_none();
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (index, version) in report.versions.iter().enumerate() {
                    widgets::list_row(ui, index, 60.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if version.in_use {
                                widgets::badge(ui, tr("In use"), t.accent);
                            } else if widgets::row_button(ui, tr("Remove…"), idle).clicked() {
                                ask = Some(version.clone());
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(120.0, 40.0),
                                egui::Layout::top_down(egui::Align::Max),
                                |ui| {
                                    ui.label(
                                        RichText::new(bytes(version.bytes)).family(theme::bold()),
                                    );
                                },
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    widgets::icon_tile(ui, Glyph::Code, tile(version.kind), 36.0);
                                    widgets::card_text(ui, &version.name, tr(version.kind.label()));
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
        if let Some(version) = &self.confirm {
            let body = trf(
                "Its own tool removes it: {size} freed. It can be installed again with the same tool.",
                &[("size", &bytes(version.bytes))],
            );
            match widgets::confirm(
                &ctx,
                "confirm_devtool_remove",
                &trf("Remove {name}?", &[("name", &version.name)]),
                &body,
                tr("Remove"),
            ) {
                Choice::Open => {}
                Choice::Cancelled => self.confirm = None,
                Choice::Confirmed => {
                    let request = Request::DevtoolRemove {
                        id: version.id.clone(),
                    };
                    self.confirm = None;
                    self.remove_job = Some(Job::start(&ctx, &shared.engine, request));
                }
            }
        }
    }
}

/// How many versions could go and what they take.
fn figures(ui: &mut egui::Ui, report: &Report) {
    let spare = report.versions.iter().filter(|v| !v.in_use).count();
    let largest = report.versions.iter().find(|v| !v.in_use);
    charts::grid(ui, 3, 180.0, |ui, i| match i {
        0 => charts::stat_tile(
            ui,
            tr("Versions not in use"),
            &count(spare as u64),
            "",
            None,
        ),
        1 => charts::stat_tile(
            ui,
            tr("Space they take"),
            &bytes(report.removable),
            "",
            None,
        ),
        _ => charts::stat_tile(
            ui,
            tr("Largest"),
            &largest.map(|v| bytes(v.bytes)).unwrap_or_default(),
            largest.map(|v| v.name.as_str()).unwrap_or(""),
            None,
        ),
    });
}
