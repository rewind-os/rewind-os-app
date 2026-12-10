//! Maintenance: the system's own tools, as a list of actions. Measuring runs at once; what
//! deletes or changes the system asks first. Only the actions of this system are listed.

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
use rewind_os_engine::{AdminNeed, Request, Response};
use rewind_os_i18n::{tr, trf};

/// One action of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    JournalUsage,
    JournalVacuum,
    KernelsList,
    KernelsClean,
    SnapsList,
    SnapsClean,
    FlatpakList,
    FlatpakClean,
    DockerReport,
    DockerClean,
    UpgradeReport,
    UpgradeSettings,
    SnapshotsList,
    SnapshotsClean,
    ComponentStore,
    ComponentCleanup,
    RestoreList,
    RestoreClean,
    DriversList,
    DriversClean,
    HibernationOff,
    HibernationOn,
    CompactOsStatus,
    CompactOsOn,
    CompactOsOff,
    ReservedStorageStatus,
    ReservedStorageOff,
    ReservedStorageOn,
}

impl Action {
    const ALL: [Action; 28] = [
        Action::JournalUsage,
        Action::JournalVacuum,
        Action::KernelsList,
        Action::KernelsClean,
        Action::SnapsList,
        Action::SnapsClean,
        Action::FlatpakList,
        Action::FlatpakClean,
        Action::DockerReport,
        Action::DockerClean,
        Action::UpgradeReport,
        Action::UpgradeSettings,
        Action::SnapshotsList,
        Action::SnapshotsClean,
        Action::ComponentStore,
        Action::ComponentCleanup,
        Action::RestoreList,
        Action::RestoreClean,
        Action::DriversList,
        Action::DriversClean,
        Action::HibernationOff,
        Action::HibernationOn,
        Action::CompactOsStatus,
        Action::CompactOsOn,
        Action::CompactOsOff,
        Action::ReservedStorageStatus,
        Action::ReservedStorageOff,
        Action::ReservedStorageOn,
    ];

    pub fn request(self) -> Request {
        match self {
            Action::JournalUsage => Request::JournalUsage,
            Action::JournalVacuum => Request::JournalVacuum,
            Action::KernelsList => Request::KernelsList,
            Action::KernelsClean => Request::KernelsClean {
                releases: Vec::new(),
            },
            Action::FlatpakList => Request::FlatpakList,
            Action::FlatpakClean => Request::FlatpakClean {
                runtimes: Vec::new(),
            },
            Action::SnapsList => Request::SnapsList,
            Action::SnapsClean => Request::SnapsClean {
                revisions: Vec::new(),
            },
            Action::DockerReport => Request::DockerReport,
            Action::DockerClean => Request::DockerClean,
            Action::UpgradeReport => Request::UpgradeReport,
            Action::UpgradeSettings => Request::UpgradeSettings,
            Action::SnapshotsList => Request::SnapshotsList,
            Action::SnapshotsClean => Request::SnapshotsClean,
            Action::ComponentStore => Request::AnalyzeComponentStore,
            Action::ComponentCleanup => Request::ComponentCleanup,
            Action::RestoreList => Request::RestoreList,
            Action::RestoreClean => Request::RestoreClean,
            Action::DriversList => Request::DriversList,
            Action::DriversClean => Request::DriversClean {
                packages: Vec::new(),
            },
            Action::HibernationOff => Request::Hibernation { enabled: false },
            Action::HibernationOn => Request::Hibernation { enabled: true },
            Action::CompactOsStatus => Request::CompactOsStatus,
            Action::CompactOsOn => Request::CompactOsSet { on: true },
            Action::CompactOsOff => Request::CompactOsSet { on: false },
            Action::ReservedStorageStatus => Request::ReservedStorageStatus,
            Action::ReservedStorageOff => Request::ReservedStorageSet { on: false },
            Action::ReservedStorageOn => Request::ReservedStorageSet { on: true },
        }
    }

