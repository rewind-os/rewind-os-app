//! Window layout: a rail of groups and the group's pages on the left, the current page in the middle, status at the
//! bottom. Pages change the system only through engine requests.

use crate::jobs::{self, Job};
use crate::pages;
use crate::theme;
use crate::widgets;
use egui::{CornerRadius, Margin, RichText};
use rewind_os_engine::system::Overview;
use rewind_os_engine::{Engine, Request, Response};
use rewind_os_i18n::tr;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    Analyzer,
    Duplicates,
    Cleanup,
    Leftovers,
    BuildFolders,
    VirtualDisks,
    Machines,
    Models,
    DevTools,
    Backups,
    OneDrive,
    Programs,
    Games,
    Startup,
    Lighten,
    Maintenance,
    Disks,
    Processes,
}

/// The groups of the navigation rail, each with its pages in the order the list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Home,
    Space,
    Programs,
    System,
}

impl Group {
    const ALL: [Group; 4] = [Group::Home, Group::Space, Group::Programs, Group::System];

    fn pages(self) -> &'static [Page] {
        match self {
            Group::Home => &[Page::Overview],
            Group::Space => &[
                Page::Analyzer,
                Page::Duplicates,
                Page::Cleanup,
                Page::Leftovers,
                Page::BuildFolders,
                Page::VirtualDisks,
                Page::Machines,
                Page::Models,
                Page::DevTools,
                Page::Backups,
                Page::OneDrive,
            ],
            Group::Programs => &[Page::Programs, Page::Games, Page::Startup, Page::Processes],
            Group::System => &[Page::Lighten, Page::Maintenance, Page::Disks],
        }
    }

    /// The group's name, at the top of its list and as the rail's tooltip.
    fn title(self) -> &'static str {
        match self {
            Group::Home => "Home",
            Group::Space => "Free up space",
            Group::Programs => "Programs",
            Group::System => "System",
        }
    }

    /// The short name under the rail's icon.
    fn short(self) -> &'static str {
        match self {
            Group::Space => "Space",
            other => other.title(),
        }
    }

    fn glyph(self) -> crate::glyphs::Glyph {
        use crate::glyphs::Glyph;
        match self {
            Group::Home => Glyph::Home,
            Group::Space => Glyph::Drive,
            Group::Programs => Glyph::Programs,
            Group::System => Glyph::Maintenance,
        }
    }

    fn of(page: Page) -> Group {
        Group::ALL
            .into_iter()
            .find(|g| g.pages().contains(&page))
            .unwrap_or(Group::Home)
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Whether this system has any page of the group; the rail leaves the others out.
    fn shown(self) -> bool {
        self.pages().iter().any(|p| p.available())
    }

    /// The page the group opens: the one last used in it, or its first page this system has.
    /// Never a page of another system, even when it is the group's first.
    fn landing(self, last: Option<Page>) -> Page {
        last.filter(|p| p.available() && self.pages().contains(p))
            .or_else(|| self.pages().iter().copied().find(|p| p.available()))
            .unwrap_or(Page::Overview)
    }
}

impl Page {
    const ALL: [Page; 19] = [
        Page::Overview,
        Page::Analyzer,
        Page::Duplicates,
        Page::Cleanup,
        Page::Leftovers,
        Page::BuildFolders,
        Page::VirtualDisks,
        Page::Machines,
        Page::Models,
        Page::DevTools,
        Page::Backups,
        Page::OneDrive,
        Page::Programs,
        Page::Games,
        Page::Startup,
        Page::Lighten,
        Page::Maintenance,
        Page::Disks,
        Page::Processes,
    ];

