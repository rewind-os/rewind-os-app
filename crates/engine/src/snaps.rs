//! Linux: old Snap revisions. After each update snapd keeps the previous revisions of every
//! snap (two or three by default) as `.snap` files in `/var/lib/snapd/snaps`, so it can go
//! back. They are listed by `snap list --all` with `disabled` in their notes.
//!
//! Only disabled revisions are removed, one at a time with `snap remove NAME --revision=N`;
//! snapd itself refuses to remove the revision in use. Going back to a removed revision is no
//! longer possible, so it asks first.

use crate::packages;
use crate::safety;
use crate::task::Task;
use crate::{EngineError, Result};
use rewind_os_platform::Os;
use serde::Serialize;
use std::path::Path;

/// English reasons; translate with `rewind_os_i18n::tr`.
pub const NO_SNAP: &str = "Snap is not installed on this system.";
pub const NOT_OLD: &str = "This is not an old revision: it is the one in use, or it is gone.";

/// Where snapd keeps each revision's file.
const SNAPS: &str = "/var/lib/snapd/snaps";

/// One revision snapd keeps but does not use.
#[derive(Debug, Clone, Serialize)]
pub struct Revision {
    pub name: String,
    pub version: String,
    pub revision: String,
    /// What its `.snap` file takes.
    pub bytes: u64,
}

impl Revision {
    /// `name@revision`, what `snaps.clean` takes.
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.revision)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Largest first.
    pub old: Vec<Revision>,
}

impl Report {
    pub fn reclaimable(&self) -> u64 {
        self.old.iter().map(|r| r.bytes).sum()
    }
}

/// What removing did.
#[derive(Debug, Clone, Serialize)]
pub struct Removed {
    pub removed: Vec<String>,
    pub bytes: u64,
    /// Revisions not removed, with why (English, or snap's own words).
    pub failed: Vec<(String, String)>,
}

/// The disabled revisions in `snap list --all` (C locale), without their sizes.
pub fn parse_list(out: &str) -> Vec<Revision> {
    let mut lines = out.lines();
    // Only a list with its columns: name, version, revision, tracking, publisher, notes.
    if !lines
        .next()
        .is_some_and(|h| h.split_whitespace().last() == Some("Notes"))
    {
        return Vec::new();
    }
    lines
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [name, version, revision, .., notes] = fields.as_slice() else {
                return None;
            };
            // Six columns; the notes never contain spaces.
            if fields.len() != 6 {
                return None;
            }
            let (name, version, revision, notes) = (*name, *version, *revision, *notes);
            safety::is_removable_snap_revision(name, revision, notes).then(|| Revision {
                name: name.to_owned(),
                version: version.to_owned(),
                revision: revision.to_owned(),
                bytes: 0,
            })
        })
        .collect()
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

/// The old revisions and the space each takes.
pub fn list(task: &Task) -> Result<Report> {
    require_linux("snaps.list")?;
    task.set_stage("Reading the installed snaps");
    let out = packages::run("snap", &["list", "--all"]).ok_or(EngineError::Refused(NO_SNAP))?;
    let mut old = parse_list(&out);
    for r in &mut old {
        let file = Path::new(SNAPS).join(format!("{}_{}.snap", r.name, r.revision));
        if let Ok(meta) = std::fs::symlink_metadata(file)
            && meta.is_file()
        {
            r.bytes = meta.len();
        }
    }
    old.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    Ok(Report { old })
}

/// Removes the named old revisions (`name@revision`; every old one when `ids` is empty). Each
/// is checked again against a fresh list first.
pub fn remove(ids: &[String], task: &Task) -> Result<Removed> {
    require_linux("snaps.clean")?;
    let report = list(task)?;
    let wanted: Vec<String> = if ids.is_empty() {
        report.old.iter().map(Revision::id).collect()
    } else {
        ids.to_vec()
    };
    let mut done = Removed {
        removed: Vec::new(),
        bytes: 0,
        failed: Vec::new(),
    };
    task.set_stage("Removing old snap revisions");
    for id in wanted {
        if task.is_cancelled() {
            break;
        }
        let Some(r) = report.old.iter().find(|r| r.id() == id) else {
            done.failed.push((id, NOT_OLD.to_owned()));
            continue;
        };
        let revision = format!("--revision={}", r.revision);
        match packages::run_as_admin("snap", &["remove", &r.name, &revision]) {
            Ok(()) => {
                task.add(1, r.bytes);
                done.bytes += r.bytes;
                done.removed.push(id);
            }
            // The password was not given: nothing else will be either.
            Err(EngineError::NeedsAdmin) => return Err(EngineError::NeedsAdmin),
            Err(err) => done.failed.push((id, err.to_string())),
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
Name               Version          Rev    Tracking         Publisher   Notes
bare               1.0              5      latest/stable    canonical✓  base
core22             20240111         1122   latest/stable    canonical✓  base,disabled
core22             20240408         1380   latest/stable    canonical✓  base
firefox            124.0.2-1        4090   latest/stable/…  mozilla✓    disabled
broken line
firefox            125.0.1-1        4173   latest/stable/…  mozilla✓    -
my-disabled-app    1.0              12     latest/stable    someone     -
snapd              2.62             21465  latest/stable    canonical✓  snapd
";

    #[test]
    fn only_disabled_revisions_are_old() {
        let old = parse_list(LIST);
        let ids: Vec<String> = old.iter().map(Revision::id).collect();
        // A snap whose name contains "disabled" is not old; the revisions in use stay.
        assert_eq!(ids, ["core22@1122", "firefox@4090"]);
    }

    #[test]
    fn a_list_without_its_header_offers_nothing() {
        assert!(parse_list("firefox 124 4090 latest/stable mozilla disabled").is_empty());
        assert!(parse_list("").is_empty());
    }
}
