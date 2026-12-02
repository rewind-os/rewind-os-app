//! Home: the computer, its drives and what is worth doing.

use crate::app::Effect;
use crate::jobs::{Jobs, Purpose};
use crate::style;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Table, Wrap};
use rewind_os_engine::format::bytes;
use rewind_os_engine::recommend::{Level, Recommendation};
use rewind_os_engine::system::Overview;
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    pub overview: Option<Overview>,
    pub recommendations: Option<Vec<Recommendation>>,
    pub error: Option<String>,
    pub activity: Option<rewind_os_engine::activity::Report>,
    /// What putting files back said, and whether it is an error.
    pub note: Option<(String, bool)>,
}

/// Entries of the activity record shown on Home.
const SHOWN_ACTIVITY: usize = 5;

impl State {
    pub fn load(&mut self) -> Vec<Effect> {
        vec![
            Effect::Run(Purpose::Overview, Request::SystemOverview),
            Effect::Run(Purpose::Recommendations, Request::Recommendations),
            Effect::Run(Purpose::Activity, Request::ActivityList),
        ]
    }

    pub fn key(&mut self, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Char('r') => self.load(),
            KeyCode::Char('u') => match self.undoable() {
                Some(at) => vec![Effect::Run(Purpose::Undo, Request::ActivityUndo { at })],
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Overview, Ok(Response::Overview(o))) => self.overview = Some(o),
            (Purpose::Recommendations, Ok(Response::Recommendations(r))) => {
                self.recommendations = Some(r)
            }
            (Purpose::Activity, Ok(Response::Activity(report))) => self.activity = Some(report),
            (Purpose::Undo, Ok(Response::Undone(done))) => {
                let mut text = trf(
                    "Put back {n} items where they were.",
                    &[("n", &done.restored.len().to_string())],
                );
                if !done.occupied.is_empty() {
                    text.push(' ');
                    text.push_str(&trf(
                        "{n} stay in the recycle bin: something is at their place again.",
                        &[("n", &done.occupied.len().to_string())],
                    ));
                }
                self.note = Some((text, !done.occupied.is_empty()));
                return vec![Effect::Run(Purpose::Activity, Request::ActivityList)];
            }
            (Purpose::Undo, Err(err)) => self.note = Some((err, true)),
            // Without the record, Home only leaves it out.
            (Purpose::Activity, Err(_)) => {}
            (_, Err(err)) => self.error = Some(err),
            _ => {}
        }
        Vec::new()
    }

    /// The newest action whose files can still be put back from the recycle bin.
    fn undoable(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        if !rewind_os_engine::tool("activity.undo").is_some_and(|t| t.available()) {
            return None;
        }
        self.activity
            .as_ref()?
            .entries
            .iter()
            .find(|e| !e.restorable.is_empty())
            .map(|e| e.at)
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let mut hints = vec![("r", tr("Refresh"))];
        if self.undoable().is_some() {
            hints.push(("u", tr("Put back the last files sent to the recycle bin")));
        }
        hints
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let drives = self.overview.as_ref().map_or(1, |o| o.drives.len().max(1));
        let [system, drives_area, rest] = Layout::vertical([
            Constraint::Length(3),
            Constraint::Length(u16::try_from(drives).unwrap_or(8).saturating_add(3).min(12)),
            Constraint::Min(3),
        ])
        .areas(area);

        let block = |title: &'static str| {
            Block::bordered().title(Span::styled(tr(title), style::heading()))
        };
        match &self.overview {
            Some(o) => {
                let line = Line::from(vec![
                    Span::styled(o.host.clone(), style::heading()),
                    Span::raw(" · "),
                    Span::raw(o.os.clone()),
                    Span::raw(" · "),
                    Span::raw(trf(
                        "{used} of {total} memory in use",
                        &[
                            ("used", &bytes(o.memory_used)),
                            ("total", &bytes(o.memory_total)),
                        ],
                    )),
                    Span::raw(" · "),
                    Span::styled(
                        trf(
                            "On for {hours} h",
                            &[("hours", &(o.uptime_secs / 3600).to_string())],
                        ),
                        style::muted(),
                    ),
                ]);
                frame.render_widget(Paragraph::new(line).block(block("This computer")), system);
                let rows = o.drives.iter().map(|d| {
                    let used = d.total.saturating_sub(d.available);
                    let share = if d.total == 0 {
                        0.0
                    } else {
                        used as f64 / d.total as f64
                    };
                    let bar_style = if share >= 0.9 {
                        style::warn()
                    } else {
                        style::size()
                    };
                    Row::new(vec![
                        Line::from(d.mount.display().to_string()),
                        Line::from(Span::styled(d.file_system.clone(), style::muted())),
                        Line::from(Span::styled(style::bar(share, 20), bar_style)),
                        Line::from(Span::styled(format!("{:>3.0} %", share * 100.0), bar_style)),
                        Line::from(trf(
                            "{free} free of {total}",
                            &[("free", &bytes(d.available)), ("total", &bytes(d.total))],
                        )),
                        o.trend(&d.mount)
                            .and_then(trend_text)
                            .map(|(text, soon)| {
                                Line::styled(
                                    text,
                                    if soon { style::warn() } else { style::muted() },
                                )
                            })
                            .unwrap_or_default(),
                    ])
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Fill(2),
                        Constraint::Length(8),
                        Constraint::Length(20),
                        Constraint::Length(5),
                        Constraint::Fill(2),
                        Constraint::Fill(3),
                    ],
                )
                .header(
                    Row::new(vec![tr("Drive"), "", tr("Used"), "", tr("Space"), ""])
                        .style(style::muted()),
                )
                .block(block("Drives"));
                frame.render_widget(table, drives_area);
            }
            None => {
                let text = match &self.error {
                    Some(err) => Line::styled(err.clone(), style::error()),
                    None => Line::styled(tr("Reading this computer…"), style::muted()),
                };
                frame.render_widget(Paragraph::new(text).block(block("This computer")), system);
                frame.render_widget(block("Drives"), drives_area);
            }
        }

        let lines: Vec<Line> = match &self.recommendations {
            Some(list) if list.is_empty() => vec![Line::styled(
                tr("Nothing to do: this computer is in good shape."),
                style::good(),
            )],
            Some(list) => list.iter().flat_map(recommendation).collect(),
            None => {
                let stage = jobs
                    .running(Purpose::Recommendations)
                    .map(|r| r.progress.stage)
                    .filter(|s| !s.is_empty())
                    .map(tr)
                    .unwrap_or_else(|| tr("Looking for what is worth doing…"));
                vec![Line::styled(stage, style::muted())]
            }
        };
        let done = self.activity.as_ref().filter(|r| !r.entries.is_empty());
        let shown = done.map_or(0, |r| r.entries.len().min(SHOWN_ACTIVITY))
            + usize::from(self.note.is_some() && done.is_some());
        let [advice, did] = Layout::vertical([
            Constraint::Min(3),
            Constraint::Length(if shown == 0 {
                0
            } else {
                u16::try_from(shown).unwrap_or(5) + 2
            }),
        ])
        .areas(rest);
        frame.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(block("Worth doing")),
            advice,
        );
        if let Some(report) = done {
            let mut rows: Vec<Line> = self
                .note
                .iter()
                .map(|(text, error)| {
                    Line::styled(
                        text.clone(),
                        if *error {
                            style::error()
                        } else {
                            style::good()
                        },
                    )
                })
                .collect();
            rows.extend(report.entries.iter().take(SHOWN_ACTIVITY).map(|e| {
                Line::from(vec![
                    Span::styled(
                        format!("{:<12}", rewind_os_engine::format::local_date(e.at)),
                        style::muted(),
                    ),
                    Span::raw(activity_label(e)),
                    Span::styled(
                        e.freed
                            .filter(|b| *b > 0)
                            .map(|b| format!("  {}", bytes(b)))
                            .unwrap_or_default(),
                        style::size(),
                    ),
                ])
            }));
            let title = if report.freed > 0 {
                trf("{size} freed so far", &[("size", &bytes(report.freed))])
            } else {
                tr("What Rewind OS did").to_owned()
            };
            frame.render_widget(
                Paragraph::new(rows)
                    .block(Block::bordered().title(Span::styled(title, style::heading()))),
                did,
            );
        }
    }
}

