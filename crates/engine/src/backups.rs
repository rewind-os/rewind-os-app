//! iPhone and iPad backups that Apple Devices, iTunes or Finder keep on this computer
//! (`MobileSync/Backup/<id>`), each with its device, date and size. They are personal data:
//! removing one moves it to the recycle bin (the Trash on macOS) after asking, and the newest
//! of each device is marked so people see what they would be left with.

use crate::{Result, Task, TrashResult, safety, walk};
use chrono::{DateTime, Utc};
use rewind_os_platform::Os;
use rewind_os_platform::paths::Known;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Backup {
    pub path: PathBuf,
    /// The name the device had (`Ana's iPhone`), or the folder's name when unreadable.
    pub device: String,
    /// `iPhone15,2`, when the backup says.
    pub model: Option<String>,
    /// The iOS or iPadOS version it had.
    pub version: Option<String>,
    pub date: Option<DateTime<Utc>>,
    pub bytes: u64,
    /// The newest backup of its device.
    pub newest: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Largest first.
    pub backups: Vec<Backup>,
    pub bytes: u64,
    /// Backup folders that exist but could not be read (on macOS, without Full Disk Access).
    pub unreadable: Vec<PathBuf>,
}

/// What these backups are, for every front end (English; translate with `rewind_os_i18n::tr`).
pub const ABOUT: &str = "Backups of iPhones and iPads made with Apple Devices, iTunes or Finder. Each has the whole device, so old ones and those of devices you no longer have can take many gigabytes. Removing one moves it to the recycle bin.";
pub const UNREADABLE: &str = "Some backups could not be read. On macOS, give Rewind OS Full Disk Access in System Settings → Privacy & Security.";
pub const NOT_A_BACKUP: &str = "Not a device backup folder.";

/// Where Apple's programs keep backups on this system.
pub fn roots() -> Vec<PathBuf> {
    let home = Known::Home.path();
    match Os::current() {
        Os::Windows => [
            Known::RoamingAppData
                .path()
                .map(|p| p.join(r"Apple Computer\MobileSync\Backup")),
            // The Microsoft Store versions of iTunes and Apple Devices.
            home.map(|h| h.join(r"Apple\MobileSync\Backup")),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Os::MacOs => home
            .map(|h| h.join("Library/Application Support/MobileSync/Backup"))
            .into_iter()
            .collect(),
        Os::Linux => Vec::new(),
    }
}

/// The text after `<key>name</key>` in an XML property list: its `<string>` or `<date>`.
pub fn plist_value(xml: &str, name: &str) -> Option<String> {
    let key = format!("<key>{name}</key>");
    let rest = &xml[xml.find(&key)? + key.len()..];
    let rest = rest.trim_start();
    let open_end = rest.find('>')?;
    let tag = rest.get(1..open_end)?;
    if tag.ends_with('/') || !(tag == "string" || tag == "date") {
        return None;
    }
    let body = rest.get(open_end + 1..)?;
    let value = body.get(..body.find('<')?)?;
    Some(
        value
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&apos;", "'")
            .replace("&quot;", "\"")
            .replace("&amp;", "&")
            .trim()
            .to_owned(),
    )
    .filter(|v| !v.is_empty())
}

/// What a backup's `Info.plist` says about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    pub device: Option<String>,
    pub model: Option<String>,
    pub version: Option<String>,
    pub date: Option<DateTime<Utc>>,
    /// The device's identifier, the same in every backup of it.
    pub id: Option<String>,
}

/// Reads a backup's `Info.plist` (XML; nothing comes from a binary one).
pub fn read_info(xml: &str) -> Info {
    Info {
        device: plist_value(xml, "Device Name").or_else(|| plist_value(xml, "Display Name")),
        model: plist_value(xml, "Product Type"),
        version: plist_value(xml, "Product Version"),
        date: plist_value(xml, "Last Backup Date")
            .and_then(|d| DateTime::parse_from_rfc3339(&d).ok())
            .map(|d| d.with_timezone(&Utc)),
        id: plist_value(xml, "Unique Identifier").or_else(|| plist_value(xml, "Target Identifier")),
    }
}

/// Marks the newest backup of each device (by its identifier, or its name without one).
pub fn mark_newest(backups: &mut [(Backup, Option<String>)]) {
    let key = |b: &(Backup, Option<String>)| b.1.clone().unwrap_or_else(|| b.0.device.clone());
    let keys: Vec<String> = backups.iter().map(key).collect();
    for (i, k) in keys.iter().enumerate() {
        let newest = keys
            .iter()
            .enumerate()
            .filter(|(_, other)| *other == k)
            .filter_map(|(j, _)| backups.get(j))
            .max_by_key(|b| b.0.date)
            .map(|b| b.0.path.clone());
        if let Some(entry) = backups.get_mut(i) {
            entry.0.newest = newest.as_deref() == Some(entry.0.path.as_path());
        }
    }
}

