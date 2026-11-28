//! Virtual disks of WSL and Docker Desktop: what each takes on Windows and what compacting it
//! would give back. Compacting stops WSL and needs administrator rights, so it asks first.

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
use rewind_os_engine::vdisks::{Owner, QUIT_DOCKER, Report, VirtualDisk};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    pub report: Option<Result<Report, String>>,
    pub cursor: usize,
    /// The disk waiting for an answer.
    pub asking: Option<VirtualDisk>,
    /// What the last action said, and whether it is an error.
    pub note: Option<(Vec<String>, bool)>,
    pub elevated: bool,
    started: bool,
}

/// What compacting would give back, or why it is not known.
fn reclaim_text(disk: &VirtualDisk) -> String {
    match disk.reclaimable() {
        Some(free) => trf("about {free} to give back", &[("free", &bytes(free))]),
        None if disk.owner == Owner::Docker => {
            tr("what Docker uses inside is not known").to_owned()
        }
        None => tr("start it to see what it uses inside").to_owned(),
    }
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        self.elevated = rewind_os_engine::system::is_elevated();
        self.load()
    }

    fn load(&mut self) -> Vec<Effect> {
        vec![Effect::Run(Purpose::Vdisks, Request::VdiskList)]
    }

    fn disks(&self) -> &[VirtualDisk] {
        match &self.report {
            Some(Ok(report)) => &report.disks,
            _ => &[],
        }
    }

    pub fn captures_keys(&self) -> bool {
        self.asking.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(disk) = &self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    let path = disk.path.clone();
                    self.asking = None;
                    self.note = None;
                    vec![Effect::Run(
                        Purpose::Compact,
                        Request::VdiskCompact { path },
                    )]
                }
                Some(false) => {
                    self.asking = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::Compact).is_some() {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.disks().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        match key.code {
            KeyCode::Char('c') | KeyCode::Enter => {
                let docker_running = matches!(&self.report, Some(Ok(r)) if r.docker_running);
                let Some(disk) = self.disks().get(self.cursor).cloned() else {
                    return Vec::new();
                };
                if !self.elevated {
                    self.note = Some((
                        vec![tr("This needs administrator rights. Start Rewind OS as administrator.").to_owned()],
                        true,
                    ));
                } else if docker_running {
                    self.note = Some((vec![tr(QUIT_DOCKER).to_owned()], true));
                } else {
                    self.asking = Some(disk);
                }
                Vec::new()
            }
            KeyCode::Char('r') => {
                self.note = None;
                self.load()
            }
            _ => Vec::new(),
        }
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Vdisks, Ok(Response::VirtualDisks(report))) => {
                self.cursor = self.cursor.min(report.disks.len().saturating_sub(1));
                self.report = Some(Ok(report));
            }
            (Purpose::Vdisks, Err(err)) => self.report = Some(Err(err)),
            (Purpose::Compact, Ok(Response::Compacted(done))) => {
                let mut lines = vec![trf(
                    "{name}: {before} → {after}",
                    &[
                        ("name", &done.name),
                        ("before", &bytes(done.before)),
                        ("after", &bytes(done.after)),
                    ],
                )];
                lines.extend(done.output.lines().map(str::to_owned));
                self.note = Some((lines, false));
                return self.load();
            }
            (_, Err(err)) => self.note = Some((vec![err], true)),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.asking.is_some() {
            return vec![("y", tr("Compact")), ("n", tr("Cancel"))];
        }
        vec![
            ("↑↓", tr("Move")),
            ("c", tr("Compact")),
            ("r", tr("Check again")),
        ]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area, bottom] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(4),
            Constraint::Length(7),
        ])
        .areas(area);
        let report = match &self.report {
            Some(Ok(report)) => report,
            Some(Err(err)) => {
                frame.render_widget(
                    Paragraph::new(Line::styled(err.clone(), style::error())),
                    top,
                );
                return;
            }
            None => {
                frame.render_widget(
                    Paragraph::new(Line::styled(tr("Reading…"), style::muted())),
                    top,
                );
                return;
            }
        };

        let total: u64 = report.disks.iter().map(|d| d.bytes).sum();
        let known: Vec<u64> = report
            .disks
            .iter()
            .filter_map(VirtualDisk::reclaimable)
            .collect();
        let mut lines = vec![Line::from(vec![
            Span::raw(format!("{} ", tr("Space they take"))),
            Span::styled(bytes(total), style::size()),
            Span::raw(format!(" · {} ", tr("Space you can recover"))),
            Span::styled(
                if known.is_empty() {
                    "-".to_owned()
                } else {
                    bytes(known.iter().sum())
                },
                style::size(),
            ),
        ])];
        if report.docker_running {
            lines.push(Line::styled(tr(QUIT_DOCKER), style::warn()));
        } else if !self.elevated {
            lines.push(Line::styled(
                tr("Compacting needs administrator rights."),
                style::warn(),
            ));
        }
        frame.render_widget(Paragraph::new(lines), top);

        let rows = report.disks.iter().map(|d| {
            let owner = match d.owner {
                Owner::Wsl => "WSL",
                Owner::Docker => "Docker",
            };
            Row::new(vec![
                Line::styled(owner, style::muted()),
                Line::from(d.name.clone()),
                Line::styled(format!("{:>10}", bytes(d.bytes)), style::size()),
                Line::styled(reclaim_text(d), style::muted()),
            ])
        });
        let table = Table::new(
            rows,
            [
                Constraint::Length(7),
                Constraint::Fill(2),
                Constraint::Length(10),
                Constraint::Fill(2),
            ],
        )
        .row_highlight_style(style::selected())
        .block(Block::bordered().title(Span::styled(tr("Virtual disks"), style::heading())));
        if report.disks.is_empty() {
            frame.render_widget(
                Paragraph::new(tr("No virtual disks of WSL or Docker Desktop were found."))
                    .block(Block::bordered()),
                table_area,
            );
        } else {
            let mut state = TableState::default().with_selected(Some(self.cursor));
            list::render(frame, table, table_area, &mut state, 0);
        }

        let mut text: Vec<Line> = Vec::new();
        if let Some(running) = jobs.running(Purpose::Compact) {
            text.push(dialog::progress(&running, "Compacting"));
            text.push(Line::styled(
                tr("This can take several minutes."),
                style::muted(),
            ));
        } else if let Some((lines, error)) = &self.note {
            let s = if *error {
                style::error()
            } else {
                style::good()
            };
            text.extend(lines.iter().map(|l| Line::styled(l.clone(), s)));
        } else if let Some(d) = report.disks.get(self.cursor) {
            text.push(Line::from(d.path.display().to_string()));
            text.push(Line::styled(
                tr("Disk files of WSL and Docker grow and never shrink by themselves; compacting gives the space back."),
                style::muted(),
            ));
        }
        frame.render_widget(
            Paragraph::new(text)
                .wrap(Wrap { trim: true })
                .block(Block::bordered()),
            bottom,
        );

        if let Some(disk) = &self.asking {
            let body = match disk.owner {
                Owner::Wsl => tr(
                    "Every Linux program and WSL window closes, Linux is told which space it freed, and the disk file is compacted. Nothing inside it is deleted. It can take several minutes.",
                ),
                Owner::Docker => tr(
                    "WSL stops while the disk file is compacted. Nothing inside it is deleted: images, containers and volumes stay. It can take several minutes.",
                ),
            };
            dialog::confirm(
                frame,
                area,
                &trf("Compact the disk of {name}?", &[("name", &disk.name)]),
                vec![Line::from(body)],
                tr("Compact"),
            );
        }
    }
}
