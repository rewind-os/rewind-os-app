//! Installed games of each launcher (`games.list`): what each takes and when it was last
//! played. Uninstalling (`games.uninstall`) asks first, then leaves it to the game's launcher,
//! which asks again and removes the game.

use crate::app::Shared;
use crate::charts;
use crate::glyphs::Glyph;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, page_header_with};
use egui::RichText;
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::games::Game;
use rewind_os_engine::recommend::UNUSED_DAYS;
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Sort {
    #[default]
    Size,
    Played,
}

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    uninstall_job: Option<Job>,
    games: Option<Vec<Game>>,
    sort: Sort,
    confirm: Option<Game>,
    started: bool,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.uninstall_job.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        if std::mem::take(&mut shared.games_by_play) {
            self.sort = Sort::Played;
        }
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        if !self.started {
            self.started = true;
            self.job = Some(Job::start(&ctx, &shared.engine, Request::GamesList));
        }
        match jobs::finished(&mut self.job, &ctx) {
            Some(Ok(Response::Games(list))) => self.games = Some(list),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.uninstall_job, &ctx) {
            Some(Ok(Response::Done(message))) => shared.info(tr(message)),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        let mut refresh = false;
        let busy = self.busy();
        page_header_with(
            ui,
            tr("Games"),
            &trf(
                "Games installed with {stores}. Each launcher uninstalls its games and installs them again whenever you want to play.",
                &[("stores", &rewind_os_engine::games::store_names())],
            ),
            |ui| {
                refresh = ui
                    .add_enabled(!busy, egui::Button::new(tr("Refresh")))
                    .clicked();
            },
        );
        if refresh {
            self.job = Some(Job::start(&ctx, &shared.engine, Request::GamesList));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Sort by"));
            ui.selectable_value(&mut self.sort, Sort::Size, tr("Size"));
            ui.selectable_value(&mut self.sort, Sort::Played, tr("Least recently played"));
        });
        ui.add_space(t.gap);
        let Some(games) = &self.games else {
            ui.spinner();
            return;
        };
        if games.is_empty() {
            ui.label(
                RichText::new(trf(
                    "No games installed with {stores} were found.",
                    &[("stores", &rewind_os_engine::games::store_names())],
                ))
                .color(t.text_muted),
            );
            return;
        }
        let mut shown: Vec<&Game> = games.iter().collect();
        if self.sort == Sort::Played {
            // Least recently played first; games without a record at the end.
            shown.sort_by_key(|g| (g.last_played.is_none(), g.last_played));
        }
        figures(ui, games);
        ui.add_space(t.gap * 0.75);
        let mut ask = None;
        let idle = self.uninstall_job.is_none();
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for (index, game) in shown.iter().enumerate() {
                    widgets::list_row(ui, index, 60.0, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::row_button(ui, tr("Uninstall…"), idle).clicked() {
                                ask = Some((*game).clone());
                            }
                            if widgets::row_button(ui, tr("Open folder"), true).clicked() {
                                shared.reveal(game.folder.clone());
                            }
                            ui.allocate_ui_with_layout(
                                egui::vec2(200.0, 40.0),
                                egui::Layout::top_down(egui::Align::Max),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        RichText::new(bytes(game.bytes)).family(theme::bold()),
                                    );
                                    let played = match game.last_played {
                                        Some(at) => trf(
                                            "Last played {date}",
                                            &[("date", &widgets::date(Some(at)))],
                                        ),
                                        None => tr("No record of when it was played").to_owned(),
                                    };
                                    ui.label(RichText::new(played).small().color(t.text_muted));
                                },
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    widgets::icon_tile(ui, Glyph::Games, theme::TILES[3], 36.0);
                                    widgets::card_text(ui, &game.name, game.store.name());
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
        if let Some(game) = &self.confirm {
            match widgets::confirm(
                &ctx,
                "confirm_game_uninstall",
                &trf("Uninstall {name}?", &[("name", &game.name)]),
                &trf(
                    game.store.consequence(),
                    &[("size", &bytes(game.bytes)), ("store", game.store.name())],
                ),
                tr(game.store.proceed()),
            ) {
                Choice::Open => {}
                Choice::Cancelled => self.confirm = None,
                Choice::Confirmed => {
                    let request = Request::GameUninstall {
                        id: game.id.clone(),
                    };
                    self.confirm = None;
                    self.uninstall_job = Some(Job::start(&ctx, &shared.engine, request));
                }
            }
        }
    }
}

/// How many games, what they take, and what those not played in a year take.
fn figures(ui: &mut egui::Ui, games: &[Game]) {
    let total: u64 = games.iter().map(|g| g.bytes).sum();
    let since = chrono::Utc::now() - chrono::Duration::days(UNUSED_DAYS);
    let old: Vec<&Game> = games
        .iter()
        .filter(|g| g.last_played.is_some_and(|at| at < since))
        .collect();
    charts::grid(ui, 3, 180.0, |ui, i| match i {
        0 => charts::stat_tile(
            ui,
            tr("Games"),
            &count(games.len() as u64),
            &stores_of(games),
            None,
        ),
        1 => charts::stat_tile(ui, tr("Space they take"), &bytes(total), "", None),
        _ => charts::stat_tile(
            ui,
            tr("Not played in a year"),
            &bytes(old.iter().map(|g| g.bytes).sum()),
            &trf("{n} games", &[("n", &count(old.len() as u64))]),
            None,
        ),
    });
}

/// The launchers that installed these games, for the figure under their count.
fn stores_of(games: &[Game]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for game in games {
        if !names.contains(&game.store.name()) {
            names.push(game.store.name());
        }
    }
    names.join(", ")
}
