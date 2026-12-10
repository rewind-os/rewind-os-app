//! Compact OS: Windows keeps its own files compressed (`compact /CompactOS`), which frees a
//! few gigabytes on the system drive for a little processor time when they are read. Windows'
//! own tool turns it on and off; both can be undone, and nothing is removed.

use crate::{EngineError, Result};
use rewind_os_platform::paths::Known;
use rewind_os_platform::{elevation, files, process};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Status {
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Changed {
    pub on: bool,
    /// Space the system drive gained while Windows compressed its files (0 when it lost).
    pub bytes: u64,
}

/// Compact OS compresses nearly all of Windows' own programs; a few compressed ones alone can
/// be someone else's doing, so it counts as on only when most are.
pub fn mostly_compressed(compressed: usize, total: usize) -> bool {
    total > 0 && compressed.saturating_mul(2) >= total
}

fn system32() -> Result<PathBuf> {
    Known::Windows
        .path()
        .map(|w| w.join("System32"))
        .ok_or_else(|| EngineError::NotFound("Windows".to_owned()))
}

/// Whether Compact OS is on, read from the files themselves: what `compact /CompactOS:query`
/// says is in the system's language.
pub fn status() -> Result<Status> {
    let dir = system32()?;
    let entries = std::fs::read_dir(&dir).map_err(|source| EngineError::Io {
        path: dir.clone(),
        source,
    })?;
    let (mut total, mut compressed) = (0, 0);
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("dll"))
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            total += 1;
            if files::is_overlay_compressed(&path, &meta) {
                compressed += 1;
            }
        }
    }
    Ok(Status {
        on: mostly_compressed(compressed, total),
    })
}

/// Free space on the drive Windows is on.
pub(crate) fn free_space() -> Option<u64> {
    let windows = Known::Windows.path()?;
    let root = windows.ancestors().last().map(Path::to_path_buf)?;
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .find(|d| d.mount_point() == root)
        .map(sysinfo::Disk::available_space)
}

/// Turns Compact OS on or off with Windows' own tool. Takes from several minutes to half an
/// hour; Windows keeps working meanwhile.
pub fn set(on: bool) -> Result<Changed> {
    if !elevation::is_elevated() {
        return Err(EngineError::NeedsAdmin);
    }
    let before = free_space();
    let mode = if on {
        "/CompactOS:always"
    } else {
        "/CompactOS:never"
    };
    process::run_checked("compact.exe", &[mode])?;
    let bytes = match (before, free_space()) {
        (Some(before), Some(after)) => after.saturating_sub(before),
        _ => 0,
    };
    Ok(Changed { on, bytes })
}

/// What Compact OS is, for every front end (English; translate with `rewind_os_i18n::tr`).
pub const ABOUT: &str = "Windows keeps its own files compressed, which usually frees 2 GB or more on the system drive for a little processor time when they are read. Windows' own tool does it in 10 to 30 minutes, and it can be turned back off.";
pub const TURN_ON_QUESTION: &str = "Windows compresses its own files. It takes 10 to 30 minutes and the computer keeps working meanwhile. You can turn it back off here.";
pub const TURN_OFF_QUESTION: &str = "Windows stores its own files uncompressed again, which takes back the space Compact OS freed. It takes 10 to 30 minutes.";

impl Status {
    /// English; translate with `rewind_os_i18n::tr`.
    pub fn label(self) -> &'static str {
        if self.on {
            "Compact OS is on"
        } else {
            "Compact OS is off"
        }
    }
}

impl Changed {
    /// English with `{size}`; translate with `rewind_os_i18n::trf`.
    pub fn message(self) -> &'static str {
        if self.on {
            "Compact OS is on; the system drive gained {size}."
        } else {
            "Compact OS is off; Windows' files are stored uncompressed again."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mostly_compressed;

    #[test]
    fn a_few_compressed_programs_do_not_mean_compact_os_is_on() {
        assert!(!mostly_compressed(0, 0));
        assert!(!mostly_compressed(40, 3800));
        assert!(mostly_compressed(3700, 3800));
    }
}
