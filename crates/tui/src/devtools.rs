//! Older versions of developer tools: Rust toolchains, Node.js versions of nvm, Python versions
//! of pyenv, conda environments, Android system images and Xcode simulators. Removing one asks
//! first and runs the tool's own command; what is in use is shown and never offered.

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
use rewind_os_engine::devtools::{Report, Version};
use rewind_os_engine::format::bytes;
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    pub report: Option<Report>,
    pub cursor: usize,
    /// The version whose removal is being confirmed.
    pub asking: Option<Version>,
    pub note: Option<(String, bool)>,
    started: bool,
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![Effect::Run(Purpose::Devtools, Request::DevtoolsList)]
    }

    pub fn versions(&self) -> &[Version] {
        self.report
            .as_ref()
            .map(|r| r.versions.as_slice())
            .unwrap_or(&[])
    }

    pub fn captures_keys(&self) -> bool {
        self.asking.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(version) = &self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    let id = version.id.clone();
                    self.asking = None;
                    vec![Effect::Run(
                        Purpose::DevtoolRemove,
                        Request::DevtoolRemove { id },
                    )]
                }
                Some(false) => {
                    self.asking = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::Devtools).is_some()
            || jobs.running(Purpose::DevtoolRemove).is_some()
        {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.versions().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(version) = self.versions().get(self.cursor).cloned() {
                    if version.in_use {
                        self.note = Some((tr(rewind_os_engine::devtools::IN_USE).to_owned(), true));
                    } else {
                        self.note = None;
                        self.asking = Some(version);
                    }
                }
            }
            KeyCode::Char('r') => {
                self.note = None;
                return vec![Effect::Run(Purpose::Devtools, Request::DevtoolsList)];
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Devtools, Ok(Response::Devtools(report))) => {
                self.cursor = self.cursor.min(report.versions.len().saturating_sub(1));
                self.report = Some(report);
            }
            (Purpose::DevtoolRemove, Ok(Response::DevtoolRemoved(done))) => {
                self.note = Some((
                    trf(
                        "{name} was removed: {size} freed",
                        &[("name", &done.name), ("size", &bytes(done.bytes))],
                    ),
                    false,
                ));
                return vec![Effect::Run(Purpose::Devtools, Request::DevtoolsList)];
            }
            (Purpose::DevtoolRemove, Err(err)) => {
                self.note = Some((err, true));
                return vec![Effect::Run(Purpose::Devtools, Request::DevtoolsList)];
            }
            (_, Err(err)) => self.note = Some((err, true)),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.asking.is_some() {
            return vec![("y", tr("Remove")), ("n", tr("Cancel"))];
        }
        vec![
            ("↑↓", tr("Move")),
            ("d", tr("Remove…")),
            ("r", tr("Refresh")),
        ]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(4)]).areas(area);
        let Some(report) = &self.report else {
            let text = if jobs.running(Purpose::Devtools).is_some() {
                tr("Reading…")
            } else {
                ""
            };
            frame.render_widget(Paragraph::new(Line::styled(text, style::muted())), top);
            return;
        };
        let spare = report.versions.iter().filter(|v| !v.in_use).count();
        let mut lines = vec![Line::from(vec![
            Span::styled(
                trf("{n} versions not in use", &[("n", &spare.to_string())]),
                style::heading(),
            ),
            Span::raw(format!(" · {} ", tr("Space they take"))),
            Span::styled(bytes(report.removable), style::size()),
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
        if report.versions.is_empty() {
            frame.render_widget(
                Paragraph::new(tr(
                    "No other versions of rustup, nvm, pyenv, conda, the Android SDK or Xcode were found on this computer.",
                ))
                .block(Block::bordered()),
                table_area,
            );
        } else {
            let rows = report.versions.iter().map(|v| {
                Row::new(vec![
                    Line::from(v.name.clone()),
                    Line::styled(tr(v.kind.label()), style::muted()),
                    Line::styled(if v.in_use { tr("In use") } else { "" }, style::good()),
                    Line::styled(format!("{:>10}", bytes(v.bytes)), style::size()),
                ])
            });
            let table = Table::new(
                rows,
                [
                    Constraint::Fill(3),
                    Constraint::Length(22),
                    Constraint::Length(10),
                    Constraint::Length(10),
                ],
            )
            .row_highlight_style(style::selected())
            .block(
                Block::bordered().title(Span::styled(tr("SDKs and toolchains"), style::heading())),
            );
            let mut state = TableState::default().with_selected(Some(self.cursor));
            list::render(frame, table, table_area, &mut state, 0);
        }
        if let Some(version) = &self.asking {
            let body = trf(
                "Its own tool removes it: {size} freed. It can be installed again with the same tool.",
                &[("size", &bytes(version.bytes))],
            );
            dialog::confirm(
                frame,
                area,
                &trf("Remove {name}?", &[("name", &version.name)]),
                vec![Line::from(body)],
                tr("Remove"),
            );
        }
    }
}
