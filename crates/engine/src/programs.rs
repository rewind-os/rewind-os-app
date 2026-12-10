//! Installed programs, read from the uninstall entries Windows keeps in the registry.

use crate::{EngineError, Result};
use chrono::NaiveDate;
use rewind_os_platform::registry::{self, Hive, Value};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Installed for every user.
    Machine,
    /// Installed for the current user only.
    User,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstalledProgram {
    /// Stable id: `<hive>\<view>\<subkey>`.
    pub key: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<PathBuf>,
    pub display_icon: Option<String>,
    #[serde(skip)]
    pub uninstall_command: Option<String>,
    /// Size the installer declared; often missing or outdated.
    pub estimated_bytes: Option<u64>,
    pub installed_on: Option<NaiveDate>,
    pub scope: Scope,
    /// The package manager that installed it, on Linux (`APT`, `Flatpak`…).
    pub manager: Option<&'static str>,
    /// When it was last opened, where the system records it (`usage.rs`); unknown otherwise,
    /// which never means "never".
    pub last_used: Option<chrono::DateTime<chrono::Utc>>,
    /// What its folder takes on the disk, when it was measured (`programs.measure`, Windows):
    /// truer than the size the installer declared.
    #[serde(default)]
    pub measured_bytes: Option<u64>,
}

impl InstalledProgram {
    /// Its size: measured on the disk when it was, or else what the installer declared.
    pub fn size(&self) -> Option<u64> {
        self.measured_bytes.or(self.estimated_bytes)
    }
}

pub(crate) fn sources() -> [(Hive, &'static str, &'static str); 3] {
    [
        (Hive::LocalMachine, UNINSTALL, "hklm64"),
        (Hive::LocalMachine, UNINSTALL_32, "hklm32"),
        (Hive::CurrentUser, UNINSTALL, "hkcu"),
    ]
}

/// Every installed program: Windows' own list, or the package managers on Linux. Sorted by
/// name.
pub fn installed() -> Vec<InstalledProgram> {
    match rewind_os_platform::Os::current() {
        rewind_os_platform::Os::Windows => windows_installed(),
        rewind_os_platform::Os::Linux => crate::packages::installed(),
        rewind_os_platform::Os::MacOs => crate::macapps::installed(),
    }
}

fn windows_installed() -> Vec<InstalledProgram> {
    let mut seen = HashSet::new();
    let mut programs: Vec<InstalledProgram> = sources()
        .into_iter()
        .flat_map(|(hive, base, tag)| {
            registry::subkeys(hive, base)
                .into_iter()
                .filter_map(move |sub| read(hive, base, tag, &sub))
        })
        .filter(|p| seen.insert((p.name.to_lowercase(), p.version.clone())))
        .collect();
    // Store apps the person installed, which Windows keeps out of the uninstall entries.
    let store_uses = crate::usage::windows_store_uses();
    for mut app in crate::apps::user_apps() {
        let family = app
            .key
            .strip_prefix(crate::apps::STORE_KEY)
            .and_then(crate::apps::family_of);
        app.last_used = family.and_then(|f| crate::usage::last_use_keyed(&f, &store_uses));
        programs.push(app);
    }
    programs.sort_by_key(|p| p.name.to_lowercase());
    let uses = crate::usage::windows_uses();
    for p in programs.iter_mut().filter(|p| p.manager.is_none()) {
        p.last_used = program_folder(p)
            .and_then(|f| crate::usage::last_use_in(&f, &uses))
            .or_else(|| crate::usage::last_use_named(&p.name, &uses));
    }
    let measured = measured_sizes();
    for p in &mut programs {
        p.measured_bytes = measured
            .iter()
            .find(|m| m.key == p.key && m.version == p.version)
            .map(|m| m.bytes);
    }
    programs
}

/// A size measured on the disk, kept until the program changes version.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
struct Measured {
    key: String,
    version: Option<String>,
    folder: PathBuf,
    bytes: u64,
    at: chrono::DateTime<chrono::Utc>,
}

/// Where measured sizes are kept, on this computer only.
fn sizes_file() -> Option<PathBuf> {
    rewind_os_platform::paths::Known::Data.path().map(|data| {
        data.join(crate::history::APP_FOLDER)
            .join("program-sizes.json")
    })
}

fn measured_sizes() -> Vec<Measured> {
    sizes_file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Keeps the sizes; written next to the file first, so a crash never leaves half of it. A
/// failure only means measuring again next time.
fn save_sizes(all: &[Measured]) {
    let Some(path) = sizes_file() else {
        return;
    };
    let Ok(json) = serde_json::to_vec_pretty(all) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, json).is_ok() {
        let _ = std::fs::rename(&temporary, &path);
    }
}

