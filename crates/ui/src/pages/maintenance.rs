use crate::app::Shared;
use crate::charts;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, card, page_header};
use egui::RichText;
use rewind_os_engine::format::{bytes, count, local_date};
use rewind_os_engine::system::{Overview, SystemFileKind};
use rewind_os_engine::{Request, Response};
use rewind_os_engine::{compactos, reservedstorage, restore};
use rewind_os_i18n::{tr, trf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    ComponentCleanup,
    HibernationOff,
    HibernationOn,
    CompactOsOn,
    CompactOsOff,
    ReservedStorageOn,
    ReservedStorageOff,
    JournalVacuum,
    RestoreClean,
    DriversClean,
    KernelsClean,
    SnapsClean,
    FlatpakClean,
    DockerClean,
    SnapshotsClean,
}

fn available(id: &str) -> bool {
    rewind_os_engine::tool(id).is_some_and(|t| t.available())
}

#[derive(Default)]
pub struct State {
    job: Option<Job>,
    output: Option<String>,
    confirm: Option<Action>,
    /// The restore points, once checked.
    restore: Option<restore::Report>,
    /// The old driver packages, once checked.
    drivers: Option<rewind_os_engine::drivers::Report>,
    /// The installed kernels, once checked.
    kernels: Option<rewind_os_engine::kernels::Report>,
    /// The old Snap revisions, once checked.
    snaps: Option<rewind_os_engine::snaps::Report>,
    /// The Flatpak runtimes no app uses, once checked.
    flatpak: Option<rewind_os_engine::flatpak::Report>,
    /// What Docker keeps, once checked.
    docker: Option<rewind_os_engine::docker::Report>,
    /// What the last Windows update left, once checked.
    upgrade: Option<rewind_os_engine::upgrade::Report>,
    /// Time Machine's local snapshots, once checked (macOS).
    snapshots: Option<Vec<rewind_os_engine::snapshots::Snapshot>>,
    /// Whether Compact OS is on, read when the page is first shown (Windows).
    compact_os: Option<compactos::Status>,
    compact_os_read: bool,
    reserved_storage: Option<reservedstorage::Status>,
    reserved_storage_read: bool,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        match jobs::finished(&mut self.job, &ctx) {
            Some(Ok(Response::ToolOutput(text))) => self.output = Some(text),
            // Run with administrator rights: the same answer, as JSON.
            Some(Ok(Response::Elevated(value))) => match value["kind"].as_str() {
                Some("tool_output") => {
                    self.output = value["data"].as_str().map(str::to_owned);
                }
                Some("done") => {
                    if let Some(message) = value["data"].as_str() {
                        shared.info(rewind_os_i18n::tr_text(message));
                    }
                }
                Some("snapshots_deleted") => {
                    let deleted = value["data"]["deleted"].as_u64().unwrap_or(0);
                    shared.info(trf(
                        "Deleted {n} local snapshots.",
                        &[("n", &deleted.to_string())],
                    ));
                    self.job = Some(Job::start(&ctx, &shared.engine, Request::SnapshotsList));
                }
                Some("snaps_removed") => {
                    let data = &value["data"];
                    let removed = data["removed"].as_array().map_or(0, Vec::len);
                    shared.info(trf(
                        "Removed {n} old revisions, {size}.",
                        &[
                            ("n", &count(removed as u64)),
                            ("size", &bytes(data["bytes"].as_u64().unwrap_or(0))),
                        ],
                    ));
                    // `failed` as pairs of id and why.
                    let lines: Vec<String> = data["failed"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|pair| {
                            let id = pair.get(0)?.as_str()?;
                            let why = pair.get(1)?.as_str()?;
                            Some(format!("{id}: {}", rewind_os_i18n::tr_text(why)))
                        })
                        .collect();
                    self.output = (!lines.is_empty()).then(|| lines.join("\n"));
                    self.job = Some(Job::start(&ctx, &shared.engine, Request::SnapsList));
                }
                _ => {}
            },
            Some(Ok(Response::RestorePoints(report))) => self.restore = Some(report),
            Some(Ok(Response::CompactOsChanged(done))) => {
                shared.info(trf(done.message(), &[("size", &bytes(done.bytes))]));
                self.compact_os = Some(compactos::Status { on: done.on });
            }
            Some(Ok(Response::ReservedStorageChanged(done))) => {
                shared.info(trf(done.message(), &[("size", &bytes(done.bytes))]));
                // Read again: the size it sets aside comes from Windows.
                self.reserved_storage_read = false;
            }
            Some(Ok(Response::Drivers(report))) => self.drivers = Some(report),
            Some(Ok(Response::DriversRemoved(done))) => {
                shared.info(trf(
                    "Removed {n} old driver packages, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                ));
                if !done.failed.is_empty() {
                    shared.error(trf(
                        "Windows kept {n} driver packages.",
                        &[("n", &count(done.failed.len() as u64))],
                    ));
                }
                self.output = (!done.failed.is_empty()).then(|| {
                    done.failed
                        .iter()
                        .map(|(name, why)| format!("{name}: {}", rewind_os_i18n::tr_text(why)))
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                // Checked again, so the card shows what is left.
                self.job = Some(Job::start(&ctx, &shared.engine, Request::DriversList));
            }
            Some(Ok(Response::Kernels(report))) => self.kernels = Some(report),
            Some(Ok(Response::Snaps(report))) => self.snaps = Some(report),
            Some(Ok(Response::FlatpakRuntimes(report))) => self.flatpak = Some(report),
            Some(Ok(Response::FlatpakRemoved(done))) => {
                shared.info(trf(
                    "Removed {n} unused runtimes, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                ));
                self.output = (!done.failed.is_empty()).then(|| {
                    done.failed
                        .iter()
                        .map(|(id, why)| format!("{id}: {}", rewind_os_i18n::tr_text(why)))
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                self.job = Some(Job::start(&ctx, &shared.engine, Request::FlatpakList));
            }
            Some(Ok(Response::Docker(report))) => self.docker = Some(report),
            Some(Ok(Response::Upgrade(report))) => self.upgrade = Some(report),
            Some(Ok(Response::Snapshots(list))) => self.snapshots = Some(list),
            Some(Ok(Response::SnapshotsDeleted(done))) => {
                shared.info(trf(
                    "Deleted {n} local snapshots.",
                    &[("n", &done.deleted.to_string())],
                ));
                self.job = Some(Job::start(&ctx, &shared.engine, Request::SnapshotsList));
            }
            Some(Ok(Response::DockerCleaned(done))) => {
                shared.info(trf("Docker freed {size}.", &[("size", &bytes(done.bytes))]));
                self.output = Some(done.output);
                self.job = Some(Job::start(&ctx, &shared.engine, Request::DockerReport));
            }
            Some(Ok(Response::SnapsRemoved(done))) => {
                shared.info(trf(
                    "Removed {n} old revisions, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                ));
                self.output = (!done.failed.is_empty()).then(|| {
                    done.failed
                        .iter()
                        .map(|(id, why)| format!("{id}: {}", rewind_os_i18n::tr_text(why)))
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                self.job = Some(Job::start(&ctx, &shared.engine, Request::SnapsList));
            }
            Some(Ok(Response::KernelsRemoved(done))) => {
                shared.info(trf(
                    "Removed {n} old kernels, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes)),
                    ],
                ));
                self.output = (!done.failed.is_empty()).then(|| {
                    done.failed
                        .iter()
                        .map(|(release, why)| {
                            format!("{release}: {}", rewind_os_i18n::tr_text(why))
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                // Checked again, so the card shows what is left.
                self.job = Some(Job::start(&ctx, &shared.engine, Request::KernelsList));
            }
            Some(Ok(Response::RestoreCleaned(done))) => {
                shared.info(trf(
                    "{count} restore points deleted; they took {before}, now {after}",
                    &[
                        ("count", &count(done.deleted as u64)),
                        ("before", &bytes(done.before)),
                        ("after", &bytes(done.after)),
                    ],
                ));
                if !done.failed.is_empty() {
                    shared.error(trf(
                        "Windows did not delete {count} restore points.",
                        &[("count", &count(done.failed.len() as u64))],
                    ));
                }
                self.output = (!done.failed.is_empty()).then(|| {
                    done.failed
                        .iter()
                        .map(|(id, why)| format!("{id}: {why}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                // Read them again, so the card shows what is left.
                self.job = Some(Job::start(&ctx, &shared.engine, Request::RestoreList));
            }
            Some(Ok(Response::Done(message))) => {
                shared.info(tr(message));
                if let Some(o) = shared.overview.as_mut() {
                    // The hibernation file changes; ask for a fresh overview next time.
                    o.system_files
                        .retain(|f| f.kind != SystemFileKind::Hibernation);
                }
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        page_header(
            ui,
            tr("Maintenance"),
            tr("The system's own maintenance tools, run when you ask for them."),
        );
        if !shared.elevated {
            shared.admin_hint(ui);
            ui.add_space(t.gap);
        }
        let ready = shared.elevated && self.job.is_none();
        // The journal can ask for the password for one action instead.
        let journal_ready =
            self.job.is_none() && (shared.elevated || crate::app::can_elevate_actions());
        let windows = available("maintenance.component_cleanup");
        let journal = available("maintenance.journal_vacuum");
        let restore_points = available("restore.list");
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if let Some(overview) = &shared.overview {
                figures(ui, overview);
                ui.add_space(t.gap * 1.5);
            }
            if journal {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(tr("System journal")).strong().family(crate::theme::bold()));
                    ui.label(RichText::new(tr("systemd keeps a log of everything the system does. Old entries are rarely needed and can take gigabytes.")).color(t.text_muted));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.job.is_none(), egui::Button::new(tr("Measure"))).clicked() {
                            let request = shared.with_rights(Request::JournalUsage);
                            self.job = Some(Job::start(&ctx, &shared.engine, request));
                        }
                        if widgets::primary_button(ui, tr("Keep only the last two weeks"), journal_ready).clicked() {
                            self.confirm = Some(Action::JournalVacuum);
                        }
                    });
                });
            }
            if available("kernels.list") {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.kernels_card(ui, &ctx, shared);
                });
                ui.add_space(t.gap);
            }
            if available("snapshots.list") {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.snapshots_card(ui, &ctx, shared);
                });
                ui.add_space(t.gap);
            }
            if available("upgrade.report") {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.upgrade_card(ui, &ctx, shared);
                });
                ui.add_space(t.gap);
            }
            if rewind_os_engine::docker::installed() {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.docker_card(ui, &ctx, shared);
                });
                ui.add_space(t.gap);
            }
            if available("snaps.list") {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.snaps_card(ui, &ctx, shared);
                });
                ui.add_space(t.gap);
            }
            if available("flatpak.list") {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.flatpak_card(ui, &ctx, shared);
                });
                ui.add_space(t.gap);
            }
            if windows {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Windows component store")).strong().family(crate::theme::bold()));
                ui.label(RichText::new(tr("The WinSxS folder looks huge in a disk scan because most of its files are shared with Windows itself. This measures its real size and removes old versions of updated components.")).color(t.text_muted));
                ui.horizontal(|ui| {
                    if ui.add_enabled(ready, egui::Button::new(tr("Measure real size"))).clicked() {
                        self.job = Some(Job::start(&ctx, &shared.engine, Request::AnalyzeComponentStore));
                    }
                    if widgets::primary_button(ui, tr("Remove old components"), ready).clicked() {
                        self.confirm = Some(Action::ComponentCleanup);
                    }
                });
            });
            ui.add_space(t.gap);
            if restore_points {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.restore_card(ui, &ctx, shared, ready);
                });
                ui.add_space(t.gap);
            }
            if available("drivers.list") {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.drivers_card(ui, &ctx, shared, ready);
                });
                ui.add_space(t.gap);
            }
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Hibernation")).strong().family(crate::theme::bold()));
                ui.label(RichText::new(tr("Turning hibernation off deletes hiberfil.sys, which is often as large as your memory. Fast startup also stops working.")).color(t.text_muted));
                ui.horizontal(|ui| {
                    if ui.add_enabled(ready, egui::Button::new(tr("Turn off"))).clicked() {
                        self.confirm = Some(Action::HibernationOff);
                    }
                    if ui.add_enabled(ready, egui::Button::new(tr("Turn on"))).clicked() {
                        self.confirm = Some(Action::HibernationOn);
                    }
                });
            });
            if available("compact_os.status") {
                ui.add_space(t.gap);
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.compact_os_card(ui, &ctx, shared, ready);
                });
            }
            if available("reserved_storage.status") {
                ui.add_space(t.gap);
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.reserved_storage_card(ui, &ctx, shared, ready);
                });
            }
            }
            if let Some(job) = &self.job {
                ui.add_space(t.gap);
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::job_progress(ui, job, false);
                    ui.label(RichText::new(tr("This can take several minutes.")).color(t.text_muted));
                });
            }
            if let Some(output) = &self.output {
                ui.add_space(t.gap);
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(tr("Result")).strong().family(crate::theme::bold()));
                    ui.add(egui::Label::new(RichText::new(output).monospace().small()).wrap());
                });
            }
        });

        if let Some(action) = self.confirm {
            let (title, body, button, request) = match action {
                Action::ComponentCleanup => (
                    tr("Remove old components?"),
                    tr(
                        "Old versions of updated Windows components are removed. Installed updates can no longer be uninstalled afterwards.",
                    ),
                    tr("Remove"),
                    Request::ComponentCleanup,
                ),
                Action::HibernationOff => (
                    tr("Turn hibernation off?"),
                    tr(
                        "hiberfil.sys is deleted and fast startup stops working. You can turn it back on here.",
                    ),
                    tr("Turn off"),
                    Request::Hibernation { enabled: false },
                ),
                Action::JournalVacuum => (
                    tr("Delete old journal entries?"),
                    tr("Entries older than two weeks are deleted for good."),
                    tr("Delete"),
                    Request::JournalVacuum,
                ),
                Action::RestoreClean => (
                    tr("Delete old restore points?"),
                    tr(
                        "Every restore point and shadow copy except the newest on each drive is deleted, as Windows' Disk Cleanup does. You can no longer go back to those moments. This cannot be undone.",
                    ),
                    tr("Delete"),
                    Request::RestoreClean,
                ),
                Action::DriversClean => (
                    tr("Remove old driver packages?"),
                    tr(
                        "The older versions of each driver that no device uses are removed from the driver store. The newest of each driver and every one in use stay. They cannot be put back here; Windows Update or the maker's installer brings a driver again if one is needed.",
                    ),
                    tr("Remove"),
                    Request::DriversClean {
                        packages: Vec::new(),
                    },
                ),
                Action::KernelsClean => (
                    tr("Remove old kernels?"),
                    tr(KERNELS_QUESTION),
                    tr("Remove"),
                    Request::KernelsClean {
                        releases: Vec::new(),
                    },
                ),
                Action::SnapshotsClean => (
                    tr("Delete Time Machine's local snapshots?"),
                    tr(SNAPSHOTS_QUESTION),
                    tr("Delete"),
                    Request::SnapshotsClean,
                ),
                Action::DockerClean => (
                    tr("Remove Docker's build cache and images without a name?"),
                    tr(DOCKER_QUESTION),
                    tr("Remove"),
                    Request::DockerClean,
                ),
                Action::SnapsClean => (
                    tr("Remove old Snap revisions?"),
                    tr(SNAPS_QUESTION),
                    tr("Remove"),
                    Request::SnapsClean {
                        revisions: Vec::new(),
                    },
                ),
                Action::FlatpakClean => (
                    tr("Remove the Flatpak runtimes no app uses?"),
                    tr(FLATPAK_QUESTION),
                    tr("Remove"),
                    Request::FlatpakClean {
                        runtimes: Vec::new(),
                    },
                ),
                Action::HibernationOn => (
                    tr("Turn hibernation on?"),
                    tr("Windows creates hiberfil.sys again."),
                    tr("Turn on"),
                    Request::Hibernation { enabled: true },
                ),
                Action::CompactOsOn => (
                    tr("Turn Compact OS on?"),
                    tr(compactos::TURN_ON_QUESTION),
                    tr("Turn on"),
                    Request::CompactOsSet { on: true },
                ),
                Action::CompactOsOff => (
                    tr("Turn Compact OS off?"),
                    tr(compactos::TURN_OFF_QUESTION),
                    tr("Turn off"),
                    Request::CompactOsSet { on: false },
                ),
                Action::ReservedStorageOff => (
                    tr("Turn reserved storage off?"),
                    tr(reservedstorage::TURN_OFF_QUESTION),
                    tr("Turn off"),
                    Request::ReservedStorageSet { on: false },
                ),
                Action::ReservedStorageOn => (
                    tr("Turn reserved storage on?"),
                    tr(reservedstorage::TURN_ON_QUESTION),
                    tr("Turn on"),
                    Request::ReservedStorageSet { on: true },
                ),
            };
            match widgets::confirm(&ctx, "confirm_maintenance", title, body, button) {
                Choice::Open => {}
                Choice::Cancelled => self.confirm = None,
                Choice::Confirmed => {
                    self.confirm = None;
                    self.output = None;
                    let request = shared.with_rights(request);
                    self.job = Some(Job::start(&ctx, &shared.engine, request));
                }
            }
        }
    }
}

