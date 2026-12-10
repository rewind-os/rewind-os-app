//! Older versions of developer tools kept next to the one in use: Rust toolchains of rustup,
//! Node.js versions of nvm (nvm-windows on Windows), Python versions of pyenv (Linux and
//! macOS), conda environments, Android system images and Xcode simulators whose runtime is
//! gone (macOS). What each takes is measured; removing one runs the tool's own command
//! (`rustup toolchain uninstall`, `nvm uninstall`, `pyenv uninstall`, `conda env remove`,
//! `sdkmanager --uninstall`, `xcrun simctl delete`), and what each tool uses now is shown but
//! never offered.

use crate::{EngineError, Result, Task, safety, walk};
use rewind_os_platform::Os;
use rewind_os_platform::paths::Known;
use rewind_os_platform::process;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Rustup,
    Nvm,
    Pyenv,
    Conda,
    Android,
    Simulator,
    DotNet,
}

impl Kind {
    /// English; translate with `rewind_os_i18n::tr`.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Rustup => "Rust (rustup)",
            Kind::Nvm => "Node.js (nvm)",
            Kind::Pyenv => "Python (pyenv)",
            Kind::Conda => "conda environment",
            Kind::Android => "Android system image",
            Kind::Simulator => "Xcode simulator without its runtime",
            Kind::DotNet => ".NET SDK",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Kind::Rustup => "rustup",
            Kind::Nvm => "nvm",
            Kind::Pyenv => "pyenv",
            Kind::Conda => "conda",
            Kind::Android => "android",
            Kind::Simulator => "simulator",
            Kind::DotNet => "dotnet",
        }
    }

    /// What removing a version does, with `{size}` (English; translate with
    /// `rewind_os_i18n::trf`).
    pub fn consequence(self) -> &'static str {
        match self {
            Kind::DotNet if Os::current() == Os::Windows => {
                "Its uninstaller starts and removes it ({size}). A newer patch of the same SDK stays, and builds what this one built."
            }
            Kind::DotNet => {
                "It moves to the recycle bin ({size}). A newer patch of the same SDK stays, and builds what this one built."
            }
            _ => {
                "Its own tool removes it: {size} freed. It can be installed again with the same tool."
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    /// `rustup:nightly-x86_64-unknown-linux-gnu`, `nvm:v18.20.4`, `pyenv:3.11.9`,
    /// `conda:ml`, `android:system-images;android-34;google_apis;x86_64`, `simulator:<udid>`.
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    /// The version the tool uses now: shown, never offered.
    pub in_use: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Versions not in use first, largest first; then those in use.
    pub versions: Vec<Version>,
    /// What the versions not in use take.
    pub removable: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Removed {
    pub name: String,
    pub bytes: u64,
    /// What happened, with `{name}` and `{size}` (English; translate with
    /// `rewind_os_i18n::trf`).
    pub message: &'static str,
}

/// English messages; translate with `rewind_os_i18n::trf`.
pub const REMOVED: &str = "{name} was removed: {size} freed";
pub const UNINSTALLER_STARTED: &str =
    "The uninstaller of {name} was started; it frees {size} when it finishes.";
pub const TRASHED: &str =
    "{name} was moved to the recycle bin: {size} freed when the recycle bin is emptied.";

/// What the tool's versions are, for every front end (English; translate with `rewind_os_i18n::tr`).
pub const ABOUT: &str = "Rust toolchains, Node.js and Python versions, conda environments, Android system images, Xcode simulators and .NET SDKs next to what is in use. Each is removed with its own tool and can be installed again with it; what each tool uses now is never offered, and a .NET SDK only when a newer patch of it is there.";
pub const IN_USE: &str = "This is what the tool uses now.";
pub const STILL_THERE: &str = "The tool finished, but the version's folder is still there.";

/// Numbers in a version name, to sort `v18.9.0` before `v18.10.0`.
pub fn version_key(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// The default toolchain in `rustup default`'s answer
/// (`stable-x86_64-unknown-linux-gnu (default)`).
pub fn rustup_default(stdout: &str) -> Option<String> {
    let first = stdout.lines().next()?.split_whitespace().next()?;
    (!first.is_empty() && first != "error:").then(|| first.to_owned())
}

/// The installed Node.js version an nvm alias stands for: the newest installed version that
/// starts with it (`20` -> `v20.11.1`), the newest of all for `node` or `stable`. `None` when
/// no installed version matches.
pub fn nvm_resolve(alias: &str, installed: &[String]) -> Option<String> {
    let alias = alias.trim();
    let newest = |matches: &dyn Fn(&str) -> bool| {
        installed
            .iter()
            .filter(|v| matches(v))
            .max_by_key(|v| version_key(v))
            .cloned()
    };
    if alias == "node" || alias == "stable" {
        return newest(&|_| true);
    }
    let wanted = alias.trim_start_matches('v');
    if wanted.is_empty() || !wanted.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let wanted_key = version_key(wanted);
    newest(&|v| version_key(v).starts_with(&wanted_key))
}

/// The system image an Android virtual device uses, from its `config.ini`
/// (`image.sysdir.1=system-images/android-34/google_apis/x86_64/`), as sdkmanager names it
/// (`system-images;android-34;google_apis;x86_64`).
pub fn avd_image(config: &str) -> Option<String> {
    let value = config.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "image.sysdir.1").then(|| value.trim().replace('\\', "/"))
    })?;
    let parts: Vec<&str> = value.split('/').filter(|p| !p.is_empty()).collect();
    (parts.len() == 4 && parts.first() == Some(&"system-images")).then(|| parts.join(";"))
}