/// Folder names that hold many programs, never one program's own.
const SHARED_NAMES: &[&str] = &["common", "common files", "steamapps", "programs", "apps"];

/// The folder to measure for a program installed at `location`: never a drive, one of
/// `roots` (Program Files and the like) or a folder above one, nor a folder named like those
/// that hold many programs (`Common Files`, Steam's `common`).
pub fn measurable_folder(location: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    let text = location.to_string_lossy();
    let trimmed = text.trim().trim_matches('"').trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return None;
    }
    let folder = PathBuf::from(trimmed);
    // Split on both separators, so a Windows path reads the same wherever this runs.
    let name = trimmed.rsplit(['\\', '/']).next()?.to_lowercase();
    if SHARED_NAMES.contains(&name.as_str()) {
        return None;
    }
    let lower = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    let this = lower(&folder);
    let covers_a_root = roots.iter().any(|root| {
        let root = lower(root);
        root == this || root.starts_with(&format!("{this}\\"))
    });
    (!covers_a_root).then_some(folder)
}

/// Folders that hold many programs or the system, never measured as one program's.
pub(crate) fn shared_roots() -> Vec<PathBuf> {
    use rewind_os_platform::paths::Known;
    let mut roots: Vec<PathBuf> = [
        Known::ProgramFiles,
        Known::ProgramFilesX86,
        Known::ProgramData,
        Known::LocalAppData,
        Known::RoamingAppData,
        Known::Home,
        Known::Windows,
    ]
    .into_iter()
    .filter_map(Known::path)
    .collect();
    if let Some(local) = Known::LocalAppData.path() {
        roots.push(local.join("Programs"));
    }
    roots
}

/// Measures the folder of every Windows program that names its own, keeps the sizes until
/// each program changes version, and lists the programs with them. A folder two programs
/// name is a maker's, not one program's, and is left out. Stopped part way, what was measured
/// is kept and the rest keeps its declared size.
pub fn measure(task: &crate::Task) -> Result<Vec<InstalledProgram>> {
    if rewind_os_platform::Os::current() != rewind_os_platform::Os::Windows {
        return Err(EngineError::Unsupported {
            tool: "programs.measure",
            os: rewind_os_platform::Os::current().name(),
        });
    }
    let mut programs = windows_installed();
    let roots = shared_roots();
    let folders: Vec<Option<PathBuf>> = programs
        .iter()
        .map(|p| {
            p.install_location
                .as_deref()
                .and_then(|l| measurable_folder(l, &roots))
        })
        .collect();
    let same = |a: &Path, b: &Path| crate::kept::same(a, b);
    let mut sizes = measured_sizes();
    task.set_stage("Measuring each program's folder");
    for (i, folder) in folders.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        let Some(folder) = folder else {
            continue;
        };
        let shared = folders.iter().flatten().filter(|f| same(f, folder)).count() > 1;
        if shared || !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Some(program) = programs.get_mut(i) else {
            continue;
        };
        task.set_detail(program.name.clone());
        let tally = crate::walk::measure(folder, &crate::walk::Filter::default(), task);
        if task.is_cancelled() {
            break;
        }
        program.measured_bytes = Some(tally.bytes);
        sizes.retain(|m| m.key != program.key);
        sizes.push(Measured {
            key: program.key.clone(),
            version: program.version.clone(),
            folder: folder.clone(),
            bytes: tally.bytes,
            at: chrono::Utc::now(),
        });
    }
    // Programs no longer installed leave the list.
    sizes.retain(|m| programs.iter().any(|p| p.key == m.key));
    save_sizes(&sizes);
    Ok(programs)
}

/// The folder a Windows program lives in: its install location, or else the folder of its icon
/// (usually its own program), never Windows' own folders.
fn program_folder(p: &InstalledProgram) -> Option<PathBuf> {
    let folder = p
        .install_location
        .clone()
        .filter(|l| !l.as_os_str().is_empty())
        .or_else(|| {
            let icon = p.display_icon.as_deref()?;
            let path = icon.split(',').next()?.trim().trim_matches('"');
            PathBuf::from(path).parent().map(Path::to_path_buf)
        })?;
    let lower = folder.to_string_lossy().to_lowercase();
    let windows = lower.contains(r"\windows") || lower.ends_with(r"\windows");
    (!windows).then_some(folder)
}