impl State {
    /// Compact OS: whether Windows keeps its own files compressed, and on or off.
    fn compact_os_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        shared: &mut Shared,
        ready: bool,
    ) {
        let t = theme::current(ctx);
        if !std::mem::replace(&mut self.compact_os_read, true) {
            // Quick: it reads the attributes of Windows' own programs.
            match shared
                .engine
                .run(Request::CompactOsStatus, &rewind_os_engine::Task::new())
            {
                Ok(Response::CompactOs(status)) => self.compact_os = Some(status),
                Ok(_) => {}
                Err(err) => shared.error(widgets::error_text(&err)),
            }
        }
        ui.label(
            RichText::new(tr("Compact OS"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(compactos::ABOUT)).color(t.text_muted));
        let on = self.compact_os.map(|s| s.on);
        if let Some(status) = self.compact_os {
            ui.add_space(4.0);
            ui.label(RichText::new(tr(status.label())).family(crate::theme::bold()));
        }
        ui.horizontal(|ui| {
            if widgets::primary_button(ui, tr("Turn on"), ready && on == Some(false)).clicked() {
                self.confirm = Some(Action::CompactOsOn);
            }
            if ui
                .add_enabled(ready && on == Some(true), egui::Button::new(tr("Turn off")))
                .clicked()
            {
                self.confirm = Some(Action::CompactOsOff);
            }
        });
    }

    /// Reserved storage: what Windows sets aside for its updates, and off or on.
    fn reserved_storage_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        shared: &mut Shared,
        ready: bool,
    ) {
        let t = theme::current(ctx);
        if !std::mem::replace(&mut self.reserved_storage_read, true) {
            // Quick: a registry read, or DISM's short answer for an administrator.
            match shared.engine.run(
                Request::ReservedStorageStatus,
                &rewind_os_engine::Task::new(),
            ) {
                Ok(Response::ReservedStorage(status)) => self.reserved_storage = Some(status),
                Ok(_) => {}
                Err(err) => shared.error(widgets::error_text(&err)),
            }
        }
        ui.label(
            RichText::new(tr("Reserved storage"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(reservedstorage::ABOUT)).color(t.text_muted));
        let on = self.reserved_storage.map(|s| s.on);
        if let Some(status) = self.reserved_storage {
            ui.add_space(4.0);
            ui.label(
                RichText::new(trf(status.label(), &[("size", &bytes(status.bytes))]))
                    .family(crate::theme::bold()),
            );
        }
        ui.horizontal(|ui| {
            if widgets::primary_button(ui, tr("Turn off"), ready && on == Some(true)).clicked() {
                self.confirm = Some(Action::ReservedStorageOff);
            }
            if ui
                .add_enabled(ready && on == Some(false), egui::Button::new(tr("Turn on")))
                .clicked()
            {
                self.confirm = Some(Action::ReservedStorageOn);
            }
        });
    }

    /// Restore points: how many, what they take, and deleting all but the newest.
    fn restore_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        shared: &mut Shared,
        ready: bool,
    ) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Restore points"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(
            RichText::new(tr(
                "Windows keeps restore points and other copies of your drives to undo changes. Deleting all but the newest frees their space; the newest one on each drive is always kept.",
            ))
            .color(t.text_muted),
        );
        let deletable = self
            .restore
            .as_ref()
            .map_or(0, |r| restore::all_but_newest(&r.copies).len());
        if let Some(report) = &self.restore {
            ui.add_space(4.0);
            if report.copies.is_empty() {
                ui.label(tr("There are no restore points."));
            } else {
                ui.label(
                    RichText::new(trf(
                        "{count} restore points take {size}",
                        &[
                            ("count", &count(report.copies.len() as u64)),
                            ("size", &bytes(report.used())),
                        ],
                    ))
                    .family(crate::theme::bold()),
                );
                if let Some(newest) = report.copies.last() {
                    let line = match &newest.description {
                        Some(what) => trf(
                            "Newest: {date}, {what}",
                            &[("date", &local_date(newest.created)), ("what", what)],
                        ),
                        None => trf("Newest: {date}", &[("date", &local_date(newest.created))]),
                    };
                    ui.label(RichText::new(line).color(t.text_muted));
                }
                for storage in &report.storage {
                    if let Some(max) = storage.max {
                        ui.label(
                            RichText::new(trf(
                                "{drive}: Windows lets them take up to {max}",
                                &[("drive", &storage.drive), ("max", &bytes(max))],
                            ))
                            .small()
                            .color(t.text_muted),
                        );
                    }
                }
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready, egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::RestoreList));
            }
            let label = if deletable > 0 {
                trf(
                    "Delete {count} old ones",
                    &[("count", &count(deletable as u64))],
                )
            } else {
                tr("Delete all but the newest").to_owned()
            };
            let button = widgets::primary_button(ui, &label, ready && deletable > 0);
            if self.restore.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::RestoreClean);
            }
        });
    }

    /// Old driver packages: how many, what they take, and removing them.
    fn drivers_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        shared: &mut Shared,
        ready: bool,
    ) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Old driver packages"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(
            RichText::new(tr(
                "Every driver update leaves the previous version in the driver store. The newest of each driver and every one a device uses always stay.",
            ))
            .color(t.text_muted),
        );
        let old = self.drivers.as_ref().map_or(0, |r| r.old.len());
        if let Some(report) = &self.drivers {
            ui.add_space(4.0);
            if report.old.is_empty() {
                ui.label(tr(
                    "No old driver packages: each driver has only the version in use.",
                ));
            } else {
                ui.label(
                    RichText::new(trf(
                        "{n} old driver packages take {size}.",
                        &[
                            ("n", &count(report.old.len() as u64)),
                            ("size", &bytes(report.reclaimable())),
                        ],
                    ))
                    .family(crate::theme::bold()),
                );
                for p in report.old.iter().take(5) {
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  {} {} {}  ({})",
                            bytes(p.bytes),
                            p.provider,
                            p.original,
                            p.version,
                            trf("newest: {version}", &[("version", &p.newest)])
                        ))
                        .small()
                        .color(t.text_muted),
                    );
                }
            }
            if report.old_in_use > 0 {
                ui.label(
                    RichText::new(trf(
                        "{n} older packages stay because a device uses them.",
                        &[("n", &count(report.old_in_use as u64))],
                    ))
                    .small()
                    .color(t.text_muted),
                );
            }
        }
        ui.horizontal(|ui| {
            // Reading needs no administrator rights.
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::DriversList));
            }
            let label = if old > 0 {
                trf("Remove {count} old ones", &[("count", &count(old as u64))])
            } else {
                tr("Remove old packages").to_owned()
            };
            let button = widgets::primary_button(ui, &label, ready && old > 0);
            if self.drivers.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::DriversClean);
            }
        });
    }
}

