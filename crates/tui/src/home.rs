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
    /// What putting files back or updating said, and whether it is an error.
    pub note: Option<(String, bool)>,
    /// Whether a newer version is out, and how this copy takes it.
    pub update: Option<rewind_os_engine::update::Status>,
    /// Updating is waiting for an answer.
    pub confirming_update: bool,
}

/// Entries of the activity record shown on Home.
const SHOWN_ACTIVITY: usize = 5;

impl State {
    pub fn load(&mut self) -> Vec<Effect> {
        vec![
            Effect::Run(Purpose::Overview, Request::SystemOverview),
            Effect::Run(Purpose::Recommendations, Request::Recommendations),
            Effect::Run(Purpose::Activity, Request::ActivityList),
            // Remembered when offline; asks GitHub only if the check at start is on.
            Effect::Run(Purpose::UpdateCheck, Request::UpdateCheck { now: false }),
        ]
    }

    /// The newer version this copy can install itself, when one is out.
    fn installable(&self) -> Option<&str> {
        let status = self.update.as_ref().filter(|s| s.newer)?;
        (status.way != rewind_os_engine::update::Way::Manual)
            .then(|| status.latest.as_ref().map(|l| l.version.as_str()))
            .flatten()
    }

    pub fn captures_keys(&self) -> bool {
        self.confirming_update
    }

    pub fn key(&mut self, key: KeyEvent) -> Vec<Effect> {
        if self.confirming_update {
            return match crate::dialog::answer(key) {
                Some(true) => {
                    self.confirming_update = false;
                    self.note = None;
                    // The terminal interface does not start itself again: it says so instead.
                    vec![Effect::Run(
                        Purpose::UpdateInstall,
                        Request::UpdateInstall { restart: false },
                    )]
                }
                Some(false) => {
                    self.confirming_update = false;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        match key.code {
            KeyCode::Char('U') if self.installable().is_some() => {
                self.confirming_update = true;
                Vec::new()
            }
            KeyCode::Char('r') => self.load(),
            KeyCode::Char(c @ ('x' | 'X')) => {
                use rewind_os_engine::report::{Format, Source};
                self.note = None;
                let format = if c == 'x' { Format::Html } else { Format::Csv };
                crate::scan::report(
                    Purpose::ActivityReport,
                    Source::Activity,
                    "rewind-os-activity",
                    format,
                )
            }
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
            (Purpose::UpdateCheck, Ok(Response::Update(status))) => self.update = Some(status),
            // Offline, or the check failed: Home only leaves the notice out.
            (Purpose::UpdateCheck, Err(_)) => {}
            (Purpose::UpdateInstall, Ok(Response::UpdateInstalled(done))) => {
                use rewind_os_engine::update::Way;
                let text = match done.way {
                    Way::Installer => trf(
                        "The installer of Rewind OS {version} was started. Quit with q so it can replace the programs.",
                        &[("version", &done.version)],
                    ),
                    _ => trf(
                        "Rewind OS {version} is installed. Quit with q and start it again to use it.",
                        &[("version", &done.version)],
                    ),
                };
                self.note = Some((text, false));
                if let Some(status) = &mut self.update {
                    status.newer = false;
                }
            }
            (Purpose::UpdateInstall, Err(err)) => {
                self.note = Some((
                    trf("The update was not installed: {error}", &[("error", &err)]),
                    true,
                ));
            }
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
            (Purpose::ActivityReport, outcome) => self.note = crate::scan::report_note(outcome),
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
        if self.confirming_update {
            return vec![("y", tr("Update")), ("n", tr("Cancel"))];
        }
        let mut hints = vec![("r", tr("Refresh")), ("x/X", tr("Report (HTML/CSV)"))];
        if self.installable().is_some() {
            hints.push(("U", tr("Update")));
        }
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
                let mut computer = block("This computer");
                // A newer version, in the corner of the first box: what it is and how to take it.
                if let Some(status) = self.update.as_ref().filter(|s| s.newer)
                    && let Some(latest) = &status.latest
                {
                    let text = if jobs.running(Purpose::UpdateInstall).is_some() {
                        tr("Updating…").to_owned()
                    } else if self.installable().is_some() {
                        trf(
                            "New version {version} · U to update",
                            &[("version", &latest.version)],
                        )
                    } else {
                        trf("New version {version}", &[("version", &latest.version)])
                    };
                    computer = computer.title_top(
                        Line::from(Span::styled(format!(" {text} "), style::size()))
                            .right_aligned(),
                    );
                }
                frame.render_widget(Paragraph::new(line).block(computer), system);
                let space = |d: &rewind_os_engine::system::Drive| {
                    trf(
                        "{free} free of {total}",
                        &[("free", &bytes(d.available)), ("total", &bytes(d.total))],
                    )
                };
                // The free space whole; the drive's name and the trend share what is left.
                let space_width = o
                    .drives
                    .iter()
                    .map(|d| u16::try_from(space(d).chars().count()).unwrap_or(u16::MAX))
                    .max()
                    .unwrap_or(0);
                let has_trend = o
                    .drives
                    .iter()
                    .any(|d| o.trend(&d.mount).and_then(trend_text).is_some());
                // What the other columns leave, shared two to three with the trend when a
                // drive has one; a long mount point keeps its end.
                let rest = usize::from(
                    drives_area
                        .width
                        .saturating_sub(2 + 8 + 20 + 5 + 5)
                        .saturating_sub(space_width),
                );
                let mount_room = if has_trend { rest * 2 / 5 } else { rest };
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
                        Line::from(crate::list::ellipsis_start(
                            &d.mount.display().to_string(),
                            mount_room,
                        )),
                        Line::from(Span::styled(d.file_system.clone(), style::muted())),
                        Line::from(Span::styled(style::bar(share, 20), bar_style)),
                        Line::from(Span::styled(format!("{:>3.0} %", share * 100.0), bar_style)),
                        Line::from(space(d)),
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
                        Constraint::Length(u16::try_from(mount_room).unwrap_or(u16::MAX)),
                        Constraint::Length(8),
                        Constraint::Length(20),
                        Constraint::Length(5),
                        Constraint::Length(space_width),
                        // The trend only takes room when a drive has one.
                        if has_trend {
                            Constraint::Fill(3)
                        } else {
                            Constraint::Length(0)
                        },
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
        if self.confirming_update
            && let Some(version) = self.installable()
        {
            let way = self.update.as_ref().map(|s| s.way);
            let body = match way {
                Some(rewind_os_engine::update::Way::PackageManager) => tr(
                    "The system's package manager updates Rewind OS, and only Rewind OS, from the signed repository it was installed from. It asks for your password.",
                ),
                _ => tr(
                    "Rewind OS downloads the new version from GitHub, checks that the Rewind OS project signed it, and installs it. If anything fails, this version stays.",
                ),
            };
            crate::dialog::confirm(
                frame,
                area,
                &trf("Update Rewind OS to {version}?", &[("version", version)]),
                vec![Line::from(body)],
                tr("Update"),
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