/// A backup folder: it holds Apple's `Info.plist` or `Manifest.db`.
fn is_backup(path: &Path) -> bool {
    path.join("Info.plist").is_file() || path.join("Manifest.db").is_file()
}

pub fn list(task: &Task) -> Report {
    let mut found = Vec::new();
    let mut unreadable = Vec::new();
    for root in roots() {
        if !root.is_dir() {
            continue;
        }
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(_) => {
                unreadable.push(root);
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry
                .file_type()
                .is_ok_and(|t| t.is_dir() && !t.is_symlink())
                || !safety::is_tool_version(&root, &path)
                || !is_backup(&path)
            {
                continue;
            }
            let info = std::fs::read_to_string(path.join("Info.plist")).unwrap_or_default();
            let Info {
                device,
                model,
                version,
                date,
                id,
            } = read_info(&info);
            let date = date.or_else(|| {
                entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .map(DateTime::<Utc>::from)
            });
            let folder = entry.file_name().to_string_lossy().into_owned();
            found.push((
                Backup {
                    bytes: walk::measure(&path, &walk::Filter::default(), task).bytes,
                    device: device.unwrap_or(folder),
                    model,
                    version,
                    date,
                    path,
                    newest: false,
                },
                id,
            ));
        }
    }
    mark_newest(&mut found);
    let mut backups: Vec<Backup> = found.into_iter().map(|(b, _)| b).collect();
    backups.sort_by_key(|b| std::cmp::Reverse(b.bytes));
    Report {
        bytes: backups.iter().map(|b| b.bytes).sum(),
        backups,
        unreadable,
    }
}

/// Moves the chosen backups to the recycle bin; anything that is not a backup folder of
/// Apple's programs is refused.
pub fn remove(paths: &[PathBuf], task: &Task) -> Result<Vec<TrashResult>> {
    let roots = roots();
    let (backups, refused): (Vec<PathBuf>, Vec<PathBuf>) = paths.iter().cloned().partition(|p| {
        roots.iter().any(|root| safety::is_tool_version(root, p))
            && p.symlink_metadata().is_ok_and(|m| m.is_dir())
            && is_backup(p)
    });
    let mut results = crate::trash(&backups, task);
    results.extend(refused.into_iter().map(|path| TrashResult {
        path,
        bytes: 0,
        error: Some(NOT_A_BACKUP.to_owned()),
    }));
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
	<key>Build Version</key>
	<string>21E236</string>
	<key>Device Name</key>
	<string>Ana &amp; Leo's iPhone</string>
	<key>Last Backup Date</key>
	<date>2024-05-01T10:30:00Z</date>
	<key>Product Type</key>
	<string>iPhone15,2</string>
	<key>Product Version</key>
	<string>17.4.1</string>
	<key>Unique Identifier</key>
	<string>00008110-001A</string>
</dict>
</plist>"#;

    #[test]
    fn a_backup_s_device_and_date_are_read_from_its_info_plist() {
        let Info {
            device,
            model,
            version,
            date,
            id,
        } = read_info(INFO);
        assert_eq!(device.as_deref(), Some("Ana & Leo's iPhone"));
        assert_eq!(model.as_deref(), Some("iPhone15,2"));
        assert_eq!(version.as_deref(), Some("17.4.1"));
        assert_eq!(
            date.map(|d| d.to_rfc3339()).as_deref(),
            Some("2024-05-01T10:30:00+00:00")
        );
        assert_eq!(id.as_deref(), Some("00008110-001A"));
        // A key with another kind of value, or none, gives nothing.
        assert_eq!(
            plist_value("<key>Device Name</key><data>AA==</data>", "Device Name"),
            None
        );
        assert_eq!(read_info("bplist00"), Info::default());
    }

    #[test]
    fn only_the_newest_backup_of_each_device_is_marked() {
        let backup = |path: &str, device: &str, day: u32| Backup {
            path: PathBuf::from(path),
            device: device.to_owned(),
            model: None,
            version: None,
            date: chrono::NaiveDate::from_ymd_opt(2024, 5, day)
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|d| d.and_utc()),
            bytes: 0,
            newest: false,
        };
        let mut found = vec![
            (backup("a-old", "iPhone", 1), Some("A".to_owned())),
            (backup("a-new", "iPhone", 9), Some("A".to_owned())),
            (backup("b", "iPad", 3), None),
        ];
        mark_newest(&mut found);
        let newest: Vec<&str> = found
            .iter()
            .filter(|(b, _)| b.newest)
            .filter_map(|(b, _)| b.path.to_str())
            .collect();
        assert_eq!(newest, ["a-new", "b"]);
    }
}