impl State {
    /// Old kernels: which are installed, what the old ones take, and removing them.
    fn kernels_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shared: &mut Shared) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Old kernels"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(KERNELS_ABOUT)).color(t.text_muted));
        let old = self.kernels.as_ref().map_or(0, |r| r.old().count());
        if let Some(report) = &self.kernels {
            ui.add_space(4.0);
            if report.kernels.is_empty() {
                ui.label(tr(rewind_os_engine::kernels::NO_PACKAGES));
            } else if old == 0 {
                ui.label(tr(
                    "No old kernels: only the running one and the newest are installed.",
                ));
            } else {
                ui.label(
                    RichText::new(trf(
                        "{n} old kernels take {size}.",
                        &[
                            ("n", &count(old as u64)),
                            ("size", &bytes(report.reclaimable())),
                        ],
                    ))
                    .family(crate::theme::bold()),
                );
            }
            for k in &report.kernels {
                let why = if k.running {
                    format!("  ({})", tr("running now, kept"))
                } else if k.newest {
                    format!("  ({})", tr("newest, kept"))
                } else {
                    String::new()
                };
                ui.label(
                    RichText::new(format!("{}  ·  {}{why}", bytes(k.bytes), k.release))
                        .small()
                        .color(t.text_muted),
                );
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::KernelsList));
            }
            let label = if old > 0 {
                trf("Remove {count} old ones", &[("count", &count(old as u64))])
            } else {
                tr("Remove old kernels").to_owned()
            };
            // The package manager asks for the password itself.
            let button = widgets::primary_button(ui, &label, self.job.is_none() && old > 0);
            if self.kernels.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::KernelsClean);
            }
        });
    }
}

