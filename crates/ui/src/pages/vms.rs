//! Virtual machines (`vms.list`): VirtualBox, VMware, Hyper-V and Android emulator machines,
//! what each one's disks take and when it was last used. Nothing is removed here: each machine
//! is deleted from its own program; the page opens its folder.

use crate::app::Shared;
use crate::charts;
use crate::glyphs::Glyph;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, page_header_with};
use egui::RichText;
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::recommend::UNUSED_DAYS;
use rewind_os_engine::vms::{self, Report};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    report: Option<Report>,
    started: bool,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        if !self.started {
            self.started = true;
            self.job = Some(Job::start(&ctx, &shared.engine, Request::VmsList));
        }
        match jobs::finished(&mut self.job, &ctx) {
            Some(Ok(Response::VirtualMachines(report))) => self.report = Some(report),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        let mut refresh = false;
        let busy = self.busy();
        page_header_with(ui, tr("Virtual machines"), tr(vms::ABOUT), |ui| {
            refresh = ui
                .add_enabled(!busy, egui::Button::new(tr("Refresh")))
                .clicked();
        });
        if refresh {
            self.job = Some(Job::start(&ctx, &shared.engine, Request::VmsList));
        }
        let Some(report) = &self.report else {
            ui.spinner();
            return;
        };
        for note in &report.notes {
            ui.label(RichText::new(tr(note)).color(t.warn));
            ui.add_space(t.gap * 0.5);
        }
        if report.machines.is_empty() {
            ui.label(
                RichText::new(tr("No virtual machines were found on this computer."))
                    .color(t.text_muted),
            );
            return;
        }
        figures(ui, report);
        ui.add_space(t.gap * 0.75);
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (index, machine) in report.machines.iter().enumerate() {
                    widgets::list_row(ui, index, 60.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::row_button(ui, tr("Open folder"), true).clicked() {
                                shared.reveal(machine.folder.clone());
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(200.0, 40.0),
                                egui::Layout::top_down(egui::Align::Max),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        RichText::new(bytes(machine.bytes)).family(theme::bold()),
                                    );
                                    let used = match machine.last_used {
                                        Some(at) => trf(
                                            "Last used {date}",
                                            &[("date", &widgets::date(Some(at)))],
                                        ),
                                        None => tr("No record of when it was used").to_owned(),
                                    };
                                    ui.label(RichText::new(used).small().color(t.text_muted));
                                },
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    widgets::icon_tile(ui, Glyph::Machine, theme::TILES[2], 36.0);
                                    widgets::card_text(ui, &machine.name, tr(machine.kind.label()));
                                },
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            });
    }
}

/// How many machines, what they take, and what those not used in a year take.
fn figures(ui: &mut egui::Ui, report: &Report) {
    let since = chrono::Utc::now() - chrono::Duration::days(UNUSED_DAYS);
    let old: Vec<_> = report
        .machines
        .iter()
        .filter(|m| m.last_used.is_some_and(|at| at < since))
        .collect();
    charts::grid(ui, 3, 180.0, |ui, i| match i {
        0 => charts::stat_tile(
            ui,
            tr("Virtual machines"),
            &count(report.machines.len() as u64),
            "",
            None,
        ),
        1 => charts::stat_tile(ui, tr("Space they take"), &bytes(report.bytes), "", None),
        _ => charts::stat_tile(
            ui,
            tr("Not used in a year"),
            &bytes(old.iter().map(|m| m.bytes).sum()),
            &trf("{n} machines", &[("n", &count(old.len() as u64))]),
            None,
        ),
    });
}
