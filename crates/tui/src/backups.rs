//! iPhone and iPad backups: each with its device, date and size, the newest of each device
//! marked. Removing one asks first and moves it to the recycle bin.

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
use rewind_os_engine::backups::{Backup, Report, UNREADABLE};
use rewind_os_engine::format::bytes;
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    pub report: Option<Report>,
    pub cursor: usize,
    /// The backup whose removal is being confirmed.
    pub asking: Option<Backup>,
    pub note: Option<(String, bool)>,
    started: bool,
}

fn details(backup: &Backup) -> String {
    let mut parts = Vec::new();
    if let Some(version) = &backup.version {
        parts.push(trf("iOS {version}", &[("version", version)]));
    }
    if let Some(date) = backup.date {
        parts.push(rewind_os_engine::format::local_date(date));
    }
    parts.join(" · ")
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![Effect::Run(Purpose::Backups, Request::BackupsList)]
    }

    pub fn backups(&self) -> &[Backup] {
        self.report
            .as_ref()
            .map(|r| r.backups.as_slice())
            .unwrap_or(&[])
    }

    pub fn captures_keys(&self) -> bool {
        self.asking.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(backup) = &self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    let paths = vec![backup.path.clone()];
                    self.asking = None;
                    vec![Effect::Run(
                        Purpose::BackupsRemove,
                        Request::BackupsRemove { paths },
                    )]
                }
                Some(false) => {
                    self.asking = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::Backups).is_some()
            || jobs.running(Purpose::BackupsRemove).is_some()
        {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.backups().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(backup) = self.backups().get(self.cursor).cloned() {
                    self.note = None;
                    self.asking = Some(backup);
                }
            }
            KeyCode::Char('r') => {
                self.note = None;
                return vec![Effect::Run(Purpose::Backups, Request::BackupsList)];
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Backups, Ok(Response::Backups(report))) => {
                self.cursor = self.cursor.min(report.backups.len().saturating_sub(1));
                self.report = Some(report);
            }
            (Purpose::BackupsRemove, Ok(Response::Trashed(results))) => {
                let moved: u64 = results
                    .iter()
                    .filter(|r| r.error.is_none())
                    .map(|r| r.bytes)
                    .sum();
                let failed: Vec<String> = results
                    .iter()
                    .filter_map(|r| {
                        let why = r.error.as_deref()?;
                        Some(format!(
                            "{}: {}",
                            r.path.display(),
                            rewind_os_i18n::tr_text(why)
                        ))
                    })
                    .collect();
                let text = trf(
                    "Moved {size} to the recycle bin. Space is freed when the recycle bin is emptied.",
                    &[("size", &bytes(moved))],
                );
                self.note = Some(if failed.is_empty() {
                    (text, false)
                } else {
                    (format!("{text} {}", failed.join("; ")), true)
                });
                return vec![Effect::Run(Purpose::Backups, Request::BackupsList)];
            }
            (_, Err(err)) => self.note = Some((err, true)),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.asking.is_some() {
            return vec![("y", tr("Move to recycle bin")), ("n", tr("Cancel"))];
        }
        vec![
            ("↑↓", tr("Move")),
            ("d", tr("Move to recycle bin…")),
            ("r", tr("Refresh")),
        ]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Min(4)]).areas(area);
        let Some(report) = &self.report else {
            let text = if jobs.running(Purpose::Backups).is_some() {
                tr("Reading…")
            } else {
                ""
            };
            frame.render_widget(Paragraph::new(Line::styled(text, style::muted())), top);
            return;
        };
        let mut lines = vec![Line::from(vec![
            Span::styled(
                trf("{n} backups", &[("n", &report.backups.len().to_string())]),
                style::heading(),
            ),
            Span::raw(format!(" · {} ", tr("Space they take"))),
            Span::styled(bytes(report.bytes), style::size()),
        ])];
        if !report.unreadable.is_empty() {
            lines.push(Line::styled(tr(UNREADABLE), style::error()));
        }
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
        if report.backups.is_empty() {
            frame.render_widget(
                Paragraph::new(tr("No iPhone or iPad backups were found on this computer."))
                    .block(Block::bordered()),
                table_area,
            );
        } else {
            let rows = report.backups.iter().map(|b| {
                Row::new(vec![
                    Line::from(b.device.clone()),
                    Line::styled(details(b), style::muted()),
                    Line::styled(
                        if b.newest {
                            tr("Newest of this device")
                        } else {
                            ""
                        },
                        style::good(),
                    ),
                    Line::styled(format!("{:>10}", bytes(b.bytes)), style::size()),
                ])
            });
            let table = Table::new(
                rows,
                [
                    Constraint::Fill(2),
                    Constraint::Length(24),
                    Constraint::Length(22),
                    Constraint::Length(10),
                ],
            )
            .row_highlight_style(style::selected())
            .block(Block::bordered().title(Span::styled(tr("Device backups"), style::heading())));
            let mut state = TableState::default().with_selected(Some(self.cursor));
            list::render(frame, table, table_area, &mut state, 0);
        }
        if let Some(backup) = &self.asking {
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
            dialog::confirm(
                frame,
                area,
                &trf(
                    "Move the backup of {device} to the recycle bin?",
                    &[("device", &backup.device)],
                ),
                vec![Line::from(body)],
                tr("Move to recycle bin"),
            );
        }
    }
}