impl State {
    /// Old Snap revisions: what they take, and removing them.
    fn snaps_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shared: &mut Shared) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Old Snap revisions"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(SNAPS_ABOUT)).color(t.text_muted));
        let old = self.snaps.as_ref().map_or(0, |r| r.old.len());
        if let Some(report) = &self.snaps {
            ui.add_space(4.0);
            if old == 0 {
                ui.label(tr("No old revisions: Snap keeps only the ones in use."));
            } else {
                ui.label(
                    RichText::new(trf(
                        "{n} old revisions take {size}.",
                        &[
                            ("n", &count(old as u64)),
                            ("size", &bytes(report.reclaimable())),
                        ],
                    ))
                    .family(crate::theme::bold()),
                );
            }
            for r in &report.old {
                ui.label(
                    RichText::new(format!("{}  ·  {}  {}", bytes(r.bytes), r.name, r.version))
                        .small()
                        .color(t.text_muted),
                );
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::SnapsList));
            }
            let label = if old > 0 {
                trf("Remove {count} old ones", &[("count", &count(old as u64))])
            } else {
                tr("Remove old revisions").to_owned()
            };
            let button = widgets::primary_button(ui, &label, self.job.is_none() && old > 0);
            if self.snaps.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::SnapsClean);
            }
        });
    }
}

