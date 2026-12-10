//! Virtual machines: VirtualBox, VMware, Hyper-V and Android emulator machines, what each one's
//! disks take and when it was last used. Nothing is removed here; the folder of the machine
//! under the cursor is shown, to delete it from its own program.

use crate::app::Effect;
use crate::jobs::{Jobs, Purpose};
use crate::list;
use crate::style;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Table, TableState, Wrap};
use rewind_os_engine::format::{bytes, local_date};
use rewind_os_engine::vms::{Machine, Report};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};

#[derive(Default)]
pub struct State {
    pub report: Option<Report>,
    pub cursor: usize,
    pub note: Option<String>,
    started: bool,
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        vec![Effect::Run(Purpose::Machines, Request::VmsList)]
    }

    pub fn machines(&self) -> &[Machine] {
        self.report
            .as_ref()
            .map(|r| r.machines.as_slice())
            .unwrap_or(&[])
    }

    pub fn captures_keys(&self) -> bool {
        false
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if jobs.running(Purpose::Machines).is_some() {
            return Vec::new();
        }
        if let Some(cursor) = list::moved(key.code, self.cursor, self.machines().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        if key.code == KeyCode::Char('r') {
            self.note = None;
            return vec![Effect::Run(Purpose::Machines, Request::VmsList)];
        }
        Vec::new()
    }

    pub fn finished(&mut self, purpose: Purpose, outcome: Result<Response, String>) -> Vec<Effect> {
        match (purpose, outcome) {
            (Purpose::Machines, Ok(Response::VirtualMachines(report))) => {
                self.cursor = self.cursor.min(report.machines.len().saturating_sub(1));
                self.report = Some(report);
            }
            (_, Err(err)) => self.note = Some(err),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![("↑↓", tr("Move")), ("r", tr("Refresh"))]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area] =
            Layout::vertical([Constraint::Length(3), Constraint::Min(4)]).areas(area);
        let Some(report) = &self.report else {
            let text = if jobs.running(Purpose::Machines).is_some() {
                tr("Reading…")
            } else {
                ""
            };
            frame.render_widget(Paragraph::new(Line::styled(text, style::muted())), top);
            return;
        };
        let mut lines = vec![Line::from(vec![
            Span::styled(
                trf("{n} machines", &[("n", &report.machines.len().to_string())]),
                style::heading(),
            ),
            Span::raw(format!(" · {} ", tr("Space they take"))),
            Span::styled(bytes(report.bytes), style::size()),
        ])];
        for note in &report.notes {
            lines.push(Line::styled(tr(note), style::error()));
        }
        if let Some(err) = &self.note {
            lines.push(Line::styled(err.clone(), style::error()));
        }
        if let Some(machine) = self.machines().get(self.cursor) {
            lines.push(Line::styled(
                machine.folder.display().to_string(),
                style::muted(),
            ));
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), top);
        if report.machines.is_empty() {
            frame.render_widget(
                Paragraph::new(tr("No virtual machines were found on this computer."))
                    .block(Block::bordered()),
                table_area,
            );
            return;
        }
        let rows = report.machines.iter().map(|m| {
            Row::new(vec![
                Line::from(m.name.clone()),
                Line::styled(tr(m.kind.label()), style::muted()),
                Line::styled(format!("{:>10}", bytes(m.bytes)), style::size()),
                Line::styled(
                    m.last_used.map(local_date).unwrap_or_default(),
                    style::muted(),
                ),
            ])
        });
        let table = Table::new(
            rows,
            [
                Constraint::Fill(2),
                Constraint::Length(18),
                Constraint::Length(10),
                Constraint::Length(12),
            ],
        )
        .row_highlight_style(style::selected())
        .block(Block::bordered().title(Span::styled(tr("Virtual machines"), style::heading())));
        let mut state = TableState::default().with_selected(Some(self.cursor));
        list::render(frame, table, table_area, &mut state, 0);
    }
}
