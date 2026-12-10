//! Cleanup: the categories of junk, picked one by one, cleaned after a confirmation.

use crate::app::Effect;
use crate::jobs::{Jobs, Purpose};
use crate::list;
use crate::style;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Row, Table, TableState, Wrap};
use rewind_os_engine::cleanup::{CategoryReport, CategoryResult, Disposal, Risk};
use rewind_os_engine::format::{bytes, count, local_date};
use rewind_os_engine::schedule::{Frequency, Status};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct State {
    pub reports: Option<Vec<CategoryReport>>,
    pub selected: BTreeSet<&'static str>,
    pub cursor: usize,
    /// The confirmation is open.
    pub confirming: bool,
    pub results: Option<Vec<CategoryResult>>,
    pub error: Option<String>,
    /// Why the last key did nothing (English key).
    pub note: Option<&'static str>,
    /// The scheduled cleanup: how often, and how its last run went.
    pub schedule: Option<Status>,
    /// What turning the scheduled cleanup on or off said, and whether it is an error.
    pub schedule_note: Option<(String, bool)>,
    /// The files of the category under the cursor, shown over the list; `None` inside while
    /// they are read.
    pub preview: Option<Option<Result<rewind_os_engine::cleanup::Preview, String>>>,
    started: bool,
}

/// A category can be picked when it is on this computer and the app may clean it.
pub fn can_pick(r: &CategoryReport) -> bool {
    r.present && !r.blocked
}