impl State {
    /// Flatpak runtimes no installed app uses: what they take, and removing them.
    fn flatpak_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shared: &mut Shared) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Unused Flatpak runtimes"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(FLATPAK_ABOUT)).color(t.text_muted));
        let unused = self.flatpak.as_ref().map_or(0, |r| r.unused.len());
        if let Some(report) = &self.flatpak {
            ui.add_space(4.0);
            if unused == 0 {
                ui.label(tr("Every runtime installed is used by an app."));
            } else {
                ui.label(
                    RichText::new(trf(
                        "{n} runtimes no app uses take {size}.",
                        &[
                            ("n", &count(unused as u64)),
                            ("size", &bytes(report.reclaimable())),
                        ],
                    ))
                    .family(crate::theme::bold()),
                );
            }
            for r in &report.unused {
                ui.label(
                    RichText::new(format!("{}  ·  {}", bytes(r.bytes), r.reference))
                        .small()
                        .color(t.text_muted),
                );
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::FlatpakList));
            }
            let label = if unused > 0 {
                trf(
                    "Remove {count} runtimes",
                    &[("count", &count(unused as u64))],
                )
            } else {
                tr("Remove unused runtimes").to_owned()
            };
            let button = widgets::primary_button(ui, &label, self.job.is_none() && unused > 0);
            if self.flatpak.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::FlatpakClean);
            }
        });
    }
}