pub(crate) fn read(hive: Hive, base: &str, tag: &str, sub: &str) -> Option<InstalledProgram> {
    let path = format!(r"{base}\{sub}");
    let values = registry::values(hive, &path);
    let text = |name: &str| {
        values
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .and_then(|(_, v)| v.as_text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let number = |name: &str| {
        values
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .and_then(|(_, v)| match v {
                Value::Number(n) => Some(*n),
                _ => None,
            })
    };
    let name = text("DisplayName")?;
    // Hidden components and updates of another entry are not separate programs.
    if number("SystemComponent") == Some(1) || text("ParentKeyName").is_some() {
        return None;
    }
    Some(InstalledProgram {
        key: format!(r"{tag}\{sub}"),
        name,
        publisher: text("Publisher"),
        version: text("DisplayVersion"),
        install_location: text("InstallLocation").map(|s| PathBuf::from(s.trim_matches('"'))),
        display_icon: text("DisplayIcon"),
        uninstall_command: text("UninstallString"),
        estimated_bytes: number("EstimatedSize").map(|kb| kb * 1024),
        installed_on: text("InstallDate")
            .and_then(|d| NaiveDate::parse_from_str(&d, "%Y%m%d").ok()),
        scope: if hive == Hive::CurrentUser {
            Scope::User
        } else {
            Scope::Machine
        },
        manager: None,
        last_used: None,
        measured_bytes: None,
    })
}

/// Starts the uninstaller the program registered. It shows its own window; this returns as
/// soon as it started.
pub fn start_uninstaller(key: &str) -> Result<&'static str> {
    match rewind_os_platform::Os::current() {
        rewind_os_platform::Os::Linux => {
            return crate::packages::uninstall(key).map(|()| "The program was uninstalled");
        }
        rewind_os_platform::Os::MacOs => {
            return crate::macapps::uninstall(key).map(|()| "The app was moved to the Trash");
        }
        rewind_os_platform::Os::Windows => {}
    }
    if let Some(full) = key.strip_prefix(crate::apps::STORE_KEY) {
        return crate::apps::remove_user_app(full);
    }
    let program = installed()
        .into_iter()
        .find(|p| p.key == key)
        .ok_or_else(|| EngineError::NotFound(key.to_owned()))?;
    let command = program
        .uninstall_command
        .ok_or_else(|| EngineError::NotFound(format!("{key}: no uninstall command")))?;
    launch(&command).map(|()| "The program's uninstaller was started")
}

/// What uninstalling `program` does, as the confirmation says it, with `{name}` (English;
/// translate with `rewind_os_i18n::trf`).
pub fn consequence(program: &InstalledProgram) -> &'static str {
    if program.key.starts_with(crate::apps::STORE_KEY) {
        return "{name} will be removed for your account, with what it keeps on this computer. It can be installed again from the Microsoft Store.";
    }
    match rewind_os_platform::Os::current() {
        rewind_os_platform::Os::Windows => {
            "This starts the uninstaller of {name}. Follow its steps; afterwards, search for leftovers."
        }
        rewind_os_platform::Os::MacOs => {
            "{name} will be moved to the Trash, where you can put it back. Its settings in ~/Library stay."
        }
        rewind_os_platform::Os::Linux => {
            "{name} will be removed with the package manager, which asks for your password. Its settings in your home folder stay. If removing it would take other packages along, Rewind OS stops."
        }
    }
}

/// Refusal when the person declined the administrator prompt of the uninstaller.
#[cfg(windows)]
const DECLINED: &str = "The uninstaller was not started: the administrator prompt was declined.";
/// Refusal when the registered uninstaller is no longer on disk.
#[cfg(windows)]
const MISSING: &str = "The uninstaller this program registered is no longer on this computer. Open its folder to remove it by hand, then search for leftovers.";

/// The program and the arguments of a registered uninstall command line.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
struct Launch {
    program: String,
    args: String,
}

