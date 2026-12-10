//! What Rewind OS did: every request that changes the system and finished is kept, with when,
//! which tool and what it freed, in the app's own data folder (`rewind-os/activity.jsonl`, one
//! line each). From any front end and from scheduled runs alike, so the record is complete.
//!
//! Only the tool and figures are kept, with one exception: what went to the recycle bin keeps
//! its paths, so it can be put back from here (`activity.undo`, Windows and Linux). Nothing
//! else about what was removed is kept, and the record never leaves this computer.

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
    /// What went to the recycle bin and can still be put back from here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restorable: Vec<PathBuf>,
    /// Who asked for it, when not a person at the app, the CLI or the terminal interface:
    /// `assistant` for an AI assistant through `rewind-os-cli mcp`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

/// Who asks for what this process does, when it is not a person (set once, at start).
static VIA: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Marks every change this process makes as asked for by `who` (`assistant`).
pub fn set_via(who: &'static str) {
    let _ = VIA.set(who);
}

impl Entry {
    /// What the tool does, in a few words (English; translate with `rewind_os_i18n::tr`).
    pub fn label(&self) -> &'static str {
        label(&self.tool)
    }

    /// An AI assistant asked for it, through `rewind-os-cli mcp`.
    pub fn by_assistant(&self) -> bool {
        self.via.as_deref() == Some("assistant")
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
        "files.trash_empty" => "Moved empty folders to the recycle bin",
        "dev.clean" => "Removed build folders",
        "programs.uninstall" => "Uninstalled a program",
        "games.uninstall" => "Asked a game's launcher to uninstall it",
        "models.remove" => "Removed an AI model",
        "devtools.remove" => "Removed a version of a developer tool",
        "backups.remove" => "Moved device backups to the recycle bin",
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
        "flatpak.clean" => "Removed unused Flatpak runtimes",
        "docker.clean" => "Removed Docker's build cache",
        "restore.clean" => "Deleted old restore points",
        "maintenance.component_cleanup" => "Cleaned the component store",
        "maintenance.hibernation" => "Changed hibernation",
        "compact_os.set" => "Changed Compact OS",
        "reserved_storage.set" => "Changed reserved storage",
        "onedrive.free" => "Made OneDrive files online-only",
        "maintenance.journal_vacuum" => "Trimmed the system journal",
        "update.install" => "Installed an update",
        "update.auto" => "Changed the check for new versions",
        "activity.undo" => "Put files back from the recycle bin",
        "leftovers.keep" => "Kept a folder out of the leftovers",
        "snapshots.clean" => "Deleted Time Machine's local snapshots",
        "leftovers.unkeep" => "Showed a kept folder again",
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
        "scheduled_run"
        | "drivers_removed"
        | "kernels_removed"
        | "snaps_removed"
        | "docker_cleaned"
        | "model_removed"
        | "devtool_removed"
        | "flatpak_removed"
        | "compact_os_changed"
        | "onedrive_freed"
        | "reserved_storage_changed" => field(data, "bytes"),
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
    let restorable = match response {
        Response::Trashed(results) => results
            .iter()
            .filter(|r| r.error.is_none())
            .map(|r| r.path.clone())
            .collect(),
        _ => Vec::new(),
    };
    let entry = Entry {
        at: Utc::now(),
        tool: tool.to_owned(),
        freed,
        restorable,
        via: VIA.get().map(|w| (*w).to_owned()),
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
        let skip = entries.len() - KEPT;
        write_all(&entries[skip..]);
    }
}

/// Writes the whole record, next to it first, so a crash never leaves half a file.
fn write_all(entries: &[Entry]) -> bool {
    let Some(path) = file() else {
        return false;
    };
    let lines: Vec<String> = entries
        .iter()
        .filter_map(|e| serde_json::to_string(e).ok())
        .collect();
    let temporary = path.with_extension("jsonl.tmp");
    std::fs::write(&temporary, lines.join("\n") + "\n").is_ok()
        && std::fs::rename(&temporary, &path).is_ok()
}

/// What putting an action's files back did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Undone {
    pub restored: Vec<PathBuf>,
    /// No longer in the recycle bin.
    pub missing: Vec<PathBuf>,
    /// Something is at their place again; they stay in the recycle bin.
    pub occupied: Vec<PathBuf>,
}

/// English reason; translate with `rewind_os_i18n::tr`.
pub const NOTHING_TO_PUT_BACK: &str = "Nothing of this action can be put back any more.";

/// Puts back what the action kept at `at` moved to the recycle bin. The entry then offers only
/// what is still waiting (what something took the place of).
pub fn undo(at: DateTime<Utc>) -> crate::Result<Undone> {
    let mut entries = read();
    let Some(entry) = entries.iter_mut().find(|e| e.at == at) else {
        return Err(crate::EngineError::Refused(NOTHING_TO_PUT_BACK));
    };
    if entry.restorable.is_empty() {
        return Err(crate::EngineError::Refused(NOTHING_TO_PUT_BACK));
    }
    let done = rewind_os_platform::shell::restore_from_trash(&entry.restorable)?;
    entry.restorable = done.occupied.clone();
    // What came back was not freed after all.
    let back: u64 = done
        .restored
        .iter()
        .map(|p| {
            crate::walk::measure(p, &crate::walk::Filter::default(), &crate::Task::new()).bytes
        })
        .sum();
    entry.freed = entry.freed.map(|f| f.saturating_sub(back));
    write_all(&entries);
    Ok(Undone {
        restored: done.restored,
        missing: done.missing,
        occupied: done.occupied,
    })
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
