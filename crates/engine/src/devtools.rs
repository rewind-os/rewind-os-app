//! Older versions of developer tools kept next to the one in use: Rust toolchains of rustup,
//! Node.js versions of nvm (nvm-windows on Windows) and Python versions of pyenv (Linux and
//! macOS). What each takes is measured; removing one runs the tool's own command
//! (`rustup toolchain uninstall`, `nvm uninstall`, `pyenv uninstall`), and the version each
//! tool uses now is shown but never offered.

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
}

impl Kind {
    /// English; translate with `rewind_os_i18n::tr`.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Rustup => "Rust (rustup)",
            Kind::Nvm => "Node.js (nvm)",
            Kind::Pyenv => "Python (pyenv)",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Kind::Rustup => "rustup",
            Kind::Nvm => "nvm",
            Kind::Pyenv => "pyenv",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    /// `rustup:nightly-x86_64-unknown-linux-gnu`, `nvm:v18.20.4`, `pyenv:3.11.9`.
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
}

/// What the tool's versions are, for every front end (English; translate with `rewind_os_i18n::tr`).
pub const ABOUT: &str = "Rust toolchains, Node.js and Python versions installed next to the one in use. Each is removed with its own tool and can be installed again with it; the version each tool uses now is never offered.";
pub const IN_USE: &str = "This is the version the tool uses now.";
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

/// The Python versions pyenv's `version` file names (one per line; `system` is not pyenv's).
pub fn pyenv_global(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && *line != "system")
        .map(str::to_owned)
        .collect()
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

/// Where each tool keeps its versions, and the names of those in use.
struct Found {
    kind: Kind,
    root: PathBuf,
    in_use: Vec<String>,
}

fn rustup() -> Option<Found> {
    let home = env_dir("RUSTUP_HOME").or_else(|| home(".rustup"))?;
    let root = home.join("toolchains");
    if !root.is_dir() {
        return None;
    }
    // Without an answer from rustup, nothing can be said to be unused.
    let default = process::run("rustup", &["default"])
        .ok()
        .filter(process::Finished::success)
        .and_then(|done| rustup_default(&done.stdout))?;
    Some(Found {
        kind: Kind::Rustup,
        root,
        in_use: vec![default],
    })
}

fn nvm_root() -> Option<PathBuf> {
    if Os::current() == Os::Windows {
        env_dir("NVM_HOME")
    } else {
        env_dir("NVM_DIR").or_else(|| home(".nvm"))
    }
}

fn nvm() -> Option<Found> {
    let dir = nvm_root()?;
    let root = if Os::current() == Os::Windows {
        dir
    } else {
        dir.join("versions").join("node")
    };
    let installed: Vec<String> = folders(&root)
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| name.starts_with('v'))
        .collect();
    if installed.is_empty() {
        return None;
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
        let alias_dir = nvm_root()?.join("alias");
        let mut alias = std::fs::read_to_string(alias_dir.join("default")).unwrap_or_default();
        // An alias can name another (`lts/*` -> `lts/iron` -> `v20.18.0`).
        for _ in 0..4 {
            let name = alias.trim().to_owned();
            if name.is_empty() || nvm_resolve(&name, &installed).is_some() {
                break;
            }
            if name.contains("..") {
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
    Some(Found {
        kind: Kind::Nvm,
        root,
        in_use,
    })
}

fn pyenv_root() -> Option<PathBuf> {
    env_dir("PYENV_ROOT").or_else(|| home(".pyenv"))
}

fn pyenv() -> Option<Found> {
    if Os::current() == Os::Windows {
        return None;
    }
    let dir = pyenv_root()?;
    let root = dir.join("versions");
    if !root.is_dir() {
        return None;
    }
    let in_use = pyenv_global(&std::fs::read_to_string(dir.join("version")).unwrap_or_default());
    Some(Found {
        kind: Kind::Pyenv,
        root,
        in_use,
    })
}

fn found() -> Vec<Found> {
    [rustup(), nvm(), pyenv()].into_iter().flatten().collect()
}

fn versions_of(found: &Found, task: &Task) -> Vec<Version> {
    folders(&found.root)
        .into_iter()
        .filter(|(name, _)| found.kind != Kind::Nvm || name.starts_with('v'))
        .filter(|(_, path)| safety::is_tool_version(&found.root, path))
        .map(|(name, path)| Version {
            id: format!("{}:{name}", found.kind.prefix()),
            kind: found.kind,
            bytes: walk::measure(&path, &walk::Filter::default(), task).bytes,
            in_use: found.in_use.contains(&name),
            name,
            path,
        })
        .collect()
}

pub fn list(task: &Task) -> Report {
    let mut versions: Vec<Version> = found()
        .iter()
        .flat_map(|found| versions_of(found, task))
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
    let (prefix, name) = id
        .split_once(':')
        .ok_or_else(|| EngineError::NotFound(id.to_owned()))?;
    let found = found()
        .into_iter()
        .find(|f| f.kind.prefix() == prefix)
        .ok_or_else(|| EngineError::NotFound(id.to_owned()))?;
    let version = versions_of(&found, task)
        .into_iter()
        .find(|v| v.name == name)
        .ok_or_else(|| EngineError::NotFound(id.to_owned()))?;
    if version.in_use {
        return Err(EngineError::Refused(IN_USE));
    }
    let name = version.name.clone();
    match found.kind {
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
    }
    if version.path.exists() {
        return Err(EngineError::Refused(STILL_THERE));
    }
    Ok(Removed {
        name,
        bytes: version.bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