/// Simulators whose runtime is no longer installed, from `xcrun simctl list devices --json`:
/// (udid, name and runtime).
pub fn unavailable_simulators(json: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(runtimes) = value.get("devices").and_then(|d| d.as_object()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (runtime, devices) in runtimes {
        let runtime = runtime
            .rsplit('.')
            .next()
            .unwrap_or(runtime)
            .replacen('-', " ", 1)
            .replace('-', ".");
        for device in devices.as_array().into_iter().flatten() {
            if device.get("isAvailable").and_then(|a| a.as_bool()) != Some(false) {
                continue;
            }
            let (Some(udid), Some(name)) = (
                device.get("udid").and_then(|u| u.as_str()),
                device.get("name").and_then(|n| n.as_str()),
            ) else {
                continue;
            };
            out.push((udid.to_owned(), format!("{name} ({runtime})")));
        }
    }
    out
}

/// The Python versions pyenv's `version` file names (one per line; `system` is not pyenv's).
pub fn pyenv_global(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && *line != "system")
        .map(str::to_owned)
        .collect()
}

/// The SDKs `dotnet --list-sdks` lists (`8.0.404 [C:\Program Files\dotnet\sdk]`), each with
/// its folder.
pub fn dotnet_sdks(stdout: &str) -> Vec<(String, PathBuf)> {
    stdout
        .lines()
        .filter_map(|line| {
            let (version, rest) = line.trim().split_once(' ')?;
            let dir = rest.trim().strip_prefix('[')?.strip_suffix(']')?;
            let plain = version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
            (plain && !version.is_empty())
                .then(|| (version.to_owned(), PathBuf::from(dir).join(version)))
        })
        .collect()
}

/// The SDKs a newer patch of the same feature band replaces (8.0.100 when 8.0.404 is there):
/// a project's `global.json` rolls forward to the newest patch of its band, so it builds as
/// before. The newest of each band, and previews, are kept.
pub fn superseded(versions: &[String]) -> Vec<String> {
    // Major, minor and feature band (the hundreds of the patch), then the patch.
    let parse = |v: &str| -> Option<((u64, u64, u64), u64)> {
        if v.contains('-') {
            return None;
        }
        let mut parts = v.split('.').map(|p| p.parse::<u64>().ok());
        let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
        Some(((major, minor, patch / 100), patch))
    };
    versions
        .iter()
        .filter(|v| {
            parse(v).is_some_and(|(band, patch)| {
                versions
                    .iter()
                    .filter_map(|o| parse(o))
                    .any(|(other, newer)| other == band && newer > patch)
            })
        })
        .cloned()
        .collect()
}

