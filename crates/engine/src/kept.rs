//! Folders the person told Rewind OS to keep: program leftovers that are not leftovers (a
//! portable program, a game outside the stores, a folder another tool uses). The leftovers
//! search never offers them again until they are shown again.
//!
//! Kept in the app's own data folder (`rewind-os/kept.json`), on this computer only.

use crate::history::APP_FOLDER;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub path: PathBuf,
    pub at: DateTime<Utc>,
}

/// Where the list is kept.
pub fn file() -> Option<PathBuf> {
    rewind_os_platform::paths::Known::Data
        .path()
        .map(|data| data.join(APP_FOLDER).join("kept.json"))
}

/// Whether two paths name the same folder (without case on Windows, whose names ignore it).
pub fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        let norm = |p: &Path| {
            p.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        };
        norm(a) == norm(b)
    } else {
        a == b
    }
}

/// Every kept folder, oldest first. An unreadable list is an empty one.
pub fn list() -> Vec<Kept> {
    file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save(all: &[Kept]) -> crate::Result<()> {
    let path =
        file().ok_or_else(|| crate::EngineError::NotFound("the app's data folder".into()))?;
    let io = |p: &Path| {
        let p = p.to_path_buf();
        move |source| crate::EngineError::Io { path: p, source }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io(parent))?;
    }
    let json = serde_json::to_vec_pretty(all).map_err(|e| crate::EngineError::Io {
        path: path.clone(),
        source: std::io::Error::other(e),
    })?;
    // Written next to it first, so a crash never leaves half a list.
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json).map_err(io(&temporary))?;
    std::fs::rename(&temporary, &path).map_err(io(&path))
}

/// Keeps `path`: the leftovers search leaves it out from now on.
pub fn keep(path: &Path) -> crate::Result<()> {
    let mut all = list();
    if !all.iter().any(|k| same(&k.path, path)) {
        all.push(Kept {
            path: path.to_path_buf(),
            at: Utc::now(),
        });
    }
    save(&all)
}

/// Shows `path` again in the leftovers search.
pub fn unkeep(path: &Path) -> crate::Result<()> {
    let mut all = list();
    all.retain(|k| !same(&k.path, path));
    save(&all)
}

/// Whether `path` is kept.
pub fn is_kept(kept: &[Kept], path: &Path) -> bool {
    kept.iter().any(|k| same(&k.path, path))
}