    /// The tools behind the page; it is available when any of them works on this system.
    fn tools(self) -> &'static [&'static str] {
        match self {
            Page::Overview => &["system.overview"],
            Page::Analyzer => &["disk.scan"],
            Page::Duplicates => &["disk.duplicates"],
            Page::Cleanup => &["cleanup.analyze"],
            Page::Leftovers => &["leftovers.find"],
            Page::BuildFolders => &["dev.find"],
            Page::VirtualDisks => &["vdisk.list"],
            Page::Machines => &["vms.list"],
            Page::Models => &["models.list"],
            Page::DevTools => &["devtools.list"],
            Page::Backups => &["backups.list"],
            Page::OneDrive => &["onedrive.list"],
            Page::Programs => &["programs.list"],
            Page::Games => &["games.list"],
            Page::Startup => &["startup.list"],
            Page::Lighten => &["tweaks.list"],
            // Every card of the page: it shows when one of them works here.
            Page::Maintenance => &[
                "maintenance.analyze_component_store",
                "maintenance.hibernation",
                "compact_os.status",
                "reserved_storage.status",
                "maintenance.journal_usage",
                "restore.list",
                "drivers.list",
                "upgrade.report",
                "kernels.list",
                "snaps.list",
                "flatpak.list",
                "snapshots.list",
            ],
            Page::Disks => &["disk.health", "battery.health"],
            Page::Processes => &["processes.list"],
        }
    }

    pub fn available(self) -> bool {
        self.tools()
            .iter()
            .any(|id| rewind_os_engine::tool(id).is_some_and(|t| t.available()))
            // Docker's card is there wherever Docker is installed.
            || (self == Page::Maintenance && rewind_os_engine::docker::installed())
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Home",
            Page::Analyzer => "Disk analyzer",
            Page::Duplicates => "Duplicate files",
            Page::Cleanup => "Junk cleanup",
            Page::Leftovers => "Program leftovers",
            Page::BuildFolders => "Build folders",
            Page::VirtualDisks => "Virtual disks",
            Page::Machines => "Virtual machines",
            Page::Models => "AI models",
            Page::DevTools => "SDKs and toolchains",
            Page::Backups => "Device backups",
            Page::OneDrive => "OneDrive",
            Page::Programs => "Installed programs",
            Page::Games => "Games",
            Page::Startup => "Startup programs",
            Page::Lighten => "Make Windows lighter",
            Page::Maintenance => "Maintenance",
            Page::Disks => "Health",
            Page::Processes => "Running programs",
        }
    }

    /// A one-line hint shown under the title in the sidebar tooltip.
    fn glyph(self) -> crate::glyphs::Glyph {
        use crate::glyphs::Glyph;
        match self {
            Page::Overview => Glyph::Home,
            Page::Analyzer => Glyph::Analyzer,
            Page::Duplicates => Glyph::Duplicates,
            Page::Cleanup => Glyph::Cleanup,
            Page::Leftovers => Glyph::Leftovers,
            Page::BuildFolders => Glyph::BuildFolders,
            Page::VirtualDisks => Glyph::Stack,
            Page::Machines => Glyph::Machine,
            Page::Models => Glyph::Download,
            Page::DevTools => Glyph::Code,
            Page::Backups => Glyph::Phone,
            Page::OneDrive => Glyph::Cloud,
            Page::Programs => Glyph::Programs,
            Page::Games => Glyph::Games,
            Page::Startup => Glyph::Startup,
            Page::Lighten => Glyph::Lighten,
            Page::Maintenance => Glyph::Maintenance,
            Page::Disks => Glyph::Health,
            Page::Processes => Glyph::Gauge,
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Page::Overview => "Recommendations and your drives",
            Page::Analyzer => "See what takes up space, folder by folder",
            Page::Duplicates => "Find files you have more than once",
            Page::Cleanup => "Delete temporary files and caches",
            Page::Leftovers => "Folders left by uninstalled programs",
            Page::BuildFolders => {
                "node_modules, target and other folders your projects can rebuild"
            }
            Page::VirtualDisks => "WSL and Docker disks that kept space Windows can have back",
            Page::Machines => {
                "VirtualBox, VMware, Hyper-V and Android emulator machines, and when each was last used"
            }
            Page::Models => "Models of Ollama and Hugging Face, and what each takes",
            Page::Backups => "iPhone and iPad backups, with their device, date and size",
            Page::DevTools => {
                "Older toolchains, environments, emulator images and simulators next to what is in use"
            }
            Page::OneDrive => "OneDrive files you have not used in months, made online-only",
            Page::Programs => "Uninstall what you no longer use",
            Page::Games => "What each game takes and when you last played it",
            Page::Startup => "Choose what starts with the system",
            Page::Lighten => "Turn off ads, tracking and extras you do not use",
            Page::Maintenance => "The system's own maintenance tools",
            Page::Disks => "Whether your drives are failing, and keeping them optimized",
            Page::Processes => "What slows the computer down right now",
        }
    }
}