/// Whether an uninstall entry is the one of the .NET SDK `version` (`Microsoft .NET SDK 8.0.404
/// (x64)`).
pub fn is_dotnet_sdk_entry(display_name: &str, version: &str) -> bool {
    display_name
        .strip_prefix("Microsoft .NET SDK ")
        .and_then(|rest| rest.split_whitespace().next())
        .is_some_and(|v| v == version)
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home(rest: &str) -> Option<PathBuf> {
    Known::Home.path().map(|h| h.join(rest))
}

/// Folders right inside `dir`, never following links.
fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .filter_map(|e| Some((e.file_name().to_str()?.to_owned(), e.path())))
        .collect()
}

/// One version a tool could remove, before it is measured.
struct Candidate {
    kind: Kind,
    /// What the tool calls it, and what its command takes.
    name: String,
    path: PathBuf,
    in_use: bool,
}

/// The folders right inside `root`, as candidates of `kind`.
fn inside(
    kind: Kind,
    root: &Path,
    in_use: &[String],
    keep: impl Fn(&str) -> bool,
) -> Vec<Candidate> {
    folders(root)
        .into_iter()
        .filter(|(name, path)| keep(name) && safety::is_tool_version(root, path))
        .map(|(name, path)| Candidate {
            kind,
            in_use: in_use.contains(&name),
            name,
            path,
        })
        .collect()
}

fn rustup() -> Vec<Candidate> {
    let Some(home) = env_dir("RUSTUP_HOME").or_else(|| home(".rustup")) else {
        return Vec::new();
    };
    let root = home.join("toolchains");
    if !root.is_dir() {
        return Vec::new();
    }
    // Without an answer from rustup, nothing can be said to be unused.
    let Some(default) = process::run("rustup", &["default"])
        .ok()
        .filter(process::Finished::success)
        .and_then(|done| rustup_default(&done.stdout))
    else {
        return Vec::new();
    };
    inside(Kind::Rustup, &root, &[default], |_| true)
}

fn nvm_root() -> Option<PathBuf> {
    if Os::current() == Os::Windows {
        env_dir("NVM_HOME")
    } else {
        env_dir("NVM_DIR").or_else(|| home(".nvm"))
    }
}

fn nvm() -> Vec<Candidate> {
    let Some(dir) = nvm_root() else {
        return Vec::new();
    };
    let root = if Os::current() == Os::Windows {
        dir.clone()
    } else {
        dir.join("versions").join("node")
    };
    let installed: Vec<String> = folders(&root)
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| name.starts_with('v'))
        .collect();
    if installed.is_empty() {
        return Vec::new();
    }
    let mut in_use = Vec::new();
    if Os::current() == Os::Windows {
        // nvm-windows points NVM_SYMLINK at the version in use.
        if let Some(target) = env_dir("NVM_SYMLINK").and_then(|l| std::fs::read_link(l).ok())
            && let Some(name) = target.file_name().and_then(|n| n.to_str())
        {
            in_use.push(name.to_owned());
        }
    } else {
        let alias_dir = dir.join("alias");
        let mut alias = std::fs::read_to_string(alias_dir.join("default")).unwrap_or_default();
        // An alias can name another (`lts/*` -> `lts/iron` -> `v20.18.0`).
        for _ in 0..4 {
            let name = alias.trim().to_owned();
            if name.is_empty() || name.contains("..") || nvm_resolve(&name, &installed).is_some() {
                break;
            }
            match std::fs::read_to_string(alias_dir.join(&name)) {
                Ok(next) => alias = next,
                Err(_) => break,
            }
        }
        if let Some(version) = nvm_resolve(&alias, &installed) {
            in_use.push(version);
        }
    }
    // Not knowing which is in use, the newest is kept.
    if in_use.is_empty()
        && let Some(newest) = installed.iter().max_by_key(|v| version_key(v))
    {
        in_use.push(newest.clone());
    }
    inside(Kind::Nvm, &root, &in_use, |name| name.starts_with('v'))
}