impl State {
    /// The first time the view opens, the junk is measured.
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        let mut effects = self.analyze();
        effects.push(Effect::Run(Purpose::Schedule, Request::ScheduleStatus));
        effects
    }

    /// The next choice for the scheduled cleanup: off, every week, every four weeks, off again.
    fn next_frequency(&self) -> Option<Option<Frequency>> {
        let current = self.schedule.as_ref()?.frequency;
        Some(match current {
            None => Some(Frequency::Weekly),
            Some(Frequency::Weekly) => Some(Frequency::FourWeeks),
            Some(Frequency::FourWeeks) => None,
        })
    }

    fn analyze(&mut self) -> Vec<Effect> {
        self.error = None;
        vec![Effect::Run(Purpose::Analyze, Request::CleanupAnalyze)]
    }

    fn defaults(&mut self) {
        if let Some(reports) = &self.reports {
            self.selected = reports
                .iter()
                .filter(|r| r.category.selected_by_default && can_pick(r))
                .map(|r| r.category.id)
                .collect();
        }
    }

    /// The picked categories that can be cleaned, and the space they take.
    pub fn chosen(&self) -> (Vec<&CategoryReport>, u64) {
        let chosen: Vec<&CategoryReport> = self
            .reports
            .iter()
            .flatten()
            .filter(|r| self.selected.contains(r.category.id) && can_pick(r))
            .collect();
        let size = chosen.iter().map(|r| r.bytes).sum();
        (chosen, size)
    }

    /// The confirmation and the list of files take every key while they are open.
    pub fn captures_keys(&self) -> bool {
        self.confirming || self.preview.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if self.preview.is_some() {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('f') | KeyCode::Char('q')
            ) {
                self.preview = None;
                return vec![Effect::Stop(Purpose::Preview)];
            }
            return Vec::new();
        }
        if self.confirming {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.confirming = false;
                    let (chosen, _) = self.chosen();
                    let categories = chosen.iter().map(|r| r.category.id.to_owned()).collect();
                    return vec![Effect::Run(
                        Purpose::Clean,
                        Request::CleanupRun { categories },
                    )];
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => self.confirming = false,
                _ => {}
            }
            return Vec::new();
        }
        if jobs.running(Purpose::Clean).is_some() {
            return match key.code {
                KeyCode::Esc => vec![Effect::Stop(Purpose::Clean)],
                _ => Vec::new(),
            };
        }
        if jobs.running(Purpose::Analyze).is_some() {
            return Vec::new();
        }
        let last = self
            .reports
            .as_ref()
            .map_or(0, |r| r.len().saturating_sub(1));
        self.note = None;
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => self.cursor = (self.cursor + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => self.cursor = 0,
            KeyCode::End | KeyCode::Char('G') => self.cursor = last,
            KeyCode::Char(' ') => {
                if let Some(r) = self.reports.as_ref().and_then(|r| r.get(self.cursor))
                    && can_pick(r)
                    && !self.selected.remove(r.category.id)
                {
                    self.selected.insert(r.category.id);
                }
            }
            KeyCode::Char('a') => self.defaults(),
            KeyCode::Char('n') => self.selected.clear(),
            KeyCode::Char('r') => return self.analyze(),
            KeyCode::Char('f') => {
                if let Some(r) = self.reports.as_ref().and_then(|r| r.get(self.cursor))
                    && can_pick(r)
                    && r.category.id != "personal.recycle_bin"
                {
                    self.preview = Some(None);
                    return vec![Effect::Run(
                        Purpose::Preview,
                        Request::CleanupPreview {
                            category: r.category.id.to_owned(),
                        },
                    )];
                }
            }
            // Undone with the same key, so it acts at once, as the switches in the app do.
            KeyCode::Char('s') if jobs.running(Purpose::ScheduleSet).is_none() => {
                if let Some(frequency) = self.next_frequency() {
                    self.schedule_note = None;
                    return vec![Effect::Run(
                        Purpose::ScheduleSet,
                        Request::ScheduleSet { frequency },
                    )];
                }
            }
            KeyCode::Enter | KeyCode::Char('c') => {
                if self.chosen().0.is_empty() {
                    self.note = Some("Pick at least one category with Space.");
                } else {
                    self.confirming = true;
                }
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Analyze, Ok(Response::CleanupAnalysis(mut reports))) => {
                // What can be cleaned first, largest first; then what cannot.
                reports.sort_by_key(|r| (!can_pick(r), r.bytes == 0, std::cmp::Reverse(r.bytes)));
                let first = self.reports.is_none();
                self.cursor = self.cursor.min(reports.len().saturating_sub(1));
                self.reports = Some(reports);
                if first {
                    self.defaults();
                } else if let Some(reports) = &self.reports {
                    self.selected
                        .retain(|id| reports.iter().any(|r| r.category.id == *id && can_pick(r)));
                }
                Vec::new()
            }
            (Purpose::Clean, Ok(Response::CleanupDone(results))) => {
                self.results = Some(results);
                // Measured again, so the sizes show what is left.
                self.analyze()
            }
            (Purpose::Preview, outcome) => {
                if self.preview.is_some() {
                    self.preview = Some(Some(match outcome {
                        Ok(Response::CleanupPreview(p)) => Ok(p),
                        Ok(_) => Err(String::new()),
                        Err(err) => Err(err),
                    }));
                }
                Vec::new()
            }
            (Purpose::Schedule, Ok(Response::Schedule(status))) => {
                self.schedule = Some(status);
                Vec::new()
            }
            (Purpose::ScheduleSet, Ok(Response::Done(message))) => {
                self.schedule_note = Some((tr(message).to_owned(), false));
                vec![Effect::Run(Purpose::Schedule, Request::ScheduleStatus)]
            }
            (Purpose::Schedule | Purpose::ScheduleSet, Err(err)) => {
                self.schedule_note = Some((err, true));
                Vec::new()
            }
            (_, Err(err)) => {
                self.error = Some(err);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn hints(&self, jobs: &Jobs) -> Vec<(&'static str, &'static str)> {
        if self.confirming {
            return vec![("y", tr("Clean")), ("n", tr("Cancel"))];
        }
        if self.preview.is_some() {
            return vec![("Esc", tr("Close"))];
        }
        if jobs.running(Purpose::Clean).is_some() {
            return vec![("Esc", tr("Stop"))];
        }
        vec![
            ("↑↓", tr("Move")),
            ("Space", tr("Pick")),
            ("a", tr("Suggested")),
            ("n", tr("None")),
            ("Enter", tr("Clean")),
            ("f", tr("See the files")),
            ("r", tr("Analyze again")),
            ("s", tr("Clean automatically")),
        ]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let results = self
            .results
            .as_ref()
            .map(|r| result_lines(r))
            .unwrap_or_default();
        let [summary, list, detail, done] = Layout::vertical([
            Constraint::Length(4),
            Constraint::Min(5),
            // The tags, when they are not in the list, and three lines of description.
            Constraint::Length(5),
            Constraint::Length(if results.is_empty() {
                0
            } else {
                u16::try_from(results.len())
                    .unwrap_or(6)
                    .saturating_add(2)
                    .min(10)
            }),
        ])
        .areas(area);

        let running = jobs
            .running(Purpose::Clean)
            .map(|r| (r, tr("Cleaning")))
            .or_else(|| jobs.running(Purpose::Analyze).map(|r| (r, tr("Analyzing"))));
        let top = if let Some((r, what)) = &running {
            let stage = if r.progress.stage.is_empty() {
                what
            } else {
                &tr(r.progress.stage)
            };
            let mut spans = vec![
                Span::styled(stage.to_string(), style::heading()),
                Span::raw(" · "),
                Span::raw(trf("{n} files", &[("n", &count(r.progress.items))])),
                Span::raw(" · "),
                Span::styled(bytes(r.progress.bytes), style::size()),
            ];
            if r.stopping {
                spans.push(Span::styled(
                    format!("  {}", tr("Stopping…")),
                    style::warn(),
                ));
            }
            Line::from(spans)
        } else if let Some(err) = &self.error {
            Line::styled(err.clone(), style::error())
        } else {
            let found: u64 = self
                .reports
                .iter()
                .flatten()
                .filter(|r| can_pick(r))
                .map(|r| r.bytes)
                .sum();
            let (chosen, size) = self.chosen();
            Line::from(vec![
                Span::raw(tr("Junk found")),
                Span::raw(" "),
                Span::styled(bytes(found), style::size()),
                Span::raw(" · "),
                Span::raw(trf("{n} categories", &[("n", &chosen.len().to_string())])),
                Span::raw(" "),
                Span::styled(bytes(size), style::size()),
            ])
        };
        let mut top_lines = vec![top];
        if let Some(note) = self.note {
            top_lines.push(Line::styled(tr(note), style::warn()));
        }
        if self.reports.iter().flatten().any(|r| r.blocked) {
            top_lines.push(Line::styled(
                tr("Some categories need administrator rights."),
                style::warn(),
            ));
        }
        top_lines.extend(self.schedule_line(jobs));
        frame.render_widget(Paragraph::new(top_lines), summary);

        let tags = |r: &CategoryReport| {
            let (risk, risk_style) = match r.category.risk {
                Risk::Safe => (tr("Safe"), style::good()),
                Risk::Moderate => (tr("Rebuilt later"), style::warn()),
                Risk::Review => (tr("Review"), style::error()),
            };
            let mut tags = vec![Span::styled(risk, risk_style)];
            if r.blocked {
                tags.push(Span::raw(" · "));
                tags.push(Span::styled(tr("Needs administrator"), style::warn()));
            } else if !r.present {
                tags.push(Span::raw(" · "));
                tags.push(Span::styled(tr("Not on this computer"), style::muted()));
            }
            tags
        };
        let files = |r: &CategoryReport| trf("{n} files", &[("n", &count(r.files))]);
        // The name as wide as the longest one, so categories can be told apart at 80 columns;
        // the tags get a column only when it fits whole, otherwise they go with the
        // description below (Spanish needs more room than English).
        let width = |text: &str| u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
        let all: Vec<&CategoryReport> = self.reports.iter().flatten().collect();
        let inner = list.width.saturating_sub(2);
        let files_width = all.iter().map(|r| width(&files(r))).max().unwrap_or(0);
        let fixed = 3 + 10 + files_width + 4;
        let name_width = all
            .iter()
            .map(|r| width(tr(r.category.name)))
            .max()
            .unwrap_or(0)
            .min(inner.saturating_sub(fixed));
        let tag_width = all
            .iter()
            .map(|r| tags(r).iter().map(|s| width(&s.content)).sum::<u16>())
            .max()
            .unwrap_or(0);
        let tags_column = fixed + name_width + tag_width < inner;
        let rows = all.iter().map(|r| {
            let mark = if !can_pick(r) {
                "[-]"
            } else if self.selected.contains(r.category.id) {
                "[x]"
            } else {
                "[ ]"
            };
            let name_style = if can_pick(r) {
                ratatui::style::Style::new()
            } else {
                style::muted()
            };
            let mut cells = vec![
                Line::from(mark),
                Line::styled(tr(r.category.name), name_style),
                Line::styled(format!("{:>10}", bytes(r.bytes)), style::size()),
                Line::styled(files(r), style::muted()),
            ];
            if tags_column {
                cells.push(Line::from(tags(r)));
            }
            Row::new(cells)
        });
        let mut widths = vec![
            Constraint::Length(3),
            Constraint::Length(name_width),
            Constraint::Length(10),
            Constraint::Length(files_width),
        ];
        if tags_column {
            widths.push(Constraint::Fill(1));
        }
        let table = Table::new(rows, widths)
            .row_highlight_style(style::selected())
            .block(Block::bordered().title(Span::styled(tr("Junk cleanup"), style::heading())));
        let mut state = TableState::default().with_selected(Some(self.cursor));
        list::render(frame, table, list, &mut state, 0);

        if let Some(r) = self.reports.as_ref().and_then(|r| r.get(self.cursor)) {
            let mut text = Vec::new();
            if !tags_column {
                text.push(Line::from(tags(r)));
            }
            text.push(Line::from(tr(r.category.description)));
            if let Some(note) = &r.note {
                text.push(Line::styled(note.clone(), style::warn()));
            }
            frame.render_widget(
                Paragraph::new(text).wrap(Wrap { trim: true }).block(
                    Block::bordered().title(Span::styled(tr(r.category.name), style::heading())),
                ),
                detail,
            );
        }
        if !results.is_empty() {
            frame.render_widget(
                Paragraph::new(results).wrap(Wrap { trim: true }).block(
                    Block::bordered().title(Span::styled(tr("Last cleanup"), style::heading())),
                ),
                done,
            );
        }
        if self.confirming {
            self.draw_confirm(frame, area);
        }
        if let Some(preview) = &self.preview {
            draw_preview(frame, area, preview);
        }
    }

    /// The scheduled cleanup in one line: how often, and the last run.
    fn schedule_line(&self, jobs: &Jobs) -> Option<Line<'static>> {
        let label = Span::styled(format!("{}: ", tr("Clean automatically")), style::muted());
        if jobs.running(Purpose::ScheduleSet).is_some() {
            return Some(Line::from(vec![
                label,
                Span::styled(tr("Switching…"), style::muted()),
            ]));
        }
        if let Some((text, error)) = &self.schedule_note
            && *error
        {
            return Some(Line::from(vec![
                label,
                Span::styled(text.clone(), style::error()),
            ]));
        }
        let status = self.schedule.as_ref()?;
        let mut spans = vec![label];
        match status.frequency {
            Some(f) => spans.push(Span::styled(tr(f.label()), style::good())),
            None => spans.push(Span::raw(tr("Off"))),
        }
        if let Some(run) = status.runs.first() {
            spans.push(Span::styled(
                format!(
                    " · {}",
                    trf(
                        "Last run {date}: {size} freed, {files} files.",
                        &[
                            ("date", &local_date(run.at)),
                            ("size", &bytes(run.bytes)),
                            ("files", &count(run.files)),
                        ],
                    )
                ),
                style::muted(),
            ));
            if run.failed > 0 {
                spans.push(Span::styled(
                    format!(
                        " {}",
                        trf(
                            "{n} files were in use and stayed.",
                            &[("n", &count(run.failed))]
                        )
                    ),
                    style::warn(),
                ));
            }
            if !run.skipped.is_empty() {
                let skipped: Vec<String> = run
                    .skipped
                    .iter()
                    .map(|(id, why)| format!("{id}: {}", rewind_os_i18n::tr_text(why)))
                    .collect();
                spans.push(Span::styled(
                    format!(" {}", skipped.join(" · ")),
                    style::warn(),
                ));
            }
            for low in &run.low {
                spans.push(Span::styled(format!(" {}", low.message()), style::warn()));
            }
        } else if status.frequency.is_none() {
            spans.push(Span::styled(
                format!(" · {}", tr("s turns it on for the safe categories")),
                style::muted(),
            ));
        }
        Some(Line::from(spans))
    }

    fn draw_confirm(&self, frame: &mut Frame, area: Rect) {
        let (chosen, size) = self.chosen();
        let to_bin = chosen
            .iter()
            .any(|r| r.category.disposal == Disposal::RecycleBin);
        let mut body = trf(
            "{n} categories, about {size}, will be deleted permanently.",
            &[("n", &chosen.len().to_string()), ("size", &bytes(size))],
        );
        if to_bin {
            body.push(' ');
            body.push_str(tr("Old installers go to the recycle bin instead."));
        }
        body.push(' ');
        body.push_str(tr("Files a program has open are skipped."));
        let lines = vec![
            Line::from(body),
            Line::raw(""),
            Line::from(vec![
                Span::styled("[y] ", style::size()),
                Span::styled(tr("Clean"), style::heading()),
                Span::raw("    "),
                Span::styled("[n] ", style::muted()),
                Span::raw(tr("Cancel")),
            ]),
        ];
        let [middle] = Layout::vertical([Constraint::Length(8)])
            .flex(Flex::Center)
            .areas(area);
        let [dialog] = Layout::horizontal([Constraint::Max(64)])
            .flex(Flex::Center)
            .areas(middle);
        frame.render_widget(Clear, dialog);
        frame.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: true }).block(
                Block::bordered()
                    .border_style(style::warn())
                    .title(Span::styled(
                        tr("Clean the selected categories?"),
                        style::heading(),
                    )),
            ),
            dialog,
        );
    }
}