    /// The tool it belongs to and what it does.
    fn group(self) -> &'static str {
        match self {
            Action::JournalUsage | Action::JournalVacuum => tr("System journal"),
            Action::KernelsList | Action::KernelsClean => tr("Old kernels"),
            Action::SnapsList | Action::SnapsClean => tr("Old Snap revisions"),
            Action::FlatpakList | Action::FlatpakClean => tr("Unused Flatpak runtimes"),
            Action::DockerReport | Action::DockerClean => tr("Docker"),
            Action::UpgradeReport | Action::UpgradeSettings => tr("Previous Windows installation"),
            Action::SnapshotsList | Action::SnapshotsClean => tr("Time Machine's local snapshots"),
            Action::ComponentStore | Action::ComponentCleanup => tr("Windows component store"),
            Action::RestoreList | Action::RestoreClean => tr("Restore points"),
            Action::DriversList | Action::DriversClean => tr("Old driver packages"),
            Action::HibernationOff | Action::HibernationOn => tr("Hibernation"),
            Action::CompactOsStatus | Action::CompactOsOn | Action::CompactOsOff => {
                tr("Compact OS")
            }
            Action::ReservedStorageStatus
            | Action::ReservedStorageOff
            | Action::ReservedStorageOn => tr("Reserved storage"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Action::JournalUsage => tr("Measure"),
            Action::JournalVacuum => tr("Keep only the last two weeks"),
            Action::KernelsList => tr("Check"),
            Action::KernelsClean => tr("Remove old kernels"),
            Action::SnapsList => tr("Check"),
            Action::SnapsClean => tr("Remove old revisions"),
            Action::FlatpakList => tr("Check"),
            Action::FlatpakClean => tr("Remove unused runtimes"),
            Action::DockerReport => tr("Check"),
            Action::DockerClean => tr("Remove what can be made again"),
            Action::UpgradeReport => tr("Check"),
            Action::UpgradeSettings => tr("Open storage settings"),
            Action::SnapshotsList => tr("Check"),
            Action::SnapshotsClean => tr("Delete snapshots"),
            Action::ComponentStore => tr("Measure real size"),
            Action::ComponentCleanup => tr("Remove old components"),
            Action::RestoreList => tr("Check"),
            Action::RestoreClean => tr("Delete all but the newest"),
            Action::DriversList => tr("Check"),
            Action::DriversClean => tr("Remove old packages"),
            Action::HibernationOff => tr("Turn off"),
            Action::HibernationOn => tr("Turn on"),
            Action::CompactOsStatus => tr("Check"),
            Action::CompactOsOn => tr("Turn on"),
            Action::CompactOsOff => tr("Turn off"),
            Action::ReservedStorageStatus => tr("Check"),
            Action::ReservedStorageOff => tr("Turn off"),
            Action::ReservedStorageOn => tr("Turn on"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Action::JournalUsage | Action::JournalVacuum => tr(
                "systemd keeps a log of everything the system does. Old entries are rarely needed and can take gigabytes.",
            ),
            Action::KernelsList | Action::KernelsClean => tr(
                "Each kernel update installs the new kernel next to the old ones, in /boot and /lib/modules. The kernel running now and the newest always stay.",
            ),
            Action::FlatpakList | Action::FlatpakClean => tr(
                "When Flatpak apps move to a newer runtime or are uninstalled, the old runtime stays. Only base runtimes no installed app uses and nothing pins are offered; graphics drivers, codecs and themes never are.",
            ),
            Action::SnapsList | Action::SnapsClean => tr(
                "After each update Snap keeps the previous revisions of every snap, to go back to them. The revision each snap uses always stays.",
            ),
            Action::SnapshotsList | Action::SnapshotsClean => tr(
                "While the backup disk is away, Time Machine keeps hourly snapshots on this Mac for up to a day. macOS shows their space as System Data and frees it only when space runs short. Backups on the backup disk are never touched.",
            ),
            Action::UpgradeReport | Action::UpgradeSettings => tr(
                "A Windows feature update keeps the previous installation (Windows.old) for ten days, to go back, and leaves its working folders. Windows removes them in Settings → System → Storage → Temporary files → Previous Windows installation(s); after that, going back is no longer possible.",
            ),
            Action::DockerReport | Action::DockerClean => tr(
                "Builds leave a cache of every step, and each rebuild leaves the previous image without a name. Docker makes both again when needed. Containers, volumes and tagged images are never removed.",
            ),
            Action::ComponentStore | Action::ComponentCleanup => tr(
                "The WinSxS folder looks huge in a disk scan because most of its files are shared with Windows itself. This measures its real size and removes old versions of updated components.",
            ),
            Action::RestoreList | Action::RestoreClean => tr(
                "Windows keeps restore points and other copies of your drives to undo changes. Deleting all but the newest frees their space; the newest one on each drive is always kept.",
            ),
            Action::DriversList | Action::DriversClean => tr(
                "Every driver update leaves the previous version in the driver store. The newest of each driver and every one a device uses always stay.",
            ),
            Action::HibernationOff | Action::HibernationOn => tr(
                "Turning hibernation off deletes hiberfil.sys, which is often as large as your memory. Fast startup also stops working.",
            ),
            Action::CompactOsStatus | Action::CompactOsOn | Action::CompactOsOff => {
                tr(rewind_os_engine::compactos::ABOUT)
            }
            Action::ReservedStorageStatus
            | Action::ReservedStorageOff
            | Action::ReservedStorageOn => tr(rewind_os_engine::reservedstorage::ABOUT),
        }
    }

    /// The question asked first, for what changes the system: title, text and the button.
    pub fn question(self) -> Option<(&'static str, &'static str, &'static str)> {
        Some(match self {
            Action::ComponentCleanup => (
                tr("Remove old components?"),
                tr(
                    "Old versions of updated Windows components are removed. Installed updates can no longer be uninstalled afterwards.",
                ),
                tr("Remove"),
            ),
            Action::HibernationOff => (
                tr("Turn hibernation off?"),
                tr(
                    "hiberfil.sys is deleted and fast startup stops working. You can turn it back on here.",
                ),
                tr("Turn off"),
            ),
            Action::HibernationOn => (
                tr("Turn hibernation on?"),
                tr("Windows creates hiberfil.sys again."),
                tr("Turn on"),
            ),
            Action::CompactOsOn => (
                tr("Turn Compact OS on?"),
                tr(rewind_os_engine::compactos::TURN_ON_QUESTION),
                tr("Turn on"),
            ),
            Action::CompactOsOff => (
                tr("Turn Compact OS off?"),
                tr(rewind_os_engine::compactos::TURN_OFF_QUESTION),
                tr("Turn off"),
            ),
            Action::ReservedStorageOff => (
                tr("Turn reserved storage off?"),
                tr(rewind_os_engine::reservedstorage::TURN_OFF_QUESTION),
                tr("Turn off"),
            ),
            Action::ReservedStorageOn => (
                tr("Turn reserved storage on?"),
                tr(rewind_os_engine::reservedstorage::TURN_ON_QUESTION),
                tr("Turn on"),
            ),
            Action::JournalVacuum => (
                tr("Delete old journal entries?"),
                tr("Entries older than two weeks are deleted for good."),
                tr("Delete"),
            ),
            Action::KernelsClean => (
                tr("Remove old kernels?"),
                tr(
                    "The old kernels are removed with the package manager, which asks for your password. The running kernel and the newest stay, so the computer keeps starting. If removing them would take other packages along, Rewind OS stops.",
                ),
                tr("Remove"),
            ),
            Action::SnapshotsClean => (
                tr("Delete Time Machine's local snapshots?"),
                tr(
                    "Every local snapshot of the startup disk is deleted, which frees the space it held. Your backups on the backup disk stay; until the next backup, going back to those hours is no longer possible. macOS asks for your password.",
                ),
                tr("Delete"),
            ),
            Action::DockerClean => (
                tr("Remove Docker's build cache and images without a name?"),
                tr(
                    "Docker removes its build cache and the images without a name. The next build runs its steps again. Containers, volumes and tagged images stay.",
                ),
                tr("Remove"),
            ),
            Action::SnapsClean => (
                tr("Remove old Snap revisions?"),
                tr(
                    "The old revisions are removed with snap, which asks for your password once. The revision each snap uses stays; going back to an old one will no longer be possible.",
                ),
                tr("Remove"),
            ),
            Action::FlatpakClean => (
                tr("Remove the Flatpak runtimes no app uses?"),
                tr(
                    "Each runtime is removed with flatpak, which refuses one an app still needs and asks for your password for those installed for everyone. An app that needs one later installs it again.",
                ),
                tr("Remove"),
            ),
            Action::RestoreClean => (
                tr("Delete old restore points?"),
                tr(
                    "Every restore point and shadow copy except the newest on each drive is deleted, as Windows' Disk Cleanup does. You can no longer go back to those moments. This cannot be undone.",
                ),
                tr("Delete"),
            ),
            Action::DriversClean => (
                tr("Remove old driver packages?"),
                tr(
                    "The older versions of each driver that no device uses are removed from the driver store. The newest of each driver and every one in use stay. They cannot be put back here; Windows Update or the maker's installer brings a driver again if one is needed.",
                ),
                tr("Remove"),
            ),
            Action::JournalUsage
            | Action::KernelsList
            | Action::SnapsList
            | Action::FlatpakList
            | Action::DockerReport
            | Action::UpgradeReport
            | Action::SnapshotsList
            | Action::UpgradeSettings
            | Action::ComponentStore
            | Action::RestoreList
            | Action::DriversList
            | Action::CompactOsStatus
            | Action::ReservedStorageStatus => return None,
        })
    }

    fn available(self) -> bool {
        if matches!(self, Action::DockerReport | Action::DockerClean)
            && !rewind_os_engine::docker::installed()
        {
            return false;
        }
        rewind_os_engine::tool(self.request().id()).is_some_and(|t| t.available())
    }

    fn needs_admin(self) -> bool {
        rewind_os_engine::tool(self.request().id()).is_some_and(|t| t.admin == AdminNeed::Yes)
    }

    /// Asks the system for the password itself (one request with rights), so it is not
    /// refused for lack of them.
    fn asks_for_rights(self) -> bool {
        matches!(self, Action::SnapsClean | Action::SnapshotsClean)
            && rewind_os_engine::elevated::available()
    }
}

#[derive(Default)]
pub struct State {
    pub cursor: usize,
    /// The action waiting for an answer.
    pub confirming: Option<Action>,
    /// What the last action said.
    pub output: Option<(Vec<String>, bool)>,
    pub elevated: bool,
    started: bool,
}

impl State {
    pub fn open(&mut self) -> Vec<Effect> {
        if !std::mem::replace(&mut self.started, true) {
            self.elevated = rewind_os_engine::system::is_elevated();
        }
        Vec::new()
    }