/// The app icon for the top bar, from the 64 px render.
fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let png = include_bytes!(
        "../../../assets/app-icon/hicolor/64x64/apps/io.github.rewind_os.rewind_os_app.png"
    );
    let icon = eframe::icon_data::from_png_bytes(png).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture("app-logo", image, egui::TextureOptions::LINEAR))
}

/// Restarting elevated is a Windows feature; elsewhere the CLI runs under sudo instead.
/// Linux and macOS ask for the password for one action instead of restarting the app.
pub fn can_elevate_actions() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        rewind_os_engine::tool("system.run_elevated").is_some_and(|t| t.available())
            && rewind_os_engine::elevated::available()
    })
}

fn can_relaunch() -> bool {
    rewind_os_engine::tool("system.relaunch_elevated").is_some_and(|t| t.available())
}

pub struct Status {
    pub text: String,
    pub error: bool,
}

/// State every page can read and write.
pub struct Shared {
    pub engine: Arc<Engine>,
    pub elevated: bool,
    pub overview: Option<Overview>,
    pub status: Option<Status>,
    /// Set by a page to switch pages at the end of the frame.
    pub goto: Option<Page>,
    /// Set by the overview to start a scan in the analyzer, or a search on the duplicates page.
    pub scan_request: Option<PathBuf>,
    /// Set by a recommendation: the cleanup categories to select.
    pub cleanup_request: Option<Vec<String>>,
    /// Search for program leftovers when the page opens.
    pub leftovers_request: bool,
    /// Home asked to show installed programs least recently opened first.
    pub programs_by_use: bool,
    /// Home asked to show the games least recently played first.
    pub games_by_play: bool,
    pub relaunch: Option<Job>,
    /// Program icons, shared by the pages that list programs.
    pub icons: crate::icons::IconCache,
}

impl Shared {
    /// `request` as it should run: with administrator rights through the system's password
    /// prompt when the app is not elevated and the request may run that way.
    pub fn with_rights(&self, request: Request) -> Request {
        if !self.elevated
            && can_elevate_actions()
            && rewind_os_engine::elevated::ALLOWED.contains(&request.id())
        {
            Request::RunElevated {
                request: Box::new(request),
            }
        } else {
            request
        }
    }

    /// Shows `path` in the file manager. Says so when it is gone and the nearest folder that
    /// still exists was opened instead.
    pub fn reveal(&mut self, path: std::path::PathBuf) {
        match self.engine.run(
            rewind_os_engine::Request::FilesReveal { path },
            &rewind_os_engine::Task::new(),
        ) {
            Ok(rewind_os_engine::Response::Done(message))
                if message == rewind_os_engine::REVEALED_NEAREST =>
            {
                self.info(rewind_os_i18n::tr(message));
            }
            Ok(_) => {}
            Err(err) => self.error(crate::widgets::error_text(&err)),
        }
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: false,
        });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: true,
        });
    }

    /// Starts an elevated copy of the app; the window closes once it started.
    pub fn relaunch_elevated(&mut self, ctx: &egui::Context) {
        if self.relaunch.is_none() {
            self.relaunch = Some(Job::start(
                ctx,
                &self.engine,
                Request::RelaunchElevated { args: Vec::new() },
            ));
        }
    }

    /// A short "needs administrator" note with a restart button, for pages and cards.
    /// One small line where a page has parts that need administrator rights: a short note and
    /// the way to get them. The page itself says what needs them.
    pub fn admin_hint(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new(tr("Some of this needs administrator rights"))
                    .small()
                    .color(t.text_muted),
            );
            ui.label(RichText::new("·").small().color(t.text_muted));
            if can_relaunch() {
                let restart = egui::Button::new(
                    RichText::new(tr("Restart as administrator")).small().color(t.accent),
                )
                .frame(false);
                if ui
                    .add(restart)
                    .on_hover_text(tr(
                        "Some cleanups and settings need administrator rights. Windows will ask for permission.",
                    ))
                    .clicked()
                {
                    self.relaunch_elevated(ui.ctx());
                }
            } else if can_elevate_actions() {
                ui.label(
                    RichText::new(tr("the system asks for your password"))
                        .small()
                        .color(t.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(tr("use sudo rewind-os-cli"))
                        .small()
                        .color(t.text_muted),
                );
            }
        });
    }
}