fn pyenv_root() -> Option<PathBuf> {
    env_dir("PYENV_ROOT").or_else(|| home(".pyenv"))
}

fn pyenv() -> Vec<Candidate> {
    if Os::current() == Os::Windows {
        return Vec::new();
    }
    let Some(dir) = pyenv_root() else {
        return Vec::new();
    };
    let in_use = pyenv_global(&std::fs::read_to_string(dir.join("version")).unwrap_or_default());
    inside(Kind::Pyenv, &dir.join("versions"), &in_use, |_| true)
}

/// conda installations: the one `CONDA_EXE` names and those in the usual places.
fn conda_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = env_dir("CONDA_EXE")
        .and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    for name in ["miniconda3", "anaconda3", "miniforge3", "mambaforge"] {
        if let Some(root) = home(name) {
            roots.push(root);
        }
    }
    roots.sort();
    roots.dedup();
    roots.retain(|root| root.join("conda-meta").is_dir());
    roots
}

fn conda_program(root: &Path) -> PathBuf {
    if Os::current() == Os::Windows {
        root.join("Scripts").join("conda.exe")
    } else {
        root.join("bin").join("conda")
    }
}

fn conda() -> Vec<Candidate> {
    // The environment this program runs in, if any, is in use; base is never listed.
    let active = env_dir("CONDA_PREFIX");
    conda_roots()
        .iter()
        .flat_map(|root| {
            let envs = root.join("envs");
            inside(Kind::Conda, &envs, &[], |_| true)
                .into_iter()
                .filter(|c| c.path.join("conda-meta").is_dir())
                .map(|mut c| {
                    c.in_use = active.as_deref() == Some(c.path.as_path());
                    c
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn android_sdk() -> Option<PathBuf> {
    env_dir("ANDROID_HOME")
        .or_else(|| env_dir("ANDROID_SDK_ROOT"))
        .or_else(|| match Os::current() {
            Os::Windows => Known::LocalAppData
                .path()
                .map(|p| p.join("Android").join("Sdk")),
            Os::MacOs => home("Library/Android/sdk"),
            _ => home("Android/Sdk"),
        })
        .filter(|sdk| sdk.join("system-images").is_dir())
}

/// The system images the Android virtual devices use.
fn avd_images() -> Vec<String> {
    let dir = env_dir("ANDROID_AVD_HOME")
        .or_else(|| env_dir("ANDROID_USER_HOME").map(|h| h.join("avd")))
        .or_else(|| home(".android/avd"));
    let Some(dir) = dir else {
        return Vec::new();
    };
    folders(&dir)
        .into_iter()
        .filter(|(name, _)| name.ends_with(".avd"))
        .filter_map(|(_, path)| avd_image(&std::fs::read_to_string(path.join("config.ini")).ok()?))
        .collect()
}

fn android() -> Vec<Candidate> {
    let Some(sdk) = android_sdk() else {
        return Vec::new();
    };
    let images = sdk.join("system-images");
    let used = avd_images();
    let mut out = Vec::new();
    for (api, api_path) in folders(&images) {
        for (tag, tag_path) in folders(&api_path) {
            for (abi, path) in folders(&tag_path) {
                if !safety::is_android_image(&sdk, &path) {
                    continue;
                }
                let name = format!("system-images;{api};{tag};{abi}");
                out.push(Candidate {
                    kind: Kind::Android,
                    in_use: used.contains(&name),
                    name,
                    path,
                });
            }
        }
    }
    out
}

fn simulators() -> Vec<Candidate> {
    if Os::current() != Os::MacOs {
        return Vec::new();
    }
    let Some(devices) = home("Library/Developer/CoreSimulator/Devices") else {
        return Vec::new();
    };
    let Some(listed) = process::run("xcrun", &["simctl", "list", "devices", "--json"])
        .ok()
        .filter(process::Finished::success)
    else {
        return Vec::new();
    };
    unavailable_simulators(&listed.stdout)
        .into_iter()
        .filter_map(|(udid, label)| {
            let path = devices.join(&udid);
            safety::is_tool_version(&devices, &path).then_some(Candidate {
                kind: Kind::Simulator,
                // The command takes the udid; the label is what people read.
                name: format!("{udid} {label}"),
                path,
                in_use: false,
            })
        })
        .collect()
}

fn dotnet() -> Vec<Candidate> {
    let Some(listed) = process::run("dotnet", &["--list-sdks"])
        .ok()
        .filter(process::Finished::success)
    else {
        return Vec::new();
    };
    // Without the SDK dotnet uses now, nothing can be said to be unused.
    let Some(current) = process::run("dotnet", &["--version"])
        .ok()
        .filter(process::Finished::success)
        .map(|done| done.stdout.trim().to_owned())
        .filter(|v| !v.is_empty())
    else {
        return Vec::new();
    };
    let sdks = dotnet_sdks(&listed.stdout);
    let names: Vec<String> = sdks.iter().map(|(v, _)| v.clone()).collect();
    let old = superseded(&names);
    let home = Known::Home.path();
    sdks.into_iter()
        .filter(|(_, path)| {
            let Some(root) = path.parent() else {
                return false;
            };
            if !safety::is_tool_version(root, path) {
                return false;
            }
            // Outside Windows, only an installation of the person's own (dotnet-install in the
            // home folder); a system one belongs to the package manager.
            Os::current() == Os::Windows || home.as_ref().is_some_and(|h| path.starts_with(h))
        })
        .map(|(name, path)| Candidate {
            kind: Kind::DotNet,
            in_use: name == current || !old.contains(&name),
            name,
            path,
        })
        .collect()
}

fn candidates() -> Vec<Candidate> {
    [
        rustup(),
        nvm(),
        pyenv(),
        conda(),
        android(),
        simulators(),
        dotnet(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn id_of(candidate: &Candidate) -> String {
    let key = match candidate.kind {
        Kind::Simulator => candidate.name.split(' ').next().unwrap_or(""),
        _ => candidate.name.as_str(),
    };
    format!("{}:{key}", candidate.kind.prefix())
}

fn shown_name(candidate: &Candidate) -> String {
    match candidate.kind {
        Kind::Simulator => candidate
            .name
            .split_once(' ')
            .map_or(candidate.name.clone(), |(_, label)| label.to_owned()),
        Kind::Android => candidate
            .name
            .trim_start_matches("system-images;")
            .replace(';', " · "),
        _ => candidate.name.clone(),
    }
}

fn measured(candidate: Candidate, task: &Task) -> Version {
    Version {
        id: id_of(&candidate),
        kind: candidate.kind,
        name: shown_name(&candidate),
        bytes: walk::measure(&candidate.path, &walk::Filter::default(), task).bytes,
        in_use: candidate.in_use,
        path: candidate.path,
    }
}

pub fn list(task: &Task) -> Report {
    let mut versions: Vec<Version> = candidates()
        .into_iter()
        .map(|c| measured(c, task))
        .collect();
    versions.sort_by_key(|v| (v.in_use, std::cmp::Reverse(v.bytes)));
    let removable = versions.iter().filter(|v| !v.in_use).map(|v| v.bytes).sum();
    Report {
        versions,
        removable,
    }
}

/// Removes one version with its tool's own command, after checking again that it is not in use.
pub fn remove(id: &str, task: &Task) -> Result<Removed> {
    let candidate = candidates()
        .into_iter()
        .find(|c| id_of(c) == id)
        .ok_or_else(|| EngineError::NotFound(id.to_owned()))?;
    if candidate.in_use {
        return Err(EngineError::Refused(IN_USE));
    }
    let name = candidate.name.clone();
    let path = candidate.path.clone();
    let version = measured(candidate, task);
    let shown = version.name.clone();
    let path_text = path.to_string_lossy().into_owned();
    match version.kind {
        Kind::Rustup => {
            process::run_checked("rustup", &["toolchain", "uninstall", &name])?;
        }
        Kind::Nvm if Os::current() == Os::Windows => {
            process::run_checked("nvm", &["uninstall", name.trim_start_matches('v')])?;
        }
        Kind::Nvm => {
            let dir = nvm_root().ok_or_else(|| EngineError::NotFound("nvm".to_owned()))?;
            let dir = dir.to_string_lossy();
            process::run_checked(
                "bash",
                &[
                    "-c",
                    r#"export NVM_DIR="$1"; . "$1/nvm.sh" && nvm uninstall "$2""#,
                    "rewind-os",
                    &dir,
                    &name,
                ],
            )?;
        }
        Kind::Pyenv => {
            let root = pyenv_root().ok_or_else(|| EngineError::NotFound("pyenv".to_owned()))?;
            let own = root.join("bin").join("pyenv");
            let program = if own.is_file() {
                own.to_string_lossy().into_owned()
            } else {
                "pyenv".to_owned()
            };
            process::run_checked(&program, &["uninstall", "-f", &name])?;
        }
        Kind::Conda => {
            // The conda of the installation the environment belongs to.
            let root = path
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| EngineError::NotFound("conda".to_owned()))?;
            let program = conda_program(root);
            if !program.is_file() {
                return Err(EngineError::NotFound(
                    program.to_string_lossy().into_owned(),
                ));
            }
            process::run_checked(
                &program.to_string_lossy(),
                &["env", "remove", "-y", "-p", &path_text],
            )?;
        }
        Kind::Android => {
            let sdk =
                android_sdk().ok_or_else(|| EngineError::NotFound("Android SDK".to_owned()))?;
            let bin = sdk.join("cmdline-tools").join("latest").join("bin");
            let root = format!("--sdk_root={}", sdk.to_string_lossy());
            if Os::current() == Os::Windows {
                let program = bin.join("sdkmanager.bat");
                if !program.is_file() {
                    return Err(EngineError::NotFound(
                        program.to_string_lossy().into_owned(),
                    ));
                }
                process::run_checked(
                    "cmd.exe",
                    &[
                        "/d",
                        "/c",
                        &program.to_string_lossy(),
                        &root,
                        "--uninstall",
                        &name,
                    ],
                )?;
            } else {
                let program = bin.join("sdkmanager");
                if !program.is_file() {
                    return Err(EngineError::NotFound(
                        program.to_string_lossy().into_owned(),
                    ));
                }
                process::run_checked(&program.to_string_lossy(), &[&root, "--uninstall", &name])?;
            }
        }
        Kind::Simulator => {
            let udid = name.split(' ').next().unwrap_or("");
            process::run_checked("xcrun", &["simctl", "delete", udid])?;
        }
        Kind::DotNet if Os::current() == Os::Windows => {
            // The SDK's own uninstaller (Windows' Programs list); it shows its own window.
            let command = crate::programs::sources()
                .into_iter()
                .flat_map(|(hive, base, tag)| {
                    rewind_os_platform::registry::subkeys(hive, base)
                        .into_iter()
                        .filter_map(move |sub| crate::programs::read(hive, base, tag, &sub))
                })
                .find(|p| is_dotnet_sdk_entry(&p.name, &name))
                .and_then(|p| p.uninstall_command)
                .ok_or_else(|| EngineError::NotFound(format!(".NET SDK {name}")))?;
            crate::programs::launch(&command)?;
            return Ok(Removed {
                name: shown,
                bytes: version.bytes,
                message: UNINSTALLER_STARTED,
            });
        }
        Kind::DotNet => {
            let moved = crate::trash(std::slice::from_ref(&path), task);
            if let Some(why) = moved.into_iter().find_map(|r| r.error) {
                return Err(EngineError::NotFound(format!("{path_text}: {why}")));
            }
            return Ok(Removed {
                name: shown,
                bytes: version.bytes,
                message: TRASHED,
            });
        }
    }
    if path.exists() {
        return Err(EngineError::Refused(STILL_THERE));
    }
    Ok(Removed {
        name: shown,
        bytes: version.bytes,
        message: REMOVED,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dotnet_sdk_is_offered_only_when_a_newer_patch_of_its_band_is_there() {
        let listed = "6.0.428 [C:\\Program Files\\dotnet\\sdk]\n8.0.100 [C:\\Program Files\\dotnet\\sdk]\n8.0.404 [C:\\Program Files\\dotnet\\sdk]\n8.0.204 [/home/me/.dotnet/sdk]\n9.0.100-rc.2.24474.11 [/home/me/.dotnet/sdk]\n";
        let sdks = dotnet_sdks(listed);
        assert_eq!(sdks.len(), 5);
        assert!(
            sdks.iter()
                .any(|(v, p)| v == "8.0.204" && p.ends_with("8.0.204"))
        );
        let names: Vec<String> = sdks.into_iter().map(|(v, _)| v).collect();
        // 8.0.4xx and 8.0.2xx are other bands: only a newer patch of the same band (8.0.1xx)
        // replaces 8.0.100.
        let more: Vec<String> = names
            .iter()
            .cloned()
            .chain(["8.0.110".to_owned()])
            .collect();
        assert_eq!(superseded(&more), ["8.0.100"]);
        // The only SDK of a band, the newest of each and previews always stay.
        assert!(superseded(&names).is_empty());
    }

    #[test]
    fn only_the_uninstall_entry_of_that_very_sdk_is_taken() {
        assert!(is_dotnet_sdk_entry(
            "Microsoft .NET SDK 8.0.100 (x64)",
            "8.0.100"
        ));
        assert!(!is_dotnet_sdk_entry(
            "Microsoft .NET SDK 8.0.100 (x64)",
            "8.0.10"
        ));
        assert!(!is_dotnet_sdk_entry(
            "Microsoft .NET Runtime - 8.0.10 (x64)",
            "8.0.10"
        ));
    }

    #[test]
    fn nvm_aliases_stand_for_the_newest_matching_installed_version() {
        let installed = ["v18.20.4", "v20.9.0", "v20.11.1", "v22.1.0"].map(String::from);
        assert_eq!(nvm_resolve("20", &installed).as_deref(), Some("v20.11.1"));
        assert_eq!(
            nvm_resolve("v18.20.4", &installed).as_deref(),
            Some("v18.20.4")
        );
        assert_eq!(nvm_resolve("node", &installed).as_deref(), Some("v22.1.0"));
        assert_eq!(nvm_resolve("lts/iron", &installed), None);
        assert_eq!(nvm_resolve("16", &installed), None);
        // 2 is not a prefix of 20 or 22 as numbers.
        assert_eq!(nvm_resolve("2", &installed), None);
    }

    #[test]
    fn an_avd_s_image_is_named_as_sdkmanager_names_it() {
        let config = "avd.ini.encoding=UTF-8\nimage.sysdir.1=system-images/android-34/google_apis/x86_64/\nhw.ramSize=2048\n";
        assert_eq!(
            avd_image(config).as_deref(),
            Some("system-images;android-34;google_apis;x86_64")
        );
        assert_eq!(avd_image("image.sysdir.1=somewhere/else/\n"), None);
        assert_eq!(avd_image("hw.ramSize=2048\n"), None);
    }

    #[test]
    fn only_simulators_xcode_marks_unavailable_are_listed() {
        let json = r#"{"devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-16-4": [
                {"udid": "A1", "name": "iPhone 14", "isAvailable": false, "availabilityError": "runtime profile not found"}
            ],
            "com.apple.CoreSimulator.SimRuntime.iOS-18-0": [
                {"udid": "B2", "name": "iPhone 16", "isAvailable": true}
            ]
        }}"#;
        assert_eq!(
            unavailable_simulators(json),
            [("A1".to_owned(), "iPhone 14 (iOS 16.4)".to_owned())]
        );
        assert!(unavailable_simulators("not json").is_empty());
    }

    #[test]
    fn rustup_s_default_and_pyenv_s_global_are_read_from_their_answers() {
        assert_eq!(
            rustup_default("stable-x86_64-unknown-linux-gnu (default)\n").as_deref(),
            Some("stable-x86_64-unknown-linux-gnu")
        );
        assert_eq!(rustup_default(""), None);
        assert_eq!(
            pyenv_global("3.12.4\n3.11.9\nsystem\n"),
            ["3.12.4", "3.11.9"]
        );
    }
}