impl State {
    /// Docker: what it keeps, what can be made again, and removing that.
    fn docker_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shared: &mut Shared) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Docker"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(DOCKER_ABOUT)).color(t.text_muted));
        let reclaimable = self.docker.as_ref().map_or(0, |r| r.reclaimable());
        if let Some(r) = &self.docker {
            ui.add_space(4.0);
            ui.label(
                RichText::new(trf(
                    "{size} can be made again: the build cache, and {n} images without a name.",
                    &[
                        ("size", &bytes(reclaimable)),
                        ("n", &count(r.dangling_images as u64)),
                    ],
                ))
                .family(crate::theme::bold()),
            );
            ui.label(
                RichText::new(format!(
                    "{} {}  ·  {} {}  ·  {} {}  ·  {} {}",
                    tr("Images"),
                    bytes(r.images),
                    tr("Containers"),
                    bytes(r.containers),
                    tr("Volumes"),
                    bytes(r.volumes),
                    tr("Build cache"),
                    bytes(r.build_cache),
                ))
                .small()
                .color(t.text_muted),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::DockerReport));
            }
            let button = widgets::primary_button(
                ui,
                tr("Remove what can be made again"),
                self.job.is_none() && reclaimable > 0,
            );
            if self.docker.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::DockerClean);
            }
        });
    }
}

