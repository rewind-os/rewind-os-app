//! Windows: settings that make Windows lighter (ads, tracking and extras), each turned off or
//! back on with Space, the recommended ones all at once after a confirmation; and the
//! preinstalled Store apps, picked with Space and removed after a confirmation (the Store
//! installs them again).

use crate::app::Effect;
use crate::dialog;
use crate::jobs::{Jobs, Purpose};
use crate::list;
use crate::style;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Row, Table, TableState, Wrap};
use rewind_os_engine::apps::StoreApp;
use rewind_os_engine::tweaks::{Group, State as TweakState, TweakStatus};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};
use std::collections::BTreeSet;

/// What is being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    Recommended,
    RemoveApps,
}

#[derive(Default)]
pub struct State {
    pub tweaks: Option<Vec<TweakStatus>>,
    pub apps: Option<Vec<StoreApp>>,
    /// The apps picked for removal, by package name.
    pub picked: BTreeSet<String>,
    pub cursor: usize,
    pub asking: Option<Question>,
    /// Settings still to change, one request at a time.
    pub queue: Vec<(String, bool)>,
    /// What the last action said, and whether it is an error.
    pub note: Option<(Vec<String>, bool)>,
    pub elevated: bool,
    failures: Vec<String>,
    started: bool,
}

/// One row: a setting or an app.
enum Item<'a> {
    Tweak(&'a TweakStatus),
    App(&'a StoreApp),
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
        let mut effects = vec![Effect::Run(Purpose::Tweaks, Request::TweaksList)];
        if rewind_os_engine::tool("apps.list").is_some_and(|t| t.available()) {
            effects.push(Effect::Run(Purpose::Apps, Request::AppsList));
        }
        effects
    }

    /// The settings by group, then the apps.
    fn items(&self) -> Vec<Item<'_>> {
        let mut items = Vec::new();
        if let Some(tweaks) = &self.tweaks {
            for group in Group::ALL {
                items.extend(
                    tweaks
                        .iter()
                        .filter(|s| s.tweak.group == group)
                        .map(Item::Tweak),
                );
            }
        }
        items.extend(self.apps.iter().flatten().map(Item::App));
        items
    }

    fn usable(&self, s: &TweakStatus) -> bool {
        !s.needs_admin || self.elevated
    }

    /// The recommended settings still on that this run of the app may change.
    pub fn pending(&self) -> Vec<&TweakStatus> {
        self.tweaks
            .iter()
            .flatten()
            .filter(|s| s.tweak.recommended && s.state != TweakState::Applied && self.usable(s))
            .collect()
    }

    fn busy(&self, jobs: &Jobs) -> bool {
        !self.queue.is_empty()
            || [Purpose::TweakSet, Purpose::AppsRemove, Purpose::Tweaks]
                .iter()
                .any(|p| jobs.running(*p).is_some())
    }

    /// Starts the first change in the queue.
    fn next(&mut self) -> Vec<Effect> {
        match self.queue.pop() {
            Some((id, applied)) => vec![Effect::Run(
                Purpose::TweakSet,
                Request::TweakSet { id, applied },
            )],
            None => {
                let mut effects = Vec::new();
                if !self.failures.is_empty() {
                    self.note = Some((std::mem::take(&mut self.failures), true));
                }
                // Read again, to show how each setting is now.
                effects.push(Effect::Run(Purpose::Tweaks, Request::TweaksList));
                effects
            }
        }
    }

    fn change(&mut self, mut changes: Vec<(String, bool)>) -> Vec<Effect> {
        changes.reverse();
        self.queue = changes;
        self.note = None;
        self.next()
    }

    pub fn captures_keys(&self) -> bool {
        self.asking.is_some()
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(question) = self.asking {
            return match dialog::answer(key) {
                Some(true) => {
                    self.asking = None;
                    match question {
                        Question::Recommended => {
                            let changes = self
                                .pending()
                                .iter()
                                .map(|s| (s.tweak.id.to_owned(), true))
                                .collect();
                            self.change(changes)
                        }
                        Question::RemoveApps => {
                            self.note = None;
                            let ids = self.picked.iter().cloned().collect();
                            vec![Effect::Run(
                                Purpose::AppsRemove,
                                Request::AppsRemove { ids },
                            )]
                        }
                    }
                }
                Some(false) => {
                    self.asking = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        let len = self.items().len();
        if let Some(cursor) = list::moved(key.code, self.cursor, len) {
            self.cursor = cursor;
            return Vec::new();
        }
        if self.busy(jobs) {
            return Vec::new();
        }
        match key.code {
            KeyCode::Char(' ') => {
                let (tweak, app) = match self.items().get(self.cursor) {
                    Some(Item::Tweak(s)) => (Some((*s).clone()), None),
                    Some(Item::App(a)) => (None, Some(a.id.clone())),
                    None => (None, None),
                };
                if let Some(s) = tweak {
                    if !self.usable(&s) {
                        self.note = Some((
                            vec![tr("This needs administrator rights. Start Rewind OS as administrator.").to_owned()],
                            true,
                        ));
                        return Vec::new();
                    }
                    // Undone with the same key, so it acts at once, as in the app.
                    let apply = s.state != TweakState::Applied;
                    return self.change(vec![(s.tweak.id.to_owned(), apply)]);
                }
                if let Some(id) = app
                    && !self.picked.remove(&id)
                {
                    self.picked.insert(id);
                }
                Vec::new()
            }
            KeyCode::Char('a') => {
                if self.pending().is_empty() {
                    self.note = Some((
                        vec![tr("Every recommended setting is already off.").to_owned()],
                        false,
                    ));
                } else {
                    self.asking = Some(Question::Recommended);
                }
                Vec::new()
            }
            KeyCode::Char('s') => {
                self.picked = self
                    .apps
                    .iter()
                    .flatten()
                    .filter(|a| a.recommended)
                    .map(|a| a.id.clone())
                    .collect();
                Vec::new()
            }
            KeyCode::Char('x') | KeyCode::Delete => {
                if self.picked.is_empty() {
                    self.note = Some((vec![tr("Pick apps with Space first.").to_owned()], true));
                } else {
                    self.asking = Some(Question::RemoveApps);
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
            (Purpose::Tweaks, Ok(Response::Tweaks(list))) => self.tweaks = Some(list),
            (Purpose::Apps, Ok(Response::Apps(apps))) => {
                self.picked.retain(|id| apps.iter().any(|a| &a.id == id));
                self.apps = Some(apps);
            }
            (Purpose::TweakSet, outcome) => {
                if let Err(err) = outcome {
                    self.failures.push(err);
                }
                return self.next();
            }
            (Purpose::AppsRemove, Ok(Response::AppsRemoved(results))) => {
                let removed = results.iter().filter(|r| r.error.is_none()).count();
                let mut lines = vec![trf(
                    "Removed {n} apps. They can be installed again from the Microsoft Store.",
                    &[("n", &removed.to_string())],
                )];
                lines.extend(
                    results
                        .iter()
                        .filter_map(|r| r.error.as_ref().map(|e| format!("{}: {e}", r.id))),
                );
                let failed = lines.len() > 1;
                self.note = Some((lines, failed));
                self.picked.clear();
                return vec![Effect::Run(Purpose::Apps, Request::AppsList)];
            }
            (_, Err(err)) => self.note = Some((vec![err], true)),
            _ => {}
        }
        let len = self.items().len();
        self.cursor = self.cursor.min(len.saturating_sub(1));
        Vec::new()
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if let Some(question) = self.asking {
            let yes = match question {
                Question::Recommended => tr("Apply"),
                Question::RemoveApps => tr("Remove"),
            };
            return vec![("y", yes), ("n", tr("Cancel"))];
        }
        let mut hints = vec![
            ("↑↓", tr("Move")),
            ("Space", tr("Turn off or undo; pick an app")),
            ("a", tr("Apply recommended")),
        ];
        if self.apps.as_ref().is_some_and(|a| !a.is_empty()) {
            hints.extend([("s", tr("Select suggested")), ("x", tr("Remove"))]);
        }
        hints.push(("r", tr("Check again")));
        hints
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let [top, table_area, detail] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(5),
            Constraint::Length(5),
        ])
        .areas(area);

        let tweaks = self.tweaks.as_deref().unwrap_or_default();
        let applied = tweaks
            .iter()
            .filter(|s| s.state == TweakState::Applied)
            .count();
        let mut lines = vec![Line::from(vec![
            Span::styled(
                trf(
                    "{done} of {n} turned off",
                    &[
                        ("done", &applied.to_string()),
                        ("n", &tweaks.len().to_string()),
                    ],
                ),
                style::heading(),
            ),
            Span::styled(
                format!(
                    " · {}",
                    trf(
                        "Apply {n} recommended",
                        &[("n", &self.pending().len().to_string())]
                    )
                ),
                style::muted(),
            ),
            Span::styled(
                format!(
                    " · {}",
                    trf("Remove {n} apps…", &[("n", &self.picked.len().to_string())])
                ),
                style::muted(),
            ),
        ])];
        if !self.elevated && tweaks.iter().any(|s| s.needs_admin) {
            lines.push(Line::styled(
                tr("Some of this needs administrator rights."),
                style::warn(),
            ));
        }
        frame.render_widget(Paragraph::new(lines), top);

        let items = self.items();
        let rows = items.iter().map(|item| match item {
            Item::Tweak(s) => {
                let (state, state_style) = match s.state {
                    TweakState::Applied => (tr("Turned off"), style::good()),
                    TweakState::Partial => (tr("Partly"), style::warn()),
                    TweakState::Default => (tr("On"), style::muted()),
                };
                let name_style = if self.usable(s) {
                    Style::new()
                } else {
                    style::muted()
                };
                let mut tags = vec![Span::styled(tr(s.tweak.group.label()), style::muted())];
                if s.tweak.recommended {
                    tags.push(Span::raw(" · "));
                    tags.push(Span::styled(tr("Recommended"), style::size()));
                }
                if !self.usable(s) {
                    tags.push(Span::raw(" · "));
                    tags.push(Span::styled(tr("Needs administrator"), style::warn()));
                }
                Row::new(vec![
                    Line::styled(state, state_style),
                    Line::styled(tr(s.tweak.name), name_style),
                    Line::from(tags),
                ])
            }
            Item::App(a) => {
                let mark = if self.picked.contains(&a.id) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let mut tags = vec![Span::styled(tr("Preinstalled apps"), style::muted())];
                if a.recommended {
                    tags.push(Span::raw(" · "));
                    tags.push(Span::styled(tr("Suggested"), style::size()));
                }
                Row::new(vec![
                    Line::from(mark),
                    Line::from(tr(a.name)),
                    Line::from(tags),
                ])
            }
        });
        let table = Table::new(
            rows,
            [
                Constraint::Length(12),
                Constraint::Fill(3),
                Constraint::Fill(2),
            ],
        )
        .row_highlight_style(style::selected())
        .block(Block::bordered().title(Span::styled(tr("Make Windows lighter"), style::heading())));
        let mut state = TableState::default().with_selected(Some(self.cursor));
        list::render(frame, table, table_area, &mut state, 0);

        let mut text: Vec<Line> = Vec::new();
        if self.busy(jobs) {
            let what = if jobs.running(Purpose::AppsRemove).is_some() {
                tr("Removing…")
            } else {
                tr("Applying…")
            };
            text.push(Line::styled(what, style::muted()));
        } else if let Some((lines, error)) = &self.note {
            let s = if *error {
                style::error()
            } else {
                style::good()
            };
            text.extend(lines.iter().map(|l| Line::styled(l.clone(), s)));
        } else {
            match items.get(self.cursor) {
                Some(Item::Tweak(s)) => {
                    text.push(Line::from(tr(s.tweak.description)));
                    text.push(Line::styled(tr(s.tweak.takes.label()), style::muted()));
                }
                Some(Item::App(a)) => {
                    text.push(Line::from(a.id.clone()));
                    text.push(Line::styled(
                        tr("Removed for your account only. Any of them can be installed again from the Microsoft Store."),
                        style::muted(),
                    ));
                }
                None if jobs.running(Purpose::Tweaks).is_some() => {
                    text.push(Line::styled(tr("Reading…"), style::muted()));
                }
                None => {}
            }
        }
        frame.render_widget(
            Paragraph::new(text)
                .wrap(Wrap { trim: true })
                .block(Block::bordered()),
            detail,
        );

        match self.asking {
            Some(Question::Recommended) => {
                let mut body = vec![Line::from(tr(
                    "These settings will be turned off. You can undo each one here at any time.",
                ))];
                body.extend(
                    self.pending()
                        .iter()
                        .map(|s| Line::raw(format!("• {}", tr(s.tweak.name)))),
                );
                dialog::confirm(
                    frame,
                    area,
                    tr("Apply the recommended settings?"),
                    body,
                    tr("Apply"),
                );
            }
            Some(Question::RemoveApps) => {
                let mut body = vec![Line::from(tr(
                    "These apps will be removed for your account. You can install any of them again from the Microsoft Store.",
                ))];
                body.extend(
                    self.apps
                        .iter()
                        .flatten()
                        .filter(|a| self.picked.contains(&a.id))
                        .map(|a| Line::raw(format!("• {}", tr(a.name)))),
                );
                dialog::confirm(frame, area, tr("Remove these apps?"), body, tr("Remove"));
            }
            None => {}
        }
    }
}
