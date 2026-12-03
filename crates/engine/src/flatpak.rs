//! Linux: Flatpak runtimes no installed app uses any more. When apps update to a newer
//! runtime or are uninstalled, the old runtime stays (often 0.5 to 1 GB each).
//!
//! `flatpak uninstall --unused` has no way to list without removing, so the candidates are
//! found here, cautiously: only base runtimes (`*.Platform`, `*.Sdk`) that no installed app
//! names as its runtime and that are not pinned (`flatpak pin`). Extensions (graphics
//! drivers, codecs, themes) are never offered. Each one is removed with
//! `flatpak uninstall <ref>`, which itself refuses to remove a runtime an app needs; Flatpak
//! asks for rights itself for runtimes installed for everyone. Apps can install them again.

use crate::packages;
use crate::safety;
use crate::task::Task;
use crate::{EngineError, Result};
use rewind_os_platform::{Os, process};
use serde::Serialize;

/// English reasons; translate with `rewind_os_i18n::tr`.
pub const NO_FLATPAK: &str = "Flatpak is not installed on this system.";
pub const NOT_UNUSED: &str = "This runtime is in use now, pinned, or gone.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Runtime {
    /// `org.gnome.Platform/x86_64/46`, what `flatpak.clean` takes.
    pub reference: String,
    /// `system` or `user`.
    pub installation: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// Largest first.
    pub unused: Vec<Runtime>,
}

impl Report {
    pub fn reclaimable(&self) -> u64 {
        self.unused.iter().map(|r| r.bytes).sum()
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Removed {
    pub removed: Vec<String>,
    pub bytes: u64,
    /// Runtimes not removed, with why (English, or Flatpak's own words).
    pub failed: Vec<(String, String)>,
}

/// The runtimes in `flatpak list --runtime --columns=ref,installation,size`.
pub fn parse_runtimes(out: &str) -> Vec<Runtime> {
    out.lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            let reference = f.next()?.trim().to_owned();
            let installation = f.next()?.trim().to_owned();
            let bytes = f.next().and_then(packages::parse_size).unwrap_or(0);
            (reference.split('/').count() == 3).then_some(Runtime {
                reference,
                installation,
                bytes,
            })
        })
        .collect()
}

/// The runtimes the installed apps name, from `flatpak list --app --columns=runtime`.
pub fn parse_used(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| l.split('/').count() == 3)
        .map(str::to_owned)
        .collect()
}

/// Whether `reference` is pinned, from `flatpak pin` (`runtime/<ref>` patterns, `*` allowed
/// at the end of a part).
pub fn is_pinned(reference: &str, pins: &str) -> bool {
    pins.lines()
        .filter_map(|l| l.trim().strip_prefix("runtime/"))
        .any(|pattern| {
            let p: Vec<&str> = pattern.split('/').collect();
            let r: Vec<&str> = reference.split('/').collect();
            p.len() == r.len()
                && p.iter().zip(&r).all(|(p, r)| match p.strip_suffix('*') {
                    Some(prefix) => r.starts_with(prefix),
                    None => p == r,
                })
        })
}

/// The base runtimes among `runtimes` no app uses and nothing pins, largest first.
pub fn unused(runtimes: Vec<Runtime>, used: &[String], pins: &str) -> Vec<Runtime> {
    let mut unused: Vec<Runtime> = runtimes
        .into_iter()
        .filter(|r| safety::is_removable_flatpak_runtime(&r.reference))
        .filter(|r| !used.contains(&r.reference))
        .filter(|r| !is_pinned(&r.reference, pins))
        .collect();
    unused.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    unused
}

fn require_linux(tool: &'static str) -> Result<()> {
    if Os::current() != Os::Linux {
        return Err(EngineError::Unsupported {
            tool,
            os: Os::current().name(),
        });
    }
    Ok(())
}

/// The runtimes no installed app uses.
pub fn list(task: &Task) -> Result<Report> {
    require_linux("flatpak.list")?;
    task.set_stage("Reading the installed Flatpak runtimes");
    let runtimes = packages::run(
        "flatpak",
        &["list", "--runtime", "--columns=ref,installation,size"],
    )
    .ok_or(EngineError::Refused(NO_FLATPAK))?;
    // Without the apps' runtimes nothing is known to be unused.
    let used = packages::run("flatpak", &["list", "--app", "--columns=runtime"])
        .ok_or(EngineError::Refused(NO_FLATPAK))?;
    let pins = packages::run("flatpak", &["pin"]).unwrap_or_default();
    Ok(Report {
        unused: unused(parse_runtimes(&runtimes), &parse_used(&used), &pins),
    })
}

/// Removes the named runtimes (every unused one when `refs` is empty), each checked again
/// against a fresh list first.
pub fn remove(refs: &[String], task: &Task) -> Result<Removed> {
    require_linux("flatpak.clean")?;
    let report = list(task)?;
    let wanted: Vec<String> = if refs.is_empty() {
        report.unused.iter().map(|r| r.reference.clone()).collect()
    } else {
        refs.to_vec()
    };
    let mut done = Removed::default();
    task.set_stage("Removing unused Flatpak runtimes");
    for reference in wanted {
        if task.is_cancelled() {
            break;
        }
        let Some(r) = report.unused.iter().find(|r| r.reference == reference) else {
            done.failed.push((reference, NOT_UNUSED.to_owned()));
            continue;
        };
        let scope = if r.installation == "user" {
            "--user"
        } else {
            "--system"
        };
        // Never `--force-remove`: Flatpak refuses a runtime an app still needs.
        match process::run(
            "flatpak",
            &["uninstall", "-y", "--noninteractive", scope, &r.reference],
        ) {
            Ok(out) if out.success() => {
                task.add(1, r.bytes);
                done.bytes += r.bytes;
                done.removed.push(reference);
            }
            Ok(out) => done.failed.push((reference, out.stderr.trim().to_owned())),
            Err(err) => done.failed.push((reference, err.to_string())),
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNTIMES: &str = "org.freedesktop.Platform/x86_64/23.08\tsystem\t512.3 MB
org.freedesktop.Platform/x86_64/24.08\tsystem\t530.1 MB
org.freedesktop.Platform.GL.default/x86_64/23.08\tsystem\t350.0 MB
org.gnome.Platform/x86_64/45\tsystem\t1.1 GB
org.gnome.Sdk/x86_64/45\tuser\t1.8 GB
org.kde.Platform/x86_64/6.7\tsystem\t1.0 GB
";

    #[test]
    fn only_base_runtimes_no_app_uses_and_nothing_pins_are_offered() {
        let used =
            parse_used("org.freedesktop.Platform/x86_64/24.08\norg.gnome.Platform/x86_64/45\n");
        let pins = "runtime/org.kde.Platform/x86_64/*\n";
        let refs: Vec<String> = unused(parse_runtimes(RUNTIMES), &used, pins)
            .into_iter()
            .map(|r| r.reference)
            .collect();
        // The SDK is largest; the old freedesktop runtime follows. The graphics driver
        // extension, the runtimes in use and the pinned one stay.
        assert_eq!(
            refs,
            [
                "org.gnome.Sdk/x86_64/45",
                "org.freedesktop.Platform/x86_64/23.08"
            ]
        );
    }
}
