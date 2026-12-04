//! Speed: the power plan, switched with a key (switching back undoes it), and how long the
//! computer takes to start with what slowed it down.

use crate::app::Effect;
use crate::jobs::{Jobs, Purpose};
use crate::list;
use crate::style;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Table, TableState, Wrap};
use rewind_os_engine::boot;
use rewind_os_engine::format::{count, duration_ms, local_date};
use rewind_os_engine::power::{self, Plan};
use rewind_os_engine::{Os, Request, Response};
use rewind_os_i18n::{tr, trf};

/// Starts shown as bars.
const SHOWN_BOOTS: usize = 8;

#[derive(Default)]
pub struct State {
    pub power: Option<Result<power::Report, String>>,
    pub boot: Option<Result<boot::Report, String>>,
    /// The plan under the cursor.
    pub cursor: usize,
    /// What the last action said, and whether it is an error.
    pub note: Option<(String, bool)>,
    pub elevated: bool,
    started: bool,
}

fn tool(id: &str) -> bool {
    rewind_os_engine::tool(id).is_some_and(|t| t.available())
}

/// A plan's name: the system's own for a custom plan, ours for the known ones.
fn plan_name(plan: &Plan) -> String {
    if plan.kind == power::Kind::Custom {
        plan.name.clone()
    } else {
        tr(plan.kind.label()).to_owned()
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

    /// Windows keeps its record of starts where only administrators can read it.
    fn boot_readable(&self) -> bool {
        tool("boot.report") && (Os::current() != Os::Windows || self.elevated)
    }

    fn load(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        if tool("power.list") {
            effects.push(Effect::Run(Purpose::Power, Request::PowerList));
        }
        if self.boot_readable() {
            effects.push(Effect::Run(Purpose::Boot, Request::BootReport));
        }
        effects
    }

    fn plans(&self) -> &[Plan] {
        match &self.power {
            Some(Ok(report)) => &report.plans,
            _ => &[],
        }
    }

    pub fn captures_keys(&self) -> bool {
        false
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(cursor) = list::moved(key.code, self.cursor, self.plans().len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        let busy = jobs.running(Purpose::PowerSet).is_some();
        match key.code {
            KeyCode::Enter | KeyCode::Char(' ') if !busy => match self.plans().get(self.cursor) {
                Some(plan) if !plan.active => {
                    let id = plan.id.clone();
                    self.note = None;
                    vec![Effect::Run(Purpose::PowerSet, Request::PowerSet { id })]
                }
                _ => Vec::new(),
            },
            KeyCode::Char('s') if tool("power.settings") => {
                vec![Effect::Run(Purpose::PowerSet, Request::PowerSettings)]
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
            (Purpose::Power, Ok(Response::Power(report))) => {
                // The cursor starts on the plan in use.
                if self.power.is_none() {
                    self.cursor = report.plans.iter().position(|p| p.active).unwrap_or(0);
                }
                self.cursor = self.cursor.min(report.plans.len().saturating_sub(1));
                self.power = Some(Ok(report));
            }
            (Purpose::Power, Err(err)) => self.power = Some(Err(err)),
            (Purpose::Boot, Ok(Response::Boot(report))) => self.boot = Some(Ok(report)),
            (Purpose::Boot, Err(err)) => self.boot = Some(Err(err)),
            (Purpose::PowerSet, Ok(Response::Done(message))) => {
                self.note = Some((tr(message).to_owned(), false));
                // Read the plans again, to show the one in use now.
                return vec![Effect::Run(Purpose::Power, Request::PowerList)];
            }
            (Purpose::PowerSet, Err(err)) => self.note = Some((err, true)),
            _ => {}
        }
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let mut hints = Vec::new();
        if !self.plans().is_empty() {
            hints.extend([("↑↓", tr("Move")), ("Enter", tr("Use this plan"))]);
        }
        if tool("power.settings") {
            hints.push(("s", tr("Change in Settings")));
        }
        hints.push(("r", tr("Check again")));
        hints
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let power_height = match &self.power {
            _ if !tool("power.list") => 0,
            Some(Ok(report)) => {
                let plans = u16::try_from(report.plans.len()).unwrap_or(4);
                let mode = if report.mode_plugged_in.is_some() {
                    2
                } else {
                    0
                };
                plans + mode + 4
            }
            Some(Err(_)) | None => 4,
        };
        let [power_area, boot_area] =
            Layout::vertical([Constraint::Length(power_height), Constraint::Min(6)]).areas(area);
        if power_height > 0 {
            self.draw_power(frame, power_area, jobs);
        }
        self.draw_boot(frame, boot_area, jobs);
    }

    fn draw_power(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let block = Block::bordered().title(Span::styled(tr("Power plan"), style::heading()));
        let report = match &self.power {
            Some(Ok(report)) => report,
            Some(Err(err)) => {
                frame.render_widget(
                    Paragraph::new(Line::styled(err.clone(), style::muted()))
                        .wrap(Wrap { trim: true })
                        .block(block),
                    area,
                );
                return;
            }
            None => {
                frame.render_widget(
                    Paragraph::new(Line::styled(tr("Reading…"), style::muted())).block(block),
                    area,
                );
                return;
            }
        };
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = u16::try_from(report.plans.len()).unwrap_or(4);
        let [about, table_area, below] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(rows),
            Constraint::Min(0),
        ])
        .areas(inner);
        frame.render_widget(
            Paragraph::new(Line::styled(
                tr("How much the system favours speed over saving energy."),
                style::muted(),
            )),
            about,
        );
        let table = Table::new(
            report.plans.iter().map(|plan| {
                let (mark, mark_style) = if plan.active {
                    (tr("In use"), style::good())
                } else {
                    ("", Style::new())
                };
                Row::new(vec![
                    Line::styled(mark, mark_style),
                    Line::from(plan_name(plan)),
                    Line::styled(
                        plan.degraded
                            .as_ref()
                            .map(|why| {
                                trf(
                                    "The system holds this plan back right now: {reason}",
                                    &[("reason", why)],
                                )
                            })
                            .unwrap_or_default(),
                        style::warn(),
                    ),
                ])
            }),
            [
                Constraint::Length(10),
                Constraint::Fill(2),
                Constraint::Fill(3),
            ],
        )
        .row_highlight_style(style::selected());
        let mut state = TableState::default().with_selected(Some(self.cursor));
        list::render(frame, table, table_area, &mut state, 0);

        let mut lines = Vec::new();
        if jobs.running(Purpose::PowerSet).is_some() {
            lines.push(Line::styled(tr("Switching…"), style::muted()));
        } else if let Some((text, error)) = &self.note {
            let s = if *error {
                style::error()
            } else {
                style::good()
            };
            lines.push(Line::styled(text.clone(), s));
        }
        if let Some(plugged) = report.mode_plugged_in {
            let mut line = trf(
                "Power mode: {mode} when plugged in",
                &[("mode", tr(plugged.label()))],
            );
            if let Some(battery) = report.mode_on_battery {
                line.push_str(&format!(
                    ", {}",
                    trf("{mode} on battery", &[("mode", tr(battery.label()))])
                ));
            }
            lines.push(Line::raw(line));
            if report.plans.len() <= 1 && Os::current() == Os::Windows {
                lines.push(Line::styled(
                    tr("This computer has one power plan; Windows' power mode decides how fast it runs."),
                    style::muted(),
                ));
            }
        }
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), below);
    }

    fn draw_boot(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let block = Block::bordered().title(Span::styled(tr("Start"), style::heading()));
        let message = |text: String| Paragraph::new(text).wrap(Wrap { trim: true });
        if !tool("boot.report") {
            frame.render_widget(message(tr(boot::NO_SYSTEMD).to_owned()).block(block), area);
            return;
        }
        if !self.boot_readable() {
            frame.render_widget(
                message(
                    tr("Windows records how long each start took and what slowed it down, but only administrators can read that record.")
                        .to_owned(),
                )
                .block(block),
                area,
            );
            return;
        }
        let report = match &self.boot {
            Some(Ok(report)) => report,
            Some(Err(err)) => {
                frame.render_widget(message(err.clone()).block(block), area);
                return;
            }
            None => {
                let text = if jobs.running(Purpose::Boot).is_some() {
                    tr("Reading…")
                } else {
                    ""
                };
                frame.render_widget(message(text.to_owned()).block(block), area);
                return;
            }
        };
        let Some(last) = report.boots.first() else {
            frame.render_widget(
                message(tr("The system has no record of its starts yet.").to_owned()).block(block),
                area,
            );
            return;
        };

        let recent = report.boots.len().min(SHOWN_BOOTS);
        let recent_height = if recent > 1 {
            u16::try_from(recent).unwrap_or(0) + 2
        } else {
            0
        };
        let figure_lines = figure_lines(report, last);
        let figures_height = u16::try_from(figure_lines.len()).unwrap_or(3) + 2;
        let [figures, bars, slow_area] = Layout::vertical([
            Constraint::Length(figures_height),
            Constraint::Length(recent_height),
            Constraint::Min(3),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(figure_lines)
                .wrap(Wrap { trim: true })
                .block(block),
            figures,
        );
        if recent > 1 {
            draw_recent(frame, bars, report);
        }
        draw_slow(frame, slow_area, report);
    }
}

