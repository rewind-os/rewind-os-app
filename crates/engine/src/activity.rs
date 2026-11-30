//! What Rewind OS did: every request that changes the system and finished is kept, with when,
//! which tool and what it freed, in the app's own data folder (`rewind-os/activity.jsonl`, one
//! line each). From any front end and from scheduled runs alike, so the record is complete.
//!
//! Only the tool and figures are kept: no paths, names or other details of what was removed.

use crate::Response;
use crate::history::APP_FOLDER;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;

/// Entries kept; past this the oldest go.
const KEPT: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub at: DateTime<Utc>,
    /// The tool's id (`cleanup.run`).
    pub tool: String,
    /// Space it freed, when it frees space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freed: Option<u64>,
}

impl Entry {
    /// What the tool does, in a few words (English; translate with `rewind_os_i18n::tr`).
    pub fn label(&self) -> &'static str {
        label(&self.tool)
    }
}

/// What a tool that changes the system did, in a few words. English; translate with
/// `rewind_os_i18n::tr`.
pub fn label(tool: &str) -> &'static str {
    match tool {
        "cleanup.run" => "Cleaned junk files",
        "schedule.run" => "Scheduled cleanup",
        "schedule.set" => "Changed the scheduled cleanup",
        "files.trash" => "Moved files to the recycle bin",
        "files.trash_empty" => "Emptied the recycle bin",
        "dev.clean" => "Removed build folders",
        "programs.uninstall" => "Uninstalled a program",
        "apps.remove" => "Removed preinstalled apps",
        "startup.set" => "Changed a startup program",
        "tweaks.set" => "Changed a Windows setting",
        "processes.close" => "Closed a program",
        "power.set" => "Changed the power plan",
        "disk.optimize" => "Optimized the drives",
        "vdisk.compact" => "Compacted a virtual disk",
        "drivers.clean" => "Removed old driver packages",
        "kernels.clean" => "Removed old kernels",
        "snaps.clean" => "Removed old Snap revisions",
        "docker.clean" => "Removed Docker's build cache",
        "restore.clean" => "Deleted old restore points",
        "maintenance.component_cleanup" => "Cleaned the component store",
        "maintenance.hibernation" => "Changed hibernation",
        "maintenance.journal_vacuum" => "Trimmed the system journal",
        "update.install" => "Installed an update",
        _ => "Changed the system",
    }
}

/// What an answer says was freed, read from its JSON (`kind` and `data`), so an answer run
/// with administrator rights (`elevated`, which wraps another) counts the same.
pub fn freed(answer: &Value) -> Option<u64> {
    let data = &answer["data"];
    let field = |v: &Value, name: &str| v.get(name).and_then(Value::as_u64);
    let sum = |list: &Value, skip_failed: bool| -> Option<u64> {
        list.as_array().map(|items| {
            items
                .iter()
                .filter(|i| !skip_failed || i.get("error").is_none_or(Value::is_null))
                .filter_map(|i| field(i, "bytes"))
                .sum()
        })
    };
    match answer["kind"].as_str()? {
        "elevated" => freed(data),
        "cleanup_done" | "build_folders_cleaned" => sum(data, false),
        "trashed" => sum(data, true),
        "scheduled_run" | "drivers_removed" | "kernels_removed" | "snaps_removed"
        | "docker_cleaned" => field(data, "bytes"),
        "compacted" | "restore_cleaned" => {
            Some(field(data, "before")?.saturating_sub(field(data, "after")?))
        }
        _ => None,
    }
}

/// Where the record is kept.
pub fn file() -> Option<PathBuf> {
    rewind_os_platform::paths::Known::Data
        .path()
        .map(|data| data.join(APP_FOLDER).join("activity.jsonl"))
}

/// Keeps what `tool` did. A failure to write only loses this line.
pub fn record(tool: &str, response: &Response) {
    let Some(path) = file() else {
        return;
    };
    let freed = serde_json::to_value(response).ok().and_then(|v| freed(&v));
    let entry = Entry {
        at: Utc::now(),
        tool: tool.to_owned(),
        freed,
    };
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_ok()
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
    // Now and then, only the newest entries are kept.
    let entries = read();
    if entries.len() > KEPT + KEPT / 4 {
        let keep: Vec<String> = entries
            .iter()
            .rev()
            .take(KEPT)
            .rev()
            .filter_map(|e| serde_json::to_string(e).ok())
            .collect();
        let temporary = path.with_extension("jsonl.tmp");
        if std::fs::write(&temporary, keep.join("\n") + "\n").is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }
}

/// Every entry, oldest first. Lines that cannot be read are skipped.
fn read() -> Vec<Entry> {
    let Some(path) = file() else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Newest first.
    pub entries: Vec<Entry>,
    /// Everything the entries freed.
    pub freed: u64,
}

/// What Rewind OS did, newest first, and what it freed in all.
pub fn report() -> Report {
    let mut entries = read();
    entries.reverse();
    let freed = entries.iter().filter_map(|e| e.freed).sum();
    Report { entries, freed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn freed_space_is_read_from_every_kind_of_answer() {
        let cleaned = json!({"kind": "cleanup_done", "data": [{"bytes": 300}, {"bytes": 200}]});
        assert_eq!(freed(&cleaned), Some(500));
        // A file that could not go freed nothing.
        let trashed = json!({"kind": "trashed", "data": [
            {"bytes": 100, "error": null}, {"bytes": 900, "error": "in use"}
        ]});
        assert_eq!(freed(&trashed), Some(100));
        let compacted = json!({"kind": "compacted", "data": {"before": 1000, "after": 400}});
        assert_eq!(freed(&compacted), Some(600));
        let elevated =
            json!({"kind": "elevated", "data": {"kind": "snaps_removed", "data": {"bytes": 70}}});
        assert_eq!(freed(&elevated), Some(70));
        assert_eq!(
            freed(&json!({"kind": "done", "data": "Setting applied"})),
            None
        );
    }
}