impl State {
    /// What the last Windows update left: measured here, removed by Windows' own cleanup.
    fn upgrade_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shared: &mut Shared) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Previous Windows installation"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(UPGRADE_ABOUT)).color(t.text_muted));
        if let Some(report) = &self.upgrade {
            ui.add_space(4.0);
            if report.folders.is_empty() {
                ui.label(tr("The last Windows update left nothing behind."));
            } else {
                let size = bytes(report.bytes());
                let line = if report.partial() {
                    trf("At least {size}", &[("size", &size)])
                } else {
                    size
                };
                ui.label(RichText::new(line).family(crate::theme::bold()));
                for f in &report.folders {
                    ui.label(
                        RichText::new(format!("{}  ·  {}", bytes(f.bytes), f.path.display()))
                            .small()
                            .color(t.text_muted),
                    );
                }
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::UpgradeReport));
            }
            if ui.button(tr("Open storage settings")).clicked() {
                match shared
                    .engine
                    .run(Request::UpgradeSettings, &rewind_os_engine::Task::new())
                {
                    Ok(_) => {}
                    Err(err) => shared.error(crate::widgets::error_text(&err)),
                }
            }
        });
    }
}

impl State {
    /// Time Machine's local snapshots: when they were taken, and deleting them (macOS).
    fn snapshots_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, shared: &mut Shared) {
        let t = theme::current(ctx);
        ui.label(
            RichText::new(tr("Time Machine's local snapshots"))
                .strong()
                .family(crate::theme::bold()),
        );
        ui.label(RichText::new(tr(SNAPSHOTS_ABOUT)).color(t.text_muted));
        let n = self.snapshots.as_ref().map_or(0, Vec::len);
        if let Some(list) = &self.snapshots {
            ui.add_space(4.0);
            if list.is_empty() {
                ui.label(tr("Time Machine keeps no local snapshots."));
            } else {
                ui.label(
                    RichText::new(trf("{n} local snapshots", &[("n", &n.to_string())]))
                        .family(crate::theme::bold()),
                );
                for s in list {
                    let when = s
                        .taken
                        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|| s.date.clone());
                    ui.label(RichText::new(when).small().color(t.text_muted));
                }
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(tr("Check")))
                .clicked()
            {
                self.job = Some(Job::start(ctx, &shared.engine, Request::SnapshotsList));
            }
            let button =
                widgets::primary_button(ui, tr("Delete snapshots"), self.job.is_none() && n > 0);
            if self.snapshots.is_none() {
                button.on_disabled_hover_text(tr("Check first how many there are."));
            } else if button.clicked() {
                self.confirm = Some(Action::SnapshotsClean);
            }
        });
    }
}