/// The last start, until the desktop, and the average of the recorded starts.
fn figure_lines(report: &boot::Report, last: &boot::Boot) -> Vec<Line<'static>> {
    let date = last.at.map(local_date).unwrap_or_default();
    let mut lines = vec![Line::from(vec![
        Span::styled(format!("{}: ", tr("Last start")), style::muted()),
        Span::styled(duration_ms(last.total_ms), style::heading()),
        Span::styled(format!("  {date}"), style::muted()),
    ])];
    if let Some(desktop) = last.desktop_ms {
        lines.push(Line::from(vec![
            Span::styled(
                format!("{}: ", tr("Until the desktop was ready")),
                style::muted(),
            ),
            Span::raw(duration_ms(desktop)),
        ]));
        // On a line of its own: the box is as tall as its lines, so a wrapped one would be cut.
        lines.push(Line::styled(
            tr("The rest happens while you can already work"),
            style::muted(),
        ));
    }
    if report.boots.len() > 1 {
        let average =
            report.boots.iter().map(|b| b.total_ms).sum::<u64>() / report.boots.len() as u64;
        lines.push(Line::from(vec![
            Span::styled(format!("{}: ", tr("Average start")), style::muted()),
            Span::raw(duration_ms(average)),
            Span::styled(
                format!(
                    "  {}",
                    trf(
                        "of the last {n} starts",
                        &[("n", &count(report.boots.len() as u64))]
                    )
                ),
                style::muted(),
            ),
        ]));
    }
    lines
}