/// The files cleaning a category would remove, largest first, over the list.
fn draw_preview(
    frame: &mut Frame,
    area: Rect,
    preview: &Option<Result<rewind_os_engine::cleanup::Preview, String>>,
) {
    let [middle] = Layout::vertical([Constraint::Percentage(80)])
        .flex(Flex::Center)
        .areas(area);
    let [dialog] = Layout::horizontal([Constraint::Percentage(90)])
        .flex(Flex::Center)
        .areas(middle);
    let lines: Vec<Line> = match preview {
        None => vec![Line::styled(tr("Reading…"), style::muted())],
        Some(Err(err)) => vec![Line::styled(err.clone(), style::error())],
        Some(Ok(p)) => {
            let mut lines = vec![
                Line::styled(
                    trf(
                        "{n} files, {size}, would be removed.",
                        &[
                            ("n", &count(p.total_files)),
                            ("size", &bytes(p.total_bytes)),
                        ],
                    ),
                    style::heading(),
                ),
                Line::raw(""),
            ];
            lines.extend(p.files.iter().map(|(path, size)| {
                Line::from(vec![
                    Span::styled(format!("{:>10}  ", bytes(*size)), style::size()),
                    Span::raw(path.display().to_string()),
                ])
            }));
            lines
        }
    };
    frame.render_widget(Clear, dialog);
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(Span::styled(
            tr("Files that would be removed"),
            style::heading(),
        ))),
        dialog,
    );
}

