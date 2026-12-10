//! OneDrive files kept on this computer and not used in six months, made online-only after
//! asking. They stay in OneDrive and download again when opened; files kept on this device on
//! purpose are never listed.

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
use rewind_os_engine::format::{bytes, count, local_date};
use rewind_os_engine::onedrive::{File, Report};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Default)]
pub struct State {
    pub report: Option<Report>,
    pub cursor: usize,
    pub selected: HashSet<PathBuf>,
    pub asking: bool,
    /// What the last action said, and whether it is a problem.
    pub note: Option<(Vec<String>, bool)>,
    started: bool,
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![Effect::Run(Purpose::OneDrive, Request::OneDriveList)]
    }

    pub fn files(&self) -> &[File] {
        self.report
            .as_ref()
            .map(|r| r.files.as_slice())
            .unwrap_or(&[])
    }

    fn chosen(&self) -> Vec<&File> {
        self.files()
            .iter()
            .filter(|f| self.selected.contains(&f.path))
            .collect()
    }

    pub fn captures_keys(&self) -> bool {
        self.asking
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    self.asking = false;
                    let paths = self.chosen().iter().map(|f| f.path.clone()).collect();
                    vec![Effect::Run(
                        Purpose::OneDriveFree,
                        Request::OneDriveFree { paths },
                    )]
                }
                Some(false) => {
                    self.asking = false;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::OneDrive).is_some()
            || jobs.running(Purpose::OneDriveFree).is_some()
        {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.files().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        match key.code {
            KeyCode::Char(' ') => {
                if let Some(path) = self.files().get(self.cursor).map(|f| f.path.clone())
                    && !self.selected.remove(&path)
                {
                    self.selected.insert(path);
                }
            }
            KeyCode::Char('a') => {
                self.selected = self.files().iter().map(|f| f.path.clone()).collect();
            }
            KeyCode::Char('n') => self.selected.clear(),
            KeyCode::Enter => {
                if !self.selected.is_empty() {
                    self.note = None;
                    self.asking = true;
                }
            }
            KeyCode::Char('r') => {
                self.note = None;
                return vec![Effect::Run(Purpose::OneDrive, Request::OneDriveList)];
            }
            _ => {}
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::OneDrive, Ok(Response::OnedriveFiles(report))) => {
                self.selected.clear();
                self.cursor = self.cursor.min(report.files.len().saturating_sub(1));
                self.report = Some(report);
            }
            (Purpose::OneDriveFree, Ok(Response::OnedriveFreed(freed))) => {
                let mut lines = vec![trf(
                    "{n} files are online-only now; OneDrive frees {size} in a moment.",
                    &[
                        ("n", &count(freed.files.len() as u64)),
                        ("size", &bytes(freed.bytes)),
                    ],
                )];
                lines.extend(freed.failed.iter().map(|(path, why)| {
                    format!("{}: {}", path.display(), rewind_os_i18n::tr_text(why))
                }));
                self.note = Some((lines, !freed.failed.is_empty()));
                return vec![Effect::Run(Purpose::OneDrive, Request::OneDriveList)];
            }
            (_, Err(err)) => self.note = Some((vec![err], true)),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.asking {
            return vec![("y", tr("Make online-only")), ("n", tr("Cancel"))];
        }
        vec![
            ("↑↓", tr("Move")),
            ("Space", tr("Choose")),
            ("a", tr("All")),
            ("n", tr("None")),
            ("Enter", tr("Make online-only")),
            ("r", tr("Refresh")),
        ]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Min(4)]).areas(area);
        let Some(report) = &self.report else {
            let text = if jobs.running(Purpose::OneDrive).is_some() {
                tr("Reading…")
            } else {
                ""
            };
            frame.render_widget(Paragraph::new(Line::styled(text, style::muted())), top);
            return;
        };
        let chosen: u64 = self.chosen().iter().map(|f| f.bytes).sum();
        let mut lines = vec![Line::from(vec![
            Span::styled(tr("Unused here"), style::heading()),
            Span::raw(" "),
            Span::styled(bytes(report.bytes()), style::size()),
            Span::raw(format!(
                " · {} {} · {} {}",
                tr("Kept on this device"),
                bytes(report.kept_on_device),
                tr("Chosen"),
                bytes(chosen)
            )),
        ])];
        match &self.note {
            Some((text, error)) => lines.extend(text.iter().map(|t| {
                Line::styled(
                    t.clone(),
                    if *error {
                        style::error()
                    } else {
                        style::good()
                    },
                )
            })),
            None => lines.push(Line::styled(
                tr(rewind_os_engine::onedrive::ABOUT),
                style::muted(),
            )),
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), top);
        let empty = if report.folders.is_empty() {
            Some(tr("OneDrive is not set up on this computer."))
        } else if report.files.is_empty() {
            Some(tr(
                "Every OneDrive file on this computer was used in the last six months, is online-only or is kept on this device.",
            ))
        } else {
            None
        };
        if let Some(text) = empty {
            frame.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: true })
                    .block(Block::bordered()),
                table_area,
            );
        } else {
            let width = usize::from(table_area.width.saturating_sub(36));
            let rows = report.files.iter().map(|f| {
                let mark = if self.selected.contains(&f.path) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let place = report
                    .folders
                    .iter()
                    .find_map(|folder| f.path.strip_prefix(folder).ok())
                    .unwrap_or(&f.path)
                    .display()
                    .to_string();
                Row::new(vec![
                    Line::from(mark),
                    Line::styled(format!("{:>10}", bytes(f.bytes)), style::size()),
                    Line::styled(
                        f.last_used.map(local_date).unwrap_or_default(),
                        style::muted(),
                    ),
                    Line::from(list::ellipsis_start(&place, width)),
                ])
            });
            let table = Table::new(
                rows,
                [
                    Constraint::Length(3),
                    Constraint::Length(10),
                    Constraint::Length(12),
                    Constraint::Fill(1),
                ],
            )
            .row_highlight_style(style::selected())
            .block(Block::bordered().title(Span::styled(tr("OneDrive"), style::heading())));
            let mut state = TableState::default().with_selected(Some(self.cursor));
            list::render(frame, table, table_area, &mut state, 0);
        }
        if self.asking {
            let chosen = self.chosen();
            let size: u64 = chosen.iter().map(|f| f.bytes).sum();
            dialog::confirm(
                frame,
                area,
                tr("Make these files online-only?"),
                vec![Line::from(trf(
                    "{n} files ({size}) stay in OneDrive and in their folders, and download again when you open them, which needs the internet. OneDrive frees their space in a moment.",
                    &[("n", &count(chosen.len() as u64)), ("size", &bytes(size))],
                ))],
                tr("Make online-only"),
            );
        }
    }
}
