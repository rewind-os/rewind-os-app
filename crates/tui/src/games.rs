//! Installed games of each launcher: what each takes and when it was last played. Uninstalling
//! asks first, then leaves it to the game's launcher, which asks again and removes the game.

use crate::app::Effect;
use crate::dialog;
use crate::jobs::{Jobs, Purpose};
use crate::list;
use crate::style;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Table, TableState, Wrap};
use rewind_os_engine::format::{bytes, local_date};
use rewind_os_engine::games::Game;
use rewind_os_engine::recommend::UNUSED_DAYS;
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Size,
    Played,
}

#[derive(Default)]
pub struct State {
    pub games: Option<Vec<Game>>,
    pub cursor: usize,
    pub sort: Sort,
    /// The game whose uninstall is being confirmed.
    pub asking: Option<Game>,
    pub note: Option<(String, bool)>,
    started: bool,
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![Effect::Run(Purpose::Games, Request::GamesList)]
    }

    /// The games in the chosen order: largest first, or least recently played first (those
    /// without a record at the end).
    pub fn shown(&self) -> Vec<&Game> {
        let mut shown: Vec<&Game> = self.games.iter().flatten().collect();
        if self.sort == Sort::Played {
            shown.sort_by_key(|g| (g.last_played.is_none(), g.last_played));
        }
        shown
    }

    pub fn captures_keys(&self) -> bool {
        self.asking.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(game) = &self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    let id = game.id.clone();
                    self.asking = None;
                    vec![Effect::Run(
                        Purpose::GameUninstall,
                        Request::GameUninstall { id },
                    )]
                }
                Some(false) => {
                    self.asking = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::Games).is_some() {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.shown().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('u') | KeyCode::Delete => {
                if let Some(game) = self.shown().get(self.cursor).map(|g| (*g).clone()) {
                    self.note = None;
                    self.asking = Some(game);
                }
            }
            KeyCode::Char('s') => {
                self.sort = match self.sort {
                    Sort::Size => Sort::Played,
                    Sort::Played => Sort::Size,
                };
                self.cursor = 0;
            }
            KeyCode::Char('r') => {
                self.note = None;
                return vec![Effect::Run(Purpose::Games, Request::GamesList)];
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Games, Ok(Response::Games(games))) => {
                self.cursor = self.cursor.min(games.len().saturating_sub(1));
                self.games = Some(games);
            }
            (Purpose::GameUninstall, Ok(Response::Done(message))) => {
                self.note = Some((tr(message).to_owned(), false));
            }
            (_, Err(err)) => self.note = Some((err, true)),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if let Some(game) = &self.asking {
            return vec![("y", tr(game.store.proceed())), ("n", tr("Cancel"))];
        }
        vec![
            ("↑↓", tr("Move")),
            ("u", tr("Uninstall…")),
            ("s", tr("Sort by")),
            ("r", tr("Refresh")),
        ]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(4)]).areas(area);
        let Some(games) = &self.games else {
            let text = if jobs.running(Purpose::Games).is_some() {
                tr("Reading…")
            } else {
                ""
            };
            frame.render_widget(Paragraph::new(Line::styled(text, style::muted())), top);
            return;
        };
        let total: u64 = games.iter().map(|g| g.bytes).sum();
        let since = chrono::Utc::now() - chrono::Duration::days(UNUSED_DAYS);
        let old: u64 = games
            .iter()
            .filter(|g| g.last_played.is_some_and(|at| at < since))
            .map(|g| g.bytes)
            .sum();
        let sort = match self.sort {
            Sort::Size => tr("Size"),
            Sort::Played => tr("Least recently played"),
        };
        let mut lines = vec![Line::from(vec![
            Span::styled(
                trf("{n} games", &[("n", &games.len().to_string())]),
                style::heading(),
            ),
            Span::raw(format!(" · {} ", tr("Space they take"))),
            Span::styled(bytes(total), style::size()),
            Span::raw(format!(" · {} ", tr("Not played in a year"))),
            Span::styled(bytes(old), style::size()),
            Span::styled(format!(" · {}: {sort}", tr("Sort by")), style::muted()),
        ])];
        if let Some((text, error)) = &self.note {
            lines.push(Line::styled(
                text.clone(),
                if *error {
                    style::error()
                } else {
                    style::good()
                },
            ));
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), top);

        let shown = self.shown();
        if shown.is_empty() {
            frame.render_widget(
                Paragraph::new(trf(
                    "No games installed with {stores} were found.",
                    &[("stores", &rewind_os_engine::games::store_names())],
                ))
                .block(Block::bordered()),
                table_area,
            );
        } else {
            let rows = shown.iter().map(|g| {
                Row::new(vec![
                    Line::from(g.name.clone()),
                    Line::styled(g.store.name(), style::muted()),
                    Line::styled(format!("{:>10}", bytes(g.bytes)), style::size()),
                    Line::styled(
                        g.last_played.map(local_date).unwrap_or_default(),
                        style::muted(),
                    ),
                ])
            });
            let table = Table::new(
                rows,
                [
                    Constraint::Fill(3),
                    Constraint::Length(10),
                    Constraint::Length(10),
                    Constraint::Length(12),
                ],
            )
            .row_highlight_style(style::selected())
            .block(Block::bordered().title(Span::styled(tr("Games"), style::heading())));
            let mut state = TableState::default().with_selected(Some(self.cursor));
            list::render(frame, table, table_area, &mut state, 0);
        }

        if let Some(game) = &self.asking {
            dialog::confirm(
                frame,
                area,
                &trf("Uninstall {name}?", &[("name", &game.name)]),
                vec![Line::from(trf(
                    game.store.consequence(),
                    &[("size", &bytes(game.bytes)), ("store", game.store.name())],
                ))],
                tr(game.store.proceed()),
            );
        }
    }
}