    /// The actions of this system.
    pub fn actions(&self) -> Vec<Action> {
        Action::ALL.into_iter().filter(|a| a.available()).collect()
    }

    pub fn captures_keys(&self) -> bool {
        self.confirming.is_some()
    }

    fn run(&mut self, action: Action) -> Vec<Effect> {
        self.output = None;
        let request = action.request();
        // One password for every old revision, as in the app, instead of one per revision.
        let request = if action.asks_for_rights() && !self.elevated {
            Request::RunElevated {
                request: Box::new(request),
            }
        } else {
            request
        };
        vec![Effect::Run(Purpose::Maintenance, request)]
    }

    pub fn key(&mut self, key: KeyEvent, jobs: &Jobs) -> Vec<Effect> {
        if let Some(action) = self.confirming {
            return match dialog::answer(key) {
                Some(true) => {
                    self.confirming = None;
                    self.run(action)
                }
                Some(false) => {
                    self.confirming = None;
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if jobs.running(Purpose::Maintenance).is_some() {
            return Vec::new();
        }
        let actions = self.actions();
        if let Some(cursor) = list::moved(key.code, self.cursor, actions.len()) {
            self.cursor = cursor;
            return Vec::new();
        }
        if !matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) {
            return Vec::new();
        }
        let Some(&action) = actions.get(self.cursor) else {
            return Vec::new();
        };
        if action.needs_admin() && !self.elevated && !action.asks_for_rights() {
            self.output = Some((
                vec![tr("This needs administrator rights. Start Rewind OS as administrator (with sudo on Linux).").to_owned()],
                true,
            ));
            return Vec::new();
        }
        if action.question().is_some() {
            self.confirming = Some(action);
            return Vec::new();
        }
        self.run(action)
    }

    pub fn finished(&mut self, outcome: Result<Response, String>) {
        self.output = Some(match outcome {
            Ok(Response::ToolOutput(text)) => (text.lines().map(str::to_owned).collect(), false),
            Ok(Response::Done(message)) => (vec![tr(message).to_owned()], false),
            Ok(Response::RestorePoints(report)) => (restore_lines(&report), false),
            Ok(Response::CompactOs(status)) => (vec![tr(status.label()).to_owned()], false),
            Ok(Response::CompactOsChanged(done)) => (
                vec![trf(done.message(), &[("size", &bytes(done.bytes))])],
                false,
            ),
            Ok(Response::ReservedStorage(status)) => (
                vec![trf(status.label(), &[("size", &bytes(status.bytes))])],
                false,
            ),
            Ok(Response::ReservedStorageChanged(done)) => (
                vec![trf(done.message(), &[("size", &bytes(done.bytes))])],
                false,
            ),
            Ok(Response::Drivers(report)) => (driver_lines(&report), false),
            Ok(Response::Kernels(report)) => (kernel_lines(&report), false),
            Ok(Response::Snaps(report)) => (snap_lines(&report), false),
            Ok(Response::FlatpakRuntimes(report)) => (flatpak_lines(&report), false),
            Ok(Response::FlatpakRemoved(done)) => {
                let mut lines = vec![trf(
                    "Removed {n} unused runtimes, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                )];
                lines.extend(
                    done.failed
                        .iter()
                        .map(|(id, why)| format!("{id}: {}", rewind_os_i18n::tr_text(why))),
                );
                let error = !done.failed.is_empty();
                (lines, error)
            }
            Ok(Response::Snapshots(list)) => {
                let mut lines = vec![if list.is_empty() {
                    tr("Time Machine keeps no local snapshots.").to_owned()
                } else {
                    trf("{n} local snapshots", &[("n", &list.len().to_string())])
                }];
                lines.extend(list.iter().map(|s| {
                    s.taken
                        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|| s.date.clone())
                }));
                (lines, false)
            }
            Ok(Response::SnapshotsDeleted(done)) => {
                let mut lines = vec![trf(
                    "Deleted {n} local snapshots.",
                    &[("n", &done.deleted.to_string())],
                )];
                lines.extend(done.failed.iter().map(|(n, why)| format!("{n}: {why}")));
                let failed = !done.failed.is_empty();
                (lines, failed)
            }
            Ok(Response::Elevated(value)) if value["kind"] == "snapshots_deleted" => (
                vec![trf(
                    "Deleted {n} local snapshots.",
                    &[(
                        "n",
                        &value["data"]["deleted"].as_u64().unwrap_or(0).to_string(),
                    )],
                )],
                false,
            ),
            Ok(Response::Upgrade(report)) => {
                let mut lines = Vec::new();
                if report.folders.is_empty() {
                    lines.push(tr("The last Windows update left nothing behind.").to_owned());
                } else {
                    let size = bytes(report.bytes());
                    lines.push(if report.partial() {
                        trf("At least {size}", &[("size", &size)])
                    } else {
                        size
                    });
                    lines.extend(
                        report
                            .folders
                            .iter()
                            .map(|f| format!("{:>10}  {}", bytes(f.bytes), f.path.display())),
                    );
                }
                (lines, false)
            }
            Ok(Response::Docker(r)) => (
                vec![
                    trf(
                        "{size} can be made again: the build cache, and {n} images without a name.",
                        &[
                            ("size", &bytes(r.reclaimable())),
                            ("n", &count(r.dangling_images as u64)),
                        ],
                    ),
                    format!(
                        "{} {} · {} {} · {} {} · {} {}",
                        tr("Images"),
                        bytes(r.images),
                        tr("Containers"),
                        bytes(r.containers),
                        tr("Volumes"),
                        bytes(r.volumes),
                        tr("Build cache"),
                        bytes(r.build_cache)
                    ),
                ],
                false,
            ),
            Ok(Response::DockerCleaned(done)) => {
                let mut lines = vec![trf("Docker freed {size}.", &[("size", &bytes(done.bytes))])];
                lines.extend(done.output.lines().map(str::to_owned));
                (lines, false)
            }
            Ok(Response::SnapsRemoved(done)) => removed_lines(
                done.removed.len(),
                done.bytes,
                done.failed
                    .iter()
                    .map(|(id, why)| (id.as_str(), why.as_str())),
            ),
            // Run with administrator rights: the same answer, as JSON.
            Ok(Response::Elevated(value)) if value["kind"] == "snaps_removed" => {
                let data = &value["data"];
                let failed: Vec<(String, String)> = data["failed"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|pair| {
                        Some((
                            pair.get(0)?.as_str()?.to_owned(),
                            pair.get(1)?.as_str()?.to_owned(),
                        ))
                    })
                    .collect();
                removed_lines(
                    data["removed"].as_array().map_or(0, Vec::len),
                    data["bytes"].as_u64().unwrap_or(0),
                    failed.iter().map(|(id, why)| (id.as_str(), why.as_str())),
                )
            }
            Ok(Response::Elevated(value)) if value["kind"] == "done" => (
                vec![rewind_os_i18n::tr_text(
                    value["data"].as_str().unwrap_or_default(),
                )],
                false,
            ),
            Ok(Response::KernelsRemoved(done)) => {
                let mut lines = vec![trf(
                    "Removed {n} old kernels, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                )];
                lines.extend(
                    done.failed.iter().map(|(release, why)| {
                        format!("{release}: {}", rewind_os_i18n::tr_text(why))
                    }),
                );
                (lines, !done.failed.is_empty())
            }
            Ok(Response::DriversRemoved(done)) => {
                let mut lines = vec![trf(
                    "Removed {n} old driver packages, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                )];
                lines.extend(
                    done.failed
                        .iter()
                        .map(|(name, why)| format!("{name}: {}", rewind_os_i18n::tr_text(why))),
                );
                (lines, !done.failed.is_empty())
            }
            Ok(Response::RestoreCleaned(done)) => {
                let mut lines = vec![trf(
                    "{count} restore points deleted; they took {before}, now {after}",
                    &[
                        ("count", &count(done.deleted as u64)),
                        ("before", &bytes(done.before)),
                        ("after", &bytes(done.after)),
                    ],
                )];
                lines.extend(done.failed.iter().map(|(id, why)| format!("{id}: {why}")));
                (lines, !done.failed.is_empty())
            }
            Ok(_) => return,
            Err(err) => (vec![err], true),
        });
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.confirming.is_some() {
            return vec![("y", tr("Yes")), ("n", tr("Cancel"))];
        }
        vec![("↑↓", tr("Move")), ("Enter", tr("Run"))]
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, jobs: &Jobs) {
        let actions = self.actions();
        if actions.is_empty() {
            frame.render_widget(
                Paragraph::new(Line::styled(
                    tr("This system has no maintenance tools Rewind OS can run yet."),
                    style::muted(),
                ))
                .block(Block::bordered()),
                area,
            );
            return;
        }
        let [list_area, about, out] = Layout::vertical([
            Constraint::Length(u16::try_from(actions.len()).unwrap_or(8).saturating_add(2)),
            // The tags, when they are not in the list, and three lines of description.
            Constraint::Length(6),
            Constraint::Min(3),
        ])
        .areas(area);
        let tags = |a: &Action| {
            let mut tags = Vec::new();
            if a.question().is_some() {
                tags.push(Span::styled(tr("Asks first"), style::warn()));
            }
            if a.needs_admin() && !self.elevated && !a.asks_for_rights() {
                if !tags.is_empty() {
                    tags.push(Span::raw(" · "));
                }
                tags.push(Span::styled(tr("Needs administrator"), style::warn()));
            }
            tags
        };
        // The group and the action as wide as their longest text. The tags get a column of
        // their own only when it fits whole; otherwise they go with the description below,
        // so nothing is cut (Spanish needs more room than English).
        let width = |text: &str| u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
        let inner = list_area.width.saturating_sub(2);
        let label = actions.iter().map(|a| width(a.label())).max().unwrap_or(0);
        let group = actions
            .iter()
            .map(|a| width(a.group()))
            .max()
            .unwrap_or(0)
            .min(inner.saturating_sub(label).saturating_sub(1));
        let tag_width = actions
            .iter()
            .map(|a| tags(a).iter().map(|s| width(&s.content)).sum::<u16>())
            .max()
            .unwrap_or(0);
        let tags_column = group + label + tag_width + 2 <= inner;
        let rows = actions.iter().map(|a| {
            let mut cells = vec![
                Line::styled(a.group(), style::muted()),
                Line::from(a.label()),
            ];
            if tags_column {
                cells.push(Line::from(tags(a)));
            }
            Row::new(cells)
        });
        let mut widths = vec![Constraint::Length(group), Constraint::Length(label)];
        if tags_column {
            widths.push(Constraint::Fill(1));
        }
        let table = Table::new(rows, widths)
            .row_highlight_style(style::selected())
            .block(Block::bordered().title(Span::styled(tr("Maintenance"), style::heading())));
        let mut state = TableState::default().with_selected(Some(self.cursor));
        list::render(frame, table, list_area, &mut state, 0);

        if let Some(a) = actions.get(self.cursor) {
            let mut text = Vec::new();
            if !tags_column && !tags(a).is_empty() {
                text.push(Line::from(tags(a)));
            }
            text.push(Line::from(a.about()));
            frame.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: true })
                    .block(Block::bordered().title(Span::styled(a.group(), style::heading()))),
                about,
            );
        }
        let lines: Vec<Line> = match (&self.output, jobs.running(Purpose::Maintenance)) {
            (_, Some(running)) => vec![
                dialog::progress(&running, "Working"),
                Line::styled(tr("This can take several minutes."), style::muted()),
            ],
            (Some((lines, error)), None) => lines
                .iter()
                .map(|l| {
                    Line::styled(
                        l.clone(),
                        if *error {
                            style::error()
                        } else {
                            ratatui::style::Style::new()
                        },
                    )
                })
                .collect(),
            (None, None) => Vec::new(),
        };
        frame.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(Block::bordered().title(Span::styled(tr("Result"), style::heading()))),
            out,
        );
        if let Some(action) = self.confirming
            && let Some((title, body, yes)) = action.question()
        {
            let mut lines = vec![Line::from(body)];
            // The package manager asks for the password through the desktop, as for programs.
            if action == Action::KernelsClean && !self.elevated {
                lines.push(Line::raw(""));
                lines.push(Line::styled(
                    tr("The password is asked in a window of the desktop. Without one, or over SSH, start Rewind OS with sudo."),
                    style::muted(),
                ));
            }
            dialog::confirm(frame, area, title, lines, yes);
        }
    }
}

/// How many restore points there are and what they take.
fn restore_lines(report: &rewind_os_engine::restore::Report) -> Vec<String> {
    if report.copies.is_empty() {
        return vec![tr("There are no restore points.").to_owned()];
    }
    let mut lines = vec![trf(
        "{count} restore points take {size}",
        &[
            ("count", &count(report.copies.len() as u64)),
            ("size", &bytes(report.used())),
        ],
    )];
    if let Some(newest) = report.copies.last() {
        lines.push(match &newest.description {
            Some(what) => trf(
                "Newest: {date}, {what}",
                &[("date", &local_date(newest.created)), ("what", what)],
            ),
            None => trf("Newest: {date}", &[("date", &local_date(newest.created))]),
        });
    }
    for storage in &report.storage {
        if let Some(max) = storage.max {
            lines.push(trf(
                "{drive}: Windows lets them take up to {max}",
                &[("drive", &storage.drive), ("max", &bytes(max))],
            ));
        }
    }
    lines
}

/// How many old driver packages there are, what they take, and the largest.
fn driver_lines(report: &rewind_os_engine::drivers::Report) -> Vec<String> {
    if report.old.is_empty() {
        return vec![
            tr("No old driver packages: each driver has only the version in use.").to_owned(),
        ];
    }
    let mut lines = vec![trf(
        "{n} old driver packages take {size}.",
        &[
            ("n", &count(report.old.len() as u64)),
            ("size", &bytes(report.reclaimable())),
        ],
    )];
    lines.extend(report.old.iter().take(8).map(|p| {
        format!(
            "{:>10}  {} {} {}  ({})",
            bytes(p.bytes),
            p.provider,
            p.original,
            p.version,
            trf("newest: {version}", &[("version", &p.newest)])
        )
    }));
    if report.old_in_use > 0 {
        lines.push(trf(
            "{n} older packages stay because a device uses them.",
            &[("n", &count(report.old_in_use as u64))],
        ));
    }
    lines
}

/// What removing old Snap revisions did, and what was kept with why.
fn removed_lines<'a>(
    removed: usize,
    size: u64,
    failed: impl Iterator<Item = (&'a str, &'a str)>,
) -> (Vec<String>, bool) {
    let mut lines = vec![trf(
        "Removed {n} old revisions, {size}.",
        &[("n", &count(removed as u64)), ("size", &bytes(size))],
    )];
    lines.extend(failed.map(|(id, why)| format!("{id}: {}", rewind_os_i18n::tr_text(why))));
    let error = lines.len() > 1;
    (lines, error)
}

/// The Flatpak runtimes no app uses and what they take.
fn flatpak_lines(report: &rewind_os_engine::flatpak::Report) -> Vec<String> {
    let mut lines = vec![if report.unused.is_empty() {
        tr("Every runtime installed is used by an app.").to_owned()
    } else {
        trf(
            "{n} runtimes no app uses take {size}.",
            &[
                ("n", &count(report.unused.len() as u64)),
                ("size", &bytes(report.reclaimable())),
            ],
        )
    }];
    lines.extend(
        report
            .unused
            .iter()
            .map(|r| format!("{:>10}  {}", bytes(r.bytes), r.reference)),
    );
    lines
}

/// The old Snap revisions and what they take.
fn snap_lines(report: &rewind_os_engine::snaps::Report) -> Vec<String> {
    let mut lines = vec![if report.old.is_empty() {
        tr("No old revisions: Snap keeps only the ones in use.").to_owned()
    } else {
        trf(
            "{n} old revisions take {size}.",
            &[
                ("n", &count(report.old.len() as u64)),
                ("size", &bytes(report.reclaimable())),
            ],
        )
    }];
    lines.extend(
        report
            .old
            .iter()
            .map(|r| format!("{:>10}  {}  {}", bytes(r.bytes), r.name, r.version)),
    );
    lines
}

/// The installed kernels, which stay and what the old ones take.
fn kernel_lines(report: &rewind_os_engine::kernels::Report) -> Vec<String> {
    if report.kernels.is_empty() {
        return vec![tr(rewind_os_engine::kernels::NO_PACKAGES).to_owned()];
    }
    let old = report.old().count();
    let mut lines = vec![if old == 0 {
        tr("No old kernels: only the running one and the newest are installed.").to_owned()
    } else {
        trf(
            "{n} old kernels take {size}.",
            &[
                ("n", &count(old as u64)),
                ("size", &bytes(report.reclaimable())),
            ],
        )
    }];
    lines.extend(report.kernels.iter().map(|k| {
        let why = if k.running {
            format!("  ({})", tr("running now, kept"))
        } else if k.newest {
            format!("  ({})", tr("newest, kept"))
        } else {
            String::new()
        };
        format!("{:>10}  {}{why}", bytes(k.bytes), k.release)
    }));
    lines
}