/// Splits an `UninstallString` into the program and its arguments. Installers write these in
/// many shapes: quoted (`"C:\Program Files\App\unins000.exe" /x`), unquoted with spaces in the
/// path (`C:\Program Files\App\uninstall.exe /S`) or a bare program (`MsiExec.exe /I{…}`).
/// For an unquoted line, the first prefix that names an existing file wins, then the first
/// prefix ending in `.exe`, then the first word. Windows Installer entries registered as
/// `/I{product}` (change or repair) are turned into `/X{product}` (remove).
#[cfg(any(windows, test))]
fn split_command(command: &str, exists: impl Fn(&str) -> bool) -> Option<Launch> {
    let command = command.trim();
    let (program, args) = if let Some(rest) = command.strip_prefix('"') {
        let end = rest.find('"')?;
        (rest.get(..end)?, rest.get(end + 1..)?)
    } else {
        let cuts: Vec<usize> = command
            .char_indices()
            .filter(|(_, c)| c.is_whitespace())
            .map(|(i, _)| i)
            .chain(std::iter::once(command.len()))
            .collect();
        let prefix = |i: usize| command.get(..i).unwrap_or_default();
        let cut = cuts
            .iter()
            .copied()
            .find(|&i| exists(prefix(i)))
            .or_else(|| {
                cuts.iter()
                    .copied()
                    .find(|&i| prefix(i).to_ascii_lowercase().ends_with(".exe"))
            })
            .or_else(|| cuts.first().copied())?;
        (prefix(cut), command.get(cut..).unwrap_or_default())
    };
    let program = program.trim();
    if program.is_empty() {
        return None;
    }
    let mut args = args.trim().to_owned();
    let name = program
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    if name == "msiexec" || name == "msiexec.exe" {
        args = msi_remove(&args);
    }
    Some(Launch {
        program: program.to_owned(),
        args,
    })
}

