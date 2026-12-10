//! OneDrive files kept on this computer that have not been used in months, made online-only
//! (Files On-Demand) on request. They stay in the cloud and in their folder, and OneDrive
//! downloads each again when it is opened. Files the person keeps on this device ("Always keep
//! on this device") are never offered, and nothing is deleted.

use crate::{EngineError, Result, Task, safety, walk};
use chrono::{DateTime, Duration, Utc};
use rewind_os_platform::files::{self, CloudState};
use rewind_os_platform::registry::{self, Hive};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// What this is, for every front end (English; translate with `rewind_os_i18n::tr`).
pub const ABOUT: &str = "Files in OneDrive you have not opened or changed in six months, kept on this computer. Made online-only, they stay in OneDrive and in their folder, and download again when you open them. Files you keep on this device stay.";

/// Files neither opened nor changed in this many days are offered.
pub const UNUSED_DAYS: i64 = 180;

const ACCOUNTS: &str = r"Software\Microsoft\OneDrive\Accounts";

#[derive(Debug, Clone, Serialize)]
pub struct File {
    pub path: PathBuf,
    pub bytes: u64,
    /// When it was last opened or changed, whichever is later.
    pub last_used: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// The OneDrive folders of this account (personal and work or school).
    pub folders: Vec<PathBuf>,
    /// Kept on this computer and unused for [`UNUSED_DAYS`], largest first.
    pub files: Vec<File>,
    /// What the files the person keeps on this device take; never offered.
    pub kept_on_device: u64,
    /// What is online-only already.
    pub online_only: u64,
}

impl Report {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Freed {
    pub files: Vec<PathBuf>,
    /// What OneDrive frees once it has made them online-only, which takes it a moment.
    pub bytes: u64,
    /// Files left as they were, and why (English; translate with `rewind_os_i18n::tr_text`).
    pub failed: Vec<(PathBuf, String)>,
}

/// The OneDrive folders of this account, from OneDrive's own record of its accounts.
pub fn folders() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = registry::subkeys(Hive::CurrentUser, ACCOUNTS)
        .iter()
        .filter_map(|account| {
            registry::value(
                Hive::CurrentUser,
                &format!(r"{ACCOUNTS}\{account}"),
                "UserFolder",
            )
        })
        .filter_map(|v| v.as_text().map(PathBuf::from))
        .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Later of when it was opened and when it was changed.
fn last_used(meta: &std::fs::Metadata) -> Option<DateTime<Utc>> {
    let modified = meta.modified().ok();
    let accessed = meta.accessed().ok();
    modified.max(accessed).map(DateTime::<Utc>::from)
}

/// Whether a file used last at `last_used` counts as unused at `now`. A file whose time
/// cannot be read counts as used.
pub fn is_unused(last_used: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last_used.is_some_and(|at| now.signed_duration_since(at) > Duration::days(UNUSED_DAYS))
}

pub fn list(task: &Task) -> Result<Report> {
    let mut report = Report {
        folders: folders(),
        ..Report::default()
    };
    let now = Utc::now();
    for folder in report.folders.clone() {
        walk::list(
            &folder,
            &walk::Filter::default(),
            task,
            &mut |path, bytes| {
                let Ok(meta) = std::fs::symlink_metadata(path) else {
                    return;
                };
                match files::cloud_state(&meta) {
                    CloudState::KeptOnDevice => report.kept_on_device += bytes,
                    CloudState::OnlineOnly => report.online_only += bytes,
                    CloudState::Local => {
                        let last_used = last_used(&meta);
                        if is_unused(last_used, now) {
                            report.files.push(File {
                                path: path.to_path_buf(),
                                bytes,
                                last_used,
                            });
                        }
                    }
                    CloudState::NotCloud => {}
                }
            },
        );
        if task.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
    }
    report.files.sort_by_key(|f| std::cmp::Reverse(f.bytes));
    Ok(report)
}

/// Makes `paths` online-only, each checked again first: inside a OneDrive folder and kept on
/// this computer without the person's "Always keep on this device". Empty means every file
/// [`list`] offers.
pub fn free(paths: Vec<PathBuf>, task: &Task) -> Result<Freed> {
    let folders = folders();
    let paths = if paths.is_empty() {
        list(task)?.files.into_iter().map(|f| f.path).collect()
    } else {
        paths
    };
    let mut done = Freed::default();
    for path in paths {
        if task.is_cancelled() {
            break;
        }
        match make_online_only(&folders, &path) {
            Ok(bytes) => {
                done.bytes += bytes;
                done.files.push(path);
            }
            Err(why) => done.failed.push((path, why)),
        }
    }
    Ok(done)
}

fn make_online_only(folders: &[PathBuf], path: &Path) -> std::result::Result<u64, String> {
    if !safety::is_inside_onedrive(folders, path) {
        return Err(safety::NOT_ONEDRIVE.to_owned());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err(safety::NOT_ONEDRIVE.to_owned());
    }
    match files::cloud_state(&meta) {
        CloudState::Local => {}
        CloudState::KeptOnDevice => return Err(KEPT_ON_DEVICE.to_owned()),
        CloudState::OnlineOnly => return Err(ALREADY_ONLINE.to_owned()),
        CloudState::NotCloud => return Err(safety::NOT_ONEDRIVE.to_owned()),
    }
    files::make_online_only(path).map_err(|e| e.to_string())?;
    Ok(meta.len())
}

/// English reasons; translate with `rewind_os_i18n::tr`.
pub const KEPT_ON_DEVICE: &str = "You keep this file on this device; it stays.";
pub const ALREADY_ONLINE: &str = "This file is online-only already.";
