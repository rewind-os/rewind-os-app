//! Reserved storage: the space Windows sets aside on the system drive so its updates always
//! have room (about 7 GB). Windows' own tool (DISM) turns it off and back on; nothing is
//! removed, and Windows uses the drive's free space for its updates meanwhile.

use crate::{EngineError, Result};
use rewind_os_platform::registry::{self, Hive, Value};
use rewind_os_platform::{elevation, process};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Status {
    pub on: bool,
    /// What Windows sets aside while it is on (0 when off or unknown).
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Changed {
    pub on: bool,
    /// Space the system drive gained (0 when it lost).
    pub bytes: u64,
}

const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\ReserveManager";

fn number(name: &str) -> Option<u64> {
    match registry::value(Hive::LocalMachine, KEY, name) {
        Some(Value::Number(n)) => Some(n),
        _ => None,
    }
}

/// The state in DISM's English answer (`/English`), or `None` when it says neither.
pub fn state_in_dism_output(text: &str) -> Option<bool> {
    let text = text.to_ascii_lowercase();
    if text.contains("reserved storage is enabled") {
        Some(true)
    } else if text.contains("reserved storage is disabled") {
        Some(false)
    } else {
        None
    }
}

/// Whether reserved storage is on. DISM answers only an administrator; otherwise the mark
/// Windows keeps in the registry (and DISM changes with it) is read.
pub fn status() -> Result<Status> {
    let dism = elevation::is_elevated()
        .then(|| {
            process::run(
                "dism.exe",
                &["/English", "/Online", "/Get-ReservedStorageState"],
            )
            .ok()
        })
        .flatten()
        .and_then(|done| state_in_dism_output(&done.stdout));
    let on = match dism {
        Some(on) => on,
        None => number("ShippedWithReserves")
            .map(|n| n == 1)
            .ok_or_else(|| EngineError::NotFound("reserved storage".to_owned()))?,
    };
    let bytes = if on {
        [
            "BaseHardReserveSize",
            "BaseSoftReserveSize",
            "HardReserveAdjustment",
        ]
        .iter()
        .filter_map(|name| number(name))
        .fold(0u64, u64::saturating_add)
    } else {
        0
    };
    Ok(Status { on, bytes })
}

/// Turns reserved storage on or off with DISM. Windows refuses while an update is being
/// installed; that refusal is reported as it comes.
pub fn set(on: bool) -> Result<Changed> {
    if !elevation::is_elevated() {
        return Err(EngineError::NeedsAdmin);
    }
    let before = crate::compactos::free_space();
    let state = if on {
        "/State:Enabled"
    } else {
        "/State:Disabled"
    };
    process::run_checked(
        "dism.exe",
        &["/English", "/Online", "/Set-ReservedStorageState", state],
    )?;
    let bytes = match (before, crate::compactos::free_space()) {
        (Some(before), Some(after)) => after.saturating_sub(before),
        _ => 0,
    };
    Ok(Changed { on, bytes })
}

/// What reserved storage is, for every front end (English; translate with `rewind_os_i18n::tr`).
pub const ABOUT: &str = "Windows sets aside about 7 GB of the system drive so its updates always have room. Turned off, that space is yours, and updates use the free space instead: keep a few gigabytes free. It can be turned back on.";
pub const TURN_OFF_QUESTION: &str = "Windows stops setting space aside for its updates, which then need enough free space on the system drive. Windows does not allow it while an update is being installed. You can turn it back on here.";
pub const TURN_ON_QUESTION: &str =
    "Windows sets aside about 7 GB of the system drive again for its updates.";

impl Status {
    /// English with `{size}`; translate with `rewind_os_i18n::trf`.
    pub fn label(self) -> &'static str {
        if !self.on {
            "Reserved storage is off"
        } else if self.bytes > 0 {
            "Reserved storage is on ({size})"
        } else {
            "Reserved storage is on"
        }
    }
}

impl Changed {
    /// English with `{size}`; translate with `rewind_os_i18n::trf`.
    pub fn message(self) -> &'static str {
        if self.on {
            "Reserved storage is on; Windows sets space aside for its updates again."
        } else if self.bytes > 0 {
            "Reserved storage is off; the system drive gained {size}."
        } else {
            "Reserved storage is off; Windows gives the space back as its updates no longer need it."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::state_in_dism_output;

    #[test]
    fn dism_s_answer_is_read_and_anything_else_is_not_taken_as_a_state() {
        let answer = |line: &str| {
            format!(
                "Deployment Image Servicing and Management tool\nVersion: 10.0\n\n{line}\nThe operation completed successfully.\n"
            )
        };
        assert_eq!(
            state_in_dism_output(&answer("Reserved storage is enabled.")),
            Some(true)
        );
        assert_eq!(
            state_in_dism_output(&answer("Reserved storage is disabled.")),
            Some(false)
        );
        assert_eq!(
            state_in_dism_output(&answer("Error: 740\nElevated permissions are required.")),
            None
        );
    }
}