pub struct App {
    shared: Shared,
    page: Page,
    /// The page last open in each group, so going back to a group returns to it.
    last: [Option<Page>; 4],
    /// The window was checked against the screen's size.
    fitted: bool,
    overview: pages::overview::State,
    analyzer: pages::analyzer::State,
    duplicates: pages::duplicates::State,
    cleanup: pages::cleanup::State,
    leftovers: pages::leftovers::State,
    build_folders: pages::build_folders::State,
    vdisks: pages::vdisks::State,
    games: pages::games::State,
    models: pages::models::State,
    dev_tools: pages::devtools::State,
    machines: pages::vms::State,
    backups: pages::backups::State,
    onedrive: pages::onedrive::State,
    programs: pages::programs::State,
    startup: pages::startup::State,
    lighten: pages::lighten::State,
    maintenance: pages::maintenance::State,
    disks: pages::disks::State,
    processes: pages::processes::State,
    devtools: crate::devtools::Devtools,
    logo: Option<egui::TextureHandle>,
    update: crate::update::Notice,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let engine = Arc::new(Engine::new());
        let overview = pages::overview::State::new(ctx, &engine);
        let update = crate::update::Notice::new(ctx, &engine);
        let page = crate::devtools::start_page()
            .and_then(|name| {
                Page::ALL
                    .into_iter()
                    .find(|p| format!("{p:?}").eq_ignore_ascii_case(&name))
            })
            .unwrap_or(Page::Overview);
        Self {
            shared: Shared {
                engine,
                elevated: rewind_os_engine::system::is_elevated(),
                overview: None,
                status: None,
                goto: None,
                scan_request: crate::devtools::scan_path(),
                cleanup_request: None,
                leftovers_request: false,
                programs_by_use: false,
                games_by_play: false,
                relaunch: None,
                icons: Default::default(),
            },
            page,
            last: Default::default(),
            fitted: false,
            overview,
            analyzer: Default::default(),
            duplicates: Default::default(),
            cleanup: Default::default(),
            leftovers: Default::default(),
            build_folders: Default::default(),
            vdisks: Default::default(),
            games: Default::default(),
            models: Default::default(),
            dev_tools: Default::default(),
            machines: Default::default(),
            backups: Default::default(),
            onedrive: Default::default(),
            programs: Default::default(),
            startup: Default::default(),
            lighten: Default::default(),
            maintenance: Default::default(),
            disks: Default::default(),
            processes: Default::default(),
            devtools: crate::devtools::Devtools::from_env(),
            logo: load_logo(ctx),
            update,
        }
    }

    fn busy(&self) -> bool {
        self.overview.busy()
            || self.analyzer.busy()
            || self.duplicates.busy()
            || self.cleanup.busy()
            || self.leftovers.busy()
            || self.build_folders.busy()
            || self.vdisks.busy()
            || self.games.busy()
            || self.models.busy()
            || self.dev_tools.busy()
            || self.machines.busy()
            || self.backups.busy()
            || self.onedrive.busy()
            || self.programs.busy()
            || self.startup.busy()
            || self.lighten.busy()
            || self.maintenance.busy()
            || self.disks.busy()
            || self.processes.busy()
    }

    /// The rail: the logo and one button per group. Picking a group opens the page last open
    /// in it.
    fn rail(&mut self, ui: &mut egui::Ui) {
        let current = Group::of(self.page);
        ui.vertical_centered(|ui| {
            if let Some(logo) = &self.logo {
                ui.add(
                    egui::Image::new((logo.id(), egui::vec2(30.0, 30.0)))
                        .corner_radius(CornerRadius::same(7))
                        .alt_text("Rewind OS"),
                );
            }
            ui.add_space(18.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            // A group with nothing for this system is left out.
            for group in Group::ALL.into_iter().filter(|g| g.shown()) {
                let response =
                    widgets::rail_item(ui, group.glyph(), tr(group.short()), group == current)
                        .on_hover_text(tr(group.title()));
                if response.clicked() && group != current {
                    self.page = group.landing(self.last[group.index()]);
                }
            }
        });
    }

    /// The list next to the rail: the app's name, the current group's pages, and the rights
    /// the app runs with.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        self.update.poll(ui.ctx(), &mut self.shared);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Rewind OS")
                    .size(17.0)
                    .strong()
                    .family(crate::theme::bold()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.update.version(ui);
            });
        });
        let footer = egui::Panel::bottom("sidebar_footer")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| {
                self.update.notice(ui, &mut self.shared);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    if self.shared.elevated {
                        ui.label(RichText::new(tr("Administrator")).small().color(t.text_muted));
                    } else if can_relaunch() {
                        let restart = egui::Button::new(
                            RichText::new(tr("Restart as administrator")).small().color(t.accent),
                        )
                        .frame(false);
                        if ui
                            .add(restart)
                            .on_hover_text(tr(
                                "Some cleanups and settings need administrator rights. Windows will ask for permission.",
                            ))
                            .clicked()
                        {
                            self.shared.relaunch_elevated(ui.ctx());
                        }
                    } else {
                        ui.label(RichText::new(tr("Standard user")).small().color(t.text_muted));
                    }
                });
                ui.add_space(6.0);
            })
            .response
            .rect;
        // The pages scroll above the footer (the update notice and the rights): in a short
        // window none of them may end up under it, out of reach.
        let room = (footer.top() - ui.cursor().top()).max(0.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .max_height(room)
            .show(ui, |ui| self.navigation(ui));
    }

    /// The current group's pages.
    fn navigation(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let group = Group::of(self.page);
        ui.add_space(22.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new(tr(group.title()))
                    .size(12.0)
                    .color(t.text_muted),
            );
        });
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        // Pages of tools this system does not have are not shown at all.
        for &page in group.pages().iter().filter(|p| p.available()) {
            let response =
                widgets::nav_item(ui, page.glyph(), tr(page.title()), self.page == page, true)
                    .on_hover_text(tr(page.hint()));
            if response.clicked() {
                self.page = page;
            }
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        if let Some(status) = &self.shared.status {
            let color = if status.error { t.danger } else { t.text_muted };
            // Messages say what finished; only errors need a word in front.
            let text = if status.error {
                format!("{}: {}", tr("Error"), status.text)
            } else {
                status.text.clone()
            };
            let response = ui.label(RichText::new(text).small().color(color));
            // A live region: screen readers announce each new message without moving focus,
            // so the end of a background job is heard, not only seen.
            let live = if status.error {
                egui::accesskit::Live::Assertive
            } else {
                egui::accesskit::Live::Polite
            };
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_live(live));
        }
    }

    fn poll_relaunch(&mut self, ctx: &egui::Context) {
        if let Some(outcome) = jobs::finished(&mut self.shared.relaunch, ctx) {
            match outcome {
                Ok(Response::Done(_)) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Ok(_) => {}
                Err(err) => self.shared.error(format!(
                    "{} ({err})",
                    tr("Could not restart as administrator")
                )),
            }
        }
    }
}