const SNAPSHOTS_ABOUT: &str = "While the backup disk is away, Time Machine keeps hourly snapshots on this Mac for up to a day. macOS shows their space as System Data and frees it only when space runs short. Backups on the backup disk are never touched.";
const SNAPSHOTS_QUESTION: &str = "Every local snapshot of the startup disk is deleted, which frees the space it held. Your backups on the backup disk stay; until the next backup, going back to those hours is no longer possible. macOS asks for your password.";
const UPGRADE_ABOUT: &str = "A Windows feature update keeps the previous installation (Windows.old) for ten days, to go back, and leaves its working folders. Windows removes them in Settings → System → Storage → Temporary files → Previous Windows installation(s); after that, going back is no longer possible.";
const DOCKER_ABOUT: &str = "Builds leave a cache of every step, and each rebuild leaves the previous image without a name. Docker makes both again when needed. Containers, volumes and tagged images are never removed.";
const DOCKER_QUESTION: &str = "Docker removes its build cache and the images without a name. The next build runs its steps again. Containers, volumes and tagged images stay.";
const FLATPAK_ABOUT: &str = "When Flatpak apps move to a newer runtime or are uninstalled, the old runtime stays. Only base runtimes no installed app uses and nothing pins are offered; graphics drivers, codecs and themes never are.";
const FLATPAK_QUESTION: &str = "Each runtime is removed with flatpak, which refuses one an app still needs and asks for your password for those installed for everyone. An app that needs one later installs it again.";
const SNAPS_ABOUT: &str = "After each update Snap keeps the previous revisions of every snap, to go back to them. The revision each snap uses always stays.";
const SNAPS_QUESTION: &str = "The old revisions are removed with snap, which asks for your password once. The revision each snap uses stays; going back to an old one will no longer be possible.";
const KERNELS_ABOUT: &str = "Each kernel update installs the new kernel next to the old ones, in /boot and /lib/modules. The kernel running now and the newest always stay.";
const KERNELS_QUESTION: &str = "The old kernels are removed with the package manager, which asks for your password. The running kernel and the newest stay, so the computer keeps starting. If removing them would take other packages along, Rewind OS stops.";

/// A key figure: label, value, detail and an optional meter.
struct Tile(String, String, String, Option<(f32, egui::Color32)>);

/// The system drive, and the files the system manages itself, as key figures.
fn figures(ui: &mut egui::Ui, overview: &Overview) {
    let t = theme::current(ui.ctx());
    let system = overview.drives.iter().find(|d| {
        let mount = d.mount.to_string_lossy();
        mount == "/" || mount.eq_ignore_ascii_case(r"C:\")
    });
    let mut tiles: Vec<Tile> = Vec::new();
    if let Some(drive) = system {
        let fraction = if drive.total > 0 {
            drive.used() as f32 / drive.total as f32
        } else {
            0.0
        };
        tiles.push(Tile(
            tr("System drive").to_owned(),
            bytes(drive.available),
            trf("free of {total}", &[("total", &bytes(drive.total))]),
            Some((fraction, widgets::fill_color(t, fraction))),
        ));
    }
    for file in &overview.system_files {
        let name = match file.kind {
            SystemFileKind::Hibernation => tr("Hibernation file"),
            SystemFileKind::PageFile => tr("Page file"),
            SystemFileKind::SwapFile => tr("Swap file"),
        };
        tiles.push(Tile(
            name.to_owned(),
            bytes(file.bytes),
            file.path.display().to_string(),
            None,
        ));
    }
    // At least three columns, so a lone tile keeps the size it has next to others.
    charts::grid(ui, tiles.len().max(3), 180.0, |ui, i| {
        if let Some(Tile(label, value, detail, meter)) = tiles.get(i) {
            charts::stat_tile(ui, label, value, detail, *meter);
        }
    });
}