/// What the last cleanup freed, kept and skipped, category by category.
fn result_lines(results: &[CategoryResult]) -> Vec<Line<'static>> {
    let freed: u64 = results.iter().map(|r| r.bytes).sum();
    let kept: u64 = results.iter().map(|r| r.failed).sum();
    let mut first = vec![Span::styled(
        trf("Freed {size}.", &[("size", &bytes(freed))]),
        style::good(),
    )];
    if kept > 0 {
        first.push(Span::raw(" "));
        first.push(Span::styled(
            trf("{n} files in use were kept", &[("n", &count(kept))]),
            style::warn(),
        ));
    }
    let mut lines = vec![Line::from(first)];
    for r in results {
        let mut notes = Vec::new();
        if r.failed > 0 {
            notes.push(trf(
                "{n} files in use were kept",
                &[("n", &count(r.failed))],
            ));
        }
        if let Some(reason) = r.skipped {
            notes.push(tr(reason).to_owned());
        }
        if let Some(err) = &r.error {
            notes.push(format!("{}: {err}", tr("Error")));
        }
        if notes.is_empty() {
            continue;
        }
        let note_style = if r.error.is_some() {
            style::error()
        } else {
            style::warn()
        };
        lines.push(Line::from(vec![
            Span::raw(format!("{}: ", r.id)),
            Span::styled(notes.join(" · "), note_style),
        ]));
    }
    lines
}