/// A recommendation as two lines: its level as a word, title and saving, then its detail.
fn recommendation(r: &Recommendation) -> Vec<Line<'static>> {
    let (mark, word, mark_style) = match r.level {
        Level::Important => ("!", tr("Important"), style::error()),
        Level::Suggested => ("*", tr("Suggested"), style::size()),
        Level::Tip => ("-", tr("Tip"), style::muted()),
    };
    let args: Vec<(&str, &str)> = r.args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut first = vec![
        Span::styled(format!("{mark} {word}: "), mark_style),
        Span::styled(trf(r.title, &args), style::heading()),
    ];
    if let Some(saving) = r.saving {
        first.push(Span::raw("  "));
        first.push(Span::styled(bytes(saving), style::size()));
    }
    vec![
        Line::from(first),
        Line::styled(format!("  {}", tr(r.detail)), style::muted()),
    ]
}

/// How fast a drive fills up, and whether it is full within about two months.
fn trend_text(trend: &rewind_os_engine::space::Trend) -> Option<(String, bool)> {
    let size = bytes(trend.weekly_loss()?);
    let weeks = trend.full_in_weeks();
    let text = match weeks {
        Some(weeks) => trf(
            "Full in about {weeks} weeks at {size} a week",
            &[("weeks", &weeks.to_string()), ("size", &size)],
        ),
        None => trf("Loses {size} of free space a week", &[("size", &size)]),
    };
    Some((text, weeks.is_some_and(|w| w <= 9)))
}

/// An activity entry's label, saying when an assistant asked for it.
fn activity_label(e: &rewind_os_engine::activity::Entry) -> String {
    let mut text = tr(e.label()).to_owned();
    if e.by_assistant() {
        text.push_str(" · ");
        text.push_str(tr("by an assistant"));
    }
    text
}
