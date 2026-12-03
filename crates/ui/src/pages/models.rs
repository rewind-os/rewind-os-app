//! AI models downloaded with Ollama or into Hugging Face's cache (`models.list`): what each
//! takes and what removing it gives back. Removing (`models.remove`) asks first; the model is
//! downloaded again when wanted.

use crate::app::Shared;
use crate::charts;
use crate::glyphs::Glyph;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, page_header_with};
use egui::RichText;
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::models::{Model, Report, Source};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    remove_job: Option<Job>,
    report: Option<Report>,
    confirm: Option<Model>,
    started: bool,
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
            self.job = Some(Job::start(&ctx, &shared.engine, Request::ModelsList));
        }
        match jobs::finished(&mut self.job, &ctx) {
            Some(Ok(Response::Models(report))) => self.report = Some(report),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.remove_job, &ctx) {
            Some(Ok(Response::ModelRemoved(done))) => {
                if done.failed.is_empty() {
                    shared.info(trf(
                        "{name} was removed: {size} freed",
                        &[("name", &done.name), ("size", &bytes(done.bytes))],
                    ));
                } else {
                    shared.error(trf(
                        "{name}: {n} files could not be removed. Close the programs using the model and try again.",
                        &[("name", &done.name), ("n", &count(done.failed.len() as u64))],
                    ));
                }
                self.job = Some(Job::start(&ctx, &shared.engine, Request::ModelsList));
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        let mut refresh = false;
        let busy = self.busy();
        page_header_with(
            ui,
            tr("AI models"),
            tr(
                "Models downloaded with Ollama or by programs that use Hugging Face. Each one is downloaded again when you want it.",
            ),
            |ui| {
                refresh = ui
                    .add_enabled(!busy, egui::Button::new(tr("Refresh")))
                    .clicked();
            },
        );
        if refresh {
            self.job = Some(Job::start(&ctx, &shared.engine, Request::ModelsList));
        }
        let Some(report) = &self.report else {
            ui.spinner();
            return;
        };
        let models = &report.models;
        if models.is_empty() {
            ui.label(
                RichText::new(tr("No models of Ollama or Hugging Face were found."))
                    .color(t.text_muted),
            );
            return;
        }
        figures(ui, report);
        ui.add_space(t.gap * 0.75);
        let mut ask = None;
        let idle = self.remove_job.is_none();
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (index, model) in models.iter().enumerate() {
                    widgets::list_row(ui, index, 60.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::row_button(ui, tr("Remove…"), idle).clicked() {
                                ask = Some(model.clone());
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(220.0, 40.0),
                                egui::Layout::top_down(egui::Align::Max),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        RichText::new(bytes(model.bytes)).family(theme::bold()),
                                    );
                                    let line = if model.frees < model.bytes {
                                        trf(
                                            "{size} shared with other models",
                                            &[("size", &bytes(model.bytes - model.frees))],
                                        )
                                    } else {
                                        match model.downloaded {
                                            Some(at) => trf(
                                                "Downloaded {date}",
                                                &[("date", &widgets::date(Some(at)))],
                                            ),
                                            None => String::new(),
                                        }
                                    };
                                    ui.label(RichText::new(line).small().color(t.text_muted));
                                },
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let tile = match model.source {
                                        Source::Ollama => theme::TILES[1],
                                        Source::HuggingFace => theme::TILES[5],
                                    };
                                    widgets::icon_tile(ui, Glyph::Download, tile, 36.0);
                                    widgets::card_text(ui, &model.name, model.source.label());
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
        if let Some(model) = &self.confirm {
            let body = match model.source {
                Source::Ollama => trf(
                    "Its files go, except those another model uses: {size} freed. It is downloaded again with ollama pull. If Ollama is using it now, close it first.",
                    &[("size", &bytes(model.frees))],
                ),
                Source::HuggingFace => trf(
                    "Its folder in Hugging Face's download cache goes: {size} freed. A program that uses it downloads it again.",
                    &[("size", &bytes(model.frees))],
                ),
            };
            match widgets::confirm(
                &ctx,
                "confirm_model_remove",
                &trf("Remove {name}?", &[("name", &model.name)]),
                &body,
                tr("Remove"),
            ) {
                Choice::Open => {}
                Choice::Cancelled => self.confirm = None,
                Choice::Confirmed => {
                    let request = Request::ModelRemove {
                        id: model.id.clone(),
                    };
                    self.confirm = None;
                    self.remove_job = Some(Job::start(&ctx, &shared.engine, request));
                }
            }
        }
    }
}

/// How many models and what they take.
fn figures(ui: &mut egui::Ui, report: &Report) {
    let models = &report.models;
    charts::grid(ui, 3, 180.0, |ui, i| match i {
        0 => charts::stat_tile(ui, tr("AI models"), &count(models.len() as u64), "", None),
        1 => charts::stat_tile(
            ui,
            tr("Space they take"),
            &bytes(report.bytes),
            tr("Files shared between models counted once"),
            None,
        ),
        _ => charts::stat_tile(
            ui,
            tr("Largest"),
            &models.first().map(|m| bytes(m.bytes)).unwrap_or_default(),
            models.first().map(|m| m.name.as_str()).unwrap_or(""),
            None,
        ),
    });
}
