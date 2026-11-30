//! Windows: what a feature update leaves on the system drive. The previous installation
//! (`Windows.old`, to go back for ten days) and the upgrade's working folders (`$Windows.~BT`,
//! `$Windows.~WS`, `$WinREAgent`) often take 15 to 30 GB.
//!
//! They are only measured here. Removing them is left to Windows' own cleanup (Settings →
//! System → Storage → Temporary files → "Previous Windows installation(s)"), which this opens:
//! the folders belong to the system, and going back to the previous version stops working
//! once they are gone.

use crate::task::Task;
use crate::walk::{self, Filter};
use crate::{EngineError, Os, Result};
use rewind_os_platform::paths::Known;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The folders an update leaves at the root of the system drive.
pub const FOLDERS: &[&str] = &["Windows.old", "$Windows.~BT", "$Windows.~WS", "$WinREAgent"];

#[derive(Debug, Clone, Serialize)]
pub struct Leftover {
    pub path: PathBuf,
    pub bytes: u64,
    /// Files that could not be read (only administrators may), so the size is a minimum.
    pub unreadable: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub folders: Vec<Leftover>,
}

impl Report {
    pub fn bytes(&self) -> u64 {
        self.folders.iter().map(|f| f.bytes).sum()
    }

    /// Some files could not be read, so the sizes are at least this much.
    pub fn partial(&self) -> bool {
        self.folders.iter().any(|f| f.unreadable > 0)
    }
}

/// The update folders that exist under `root` (real folders, never links).
pub fn present(root: &Path) -> Vec<PathBuf> {
    FOLDERS
        .iter()
        .map(|name| root.join(name))
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        .collect()
}

/// The system drive's root: the drive Windows lives on.
fn system_root() -> Option<PathBuf> {
    let windows = Known::Windows.path()?;
    windows.ancestors().last().map(Path::to_path_buf)
}

fn require_windows(tool: &'static str) -> Result<()> {
    if Os::current() != Os::Windows {
        return Err(EngineError::Unsupported {
            tool,
            os: Os::current().name(),
        });
    }
    Ok(())
}

/// Measures what the last update left on the system drive.
pub fn report(task: &Task) -> Result<Report> {
    require_windows("upgrade.report")?;
    let Some(root) = system_root() else {
        return Ok(Report::default());
    };
    Ok(measure(&root, task))
}

/// Measures the update folders under `root`.
pub fn measure(root: &Path, task: &Task) -> Report {
    task.set_stage("Measuring what the last Windows update left");
    let folders = present(root)
        .into_iter()
        .map(|path| {
            let tally = walk::measure(&path, &Filter::default(), task);
            Leftover {
                path,
                bytes: tally.bytes,
                unreadable: tally.failed,
            }
        })
        .collect();
    Report { folders }
}

/// Opens Windows' storage settings, where "Temporary files" removes them.
pub fn open_settings() -> Result<()> {
    require_windows("upgrade.settings")?;
    Ok(rewind_os_platform::shell::open_settings("storagesense")?)
}
