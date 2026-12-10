//! `rewind-os-cli`: every engine tool from the command line. Destructive tools ask for
//! `--yes`; `--json` prints the engine's response for scripts and agents.

mod mcp;
mod paint;

use anstream::{eprintln, println};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use rewind_os_engine::format::{bytes, count, duration_ms, local_date, signed_bytes};
use rewind_os_engine::{Engine, Request, Response, TOOLS, Task, cleanup, kernels};
use rewind_os_i18n::{tr, tr_text, trf};
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "rewind-os-cli",
    version,
    about = "See what uses your disk and clean it up, on Windows, Linux and macOS"
)]
struct Cli {
    /// Print the engine's response as JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Language for messages (for example `es` or `en`).
    #[arg(long, global = true)]
    lang: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List every tool with its id.
    Commands,
    /// Full-screen views in the terminal, driven by keys (for computers without a desktop).
    Tui {
        /// The folder the disk view scans (your home folder if left out).
        path: Option<PathBuf>,
    },
    /// Drives, memory and large system files.
    Overview,
    /// What is worth doing on this computer.
    Recommend,
    /// Settings that make Windows lighter (every one can be undone).
    #[command(subcommand)]
    Tweaks(Tweaks),
    /// Serve the engine's tools to an assistant over the Model Context Protocol (stdin/stdout).
    /// Only tools that change nothing are offered unless the flags allow more.
    Mcp {
        /// A folder the assistant may scan and list (repeatable).
        #[arg(long = "automation-read-root")]
        read_roots: Vec<PathBuf>,
        /// A folder where the assistant may also move files to the recycle bin or Trash (repeatable).
        #[arg(long = "automation-write-root")]
        write_roots: Vec<PathBuf>,
        /// Also offer cleanup, startup, settings, apps, uninstall and maintenance tools.
        #[arg(long)]
        allow_system_changes: bool,
        /// Show the last sessions' log (who connected, each tool call) instead of serving.
        #[arg(long)]
        log: bool,
    },
    /// Preinstalled Store apps that can be removed (and installed again from the Store).
    #[command(subcommand)]
    Apps(Apps),
    /// Measure every folder under PATH.
    Scan {
        path: PathBuf,
        /// How many folders and files to print.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// Files directly inside DIR, largest first.
    Files { dir: PathBuf },
    /// Files with identical contents under PATH.
    Duplicates {
        path: PathBuf,
        /// Smallest file to compare, in megabytes.
        #[arg(long, default_value_t = 1)]
        min_mb: u64,
        /// How many sets to print.
        #[arg(long, default_value_t = 20)]
        top: usize,
        /// Also look for JPEG and PNG photos that look alike (bursts, edited copies).
        #[arg(long)]
        similar_photos: bool,
    },
    /// Build folders of software projects (node_modules, target, virtual environments).
    #[command(subcommand)]
    Dev(Dev),
    /// Junk cleanup.
    #[command(subcommand)]
    Clean(Clean),
    /// Installed programs.
    Programs {
        /// Measure what each program's folder takes on the disk first (Windows); the sizes are
        /// kept until a program changes version.
        #[arg(long)]
        measure: bool,
    },
    /// AI models downloaded with Ollama or into Hugging Face's cache.
    Models {
        /// Remove the model with this id (from `models --json`).
        #[arg(long, value_name = "ID")]
        remove: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Older Rust toolchains, Node.js (nvm) and Python (pyenv) versions, conda environments,
    /// Android system images, Xcode simulators without their runtime and .NET SDKs a newer patch
    /// replaces.
    Devtools {
        /// Remove the version with this id (from `devtools`), with the tool's own command.
        #[arg(long, value_name = "ID")]
        remove: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// iPhone and iPad backups of Apple Devices, iTunes or Finder: device, date and size.
    /// Virtual machines of VirtualBox, VMware, Hyper-V and the Android emulator: what each takes and when it was last used.
    Vms,
    Backups {
        /// Move the backup in this folder to the recycle bin (from `backups`); can be repeated.
        #[arg(long, value_name = "PATH")]
        remove: Vec<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    /// Installed games of each launcher: what each takes and when it was last played.
    Games {
        /// Least recently played first, instead of largest first.
        #[arg(long)]
        by_play: bool,
        /// Leave the game with this id to its launcher to uninstall (the launcher asks to confirm).
        #[arg(long, value_name = "ID")]
        uninstall: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Start a program's own uninstaller (KEY from `programs --json`).
    Uninstall {
        key: String,
        #[arg(long)]
        yes: bool,
    },
    /// Folders no installed program refers to.
    Leftovers {
        /// Report registry keys instead of folders (never removes them).
        #[arg(long)]
        registry: bool,
        /// Keep this folder: the search does not offer it again.
        #[arg(long, value_name = "PATH", conflicts_with_all = ["registry", "unkeep", "kept"])]
        keep: Option<PathBuf>,
        /// Offer a kept folder again.
        #[arg(long, value_name = "PATH", conflicts_with_all = ["registry", "kept"])]
        unkeep: Option<PathBuf>,
        /// List the kept folders.
        #[arg(long, conflicts_with = "registry")]
        kept: bool,
    },
    /// Move files or folders to the recycle bin (the Trash on Linux and macOS).
    Trash {
        paths: Vec<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    /// Move empty folders `scan` listed to the recycle bin or Trash; each is checked again first.
    TrashEmpty {
        paths: Vec<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    /// Programs that start with the system.
    #[command(subcommand)]
    Startup(Startup),
    /// How long the computer takes to start, and what slowed it down.
    Boot,
    /// Running programs: what each uses of the processor and memory, and closing one.
    #[command(subcommand)]
    Processes(Processes),
    /// The power plan.
    #[command(subcommand)]
    Power(Power),
    /// Virtual disks of WSL and Docker Desktop.
    #[command(subcommand)]
    Vdisks(Vdisks),
    /// Old driver packages a newer version replaced (Windows).
    #[command(subcommand)]
    Drivers(Drivers),
    /// How much charge the battery still holds against what it was made to hold.
    Battery,
    /// Cleaning the safe categories on a schedule (off until turned on).
    #[command(subcommand)]
    Schedule(Schedule),
    /// Old kernels left by kernel updates (Linux, with APT).
    #[command(subcommand)]
    Kernels(Kernels),
    /// Old revisions Snap keeps of each snap (Linux).
    #[command(subcommand)]
    Snaps(Snaps),
    /// Flatpak runtimes no installed app uses (Linux).
    #[command(subcommand)]
    Flatpak(Flatpak),
    /// OneDrive files kept on this computer and not used in six months (Windows).
    #[command(subcommand)]
    Onedrive(Onedrive),
    /// Docker's build cache and images without a name.
    #[command(subcommand)]
    Docker(Docker),
    /// Time Machine's local snapshots on the startup disk (macOS).
    #[command(subcommand)]
    Snapshots(Snapshots),
    /// What the last Windows feature update left (Windows.old and its working folders).
    #[command(subcommand)]
    Upgrade(Upgrade),
    /// Windows restore points and shadow copies (need administrator rights).
    #[command(subcommand)]
    Restore(Restore),
    /// Drive health, and optimizing the drives.
    #[command(subcommand)]
    Disks(Disks),
    /// The system's own maintenance tools (most need administrator rights).
    #[command(subcommand)]
    Maintenance(Maintenance),
    /// New versions of Rewind OS.
    #[command(subcommand)]
    Update(Update),
    /// Write a report of a scan or of the activity record: HTML or CSV, from OUT's extension.
    #[command(subcommand)]
    Report(ReportOf),
    /// What Rewind OS did on this computer, and the space it freed.
    History {
        /// Put back from the recycle bin what the action numbered N in the list moved there.
        #[arg(long, value_name = "N")]
        undo: Option<usize>,
        #[arg(long)]
        yes: bool,
    },
    /// Run a raw request, for example '{"tool":"cleanup.analyze"}'. Always prints JSON.
    Run {
        request: String,
        /// Run by the app's helper with administrator rights: the app keeps it in the
        /// activity record, so this copy does not.
        #[arg(long, hide = true)]
        elevated: bool,
    },
}

#[derive(Subcommand)]
enum Dev {
    /// Find build folders under PATH (the home folder when left out).
    Find {
        path: Option<PathBuf>,
        /// How many folders to print.
        #[arg(long, default_value_t = 30)]
        top: usize,
    },
    /// Delete build folders (paths from `dev find`); each project's tool makes them again.
    Clean {
        paths: Vec<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum ReportOf {
    /// Scan PATH and write its largest folders and files, old files and file types to OUT.
    Scan {
        path: PathBuf,
        out: PathBuf,
        /// Replace OUT when it is already there.
        #[arg(long)]
        yes: bool,
    },
    /// Write what Rewind OS did, and what it freed, to OUT.
    Activity {
        out: PathBuf,
        /// Replace OUT when it is already there.
        #[arg(long)]
        yes: bool,
    },
}

/// The report's format, from the file's extension.
fn report_format(out: &std::path::Path) -> Result<rewind_os_engine::report::Format, String> {
    use rewind_os_engine::report::Format;
    match out
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => Ok(Format::Html),
        Some("csv") => Ok(Format::Csv),
        _ => Err(tr("Name the report with .html or .csv at the end.").to_owned()),
    }
}

#[derive(Subcommand)]
enum Update {
    /// Ask GitHub now whether a newer version is out.
    Check,
    /// Let the desktop app check each time it starts (the default).
    On,
    /// Stop the desktop app from checking by itself.
    Off,
    /// Download the newer version, check its signature, and install it (MSI, portable copy, the macOS app, or through APT, dnf or zypper).
    Install {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Clean {
    /// Measure every category.
    Analyze,
    /// List the files cleaning one category would remove, largest first.
    Show {
        /// The category's id, from `clean analyze`.
        category: String,
    },
    /// Delete the given categories (ids from `clean analyze`); `--defaults` picks the safe set.
    Run {
        categories: Vec<String>,
        #[arg(long)]
        defaults: bool,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Tweaks {
    List,
    /// Apply settings by id; `--recommended` applies every recommended one.
    Apply {
        ids: Vec<String>,
        #[arg(long)]
        recommended: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Undo a setting, back to Windows' default.
    Undo {
        id: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Apps {
    List,
    /// Remove apps by package name; `--recommended` removes every suggested one installed.
    Remove {
        ids: Vec<String>,
        #[arg(long)]
        recommended: bool,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Startup {
    List,
    Enable {
        id: String,
        #[arg(long)]
        yes: bool,
    },
    Disable {
        id: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Processes {
    /// Measure for a second what each running program uses, heaviest first.
    List {
        /// How many programs to print.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// Close a running program by the name `processes list` shows (unsaved work can be lost).
    Close {
        name: String,
        /// End it at once instead of asking it to close.
        #[arg(long)]
        force: bool,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Vdisks {
    /// The virtual disks and what they take on Windows.
    List,
    /// Give Windows back the space a disk no longer uses (stops WSL; needs administrator rights).
    Compact {
        /// The distribution's name, "Docker Desktop", or the disk's path from `vdisks list`.
        disk: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Drivers {
    /// The old packages no device uses, and the space they take.
    List,
    /// Devices with a driver problem, as Device Manager marks them.
    Problems,
    /// Remove them (as administrator; cannot be undone). The newest of each driver and every
    /// package a device uses stay.
    Clean {
        /// Only these packages (`oem12.inf`), as `drivers list` names them.
        packages: Vec<String>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Schedule {
    /// Whether it is on, how often, what it cleans and how its last runs went.
    Status,
    /// Turn it on: every week, or every four weeks. Each run deletes without asking.
    On {
        #[arg(long)]
        every_four_weeks: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Turn it off.
    Off,
    /// Clean what the schedule cleans, now (the scheduler runs this).
    Run {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Kernels {
    /// The installed kernels, which are old and the space they take.
    List,
    /// Remove the old ones with the package manager (asks for the password; cannot be undone
    /// here). The running kernel and the newest stay.
    Clean {
        /// Only these releases (`6.8.0-45-generic`), as `kernels list` names them.
        releases: Vec<String>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Upgrade {
    /// Measure what the last update left on the system drive.
    Report,
    /// Open Windows' storage settings, where Temporary files removes it.
    Settings,
}

#[derive(Subcommand)]
enum Snapshots {
    /// The local snapshots and when each was taken.
    List,
    /// Delete them (needs sudo; backups on the backup disk stay).
    Clean {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Docker {
    /// What Docker keeps, and what can be made again.
    Report,
    /// Remove the build cache and images without a name (containers, volumes and tagged
    /// images stay).
    Clean {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Snaps {
    /// The old revisions Snap keeps, and the space they take.
    List,
    /// Remove them (asks for the password; going back to them is no longer possible). The
    /// revision each snap uses stays.
    Clean {
        /// Only these revisions (`firefox@4090`), as `snaps list` names them.
        revisions: Vec<String>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Flatpak {
    /// The runtimes no installed app uses, and the space they take.
    List,
    /// Remove them (Flatpak refuses one an app needs, and asks for the password for those
    /// installed for everyone).
    Clean {
        /// Only these runtimes (`org.gnome.Platform/x86_64/45`), as `flatpak list` names them.
        runtimes: Vec<String>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Onedrive {
    /// The files, largest first; those kept on this device on purpose are left out.
    List,
    /// Make them online-only: they stay in OneDrive and download again when opened.
    Free {
        /// Only these files, as `onedrive list` shows them; every one it lists without any.
        paths: Vec<std::path::PathBuf>,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Restore {
    /// The restore points and shadow copies, and the space they take.
    List,
    /// Delete every one except the newest on each drive, as Disk Cleanup does (cannot be undone).
    Clean {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Power {
    /// The power plans and which one is in use.
    List,
    /// Switch plan: its id from `power list`, or saver, balanced or performance.
    Set {
        plan: String,
        #[arg(long)]
        yes: bool,
    },
    /// Open Windows' power settings, where the power mode is chosen.
    Settings,
}

#[derive(Subcommand)]
enum Disks {
    /// Whether the drives report problems: health, temperature, wear and errors.
    Health,
    /// Optimize every drive now, as the system does on its own (TRIM or defragmentation).
    Optimize {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum Maintenance {
    /// Real size of the Windows component store.
    Store,
    /// Remove superseded Windows components (takes minutes).
    Cleanup {
        #[arg(long)]
        yes: bool,
    },
    /// Turn hibernation on or off.
    Hibernation {
        #[arg(value_parser = ["on", "off"])]
        state: String,
        #[arg(long)]
        yes: bool,
    },
    /// Whether Windows keeps its own files compressed (Compact OS), or turn it on or off.
    CompactOs {
        #[arg(value_parser = ["status", "on", "off"])]
        state: String,
        #[arg(long)]
        yes: bool,
    },
    /// Whether Windows sets space aside for its updates (reserved storage), or turn it off or on.
    ReservedStorage {
        #[arg(value_parser = ["status", "on", "off"])]
        state: String,
        #[arg(long)]
        yes: bool,
    },
    /// How much space the system journal takes (Linux).
    Journal,
    /// Delete system journal entries older than two weeks (Linux, as administrator).
    JournalClean {
        #[arg(long)]
        yes: bool,
    },
}

/// `games --by-play`: the list least recently played first.
static GAMES_BY_PLAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How the previous Windows installation goes away: Windows' own cleanup.
const UPGRADE_HOW: &str = "Windows removes it in Settings → System → Storage → Temporary files → Previous Windows installation(s) (rewind-os-cli upgrade settings opens it). After that, going back to the previous version of Windows is no longer possible.";

/// Commands, and maintenance commands, with the tool each needs: hidden from the help on a
/// system without it (they still say so when run).
const ONLY_SOME_SYSTEMS: &[(&str, &str)] = &[
    ("tweaks", "tweaks.list"),
    ("apps", "apps.list"),
    ("vdisks", "vdisk.list"),
    ("drivers", "drivers.list"),
    ("kernels", "kernels.list"),
    ("snaps", "snaps.list"),
    ("flatpak", "flatpak.list"),
    ("onedrive", "onedrive.list"),
    ("backups", "backups.list"),
    ("upgrade", "upgrade.report"),
    ("snapshots", "snapshots.list"),
    ("restore", "restore.list"),
    ("power", "power.list"),
    ("boot", "boot.report"),
];
const MAINTENANCE_ONLY_SOME: &[(&str, &str)] = &[
    ("store", "maintenance.analyze_component_store"),
    ("cleanup", "maintenance.component_cleanup"),
    ("hibernation", "maintenance.hibernation"),
    ("compact-os", "compact_os.status"),
    ("reserved-storage", "reserved_storage.status"),
    ("journal", "maintenance.journal_usage"),
    ("journal-clean", "maintenance.journal_vacuum"),
];

fn available(tool: &str) -> bool {
    rewind_os_engine::tool(tool).is_some_and(|t| t.available())
}

/// The command line, with what this system cannot do left out of the help.
fn parse() -> Cli {
    let mut command = Cli::command();
    for (name, tool) in ONLY_SOME_SYSTEMS {
        if !available(tool) {
            command = command.mut_subcommand(*name, |c| c.hide(true));
        }
    }
    if !available("programs.measure") {
        command = command.mut_subcommand("programs", |c| c.mut_arg("measure", |a| a.hide(true)));
    }
    command = command.mut_subcommand("maintenance", |mut m| {
        for (name, tool) in MAINTENANCE_ONLY_SOME {
            if !available(tool) {
                m = m.mut_subcommand(*name, |c| c.hide(true));
            }
        }
        m
    });
    Cli::from_arg_matches(&command.get_matches()).unwrap_or_else(|e| e.exit())
}

fn main() -> ExitCode {
    let cli = parse();
    rewind_os_i18n::init(cli.lang.as_deref());
    rewind_os_engine::update::tidy();
    let mut json = cli.json;
    let top = match &cli.command {
        Command::Scan { top, .. }
        | Command::Duplicates { top, .. }
        | Command::Dev(Dev::Find { top, .. })
        | Command::Processes(Processes::List { top }) => *top,
        _ => 20,
    };
    let elevated_helper = matches!(cli.command, Command::Run { elevated: true, .. });
    let request = match build(cli.command, &mut json) {
        Ok(Some(request)) => request,
        Ok(None) => return ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{}", paint::warn(message));
            return ExitCode::from(2);
        }
    };
    let task = Arc::new(Task::new());
    stop_on_ctrl_c(&task);
    let reporter = (!json && std::io::stderr().is_terminal()).then(|| spawn_reporter(&task));
    let result = if elevated_helper {
        Engine::new().run_unrecorded(request, &task)
    } else {
        Engine::new().run(request, &task)
    };
    drop(reporter);
    match result {
        Ok(response) => {
            if json {
                match serde_json::to_string_pretty(&response) {
                    Ok(text) => println!("{text}"),
                    Err(err) => {
                        eprintln!("{err}");
                        return ExitCode::FAILURE;
                    }
                }
            } else {
                print_human(&response, top);
            }
            if task.is_cancelled() {
                // Stopped with Ctrl+C: what was printed is incomplete.
                if !json && matches!(response, Response::Programs(_)) {
                    eprintln!(
                        "{}",
                        paint::warn(tr("Measuring stopped. The sizes measured so far are kept."))
                    );
                }
                ExitCode::from(130)
            } else if partly_failed(&response) {
                // What was printed says which items failed; a script sees it too.
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(err) => {
            let text = match err.message() {
                Some((key, args)) => {
                    let args: Vec<(&str, &str)> =
                        args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                    trf(key, &args)
                }
                None => err.to_string(),
            };
            eprintln!("{}: {text}", paint::error(tr("Error")));
            ExitCode::FAILURE
        }
    }
}

/// Turns the command line into a request. `Ok(None)` means the command was handled here.
fn build(command: Command, json: &mut bool) -> Result<Option<Request>, String> {
    let confirm = |yes: bool| {
        if yes {
            Ok(())
        } else {
            Err(tr("This changes your system. Run it again with --yes to confirm.").to_owned())
        }
    };
    Ok(Some(match command {
        Command::Commands => {
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(TOOLS).map_err(|e| e.to_string())?
                );
            } else {
                // Only this system's tools; `--json` lists every one, with the systems of each.
                for tool in TOOLS.iter().filter(|t| t.available()) {
                    let mark = if tool.changes_system { "*" } else { " " };
                    println!("{mark} {:<40} {}", tool.id, tr(tool.summary));
                }
                println!("\n* {}", tr("changes your system"));
                let others = TOOLS.iter().filter(|t| !t.available()).count();
                if others > 0 {
                    println!(
                        "{}",
                        paint::muted(trf(
                            "{n} tools of other systems are not listed (--json lists them all).",
                            &[("n", &others.to_string())],
                        ))
                    );
                }
            }
            return Ok(None);
        }
        Command::Tui { path } => {
            if !std::io::stdout().is_terminal() {
                return Err(tr("The terminal interface needs a terminal.").to_owned());
            }
            rewind_os_tui::run(path).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Command::Overview => Request::SystemOverview,
        Command::Recommend => Request::Recommendations,
        Command::Report(ReportOf::Scan { path, out, yes }) => Request::ReportExport {
            format: report_format(&out)?,
            source: rewind_os_engine::report::Source::Scan { root: path },
            out,
            overwrite: yes,
        },
        Command::Report(ReportOf::Activity { out, yes }) => Request::ReportExport {
            format: report_format(&out)?,
            source: rewind_os_engine::report::Source::Activity,
            out,
            overwrite: yes,
        },
        Command::History { undo: None, .. } => Request::ActivityList,
        Command::History { undo: Some(n), yes } => {
            confirm(yes)?;
            let listed = Engine::new()
                .run(Request::ActivityList, &Task::new())
                .map_err(|e| e.to_string())?;
            let Response::Activity(report) = listed else {
                return Err(tr(rewind_os_engine::activity::NOTHING_TO_PUT_BACK).to_owned());
            };
            let entry = n
                .checked_sub(1)
                .and_then(|i| report.entries.get(i))
                .filter(|e| !e.restorable.is_empty())
                .ok_or_else(|| tr(rewind_os_engine::activity::NOTHING_TO_PUT_BACK).to_owned())?;
            Request::ActivityUndo { at: entry.at }
        }
        Command::Mcp { log: true, .. } => {
            let lines = mcp::tail(60);
            if lines.is_empty() {
                println!("{}", tr("No assistant has connected yet."));
            }
            for line in lines {
                println!("{line}");
            }
            if let Some(path) = mcp::log_file() {
                println!("\n{}", paint::muted(path.display()));
            }
            return Ok(None);
        }
        Command::Mcp {
            read_roots,
            write_roots,
            allow_system_changes,
            ..
        } => {
            let policy = mcp::Policy {
                read_roots,
                write_roots,
                allow_system_changes,
            };
            mcp::serve(&policy).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Command::Tweaks(Tweaks::List) => Request::TweaksList,
        Command::Apps(Apps::List) => Request::AppsList,
        Command::Apps(Apps::Remove {
            mut ids,
            recommended,
            yes,
        }) => {
            confirm(yes)?;
            if recommended
                && let Ok(Response::Apps(apps)) = rewind_os_engine::Engine::new()
                    .run(Request::AppsList, &rewind_os_engine::Task::new())
            {
                ids.extend(apps.into_iter().filter(|a| a.recommended).map(|a| a.id));
            }
            ids.sort();
            ids.dedup();
            if ids.is_empty() {
                return Err(tr("Nothing to remove.").to_owned());
            }
            Request::AppsRemove { ids }
        }
        Command::Tweaks(Tweaks::Apply {
            ids,
            recommended,
            yes,
        }) => {
            confirm(yes)?;
            let mut ids = ids;
            if recommended {
                ids.extend(
                    rewind_os_engine::tweaks::CATALOG
                        .iter()
                        .filter(|t| t.recommended)
                        .map(|t| t.id.to_owned()),
                );
            }
            if ids.is_empty() {
                return Err(tr("Name at least one setting, or pass --recommended.").to_owned());
            }
            return apply_tweaks(&ids, *json).map(|()| None);
        }
        Command::Tweaks(Tweaks::Undo { id, yes }) => {
            confirm(yes)?;
            Request::TweakSet { id, applied: false }
        }
        Command::Scan { path, .. } => Request::DiskScan { root: path },
        Command::Duplicates {
            path,
            min_mb,
            similar_photos,
            ..
        } => Request::Duplicates {
            root: path,
            min_bytes: Some(min_mb.saturating_mul(1024 * 1024)),
            similar_photos,
        },
        Command::Files { dir } => Request::ListFiles { dir },
        Command::Dev(Dev::Find { path, .. }) => Request::DevFind { root: path },
        Command::Dev(Dev::Clean { paths, yes }) => {
            confirm(yes)?;
            if paths.is_empty() {
                return Err(tr("Name at least one build folder.").to_owned());
            }
            Request::DevClean { paths }
        }
        Command::Boot => Request::BootReport,
        Command::Processes(Processes::List { .. }) => Request::ProcessesList,
        Command::Processes(Processes::Close { name, force, yes }) => {
            confirm(yes)?;
            let listed = Engine::new()
                .run(Request::ProcessesList, &Task::new())
                .map_err(|e| e.to_string())?;
            let Response::Processes(report) = listed else {
                return Err(tr("No running program has that name.").to_owned());
            };
            // One the app may close if there is one; otherwise the engine says why not.
            let mut named: Vec<_> = report
                .programs
                .into_iter()
                .filter(|p| p.name.eq_ignore_ascii_case(&name))
                .collect();
            named.sort_by_key(|p| p.refusal.is_some());
            let program = named
                .into_iter()
                .next()
                .ok_or_else(|| tr("No running program has that name.").to_owned())?;
            Request::ProcessesClose {
                name: program.name,
                pids: program.pids,
                force,
            }
        }
        Command::Vdisks(Vdisks::List) => Request::VdiskList,
        Command::Vdisks(Vdisks::Compact { disk, yes }) => {
            confirm(yes)?;
            let listed = Engine::new()
                .run(Request::VdiskList, &Task::new())
                .map_err(|e| e.to_string())?;
            let Response::VirtualDisks(report) = listed else {
                return Err(tr("This is not one of the virtual disks Rewind OS found.").to_owned());
            };
            let found = report
                .disks
                .into_iter()
                .find(|d| {
                    d.name.eq_ignore_ascii_case(&disk)
                        || d.path.to_string_lossy().eq_ignore_ascii_case(&disk)
                })
                .ok_or_else(|| {
                    tr("This is not one of the virtual disks Rewind OS found.").to_owned()
                })?;
            Request::VdiskCompact { path: found.path }
        }
        Command::Drivers(Drivers::List) => Request::DriversList,
        Command::Drivers(Drivers::Problems) => Request::DriverProblems,
        Command::Drivers(Drivers::Clean { packages, yes }) => {
            confirm(yes)?;
            Request::DriversClean { packages }
        }
        Command::Battery => Request::BatteryHealth,
        Command::Schedule(Schedule::Status) => Request::ScheduleStatus,
        Command::Schedule(Schedule::On {
            every_four_weeks,
            yes,
        }) => {
            confirm(yes)?;
            Request::ScheduleSet {
                frequency: Some(if every_four_weeks {
                    rewind_os_engine::schedule::Frequency::FourWeeks
                } else {
                    rewind_os_engine::schedule::Frequency::Weekly
                }),
            }
        }
        // Turning it off removes nothing but the schedule.
        Command::Schedule(Schedule::Off) => Request::ScheduleSet { frequency: None },
        Command::Schedule(Schedule::Run { yes }) => {
            confirm(yes)?;
            Request::ScheduleRun
        }
        Command::Kernels(Kernels::List) => Request::KernelsList,
        Command::Kernels(Kernels::Clean { releases, yes }) => {
            confirm(yes)?;
            Request::KernelsClean { releases }
        }
        Command::Upgrade(Upgrade::Report) => Request::UpgradeReport,
        Command::Upgrade(Upgrade::Settings) => Request::UpgradeSettings,
        Command::Snapshots(Snapshots::List) => Request::SnapshotsList,
        Command::Snapshots(Snapshots::Clean { yes }) => {
            confirm(yes)?;
            Request::SnapshotsClean
        }
        Command::Docker(Docker::Report) => Request::DockerReport,
        Command::Docker(Docker::Clean { yes }) => {
            confirm(yes)?;
            Request::DockerClean
        }
        Command::Snaps(Snaps::List) => Request::SnapsList,
        Command::Snaps(Snaps::Clean { revisions, yes }) => {
            confirm(yes)?;
            Request::SnapsClean { revisions }
        }
        Command::Flatpak(Flatpak::List) => Request::FlatpakList,
        Command::Flatpak(Flatpak::Clean { runtimes, yes }) => {
            confirm(yes)?;
            Request::FlatpakClean { runtimes }
        }
        Command::Onedrive(Onedrive::List) => Request::OneDriveList,
        Command::Onedrive(Onedrive::Free { paths, yes }) => {
            confirm(yes)?;
            Request::OneDriveFree { paths }
        }
        Command::Restore(Restore::List) => Request::RestoreList,
        Command::Restore(Restore::Clean { yes }) => {
            confirm(yes)?;
            Request::RestoreClean
        }
        Command::Power(Power::List) => Request::PowerList,
        Command::Power(Power::Settings) => Request::PowerSettings,
        Command::Power(Power::Set { plan, yes }) => {
            confirm(yes)?;
            let listed = Engine::new()
                .run(Request::PowerList, &Task::new())
                .map_err(|e| e.to_string())?;
            let Response::Power(report) = listed else {
                return Err(tr("This power plan is not on this computer.").to_owned());
            };
            let wanted = plan.to_ascii_lowercase();
            let kind = match wanted.as_str() {
                "saver" | "power-saver" => Some(rewind_os_engine::power::Kind::Saver),
                "balanced" => Some(rewind_os_engine::power::Kind::Balanced),
                "performance" | "high" => Some(rewind_os_engine::power::Kind::Performance),
                _ => None,
            };
            let found = report
                .plans
                .iter()
                .find(|p| p.id == wanted || Some(p.kind) == kind)
                .ok_or_else(|| tr("This power plan is not on this computer.").to_owned())?;
            Request::PowerSet {
                id: found.id.clone(),
            }
        }
        Command::Disks(Disks::Health) => Request::DiskHealth,
        Command::Disks(Disks::Optimize { yes }) => {
            confirm(yes)?;
            Request::DiskOptimize
        }
        Command::Update(Update::Check) => Request::UpdateCheck { now: true },
        Command::Update(Update::On) => Request::UpdateAuto { enabled: true },
        Command::Update(Update::Off) => Request::UpdateAuto { enabled: false },
        Command::Update(Update::Install { yes }) => {
            confirm(yes)?;
            Request::UpdateInstall { restart: false }
        }
        Command::Clean(Clean::Analyze) => Request::CleanupAnalyze,
        Command::Clean(Clean::Show { category }) => Request::CleanupPreview { category },
        Command::Clean(Clean::Run {
            mut categories,
            defaults,
            yes,
        }) => {
            confirm(yes)?;
            if defaults {
                categories.extend(
                    cleanup::categories()
                        .iter()
                        .filter(|c| c.selected_by_default)
                        .map(|c| c.id.to_owned()),
                );
            }
            if categories.is_empty() {
                return Err(tr("Name at least one category, or pass --defaults.").to_owned());
            }
            Request::CleanupRun { categories }
        }
        Command::Programs { measure: true } => Request::ProgramsMeasure,
        Command::Programs { measure: false } => Request::ProgramsList,
        Command::Models {
            remove: Some(id),
            yes,
        } => {
            confirm(yes)?;
            Request::ModelRemove { id }
        }
        Command::Models { remove: None, .. } => Request::ModelsList,
        Command::Devtools {
            remove: Some(id),
            yes,
        } => {
            confirm(yes)?;
            Request::DevtoolRemove { id }
        }
        Command::Devtools { remove: None, .. } => Request::DevtoolsList,
        Command::Vms => Request::VmsList,
        Command::Backups { remove, yes } => {
            if remove.is_empty() {
                Request::BackupsList
            } else {
                confirm(yes)?;
                Request::BackupsRemove { paths: remove }
            }
        }
        Command::Games {
            uninstall: Some(id),
            yes,
            ..
        } => {
            confirm(yes)?;
            Request::GameUninstall { id }
        }
        Command::Games { by_play, .. } => {
            GAMES_BY_PLAY.store(by_play, std::sync::atomic::Ordering::Relaxed);
            Request::GamesList
        }
        Command::Uninstall { key, yes } => {
            confirm(yes)?;
            Request::ProgramUninstall { key }
        }
        Command::Leftovers {
            keep: Some(path), ..
        } => Request::LeftoversKeep { path },
        Command::Leftovers {
            unkeep: Some(path), ..
        } => Request::LeftoversUnkeep { path },
        Command::Leftovers { kept: true, .. } => Request::LeftoversKept,
        Command::Leftovers { registry: true, .. } => Request::RegistryLeftovers,
        Command::Leftovers { .. } => Request::LeftoversFind,
        Command::Trash { paths, yes } => {
            confirm(yes)?;
            Request::FilesTrash { paths }
        }
        Command::TrashEmpty { paths, yes } => {
            confirm(yes)?;
            Request::EmptyFoldersTrash { paths }
        }
        Command::Startup(Startup::List) => Request::StartupList,
        Command::Startup(Startup::Enable { id, yes }) => {
            confirm(yes)?;
            Request::StartupSet { id, enabled: true }
        }
        Command::Startup(Startup::Disable { id, yes }) => {
            confirm(yes)?;
            Request::StartupSet { id, enabled: false }
        }
        Command::Maintenance(Maintenance::Store) => Request::AnalyzeComponentStore,
        Command::Maintenance(Maintenance::Cleanup { yes }) => {
            confirm(yes)?;
            Request::ComponentCleanup
        }
        Command::Maintenance(Maintenance::Hibernation { state, yes }) => {
            confirm(yes)?;
            Request::Hibernation {
                enabled: state == "on",
            }
        }
        Command::Maintenance(Maintenance::CompactOs { state, yes }) => {
            if state == "status" {
                Request::CompactOsStatus
            } else {
                confirm(yes)?;
                Request::CompactOsSet { on: state == "on" }
            }
        }
        Command::Maintenance(Maintenance::ReservedStorage { state, yes }) => {
            if state == "status" {
                Request::ReservedStorageStatus
            } else {
                confirm(yes)?;
                Request::ReservedStorageSet { on: state == "on" }
            }
        }
        Command::Maintenance(Maintenance::Journal) => Request::JournalUsage,
        Command::Maintenance(Maintenance::JournalClean { yes }) => {
            confirm(yes)?;
            Request::JournalVacuum
        }
        Command::Run { request, .. } => {
            *json = true;
            serde_json::from_str(&request).map_err(|e| format!("{}: {e}", tr("Invalid request")))?
        }
    }))
}

/// Whether an answer says some of what was asked failed: an item with an error or refused by
/// the safety checks, or a list of what could not be done (`failed`), in the answer or in one
/// run with administrator rights.
fn partly_failed(response: &Response) -> bool {
    fn failed(value: &serde_json::Value) -> bool {
        let data = &value["data"];
        if value["kind"] == "elevated" {
            return failed(data);
        }
        // An item that failed (`error`) or that the safety checks refused (`refused`). Files a
        // cleanup left because they were in use are counted, not failures.
        let has_error = |item: &serde_json::Value| {
            ["error", "refused"]
                .iter()
                .any(|key| item.get(key).is_some_and(|e| !e.is_null()))
        };
        match data {
            serde_json::Value::Array(items) => items.iter().any(has_error),
            serde_json::Value::Object(fields) => fields
                .get("failed")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|f| !f.is_empty()),
            _ => false,
        }
    }
    serde_json::to_value(response).is_ok_and(|v| failed(&v))
}

/// The first Ctrl+C asks the running request to stop: a scan then reports what it found so
/// far, marked as stopped, and a cleanup what it removed. The second one quits at once. Without
/// a handler Ctrl+C quits as usual.
fn stop_on_ctrl_c(task: &Arc<Task>) {
    let task = Arc::clone(task);
    let _ = ctrlc::set_handler(move || {
        if task.is_cancelled() {
            std::process::exit(130);
        }
        task.cancel();
        eprintln!(
            "\r\x1b[2K{}",
            paint::warn(tr("Stopping… press Ctrl+C again to quit at once."))
        );
    });
}

/// Prints progress to stderr until dropped: the stage, what it counted and how long it took.
struct Reporter {
    done: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Reporter {
    fn drop(&mut self) {
        self.done.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        eprint!("\r\x1b[2K");
    }
}

fn spawn_reporter(task: &Arc<Task>) -> Reporter {
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let handle = {
        let task = Arc::clone(task);
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let p = task.snapshot();
                if !p.stage.is_empty() {
                    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    eprint!(
                        "\r\x1b[2K{} · {} · {} · {}",
                        paint::heading(tr(p.stage)),
                        trf("{n} items", &[("n", &count(p.items))]),
                        paint::size(bytes(p.bytes)),
                        paint::muted(duration_ms(elapsed - elapsed % 1000)),
                    );
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        })
    };
    Reporter {
        done,
        handle: Some(handle),
    }
}

/// Applies several settings one by one and reports each, so one failure does not hide the rest.
fn apply_tweaks(ids: &[String], json: bool) -> Result<(), String> {
    let engine = Engine::new();
    let mut failed = false;
    for id in ids {
        let outcome = engine.run(
            Request::TweakSet {
                id: id.clone(),
                applied: true,
            },
            &Task::new(),
        );
        match outcome {
            Ok(_) if json => println!("{{\"id\":{id:?},\"ok\":true}}"),
            Ok(_) => println!("{} {id}", tr("Applied")),
            Err(err) => {
                failed = true;
                if json {
                    println!(
                        "{{\"id\":{id:?},\"ok\":false,\"error\":{:?}}}",
                        err.to_string()
                    );
                } else {
                    println!("{}: {id}: {err}", tr("Error"));
                }
            }
        }
    }
    if failed {
        Err(tr("Some settings could not be applied.").to_owned())
    } else {
        Ok(())
    }
}

fn print_human(response: &Response, top: usize) {
    match response {
        Response::Overview(o) => {
            println!("{}: {}", tr("System"), o.os);
            println!(
                "{}: {} ({} {})",
                tr("Processor"),
                o.cpu,
                o.cpu_threads,
                tr("threads")
            );
            println!(
                "{}: {} / {}",
                tr("Memory in use"),
                bytes(o.memory_used),
                bytes(o.memory_total)
            );
            println!(
                "{}: {}",
                tr("Administrator"),
                if o.elevated { tr("Yes") } else { tr("No") }
            );
            println!();
            for d in &o.drives {
                let pct = if d.total > 0 {
                    d.used() as f64 * 100.0 / d.total as f64
                } else {
                    0.0
                };
                println!(
                    "{:<6} {:>10} {} {:>10} ({pct:.0}%)  {} {}",
                    d.mount.display(),
                    bytes(d.used()),
                    tr("of"),
                    bytes(d.total),
                    d.file_system,
                    d.label
                );
                if let Some(trend) = o.trend(&d.mount)
                    && let Some(loss) = trend.weekly_loss()
                {
                    let size = bytes(loss);
                    let text = match trend.full_in_weeks() {
                        Some(weeks) => trf(
                            "Full in about {weeks} weeks at {size} a week",
                            &[("weeks", &weeks.to_string()), ("size", &size)],
                        ),
                        None => trf("Loses {size} of free space a week", &[("size", &size)]),
                    };
                    println!("       {}", paint::warn(text));
                }
            }
            for f in &o.system_files {
                println!("{:<24} {:>10}", f.path.display(), bytes(f.bytes));
            }
        }
        Response::Scan(tree) => {
            if let Some(root) = tree.root_node() {
                println!(
                    "{}: {} ({}) · {} · {} ms",
                    paint::heading(tree.root.display()),
                    paint::size(bytes(root.bytes)),
                    trf("{size} on disk", &[("size", &bytes(root.disk_bytes))]),
                    trf("{n} files", &[("n", &count(root.files))]),
                    tree.elapsed_ms
                );
            }
            if tree.from_file_table {
                println!("{}", tr("Read from the master file table"));
            }
            if tree.cancelled {
                println!(
                    "{}",
                    paint::warn(tr("The scan was stopped; sizes are incomplete."))
                );
            }
            if tree.unreadable_dirs > 0 {
                println!(
                    "{}",
                    paint::warn(trf(
                        "{n} folders could not be read (administrator rights may help).",
                        &[("n", &count(tree.unreadable_dirs))]
                    ))
                );
            }
            if tree.hard_linked_bytes > 0 {
                println!(
                    "{}",
                    trf(
                        "{size} of hard links (one file under several names) was counted once.",
                        &[("size", &bytes(tree.hard_linked_bytes))]
                    )
                );
            }
            for (point, original) in &tree.repeated_mounts {
                println!(
                    "{}",
                    trf(
                        "{folder} shows {original} again; its files were counted there.",
                        &[
                            ("folder", &point.display().to_string()),
                            ("original", &original.display().to_string()),
                        ]
                    )
                );
            }
            match &tree.history {
                Some(rewind_os_engine::history::Comparison::Changes {
                    since,
                    before,
                    after,
                    grew,
                    shrank,
                    ..
                }) => {
                    println!(
                        "{}",
                        trf(
                            "Since the scan of {date}: {before} then, {after} now.",
                            &[
                                ("date", &local_date(*since)),
                                ("before", &bytes(*before)),
                                ("after", &bytes(*after)),
                            ]
                        )
                    );
                    for (title, list) in
                        [(tr("Grew the most"), grew), (tr("Shrank the most"), shrank)]
                    {
                        if list.is_empty() {
                            continue;
                        }
                        println!("\n{}", paint::heading(title));
                        for change in list {
                            println!(
                                "{}  {}",
                                paint::size(format!("{:>12}", signed_bytes(change.delta()))),
                                change.path.display()
                            );
                        }
                    }
                }
                Some(rewind_os_engine::history::Comparison::Nothing { reason }) => {
                    println!("{}", tr(reason));
                }
                None => {}
            }
            println!("\n{}", paint::heading(tr("Largest folders")));
            for (id, node) in tree
                .children(rewind_os_engine::scan::ScanTree::ROOT)
                .take(top)
            {
                println!(
                    "{}  {}",
                    paint::size(format!("{:>10}", bytes(node.bytes))),
                    tree.path(id).display()
                );
            }
            println!("\n{}", paint::heading(tr("Largest files")));
            for f in tree.top_files.iter().take(top) {
                println!(
                    "{}  {}",
                    paint::size(format!("{:>10}", bytes(f.bytes))),
                    f.path.display()
                );
            }
            if !tree.old_files.is_empty() {
                println!(
                    "\n{}",
                    paint::heading(trf(
                        "Files of {size} or more not changed in over a year",
                        &[("size", &bytes(rewind_os_engine::scan::OLD_MIN_BYTES))]
                    ))
                );
                for f in tree.old_files.iter().take(top) {
                    let date = f.modified.map(local_date).unwrap_or_default();
                    println!(
                        "{}  {}  {}",
                        paint::size(format!("{:>10}", bytes(f.bytes))),
                        paint::muted(date),
                        f.path.display()
                    );
                }
            }
            if !tree.empty_folders.is_empty() {
                println!(
                    "\n{}",
                    trf(
                        "{n} empty folders (rewind-os-cli trash-empty <path>… --yes)",
                        &[("n", &count(tree.empty_folders.len() as u64))]
                    )
                );
                for p in tree.empty_folders.iter().take(top) {
                    println!("  {}", p.display());
                }
            }
        }
        Response::Duplicates(report) => {
            println!(
                "{}",
                trf(
                    "{n} sets of identical files; keeping one copy of each frees {size}.",
                    &[
                        (
                            "n",
                            &count(report.sets.iter().filter(|s| !s.similar).count() as u64)
                        ),
                        ("size", &bytes(report.reclaimable())),
                    ]
                )
            );
            if report.cancelled {
                println!(
                    "{}",
                    paint::warn(tr(
                        "The search was stopped; some duplicates may be missing."
                    ))
                );
            }
            if report.unreadable > 0 {
                println!(
                    "{}",
                    paint::warn(trf(
                        "{n} files or folders could not be read.",
                        &[("n", &count(report.unreadable))]
                    ))
                );
            }
            if report.cloud_skipped > 0 {
                println!(
                    "{}",
                    paint::warn(trf(
                        "{n} files that are only in the cloud were not compared.",
                        &[("n", &count(report.cloud_skipped))]
                    ))
                );
            }
            if report.program_folders_skipped > 0 {
                println!(
                    "{}",
                    trf(
                        "{n} program folders were not searched: each program needs its own copy of its files.",
                        &[("n", &count(report.program_folders_skipped))]
                    )
                );
            }
            if report.similar_photos {
                let similar: Vec<_> = report.similar().collect();
                println!(
                    "{}",
                    trf(
                        "{n} sets of similar photos, up to {size} if you keep one of each. Nothing is chosen for you: they are not the same picture.",
                        &[
                            ("n", &count(similar.len() as u64)),
                            (
                                "size",
                                &bytes(similar.iter().map(|s| s.reclaimable()).sum())
                            ),
                        ]
                    )
                );
                if report.photos_unreadable > 0 {
                    println!(
                        "{}",
                        paint::warn(trf(
                            "{n} photos could not be read to compare.",
                            &[("n", &count(report.photos_unreadable))]
                        ))
                    );
                }
            }
            let identical = report.sets.iter().filter(|s| !s.similar);
            for set in identical.take(top) {
                println!(
                    "\n{} × {}",
                    bytes(set.bytes),
                    count(set.copies.len() as u64)
                );
                for copy in &set.copies {
                    println!("  {}", copy.path.display());
                }
            }
            for set in report.similar().take(top) {
                println!(
                    "\n{}",
                    paint::heading(trf(
                        "{n} similar photos",
                        &[("n", &count(set.copies.len() as u64))]
                    ))
                );
                for copy in &set.copies {
                    let pixels = copy
                        .pixels
                        .map(|(w, h)| format!("{w} × {h}"))
                        .unwrap_or_default();
                    println!(
                        "  {}  {:>11}  {}",
                        paint::size(format!("{:>10}", bytes(copy.bytes))),
                        pixels,
                        copy.path.display()
                    );
                }
            }
        }
        Response::Files(files) => {
            for f in files {
                println!(
                    "{}  {}",
                    paint::size(format!("{:>10}", bytes(f.bytes))),
                    f.path.display()
                );
            }
        }
        Response::CleanupAnalysis(reports) => {
            let mut total = 0;
            for r in reports.iter().filter(|r| r.present || r.bytes > 0) {
                let state = if r.blocked {
                    tr("needs administrator").to_owned()
                } else if let Some(note) = &r.note {
                    note.clone()
                } else {
                    bytes(r.bytes)
                };
                total += r.bytes;
                let mark = if r.category.selected_by_default {
                    "*"
                } else {
                    " "
                };
                println!(
                    "{mark} {:<32} {:>18}  {}",
                    r.category.id,
                    state,
                    tr(r.category.name)
                );
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Total")),
                paint::size(bytes(total))
            );
            println!("* {}", tr("included by --defaults"));
        }
        Response::CleanupDone(results) => {
            let mut freed = 0;
            for r in results {
                freed += r.bytes;
                let mut line = format!("{:<32} {:>10}", r.id, bytes(r.bytes));
                if r.failed > 0 {
                    line.push_str(&format!(
                        "  {}",
                        trf("{n} files in use were kept", &[("n", &count(r.failed))])
                    ));
                }
                if let Some(reason) = r.skipped {
                    line.push_str(&format!("  {}", tr(reason)));
                }
                if let Some(err) = &r.error {
                    line.push_str(&format!("  {}: {err}", tr("Error")));
                }
                println!("{line}");
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Freed")),
                paint::size(bytes(freed))
            );
        }
        Response::Models(report) => {
            if report.models.is_empty() {
                println!("{}", tr("No models of Ollama or Hugging Face were found."));
                return;
            }
            for m in &report.models {
                println!(
                    "{}  {:<13} {}  ({})",
                    paint::size(format!("{:>10}", bytes(m.bytes))),
                    m.source.label(),
                    m.name,
                    m.id
                );
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Space they take")),
                paint::size(bytes(report.bytes))
            );
        }
        Response::ModelRemoved(done) => {
            println!(
                "{}",
                trf(
                    "{name} was removed: {size} freed",
                    &[("name", &done.name), ("size", &bytes(done.bytes))]
                )
            );
            for (path, why) in &done.failed {
                println!("{}", paint::warn(format!("{}: {why}", path.display())));
            }
        }
        Response::VirtualMachines(report) => {
            for note in &report.notes {
                eprintln!("{}", paint::warn(tr(note)));
            }
            if report.machines.is_empty() {
                println!("{}", tr("No virtual machines were found on this computer."));
                return;
            }
            for m in &report.machines {
                // When it was last used, where that can be told; blank when unknown.
                let used = m
                    .last_used
                    .map(rewind_os_engine::format::local_date)
                    .unwrap_or_default();
                println!(
                    "{}  {used:<10}  {:<16}  {}  {}",
                    paint::size(format!("{:>10}", bytes(m.bytes))),
                    tr(m.kind.label()),
                    m.name,
                    paint::muted(m.folder.display())
                );
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Space they take")),
                paint::size(bytes(report.bytes))
            );
        }
        Response::Backups(report) => {
            for path in &report.unreadable {
                eprintln!(
                    "{}",
                    paint::warn(format!(
                        "{}: {}",
                        path.display(),
                        tr(rewind_os_engine::backups::UNREADABLE)
                    ))
                );
            }
            if report.backups.is_empty() {
                println!(
                    "{}",
                    tr("No iPhone or iPad backups were found on this computer.")
                );
                return;
            }
            for b in &report.backups {
                let date = b
                    .date
                    .map(rewind_os_engine::format::local_date)
                    .unwrap_or_default();
                let newest = if b.newest {
                    format!("  {}", paint::good(tr("Newest of this device")))
                } else {
                    String::new()
                };
                println!(
                    "{}  {date:<10}  {}  {}{newest}",
                    paint::size(format!("{:>10}", bytes(b.bytes))),
                    b.device,
                    b.version
                        .as_deref()
                        .map(|v| trf("iOS {version}", &[("version", v)]))
                        .unwrap_or_default(),
                );
                println!("            {}", b.path.display());
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Space they take")),
                paint::size(bytes(report.bytes))
            );
        }
        Response::Devtools(report) => {
            if report.versions.is_empty() {
                println!(
                    "{}",
                    tr(
                        "No other versions of rustup, nvm, pyenv, conda, the Android SDK or Xcode were found on this computer."
                    )
                );
                return;
            }
            for v in &report.versions {
                let note = if v.in_use {
                    format!("  {}", paint::good(tr("In use")))
                } else {
                    format!("  ({})", v.id)
                };
                println!(
                    "{}  {:<22} {}{note}",
                    paint::size(format!("{:>10}", bytes(v.bytes))),
                    tr(v.kind.label()),
                    v.name,
                );
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Not in use")),
                paint::size(bytes(report.removable))
            );
        }
        Response::DevtoolRemoved(done) => {
            println!(
                "{}",
                trf(
                    done.message,
                    &[("name", &done.name), ("size", &bytes(done.bytes))]
                )
            );
        }
        Response::Games(games) => {
            if games.is_empty() {
                println!(
                    "{}",
                    trf(
                        "No games installed with {stores} were found.",
                        &[("stores", &rewind_os_engine::games::store_names())]
                    )
                );
                return;
            }
            let mut games: Vec<&rewind_os_engine::games::Game> = games.iter().collect();
            if GAMES_BY_PLAY.load(std::sync::atomic::Ordering::Relaxed) {
                games.sort_by_key(|g| (g.last_played.is_none(), g.last_played));
            }
            for g in &games {
                // When it was last played, where Steam recorded it; blank when unknown.
                let played = g
                    .last_played
                    .map(rewind_os_engine::format::local_date)
                    .unwrap_or_default();
                println!(
                    "{}  {:<10}  {:<10}  {}  {}",
                    paint::size(format!("{:>10}", bytes(g.bytes))),
                    played,
                    g.store.name(),
                    g.name,
                    paint::muted(&g.id)
                );
            }
            println!(
                "\n{}: {}",
                paint::heading(tr("Space they take")),
                paint::size(bytes(games.iter().map(|g| g.bytes).sum()))
            );
        }
        Response::Programs(programs) => {
            for p in programs {
                let size = p.size().map(bytes).unwrap_or_default();
                // When it was last opened, where the system records it; blank when unknown.
                let opened = p
                    .last_used
                    .map(rewind_os_engine::format::local_date)
                    .unwrap_or_default();
                println!(
                    "{:<50} {:<18} {:>10}  {:<10}  {}",
                    p.name,
                    p.version.as_deref().unwrap_or(""),
                    size,
                    opened,
                    p.publisher.as_deref().unwrap_or("")
                );
            }
        }
        Response::Kept(list) => {
            if list.is_empty() {
                println!("{}", tr("No folder is kept."));
            }
            for k in list {
                println!(
                    "{}  {}",
                    paint::muted(rewind_os_engine::format::local_date(k.at)),
                    k.path.display()
                );
            }
        }
        Response::Leftovers(found) => {
            if found.is_empty() {
                println!("{}", tr("No leftover folders found."));
            }
            for l in found {
                println!(
                    "{}  {:<8} {}",
                    paint::size(format!("{:>10}", bytes(l.bytes))),
                    format!("{:?}", l.confidence),
                    l.path.display()
                );
            }
        }
        Response::RegistryLeftovers(keys) => {
            if keys.is_empty() {
                println!("{}", tr("No leftover registry keys found."));
            }
            for k in keys {
                println!("{}", k.key);
            }
            if !keys.is_empty() {
                println!(
                    "\n{}",
                    paint::heading(tr(
                        "Report only: Rewind OS never removes registry keys. Export a key in Registry Editor before removing it by hand."
                    ))
                );
            }
        }
        Response::Elevated(value) => match serde_json::to_string_pretty(value) {
            Ok(text) => println!("{text}"),
            Err(err) => eprintln!("{err}"),
        },
        Response::Apps(apps) => {
            if apps.is_empty() {
                println!("{}", tr("No preinstalled apps to remove."));
            }
            for a in apps {
                let mark = if a.recommended { "*" } else { " " };
                println!("{mark} {:<45} {}", a.id, tr(a.name));
            }
            if apps.iter().any(|a| a.recommended) {
                println!("\n* {}", tr("Suggested"));
            }
        }
        Response::AppsRemoved(results) => {
            for r in results {
                match &r.error {
                    None => println!("{}  {}", tr("Removed"), r.id),
                    Some(err) => println!("{}  {}: {err}", tr("Error"), r.id),
                }
            }
            println!(
                "{}",
                tr("Removed apps can be installed again from the Microsoft Store.")
            );
        }
        Response::Trashed(results) => {
            for r in results {
                match &r.error {
                    None => println!(
                        "{}  {}",
                        paint::size(format!("{:>10}", bytes(r.bytes))),
                        r.path.display()
                    ),
                    Some(err) => println!(
                        "{:>10}  {}  {}: {}",
                        "-",
                        r.path.display(),
                        paint::error(tr("Error")),
                        rewind_os_i18n::tr_text(err)
                    ),
                }
            }
            if results.iter().any(|r| r.error.is_none()) {
                println!("{}", tr("Space is freed when the recycle bin is emptied."));
            }
        }
        Response::BuildFolders(report) => {
            println!(
                "{}",
                trf(
                    "{n} build folders, {size} in total.",
                    &[
                        ("n", &count(report.folders.len() as u64)),
                        ("size", &bytes(report.total())),
                    ]
                )
            );
            if report.cancelled {
                println!(
                    "{}",
                    paint::warn(tr("The search was stopped; some folders may be missing."))
                );
            }
            if report.unreadable > 0 {
                println!(
                    "{}",
                    paint::warn(trf(
                        "{n} folders could not be read.",
                        &[("n", &count(report.unreadable))]
                    ))
                );
            }
            for f in report.folders.iter().take(top) {
                let used = f
                    .last_used
                    .map(rewind_os_engine::format::local_date)
                    .unwrap_or_default();
                println!(
                    "{}  {:<20} {:<10}  {}",
                    paint::size(format!("{:>10}", bytes(f.bytes))),
                    tr(f.kind.label()),
                    used,
                    f.path.display()
                );
            }
        }
        Response::BuildFoldersCleaned(results) => {
            for r in results {
                match r.refused {
                    Some(why) => println!(
                        "{:>10}  {}  {}",
                        "-",
                        r.path.display(),
                        rewind_os_i18n::tr_text(why)
                    ),
                    None if r.failed > 0 => println!(
                        "{}  {}  {}",
                        paint::size(format!("{:>10}", bytes(r.bytes))),
                        r.path.display(),
                        trf("{n} files in use were kept.", &[("n", &count(r.failed))])
                    ),
                    None => println!(
                        "{}  {}",
                        paint::size(format!("{:>10}", bytes(r.bytes))),
                        r.path.display()
                    ),
                }
            }
        }
        Response::Update(status) => {
            match (&status.latest, status.newer) {
                (Some(latest), true) => println!(
                    "{}",
                    trf(
                        "Rewind OS {latest} is out (this is {current}): {url}",
                        &[
                            ("latest", &latest.version),
                            ("current", status.current),
                            ("url", &latest.url),
                        ],
                    )
                ),
                (Some(_), false) => println!(
                    "{}",
                    trf(
                        "Rewind OS {current} is the newest version.",
                        &[("current", status.current)]
                    )
                ),
                (None, _) => println!("{}", tr("Rewind OS has not checked for new versions yet.")),
            }
            if !status.auto {
                println!(
                    "{}",
                    tr("The check at start is off; turn it on with: rewind-os-cli update on")
                );
            }
        }
        Response::UpdateInstalled(done)
            if done.way == rewind_os_engine::update::Way::PackageManager =>
        {
            println!(
                "{}",
                trf(
                    "The package manager updated Rewind OS to {version}.",
                    &[("version", &done.version)],
                )
            )
        }
        Response::UpdateInstalled(done) => match &done.folder {
            Some(folder) => println!(
                "{}",
                trf(
                    "Rewind OS {version} is installed in {folder}.",
                    &[
                        ("version", &done.version),
                        ("folder", &folder.display().to_string())
                    ],
                )
            ),
            None => println!(
                "{}",
                trf(
                    "The installer of Rewind OS {version} was started; follow its steps.",
                    &[("version", &done.version)],
                )
            ),
        },
        Response::Boot(report) => {
            use rewind_os_engine::format::local_date;
            match report.boots.first() {
                Some(last) => {
                    let mut line = trf(
                        "Last start: {time}",
                        &[("time", &duration_ms(last.total_ms))],
                    );
                    if let Some(desktop) = last.desktop_ms {
                        line.push_str(&format!(
                            " ({})",
                            trf(
                                "desktop ready after {time}",
                                &[("time", &duration_ms(desktop))]
                            )
                        ));
                    }
                    if let Some(at) = last.at {
                        line.push_str(&format!(", {}", local_date(at)));
                    }
                    println!("{line}");
                }
                None => println!("{}", tr("The system has no record of its starts yet.")),
            }
            if report.boots.len() > 1 {
                println!("\n{}", paint::heading(tr("Recent starts")));
                for b in &report.boots {
                    let date = b.at.map(local_date).unwrap_or_default();
                    println!("{:>12}  {date}", duration_ms(b.total_ms));
                }
            }
            if !report.slow.is_empty() {
                println!(
                    "\n{}",
                    if report.history {
                        tr("What made starts slower than usual")
                    } else {
                        tr("What took longest to start since the last start")
                    }
                );
                for s in report.slow.iter().take(top) {
                    let times = if report.history {
                        format!(
                            "  {}",
                            trf("{n} starts", &[("n", &count(u64::from(s.times)))])
                        )
                    } else {
                        String::new()
                    };
                    println!(
                        "{:>12}  {:<8} {}{times}",
                        duration_ms(s.delay_ms),
                        tr(s.kind.label()),
                        if s.name == s.file {
                            s.name.clone()
                        } else {
                            format!("{} ({})", s.name, s.file)
                        }
                    );
                }
            }
        }
        Response::Processes(report) => {
            println!(
                "{}: {:.0} %   {}: {} / {}   {}",
                tr("Processor"),
                report.cpu,
                tr("Memory in use"),
                bytes(report.memory_used),
                bytes(report.memory_total),
                trf("{n} processes", &[("n", &count(report.processes as u64))])
            );
            println!();
            for p in report.programs.iter().take(top) {
                let mut notes = Vec::new();
                if p.pids.len() > 1 {
                    notes.push(trf("{n} processes", &[("n", &count(p.pids.len() as u64))]));
                }
                if p.startup.is_some() {
                    notes.push(tr("starts with the system").to_owned());
                }
                if p.refusal.is_some() {
                    notes.push(tr("not closed by Rewind OS").to_owned());
                }
                println!(
                    "{:>6.1} %  {:>10}  {}{}",
                    p.cpu,
                    bytes(p.memory),
                    p.name,
                    if notes.is_empty() {
                        String::new()
                    } else {
                        format!("  ({})", notes.join(", "))
                    }
                );
            }
        }
        Response::VirtualDisks(report) => {
            if report.disks.is_empty() {
                println!(
                    "{}",
                    tr("No virtual disks of WSL or Docker Desktop were found.")
                );
            }
            for d in &report.disks {
                let inside = match (d.used_inside, d.reclaimable()) {
                    (Some(used), Some(free)) => trf(
                        "{used} used inside, about {free} to give back",
                        &[("used", &bytes(used)), ("free", &bytes(free))],
                    ),
                    _ if d.owner == rewind_os_engine::vdisks::Owner::Docker => {
                        tr("what Docker uses inside is not known").to_owned()
                    }
                    _ => tr("start it to see what it uses inside").to_owned(),
                };
                println!(
                    "{}  {:<20} {inside}",
                    paint::size(format!("{:>10}", bytes(d.bytes))),
                    d.name
                );
                println!("            {}", d.path.display());
            }
            if report.docker_running {
                println!(
                    "\n{}",
                    paint::heading(tr(
                        "Quit Docker Desktop first: it keeps WSL running, and the disk must not be in use."
                    ))
                );
            }
        }
        Response::Compacted(done) => {
            println!(
                "{}",
                trf(
                    "{name}: {before} → {after}",
                    &[
                        ("name", &done.name),
                        ("before", &bytes(done.before)),
                        ("after", &bytes(done.after))
                    ]
                )
            );
            if !done.output.is_empty() {
                println!("\n{}", done.output);
            }
        }
        Response::Drivers(report) => {
            if report.old.is_empty() {
                println!(
                    "{}",
                    paint::good(tr(
                        "No old driver packages: each driver has only the version in use."
                    ))
                );
            }
            for p in &report.old {
                println!(
                    "{}  {:<12} {} {} {}  {}",
                    paint::size(format!("{:>10}", bytes(p.bytes))),
                    p.published,
                    p.provider,
                    p.original,
                    p.version,
                    paint::muted(trf("newest: {version}", &[("version", &p.newest)]))
                );
            }
            println!(
                "\n{}",
                paint::heading(trf(
                    "{n} old driver packages take {size}.",
                    &[
                        ("n", &count(report.old.len() as u64)),
                        ("size", &bytes(report.reclaimable()))
                    ],
                ))
            );
            if report.old_in_use > 0 {
                println!(
                    "{}",
                    paint::muted(trf(
                        "{n} older packages stay because a device uses them.",
                        &[("n", &count(report.old_in_use as u64))],
                    ))
                );
            }
        }
        Response::DeviceProblems(problems) => {
            if problems.is_empty() {
                println!(
                    "{}",
                    paint::good(tr("Every device works: none has a driver problem."))
                );
            }
            for p in problems {
                println!(
                    "{}  {}  {}",
                    paint::warn(format!("{:>3}", p.code)),
                    paint::heading(&p.name),
                    paint::muted(tr(p.meaning()))
                );
            }
        }
        Response::DriversRemoved(done) => {
            println!(
                "{}",
                trf(
                    "Removed {n} old driver packages, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes))
                    ],
                )
            );
            for (name, why) in &done.failed {
                eprintln!("{}", paint::warn(format!("{name}: {}", tr_text(why))));
            }
        }
        Response::Schedule(status) => {
            match status.frequency {
                Some(f) => println!(
                    "{}",
                    paint::good(trf("On: {when}.", &[("when", tr(f.label()))]))
                ),
                None => println!("{}", tr("Off.")),
            }
            println!("{}", paint::heading(tr("What it cleans")));
            for id in &status.categories {
                let name = cleanup::categories()
                    .iter()
                    .find(|c| c.id == *id)
                    .map_or(*id, |c| tr(c.name));
                println!("  {name}");
            }
            match status.runs.first() {
                Some(run) => print_scheduled_run(run),
                None => println!("{}", paint::muted(tr("It has not run yet."))),
            }
        }
        Response::ScheduledRun(run) => print_scheduled_run(run),
        Response::Batteries(list) => {
            if list.is_empty() {
                println!("{}", tr("This computer has no battery."));
            }
            for b in list {
                println!("{}", paint::heading(&b.name));
                match (b.percent(), b.full_mwh, b.design_mwh) {
                    (Some(p), Some(full), Some(design)) => println!(
                        "  {}",
                        trf(
                            "It holds {percent} % of what it was made to hold: {now} of {design}.",
                            &[
                                ("percent", &p.to_string()),
                                ("now", &format!("{:.1} Wh", full as f64 / 1000.0)),
                                ("design", &format!("{:.1} Wh", design as f64 / 1000.0)),
                            ],
                        )
                    ),
                    (Some(p), _, _) => println!(
                        "  {}",
                        trf(
                            "It holds {percent} % of what it was made to hold.",
                            &[("percent", &p.to_string())],
                        )
                    ),
                    _ => println!("  {}", tr("This battery does not say how much it holds.")),
                }
                if let Some(cycles) = b.cycles {
                    println!(
                        "  {}",
                        trf("{n} charge cycles", &[("n", &count(u64::from(cycles)))])
                    );
                }
                if b.worn() {
                    println!(
                        "  {}",
                        paint::warn(tr(
                            "Worn: it lasts about that share of its first time on a charge."
                        ))
                    );
                }
            }
        }
        Response::Kernels(report) => {
            for k in &report.kernels {
                let why = if k.running {
                    tr("running now, kept")
                } else if k.newest {
                    tr("newest, kept")
                } else {
                    ""
                };
                println!(
                    "{}  {:<28} {}",
                    paint::size(format!("{:>10}", bytes(k.bytes))),
                    k.release,
                    paint::muted(why)
                );
            }
            let old = report.old().count();
            if report.kernels.is_empty() {
                println!("{}", tr(kernels::NO_PACKAGES));
            } else if old == 0 {
                println!(
                    "\n{}",
                    paint::good(tr(
                        "No old kernels: only the running one and the newest are installed."
                    ))
                );
            } else {
                println!(
                    "\n{}",
                    paint::heading(trf(
                        "{n} old kernels take {size}.",
                        &[
                            ("n", &count(old as u64)),
                            ("size", &bytes(report.reclaimable()))
                        ],
                    ))
                );
            }
        }
        Response::KernelsRemoved(done) => {
            println!(
                "{}",
                trf(
                    "Removed {n} old kernels, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes))
                    ],
                )
            );
            for (release, why) in &done.failed {
                eprintln!("{}", paint::warn(format!("{release}: {}", tr_text(why))));
            }
        }
        Response::CleanupPreview(p) => {
            println!(
                "{}\n",
                paint::heading(trf(
                    "{n} files, {size}, would be removed.",
                    &[
                        ("n", &count(p.total_files)),
                        ("size", &bytes(p.total_bytes))
                    ],
                ))
            );
            for (path, size) in p.files.iter().take(top) {
                println!(
                    "{}  {}",
                    paint::size(format!("{:>10}", bytes(*size))),
                    path.display()
                );
            }
            let shown = p.files.len().min(top) as u64;
            if p.total_files > shown {
                println!(
                    "{}",
                    paint::muted(trf(
                        "and {n} smaller files",
                        &[("n", &count(p.total_files - shown))]
                    ))
                );
            }
        }
        Response::Activity(report) => {
            if report.entries.is_empty() {
                println!(
                    "{}",
                    tr("Rewind OS has not changed anything on this computer yet.")
                );
            } else if report.freed > 0 {
                println!(
                    "{}\n",
                    paint::heading(trf(
                        "{size} freed so far",
                        &[("size", &bytes(report.freed))]
                    ))
                );
            }
            let can_undo = rewind_os_engine::tool("activity.undo").is_some_and(|t| t.available());
            let mut any = false;
            for (i, e) in report.entries.iter().enumerate() {
                let undo = (can_undo && !e.restorable.is_empty()).then(|| {
                    any = true;
                    format!("  [{}]", i + 1)
                });
                println!(
                    "{}  {:<40} {}{}",
                    paint::muted(rewind_os_engine::format::local_time(e.at)),
                    activity_label(e),
                    paint::size(e.freed.filter(|b| *b > 0).map(bytes).unwrap_or_default()),
                    paint::heading(undo.unwrap_or_default())
                );
            }
            if any {
                println!(
                    "\n{}",
                    paint::muted(tr(
                        "What has a number can be put back from the recycle bin: rewind-os-cli history --undo N --yes"
                    ))
                );
            }
        }
        Response::ReportWritten(written) => {
            println!(
                "{}",
                trf(
                    "Report written to {path} ({size}).",
                    &[
                        ("path", &written.path.display().to_string()),
                        ("size", &bytes(written.bytes)),
                    ]
                )
            );
        }
        Response::Undone(done) => {
            println!(
                "{}",
                trf(
                    "Put back {n} items where they were.",
                    &[("n", &count(done.restored.len() as u64))]
                )
            );
            for p in &done.missing {
                eprintln!(
                    "{}",
                    paint::warn(format!(
                        "{}: {}",
                        p.display(),
                        tr("no longer in the recycle bin")
                    ))
                );
            }
            for p in &done.occupied {
                eprintln!(
                    "{}",
                    paint::warn(format!(
                        "{}: {}",
                        p.display(),
                        tr("something is there again, so it stays in the recycle bin")
                    ))
                );
            }
        }
        Response::Upgrade(report) => {
            if report.folders.is_empty() {
                println!(
                    "{}",
                    paint::good(tr("The last Windows update left nothing behind."))
                );
            }
            for f in &report.folders {
                println!(
                    "{}  {}",
                    paint::size(format!("{:>10}", bytes(f.bytes))),
                    f.path.display()
                );
            }
            if !report.folders.is_empty() {
                if report.partial() {
                    println!(
                        "{}",
                        paint::muted(tr(
                            "Some files can only be read by administrators, so it takes at least this much."
                        ))
                    );
                }
                println!("\n{}", tr(UPGRADE_HOW));
            }
        }
        Response::Snapshots(list) => {
            if list.is_empty() {
                println!(
                    "{}",
                    paint::good(tr("Time Machine keeps no local snapshots."))
                );
            }
            for s in list {
                println!(
                    "{}  {}",
                    s.taken
                        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_else(|| s.date.clone()),
                    paint::muted(&s.name)
                );
            }
        }
        Response::SnapshotsDeleted(done) => {
            println!(
                "{}",
                trf(
                    "Deleted {n} local snapshots.",
                    &[("n", &done.deleted.to_string())]
                )
            );
            for (name, why) in &done.failed {
                eprintln!("{}", paint::warn(format!("{name}: {why}")));
            }
        }
        Response::Docker(r) => {
            for (what, size) in [
                (tr("Images"), r.images),
                (tr("Containers"), r.containers),
                (tr("Volumes"), r.volumes),
                (tr("Build cache"), r.build_cache),
            ] {
                println!(
                    "{:<14} {}",
                    what,
                    paint::size(format!("{:>10}", bytes(size)))
                );
            }
            println!(
                "\n{}",
                paint::heading(trf(
                    "{size} can be made again: the build cache, and {n} images without a name.",
                    &[
                        ("size", &bytes(r.reclaimable())),
                        ("n", &count(r.dangling_images as u64))
                    ],
                ))
            );
            println!(
                "{}",
                paint::muted(tr(
                    "Containers, volumes and tagged images are never removed."
                ))
            );
        }
        Response::DockerCleaned(done) => {
            println!(
                "{}",
                trf("Docker freed {size}.", &[("size", &bytes(done.bytes))])
            );
            if rewind_os_engine::Os::current() == rewind_os_engine::Os::Windows {
                println!(
                    "{}",
                    paint::muted(tr(
                        "To give the space back to Windows, compact Docker's virtual disk: rewind-os-cli vdisks compact \"Docker Desktop\" --yes"
                    ))
                );
            }
        }
        Response::FlatpakRuntimes(report) => {
            for r in &report.unused {
                println!(
                    "{}  {}  {}",
                    paint::size(format!("{:>10}", bytes(r.bytes))),
                    r.reference,
                    paint::muted(&r.installation)
                );
            }
            if report.unused.is_empty() {
                println!(
                    "{}",
                    paint::good(tr("Every runtime installed is used by an app."))
                );
            } else {
                println!(
                    "\n{}",
                    paint::heading(trf(
                        "{n} runtimes no app uses take {size}.",
                        &[
                            ("n", &count(report.unused.len() as u64)),
                            ("size", &bytes(report.reclaimable()))
                        ],
                    ))
                );
            }
        }
        Response::OnedriveFiles(report) => {
            for f in report.files.iter().take(top) {
                println!(
                    "{}  {}  {}",
                    paint::size(format!("{:>10}", bytes(f.bytes))),
                    paint::muted(f.last_used.map(local_date).unwrap_or_default()),
                    f.path.display()
                );
            }
            if report.files.len() > top {
                println!(
                    "{}",
                    paint::muted(trf(
                        "… and {n} more",
                        &[("n", &count((report.files.len() - top) as u64))]
                    ))
                );
            }
            if report.folders.is_empty() {
                println!("{}", tr("OneDrive is not set up on this computer."));
            } else if report.files.is_empty() {
                println!(
                    "{}",
                    paint::good(tr(
                        "Every OneDrive file on this computer was used in the last six months, is online-only or is kept on this device."
                    ))
                );
            } else {
                println!(
                    "\n{}",
                    paint::heading(trf(
                        "{n} files not used in six months take {size} on this computer.",
                        &[
                            ("n", &count(report.files.len() as u64)),
                            ("size", &bytes(report.bytes()))
                        ],
                    ))
                );
            }
            println!(
                "{}",
                paint::muted(trf(
                    "Kept on this device: {size}",
                    &[("size", &bytes(report.kept_on_device))]
                ))
            );
        }
        Response::OnedriveFreed(done) => {
            println!(
                "{}",
                trf(
                    "{n} files are online-only now; OneDrive frees {size} in a moment.",
                    &[
                        ("n", &count(done.files.len() as u64)),
                        ("size", &bytes(done.bytes))
                    ]
                )
            );
            for (path, why) in &done.failed {
                println!(
                    "{}",
                    paint::warn(format!("{}: {}", path.display(), tr_text(why)))
                );
            }
        }
        Response::FlatpakRemoved(done) => {
            println!(
                "{}",
                trf(
                    "Removed {n} unused runtimes, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes))
                    ]
                )
            );
            for (id, why) in &done.failed {
                println!("{}", paint::warn(format!("{id}: {}", tr_text(why))));
            }
        }
        Response::Snaps(report) => {
            for r in &report.old {
                println!(
                    "{}  {:<28} {}",
                    paint::size(format!("{:>10}", bytes(r.bytes))),
                    r.id(),
                    paint::muted(&r.version)
                );
            }
            if report.old.is_empty() {
                println!(
                    "{}",
                    paint::good(tr("No old revisions: Snap keeps only the ones in use."))
                );
            } else {
                println!(
                    "\n{}",
                    paint::heading(trf(
                        "{n} old revisions take {size}.",
                        &[
                            ("n", &count(report.old.len() as u64)),
                            ("size", &bytes(report.reclaimable()))
                        ],
                    ))
                );
            }
        }
        Response::SnapsRemoved(done) => {
            println!(
                "{}",
                trf(
                    "Removed {n} old revisions, {size}.",
                    &[
                        ("n", &count(done.removed.len() as u64)),
                        ("size", &bytes(done.bytes))
                    ],
                )
            );
            for (id, why) in &done.failed {
                eprintln!("{}", paint::warn(format!("{id}: {}", tr_text(why))));
            }
        }
        Response::RestorePoints(report) => {
            if report.copies.is_empty() {
                println!("{}", tr("There are no restore points."));
            }
            let doomed = rewind_os_engine::restore::all_but_newest(&report.copies);
            for c in &report.copies {
                let keep = !doomed.iter().any(|d| d.id == c.id);
                println!(
                    "{}  {:<4} {}{}",
                    local_date(c.created),
                    c.drive,
                    c.description.as_deref().unwrap_or("-"),
                    if keep {
                        format!("  ({})", tr("kept"))
                    } else {
                        String::new()
                    }
                );
            }
            for s in &report.storage {
                let line = match s.max {
                    Some(max) => trf(
                        "{drive}: {used} used, up to {max}",
                        &[
                            ("drive", &s.drive),
                            ("used", &bytes(s.used)),
                            ("max", &bytes(max)),
                        ],
                    ),
                    None => trf(
                        "{drive}: {used} used",
                        &[("drive", &s.drive), ("used", &bytes(s.used))],
                    ),
                };
                println!("{line}");
            }
        }
        Response::RestoreCleaned(done) => {
            println!(
                "{}",
                trf(
                    "{count} restore points deleted; they took {before}, now {after}",
                    &[
                        ("count", &count(done.deleted as u64)),
                        ("before", &bytes(done.before)),
                        ("after", &bytes(done.after)),
                    ],
                )
            );
            if !done.failed.is_empty() {
                eprintln!(
                    "{}",
                    trf(
                        "Windows did not delete {count} restore points.",
                        &[("count", &count(done.failed.len() as u64))],
                    )
                );
                for (id, why) in &done.failed {
                    eprintln!("  {id}: {why}");
                }
            }
        }
        Response::Power(report) => {
            for p in &report.plans {
                let name = if p.kind == rewind_os_engine::power::Kind::Custom {
                    p.name.clone()
                } else {
                    tr(p.kind.label()).to_owned()
                };
                let mut line =
                    format!("{} {:<24} {}", if p.active { "*" } else { " " }, name, p.id);
                if let Some(why) = &p.degraded {
                    line.push_str(&format!("  ({}: {why})", tr("held back")));
                }
                println!("{line}");
            }
            if let Some(mode) = report.mode_plugged_in {
                println!(
                    "\n{}: {}",
                    tr("Power mode when plugged in"),
                    tr(mode.label())
                );
            }
            if let Some(mode) = report.mode_on_battery {
                println!("{}: {}", tr("Power mode on battery"), tr(mode.label()));
            }
        }
        Response::ProcessClosed(done) => {
            if let Some(why) = done.refusal {
                println!("{}", tr(why));
            } else if done.running == 0 {
                println!("{}", trf("{name} was closed.", &[("name", &done.name)]));
            } else {
                println!(
                    "{}",
                    trf(
                        "{name} did not close: it may be asking to save your work, or it only ends when forced (--force).",
                        &[("name", &done.name)]
                    )
                );
            }
        }
        Response::DiskHealth(report) => {
            if report.disks.is_empty() {
                println!("{}", tr("No drives were found."));
            }
            for d in &report.disks {
                let mut kind = tr(d.media.label()).to_owned();
                if !d.bus.is_empty() {
                    kind.push_str(&format!(" {}", d.bus));
                }
                println!(
                    "{}  ({kind}, {}{})",
                    d.name,
                    bytes(d.size),
                    if d.volumes.is_empty() {
                        String::new()
                    } else {
                        format!(", {}", d.volumes.join(" "))
                    }
                );
                println!("  {:<22} {}", tr("Health"), tr(d.health.label()));
                if let Some(c) = d.temperature_c {
                    println!("  {:<22} {c} °C", tr("Temperature"));
                }
                if let Some(p) = d.used_life {
                    println!("  {:<22} {p} %", tr("Rated life used"));
                }
                if let Some(h) = d.power_on_hours {
                    println!("  {:<22} {} h", tr("Powered on"), count(h));
                }
                if let Some(n) = d.errors {
                    println!("  {:<22} {}", tr("Uncorrected errors"), count(n));
                }
                if let Some(n) = d.bad_sectors {
                    println!("  {:<22} {}", tr("Damaged sectors"), count(n));
                }
                for p in &d.problems {
                    println!("  ! {}", tr(p.label()));
                }
            }
            if let Some(why) = report.missing {
                println!("\n{}", paint::heading(tr(why)));
            }
            match report.schedule.enabled {
                Some(true) => println!(
                    "\n{}",
                    match report.schedule.last {
                        Some(at) => trf(
                            "The system optimizes the drives on its own; last time on {date}.",
                            &[("date", &local_date(at))]
                        ),
                        None => tr("The system optimizes the drives on its own.").to_owned(),
                    }
                ),
                Some(false) => println!(
                    "\n{}",
                    paint::heading(tr(
                        "The system's regular optimization of the drives is turned off."
                    ))
                ),
                None => {}
            }
        }
        Response::Startup(report) => {
            for e in &report.entries {
                let state = if e.enabled { tr("On") } else { tr("Off") };
                println!("{:<4} {:<40} {}", state, e.id, e.command);
            }
            for why in &report.not_shown {
                eprintln!("{}", paint::warn(tr(why)));
            }
        }
        Response::ToolOutput(text) => println!("{text}"),
        Response::Done(message) => println!("{}", tr(message)),
        Response::CompactOs(status) => {
            println!("{}", tr(status.label()));
            println!("{}", tr(rewind_os_engine::compactos::ABOUT));
        }
        Response::CompactOsChanged(done) => {
            println!("{}", trf(done.message(), &[("size", &bytes(done.bytes))]))
        }
        Response::ReservedStorage(status) => {
            println!("{}", trf(status.label(), &[("size", &bytes(status.bytes))]));
            println!("{}", tr(rewind_os_engine::reservedstorage::ABOUT));
        }
        Response::ReservedStorageChanged(done) => {
            println!("{}", trf(done.message(), &[("size", &bytes(done.bytes))]))
        }
        Response::Recommendations(list) => {
            if list.is_empty() {
                println!(
                    "{}",
                    paint::good(tr("Nothing to do: this computer is in good shape."))
                );
            }
            for r in list {
                let args: Vec<(&str, &str)> =
                    r.args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let level = match r.level {
                    rewind_os_engine::recommend::Level::Important => paint::error("!"),
                    rewind_os_engine::recommend::Level::Suggested => paint::size("*"),
                    rewind_os_engine::recommend::Level::Tip => paint::muted("-"),
                };
                println!("{level} {}", paint::heading(trf(r.title, &args)));
                println!("  {}", paint::muted(tr(r.detail)));
            }
        }
        Response::Tweaks(list) => {
            for s in list {
                let state = match s.state {
                    rewind_os_engine::tweaks::State::Applied => tr("Applied"),
                    rewind_os_engine::tweaks::State::Default => tr("Default"),
                    rewind_os_engine::tweaks::State::Partial => tr("Partly applied"),
                };
                let mark = if s.tweak.recommended { "*" } else { " " };
                println!(
                    "{mark} {:<36} {:<16} {}",
                    s.tweak.id,
                    state,
                    tr(s.tweak.name)
                );
            }
            println!("\n* {}", tr("recommended"));
        }
    }
}

/// One scheduled cleanup: when, what it freed, and what it could not do.
fn print_scheduled_run(run: &rewind_os_engine::schedule::Run) {
    println!(
        "{}",
        trf(
            "Last run {date}: {size} freed, {files} files.",
            &[
                ("date", &local_date(run.at)),
                ("size", &bytes(run.bytes)),
                ("files", &count(run.files)),
            ],
        )
    );
    if run.failed > 0 {
        println!(
            "{}",
            paint::warn(trf(
                "{n} files were in use and stayed.",
                &[("n", &count(run.failed))]
            ))
        );
    }
    for (id, why) in &run.skipped {
        println!("{}", paint::warn(format!("{id}: {}", tr_text(why))));
    }
    for low in &run.low {
        println!("{}", paint::warn(low.message()));
    }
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