/// `/I{product}` (install, change or repair) becomes `/X{product}` (remove).
#[cfg(any(windows, test))]
fn msi_remove(args: &str) -> String {
    let mut out = String::with_capacity(args.len());
    let mut rest = args;
    while let Some(at) = rest.find(['/', '-']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let mut chars = from.chars();
        let slash = chars.next().unwrap_or('/');
        let after = chars.as_str();
        let is_install = after.get(..1).is_some_and(|c| c.eq_ignore_ascii_case("i"))
            && after
                .get(1..)
                .is_some_and(|r| r.trim_start().starts_with('{'));
        out.push(slash);
        if is_install {
            out.push('X');
            rest = after.get(1..).unwrap_or_default();
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Starts the uninstaller from this process, so its window comes to the front: Windows lets
/// only the program in front, or one it starts, bring a window forward, and an uninstaller
/// started through a hidden PowerShell opened behind the app, as if nothing had happened. One
/// that needs administrator rights cannot be started this way (error 740); it goes through
/// `Start-Process` (ShellExecute), which shows Windows' prompt. An uninstaller that fails at
/// once is reported. `cmd /C` is never used: a program that needs elevation failed inside cmd
/// without a word, and cmd's quote handling broke command lines with more than one quoted part.
#[cfg(windows)]
pub(crate) fn launch(command: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let exists = |p: &str| std::path::Path::new(p).is_file();
    let launch = split_command(command, exists)
        .ok_or_else(|| EngineError::NotFound(format!("uninstall command: {command}")))?;
    let mut direct = std::process::Command::new(&launch.program);
    if !launch.args.is_empty() {
        // As the installer wrote it: it reaches the uninstaller as its command line, untouched.
        direct.raw_arg(&launch.args);
    }
    match direct.spawn() {
        Ok(mut child) => {
            let started = std::time::Instant::now();
            while started.elapsed() < std::time::Duration::from_secs(2) {
                match child.try_wait() {
                    // Many uninstallers copy themselves elsewhere and end at once with 0.
                    Ok(Some(status)) if status.success() => return Ok(()),
                    Ok(Some(status)) => {
                        return Err(rewind_os_platform::PlatformError::Command {
                            program: launch.program,
                            code: status.code(),
                            detail: String::new(),
                        }
                        .into());
                    }
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                    Err(_) => return Ok(()),
                }
            }
            Ok(())
        }
        // ERROR_ELEVATION_REQUIRED: the uninstaller asks for administrator rights.
        Err(e) if e.raw_os_error() == Some(740) => launch_elevated(launch),
        Err(e) if matches!(e.raw_os_error(), Some(2 | 3)) => Err(EngineError::Refused(MISSING)),
        Err(source) => Err(rewind_os_platform::PlatformError::Spawn {
            program: launch.program,
            source,
        }
        .into()),
    }
}

/// Starts an uninstaller that needs administrator rights the way Explorer would (ShellExecute,
/// through `Start-Process`), so Windows shows its prompt; the prompt and what it starts come to
/// the front.
#[cfg(windows)]
fn launch_elevated(launch: Launch) -> Result<()> {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let mut start = format!(
        "Start-Process -FilePath {} -ErrorAction Stop",
        quote(&launch.program)
    );
    if !launch.args.is_empty() {
        // One string: it reaches the uninstaller as its command line, untouched.
        start.push_str(&format!(" -ArgumentList {}", quote(&launch.args)));
    }
    // Exit with the Windows error code, so a declined prompt (1223) and a missing file (2, 3)
    // can be told apart from other failures without reading localized messages.
    let script = format!(
        "try {{ {start} }} catch {{ $e = $_.Exception; \
         while ($e -and -not ($e -is [System.ComponentModel.Win32Exception])) {{ $e = $e.InnerException }}; \
         if ($e) {{ [Console]::Error.WriteLine($e.Message); exit $e.NativeErrorCode }}; \
         [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}"
    );
    let finished = rewind_os_platform::process::run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )?;
    match finished.code {
        Some(0) => Ok(()),
        Some(1223) => Err(EngineError::Refused(DECLINED)),
        Some(2 | 3) => Err(EngineError::Refused(MISSING)),
        code => Err(rewind_os_platform::PlatformError::Command {
            program: launch.program,
            code,
            detail: finished.stderr.trim().to_owned(),
        }
        .into()),
    }
}

#[cfg(not(windows))]
pub(crate) fn launch(_command: &str) -> Result<()> {
    Err(rewind_os_platform::PlatformError::Unsupported("program uninstallers").into())
}

#[cfg(test)]
mod tests {
    use super::{Launch, measurable_folder, split_command};
    use std::path::{Path, PathBuf};

    #[test]
    fn only_a_program_s_own_folder_is_measured() {
        let roots = vec![
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Program Files (x86)"),
            PathBuf::from(r"C:\Users\a\AppData\Local"),
        ];
        assert_eq!(
            measurable_folder(
                Path::new(r"C:\Program Files\FUJIFILM X RAW STUDIO\"),
                &roots
            ),
            Some(PathBuf::from(r"C:\Program Files\FUJIFILM X RAW STUDIO"))
        );
        assert!(
            measurable_folder(
                Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Stoneshard"),
                &roots
            )
            .is_some()
        );
        // Program Files itself (as one installer declares it), a drive, a folder above a root,
        // or one that holds many programs: never one program's size.
        for shared in [
            r"C:\Program Files\",
            r"c:\program files",
            r"C:\",
            r"C:\Users\a",
            r"C:\Program Files (x86)\Steam\steamapps\common",
            r"C:\Program Files\Common Files",
            "",
        ] {
            assert_eq!(
                measurable_folder(Path::new(shared), &roots),
                None,
                "{shared}"
            );
        }
    }

    fn split(command: &str, existing: &[&str]) -> Option<Launch> {
        split_command(command, |p| existing.contains(&p))
    }

    #[test]
    fn a_quoted_program_keeps_every_quoted_argument() {
        let l = split(
            r#""C:\Program Files\App\unins000.exe" /uninstall "C:\Program Files\App\data""#,
            &[],
        )
        .unwrap();
        assert_eq!(l.program, r"C:\Program Files\App\unins000.exe");
        assert!(l.args.contains(r#""C:\Program Files\App\data""#));
    }

    #[test]
    fn an_unquoted_path_with_spaces_is_not_cut_at_the_first_space() {
        let l = split(r"C:\Program Files\My App\uninstall.exe /S", &[]).unwrap();
        assert_eq!(l.program, r"C:\Program Files\My App\uninstall.exe");
        assert_eq!(l.args, "/S");
    }

    #[test]
    fn an_existing_file_wins_over_the_exe_guess() {
        let l = split(
            r"C:\Program Files\Tool\remove tool.bat now",
            &[r"C:\Program Files\Tool\remove tool.bat"],
        )
        .unwrap();
        assert_eq!(l.program, r"C:\Program Files\Tool\remove tool.bat");
        assert_eq!(l.args, "now");
    }

    #[test]
    fn windows_installer_entries_remove_instead_of_repair() {
        let l = split("MsiExec.exe /I{1234-ABCD}", &[]).unwrap();
        assert!(l.args.contains("{1234-ABCD}"));
        assert!(l.args.to_ascii_uppercase().starts_with("/X"));
        // Other programs keep their arguments as they are.
        let other = split(r"C:\App\setup.exe /I{1234-ABCD}", &[]).unwrap();
        assert_eq!(other.args, "/I{1234-ABCD}");
    }

    #[test]
    fn an_empty_or_broken_command_is_not_launched() {
        assert!(split("   ", &[]).is_none());
        assert!(split(r#""C:\App\unins.exe"#, &[]).is_none());
    }
}
