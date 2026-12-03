//! AI models downloaded with Ollama or into Hugging Face's cache: what each takes and what
//! removing it gives back. Removing asks first.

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
use rewind_os_engine::format::bytes;
use rewind_os_engine::models::{Model, Report, Source};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    pub report: Option<Report>,
    pub cursor: usize,
    /// The model whose removal is being confirmed.
    pub asking: Option<Model>,
    pub note: Option<(String, bool)>,
    started: bool,
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![Effect::Run(Purpose::Models, Request::ModelsList)]
    }

    pub fn models(&self) -> &[Model] {
        self.report
            .as_ref()
            .map(|r| r.models.as_slice())
            .unwrap_or(&[])
    }

    pub fn captures_keys(&self) -> bool {
        self.asking.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(model) = &self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    let id = model.id.clone();
                    self.asking = None;
                    vec![Effect::Run(
                        Purpose::ModelRemove,
                        Request::ModelRemove { id },
                    )]
                }
                Some(false) => {
                    self.asking = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::Models).is_some() || jobs.running(Purpose::ModelRemove).is_some() {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.models().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(model) = self.models().get(self.cursor).cloned() {
                    self.note = None;
                    self.asking = Some(model);
                }
            }
            KeyCode::Char('r') => {
                self.note = None;
                return vec![Effect::Run(Purpose::Models, Request::ModelsList)];
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Models, Ok(Response::Models(report))) => {
                self.cursor = self.cursor.min(report.models.len().saturating_sub(1));
                self.report = Some(report);
            }
            (Purpose::ModelRemove, Ok(Response::ModelRemoved(done))) => {
                self.note = Some(if done.failed.is_empty() {
                    (
                        trf(
                            "{name} was removed: {size} freed",
                            &[("name", &done.name), ("size", &bytes(done.bytes))],
                        ),
                        false,
                    )
                } else {
                    (
                        trf(
                            "{name}: {n} files could not be removed. Close the programs using the model and try again.",
                            &[("name", &done.name), ("n", &done.failed.len().to_string())],
                        ),
                        true,
                    )
                });
                return vec![Effect::Run(Purpose::Models, Request::ModelsList)];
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
            let text = if jobs.running(Purpose::Models).is_some() {
                tr("Reading…")
            } else {
                ""
            };
            frame.render_widget(Paragraph::new(Line::styled(text, style::muted())), top);
            return;
        };
        let mut lines = vec![Line::from(vec![
            Span::styled(
                trf("{n} models", &[("n", &report.models.len().to_string())]),
                style::heading(),
            ),
            Span::raw(format!(" · {} ", tr("Space they take"))),
            Span::styled(bytes(report.bytes), style::size()),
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
        if report.models.is_empty() {
            frame.render_widget(
                Paragraph::new(tr("No models of Ollama or Hugging Face were found."))
                    .block(Block::bordered()),
                table_area,
            );
        } else {
            let rows = report.models.iter().map(|m| {
                Row::new(vec![
                    Line::from(m.name.clone()),
                    Line::styled(m.source.label(), style::muted()),
                    Line::styled(format!("{:>10}", bytes(m.bytes)), style::size()),
                ])
            });
            let table = Table::new(
                rows,
                [
                    Constraint::Fill(3),
                    Constraint::Length(13),
                    Constraint::Length(10),
                ],
            )
            .row_highlight_style(style::selected())
            .block(Block::bordered().title(Span::styled(tr("AI models"), style::heading())));
            let mut state = TableState::default().with_selected(Some(self.cursor));
            list::render(frame, table, table_area, &mut state, 0);
        }
        if let Some(model) = &self.asking {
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
            dialog::confirm(
                frame,
                area,
                &trf("Remove {name}?", &[("name", &model.name)]),
                vec![Line::from(body)],
                tr("Remove"),
            );
        }
    }
}
