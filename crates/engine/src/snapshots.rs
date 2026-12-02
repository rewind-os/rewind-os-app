//! macOS: Time Machine's local snapshots. While a backup disk is away, Time Machine keeps
//! hourly snapshots of the startup disk on the disk itself, for up to a day; macOS shows the
//! space they hold as "System Data" and frees it when space runs short, but not before.
//!
//! They are listed with `tmutil listlocalsnapshots /` and deleted one by one with
//! `tmutil deletelocalsnapshots <date>`, which needs administrator rights. macOS does not say
//! how much each one holds, so none is shown. Backups on the backup disk are never touched.

use crate::task::Task;
use crate::{EngineError, Os, Result};
use chrono::NaiveDateTime;
use serde::Serialize;

/// English reasons; translate with `rewind_os_i18n::tr`.
pub const NEEDS_RIGHTS: &str = "Deleting snapshots needs administrator rights.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    /// As `tmutil` names it (`com.apple.TimeMachine.2026-11-30-101530.local`).
    pub name: String,
    /// The date `tmutil deletelocalsnapshots` takes (`2026-11-30-101530`).
    pub date: String,
    pub taken: Option<NaiveDateTime>,
}

/// What deleting did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Deleted {
    pub deleted: usize,
    /// Snapshots not deleted, with what `tmutil` said.
    pub failed: Vec<(String, String)>,
}

/// The local snapshots in `tmutil listlocalsnapshots /`, oldest first. Lines that are not a
/// Time Machine snapshot (the heading, other tools' snapshots) are left out.
pub fn parse(out: &str) -> Vec<Snapshot> {
    let mut all: Vec<Snapshot> = out
        .lines()
        .filter_map(|line| {
            let name = line.trim();
            let date = name
                .strip_prefix("com.apple.TimeMachine.")?
                .strip_suffix(".local")?;
            crate::safety::is_time_machine_date(date).then(|| Snapshot {
                name: name.to_owned(),
                date: date.to_owned(),
                taken: NaiveDateTime::parse_from_str(date, "%Y-%m-%d-%H%M%S").ok(),
            })
        })
        .collect();
    all.sort_by(|a, b| a.date.cmp(&b.date));
    all
}

fn require_mac(tool: &'static str) -> Result<()> {
    if Os::current() != Os::MacOs {
        return Err(EngineError::Unsupported {
            tool,
            os: Os::current().name(),
        });
    }
    Ok(())
}

/// Time Machine's local snapshots of the startup disk.
pub fn list() -> Result<Vec<Snapshot>> {
    require_mac("snapshots.list")?;
    let done = rewind_os_platform::process::run_checked("tmutil", &["listlocalsnapshots", "/"])?;
    Ok(parse(&done.stdout))
}

/// Deletes every local snapshot, checked again against a fresh list. Needs administrator
/// rights; the app asks for them once (`elevated::ALLOWED`).
pub fn delete(task: &Task) -> Result<Deleted> {
    require_mac("snapshots.clean")?;
    if !rewind_os_platform::elevation::is_elevated() {
        return Err(EngineError::Refused(NEEDS_RIGHTS));
    }
    task.set_stage("Deleting Time Machine's local snapshots");
    let mut done = Deleted::default();
    for snapshot in list()? {
        if task.is_cancelled() {
            break;
        }
        match rewind_os_platform::process::run("tmutil", &["deletelocalsnapshots", &snapshot.date])
        {
            Ok(out) if out.success() => {
                done.deleted += 1;
                task.add(1, 0);
            }
            Ok(out) => done
                .failed
                .push((snapshot.name, out.stderr.trim().to_owned())),
            Err(err) => done.failed.push((snapshot.name, err.to_string())),
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_time_machine_snapshots_are_read_oldest_first() {
        let out = "Snapshots for disk /:\n\
                   com.apple.TimeMachine.2026-11-30-101530.local\n\
                   com.apple.TimeMachine.2026-11-29-221002.local\n\
                   com.apple.os.update-1A2B3C\n\
                   com.apple.TimeMachine.not-a-date.local\n";
        let dates: Vec<String> = parse(out).into_iter().map(|s| s.date).collect();
        assert_eq!(dates, ["2026-11-29-221002", "2026-11-30-101530"]);
    }
}
