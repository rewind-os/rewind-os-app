//! Games installed with Steam, on every system: what each takes and when it was last played,
//! read from Steam's own records (`steamapps/appmanifest_<id>.acf` in each library listed in
//! `libraryfolders.vdf`). Steam writes `LastPlayed` when a game starts from it; `0` means it
//! has no record, which is shown as unknown, never as "never".
//!
//! Uninstalling is left to Steam (`steam://uninstall/<id>`), which asks first and knows what
//! belongs to the game; the app never deletes a game's folder itself.

use crate::{EngineError, Result};
use chrono::{DateTime, TimeZone, Utc};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Game {
    pub app_id: u32,
    pub name: String,
    /// The game's folder (`<library>/steamapps/common/<installdir>`).
    pub folder: PathBuf,
    /// What Steam says the game takes on the disk.
    pub bytes: u64,
    /// When it was last played, where Steam recorded it.
    pub last_played: Option<DateTime<Utc>>,
    /// The store that installed it (`Steam`).
    pub store: &'static str,
}

/// Steam's own parts, which its games need: never offered as games.
const STEAM_TOOLS: &[u32] = &[
    228_980,   // Steamworks Common Redistributables
    1_070_560, // Steam Linux Runtime 1.0 (scout)
    1_391_110, // Steam Linux Runtime 2.0 (soldier)
    1_628_350, // Steam Linux Runtime 3.0 (sniper)
    1_826_330, // Proton BattlEye Runtime
    1_161_040, // Proton EasyAntiCheat Runtime
];

/// The value of `key` at the top of an `.acf` or `.vdf` text (`"key"  "value"`, any case).
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix('"')?;
        let (name, rest) = rest.split_once('"')?;
        if !name.eq_ignore_ascii_case(key) {
            return None;
        }
        let value = rest.trim().strip_prefix('"')?;
        value.strip_suffix('"')
    })
}

/// The game one `appmanifest_<id>.acf` describes, in the library `library`. Steam's own tools
/// and runtimes are left out.
pub fn parse_manifest(acf: &str, library: &Path) -> Option<Game> {
    let app_id: u32 = field(acf, "appid")?.parse().ok()?;
    let name = field(acf, "name")?.trim().to_owned();
    let dir = field(acf, "installdir")?.replace("\\\\", "\\");
    if STEAM_TOOLS.contains(&app_id)
        || name.is_empty()
        || name.starts_with("Proton ")
        || name.starts_with("Steam Linux Runtime")
        || dir.is_empty()
        || dir.contains("..")
        || dir.contains(['/', '\\'])
    {
        return None;
    }
    let last_played = field(acf, "LastPlayed")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|s| *s > 0)
        .and_then(|s| Utc.timestamp_opt(s, 0).single());
    Some(Game {
        app_id,
        name,
        folder: library.join("steamapps").join("common").join(dir),
        bytes: field(acf, "SizeOnDisk")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        last_played,
        store: "Steam",
    })
}

/// Every Steam game on this computer, largest first.
pub fn list() -> Vec<Game> {
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in crate::leftovers::steam_roots(rewind_os_platform::Os::current()) {
        let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf"))
        else {
            continue;
        };
        libraries.extend(crate::leftovers::steam_libraries(&vdf));
        libraries.push(root);
    }
    // `~/.steam/steam` is a link to the library under `~/.local/share`: each one once.
    let mut seen = Vec::new();
    libraries.retain(|l| {
        let real = std::fs::canonicalize(l).unwrap_or_else(|_| l.clone());
        let new = !seen.contains(&real);
        seen.push(real);
        new
    });
    let mut games: Vec<Game> = Vec::new();
    for library in &libraries {
        let apps = library.join("steamapps");
        for entry in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if !(file.starts_with("appmanifest_") && file.ends_with(".acf")) {
                continue;
            }
            if let Some(game) = std::fs::read_to_string(entry.path())
                .ok()
                .and_then(|acf| parse_manifest(&acf, library))
                && !games.iter().any(|g| g.app_id == game.app_id)
            {
                games.push(game);
            }
        }
    }
    games.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    games
}

/// English message; translate with `rewind_os_i18n::tr`.
pub const STEAM_ASKS: &str = "Steam asks you to confirm uninstalling the game.";

/// Asks Steam to uninstall the game `app_id`, which must be one of `list()`.
pub fn uninstall(app_id: u32) -> Result<&'static str> {
    if !list().iter().any(|g| g.app_id == app_id) {
        return Err(EngineError::NotFound(format!("Steam game {app_id}")));
    }
    rewind_os_platform::shell::steam_uninstall(app_id)?;
    Ok(STEAM_ASKS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_gives_the_game_its_folder_size_and_last_play() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"632360\"\n\t\"name\"\t\t\"Risk of Rain 2\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"Risk of Rain 2\"\n\t\"LastPlayed\"\t\t\"1792576700\"\n\t\"SizeOnDisk\"\t\t\"4121259045\"\n}\n";
        let library = Path::new("/games");
        let game = parse_manifest(acf, library);
        assert_eq!(
            game.as_ref().map(|g| g.folder.clone()),
            Some(library.join("steamapps/common/Risk of Rain 2"))
        );
        assert_eq!(game.as_ref().map(|g| g.bytes), Some(4_121_259_045));
        assert!(game.as_ref().is_some_and(|g| g.last_played.is_some()));
        // No record of a last play is unknown.
        let unplayed = acf.replace("1792576700", "0");
        assert!(parse_manifest(&unplayed, library).is_some_and(|g| g.last_played.is_none()));
        // Steam's own parts, and a folder that would leave the library, are no games.
        let tools = acf
            .replace("632360", "228980")
            .replace("Risk of Rain 2", "Steamworks Shared");
        assert_eq!(parse_manifest(&tools, library), None);
        let escape = acf.replace(
            "\"installdir\"\t\t\"Risk of Rain 2\"",
            "\"installdir\"\t\t\"..\"",
        );
        assert_eq!(parse_manifest(&escape, library), None);
    }
}