/// The last starts as bars, newest first.
fn draw_recent(frame: &mut Frame, area: Rect, report: &boot::Report) {
    let longest = report
        .boots
        .iter()
        .map(|b| b.total_ms)
        .max()
        .unwrap_or(1)
        .max(1);
    let width = usize::from(area.width.saturating_sub(30)).max(4);
    let lines: Vec<Line> = report
        .boots
        .iter()
        .take(SHOWN_BOOTS)
        .map(|b| {
            Line::from(vec![
                Span::styled(
                    format!("{:<12}", b.at.map(local_date).unwrap_or_default()),
                    style::muted(),
                ),
                Span::raw(format!("{:>10}  ", duration_ms(b.total_ms))),
                Span::styled(
                    style::bar(b.total_ms as f64 / longest as f64, width),
                    style::size(),
                ),
            ])
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines)
            .block(Block::bordered().title(Span::styled(tr("Recent starts"), style::heading()))),
        area,
    );
}

/// What made starts slower, largest delay first.
fn draw_slow(frame: &mut Frame, area: Rect, report: &boot::Report) {
    let title = if report.history {
        tr("What made starts slower than usual")
    } else {
        tr("What took longest to start since the last start")
    };
    let rows = report.slow.iter().map(|slow| {
        let delay = if report.history {
            trf("+{time}", &[("time", &duration_ms(slow.delay_ms))])
        } else {
            duration_ms(slow.delay_ms)
        };
        let mut about = Vec::new();
        if slow.file != slow.name {
            about.push(slow.file.clone());
        }
        if report.history {
            about.push(trf(
                "slowed {n} starts",
                &[("n", &count(u64::from(slow.times)))],
            ));
        }
        Row::new(vec![
            Line::styled(delay, style::heading()),
            Line::styled(tr(slow.kind.label()), style::muted()),
            Line::from(slow.name.clone()),
            Line::styled(about.join(" · "), style::muted()),
        ])
    });
    let table = Table::new(
        rows,
        [
            Constraint::Length(10),
            Constraint::Length(12),
            Constraint::Fill(2),
            Constraint::Fill(3),
        ],
    )
    .block(Block::bordered().title(Span::styled(title, style::heading())));
    frame.render_widget(table, area);
}