impl App {
    /// Once, as soon as the screen's size is known: a window larger than the screen (a small
    /// laptop, or a size kept from a larger monitor) is fitted to it and centred.
    fn fit_to_screen(&mut self, ctx: &egui::Context) {
        if self.fitted {
            return;
        }
        // Wayland does not tell where the window is, only its size: the area drawn on.
        let (monitor, inner) = ctx.input(|i| {
            (
                i.viewport().monitor_size,
                i.viewport().inner_rect.unwrap_or(i.content_rect()),
            )
        });
        let Some(monitor) = monitor else {
            return;
        };
        self.fitted = true;
        let room = monitor * 0.92;
        if inner.width() <= room.x && inner.height() <= room.y {
            return;
        }
        let size = egui::vec2(inner.width().min(room.x), inner.height().min(room.y));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            (monitor.x - size.x) / 2.0,
            (monitor.y - size.y) / 2.0,
        )));
    }
}

impl eframe::App for App {
    /// Only the window's size and place are kept between runs, never the interface's state.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.fit_to_screen(&ctx);
        let t = theme::current(&ctx);
        self.poll_relaunch(&ctx);
        self.overview.poll(&ctx, &mut self.shared);

        if crate::title_bar::shown() {
            egui::Panel::top("title_bar")
                .exact_size(crate::title_bar::HEIGHT)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(t.background))
                .show(ui, |ui| crate::title_bar::show(ui, tr(self.page.title())));
        }
        if self.shared.status.is_some() {
            egui::Panel::bottom("status_bar")
                .frame(
                    egui::Frame::new()
                        .fill(t.background)
                        .inner_margin(Margin::symmetric(28, 10)),
                )
                .show(ui, |ui| self.status_bar(ui));
        }
        egui::Panel::left("rail")
            .exact_size(72.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(t.background)
                    .inner_margin(Margin::symmetric(8, 18)),
            )
            .show(ui, |ui| self.rail(ui));
        egui::Panel::left("navigation")
            .exact_size(236.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(t.sidebar)
                    .inner_margin(Margin::symmetric(12, 18)),
            )
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(t.background)
                    .inner_margin(Margin {
                        left: 24,
                        right: 24,
                        top: 18,
                        bottom: 16,
                    })
                    .corner_radius(CornerRadius::ZERO),
            )
            .show(ui, |ui| {
                let shared = &mut self.shared;
                match self.page {
                    Page::Overview => self.overview.ui(ui, shared),
                    Page::Analyzer => self.analyzer.ui(ui, shared),
                    Page::Duplicates => self.duplicates.ui(ui, shared),
                    Page::Cleanup => self.cleanup.ui(ui, shared),
                    Page::Leftovers => self.leftovers.ui(ui, shared),
                    Page::BuildFolders => self.build_folders.ui(ui, shared),
                    Page::VirtualDisks => self.vdisks.ui(ui, shared),
                    Page::Machines => self.machines.ui(ui, shared),
                    Page::Models => self.models.ui(ui, shared),
                    Page::DevTools => self.dev_tools.ui(ui, shared),
                    Page::Backups => self.backups.ui(ui, shared),
                    Page::OneDrive => self.onedrive.ui(ui, shared),
                    Page::Programs => self.programs.ui(ui, shared),
                    Page::Games => self.games.ui(ui, shared),
                    Page::Startup => self.startup.ui(ui, shared),
                    Page::Lighten => self.lighten.ui(ui, shared),
                    Page::Maintenance => self.maintenance.ui(ui, shared),
                    Page::Disks => self.disks.ui(ui, shared),
                    Page::Processes => self.processes.ui(ui, shared),
                }
            });
        if let Some(page) = self.shared.goto.take() {
            self.page = page;
        }
        if let Some(last) = self.last.get_mut(Group::of(self.page).index()) {
            *last = Some(self.page);
        }
        crate::title_bar::resize_edges(&ctx);
        let busy = self.busy();
        self.devtools.frame(&ctx, busy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_never_opens_a_page_this_system_does_not_have() {
        for group in Group::ALL {
            // Whatever was last used, including a page of another system.
            let lasts = std::iter::once(None).chain(group.pages().iter().copied().map(Some));
            for last in lasts {
                let page = group.landing(last);
                assert!(page.available(), "{group:?} opened {page:?}");
            }
            // A group the rail shows opens one of its own pages.
            if group.shown() {
                assert!(group.pages().contains(&group.landing(None)), "{group:?}");
            }
        }
    }
}
