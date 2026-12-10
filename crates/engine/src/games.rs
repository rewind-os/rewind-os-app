//! Installed games, each with the launcher that installed it: what it takes and when it was
//! last played, read from the launchers' own records.
//!
//! - Steam, on every system: `steamapps/appmanifest_<id>.acf` in each library listed in
//!   `libraryfolders.vdf`. Steam writes `LastPlayed` when a game starts from it; `0` means it
//!   has no record, which is shown as unknown, never as "never".
//! - Epic Games, on Windows and macOS: the launcher's `Data/Manifests/*.item` files.
//! - GOG, the EA app and Battle.net, on Windows: the uninstall entries they write for each game.
//!   Battle.net keeps when each game was last played in its `Battle.net.config`.
//!
//! Uninstalling is always left to the launcher, which asks first and knows what belongs to the
//! game: Steam (`steam://uninstall/<id>`), the uninstaller GOG, the EA app or Battle.net
//! registered for the game, or the Epic Games Launcher's library (it has no link that
//! uninstalls a game). The app never deletes a game's folder itself.

use crate::{EngineError, Result};
use chrono::{DateTime, TimeZone, Utc};
use rewind_os_platform::Os;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The launcher that installed a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Ea,
    BattleNet,
}

impl Store {
    /// The launcher's name, as it calls itself (never translated).
    pub fn name(self) -> &'static str {
        match self {
            Store::Steam => "Steam",
            Store::Epic => "Epic Games",
            Store::Gog => "GOG",
            Store::Ea => "EA app",
            Store::BattleNet => "Battle.net",
        }
    }

    /// What uninstalling one of its games does, with `{size}` and `{store}` (English;
    /// translate with `rewind_os_i18n::trf`).
    pub fn consequence(self) -> &'static str {
        match self {
            Store::Steam => {
                "Steam opens and asks you to confirm. It removes the game ({size}); your saves in Steam Cloud stay, and Steam installs it again whenever you want."
            }
            Store::Epic => {
                "The Epic Games Launcher opens at your library: choose Uninstall in the game's menu there. It removes the game ({size}), and the launcher installs it again whenever you want."
            }
            Store::Gog | Store::Ea | Store::BattleNet => {
                "The uninstaller {store} registered for the game starts and asks you to confirm. It removes the game ({size}), and {store} installs it again whenever you want."
            }
        }
    }

    /// The confirmation's button (English; translate with `rewind_os_i18n::tr`).
    pub fn proceed(self) -> &'static str {
        match self {
            Store::Steam => "Continue in Steam",
            Store::Epic => "Open the Epic Games Launcher",
            Store::Gog | Store::Ea | Store::BattleNet => "Start the uninstaller",
        }
    }
}

/// The launchers read on this system, in the order they are named.
pub fn stores() -> &'static [Store] {
    match Os::current() {
        Os::Windows => &[
            Store::Steam,
            Store::Epic,
            Store::Gog,
            Store::Ea,
            Store::BattleNet,
        ],
        Os::MacOs => &[Store::Steam, Store::Epic],
        Os::Linux => &[Store::Steam],
    }
}

/// The names of the launchers read on this system, for text: "Steam, Epic Games".
pub fn store_names() -> String {
    stores()
        .iter()
        .map(|s| s.name())
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Game {
    /// What `games.uninstall` takes: Steam's app id (`632360`), or the launcher and its own id
    /// (`epic:Fortnite`, `gog:<uninstall entry>`).
    pub id: String,
    pub name: String,
    /// The game's folder.
    pub folder: PathBuf,
    /// What the launcher says the game takes on the disk, or what its folder measures.
    pub bytes: u64,
    /// When it was last played, where the launcher recorded it.
    pub last_played: Option<DateTime<Utc>>,
    /// The launcher that installed it.
    pub store: Store,
    /// The uninstaller the launcher registered for the game (Windows).
    #[serde(skip)]
    pub uninstaller: Option<String>,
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
        id: app_id.to_string(),
        name,
        folder: library.join("steamapps").join("common").join(dir),
        bytes: field(acf, "SizeOnDisk")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        last_played,
        store: Store::Steam,
        uninstaller: None,
    })
}

/// Every game the launchers of this system installed, largest first.
pub fn list() -> Vec<Game> {
    let mut games = steam();
    if stores().contains(&Store::Epic) {
        games.extend(epic());
    }
    if Os::current() == Os::Windows {
        games.extend(registered());
    }
    games.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    games
}

/// Every Steam game on this computer.
fn steam() -> Vec<Game> {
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
                && !games.iter().any(|g| g.id == game.id)
            {
                games.push(game);
            }
        }
    }
    games
}

/// Where the Epic Games Launcher keeps one `.item` manifest per installed game.
fn epic_manifests() -> Option<PathBuf> {
    use rewind_os_platform::paths::Known;
    let data = match Os::current() {
        Os::Windows => Known::ProgramData.path()?.join("Epic"),
        Os::MacOs => Known::Home.path()?.join("Library/Application Support/Epic"),
        Os::Linux => return None,
    };
    Some(
        data.join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests"),
    )
}

/// The game one Epic `.item` manifest describes. Unfinished installs, add-ons (whose main game
/// is another) and what is no game (engines, plugins) are left out.
pub fn parse_epic_item(json: &str) -> Option<Game> {
    let item: serde_json::Value = serde_json::from_str(json).ok()?;
    let text = |key: &str| {
        item.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let app = text("AppName")?;
    let name = text("DisplayName")?;
    let folder = text("InstallLocation")?;
    if item
        .get("bIsIncompleteInstall")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        return None;
    }
    if text("MainGameAppName").is_some_and(|main| main != app) {
        return None;
    }
    if let Some(categories) = item
        .get("AppCategories")
        .and_then(serde_json::Value::as_array)
        && !categories.iter().any(|c| c.as_str() == Some("games"))
    {
        return None;
    }
    Some(Game {
        id: format!("epic:{app}"),
        name: name.to_owned(),
        folder: PathBuf::from(folder),
        bytes: item
            .get("InstallSize")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        last_played: None,
        store: Store::Epic,
        uninstaller: None,
    })
}

fn epic() -> Vec<Game> {
    let Some(dir) = epic_manifests() else {
        return Vec::new();
    };
    let mut games: Vec<Game> = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.path().extension().is_none_or(|e| e != "item") {
            continue;
        }
        if let Some(game) = std::fs::read_to_string(entry.path())
            .ok()
            .and_then(|json| parse_epic_item(&json))
            && !games.iter().any(|g| g.id == game.id)
        {
            games.push(game);
        }
    }
    games
}

/// The launcher that registered an uninstall entry for a game, and Battle.net's id for it:
/// Battle.net's `Blizzard Uninstaller.exe --uid=<game>`, the EA app's `EAInstaller` cleanup,
/// or GOG's `<number>_is1` entries. The launchers themselves are no games.
pub fn launcher_of(
    subkey: &str,
    publisher: Option<&str>,
    command: &str,
) -> Option<(Store, Option<String>)> {
    let lower = command.to_lowercase();
    if lower.contains("blizzard uninstaller.exe") {
        let uid = lower
            .split_whitespace()
            .find_map(|part| part.strip_prefix("--uid="))?
            .trim_matches('"');
        let game = !uid.is_empty() && uid != "battle.net";
        return game.then(|| (Store::BattleNet, Some(uid.to_owned())));
    }
    if lower.contains(r"\eainstaller") {
        return Some((Store::Ea, None));
    }
    let gog = publisher.is_some_and(|p| p.trim().eq_ignore_ascii_case("GOG.com"));
    let number = subkey
        .strip_suffix("_is1")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    (gog && number).then_some((Store::Gog, None))
}

/// When Battle.net says the game `uid` was last played, from its `Battle.net.config`
/// (`"Games": {"<uid>": {"LastPlayed": "<seconds>"}}`).
pub fn battlenet_last_played(config: &str, uid: &str) -> Option<DateTime<Utc>> {
    let config: serde_json::Value = serde_json::from_str(config).ok()?;
    let played = config.get("Games")?.get(uid)?.get("LastPlayed")?;
    let seconds = match played {
        serde_json::Value::String(s) => s.parse::<i64>().ok()?,
        other => other.as_i64()?,
    };
    (seconds > 0)
        .then(|| Utc.timestamp_opt(seconds, 0).single())
        .flatten()
}

/// The games GOG, the EA app and Battle.net registered with Windows.
fn registered() -> Vec<Game> {
    let config = rewind_os_platform::paths::Known::RoamingAppData
        .path()
        .and_then(|d| std::fs::read_to_string(d.join("Battle.net").join("Battle.net.config")).ok())
        .unwrap_or_default();
    let roots = crate::programs::shared_roots();
    let mut games: Vec<Game> = Vec::new();
    for (hive, base, tag) in crate::programs::sources() {
        for sub in rewind_os_platform::registry::subkeys(hive, base) {
            let Some(program) = crate::programs::read(hive, base, tag, &sub) else {
                continue;
            };
            let Some(command) = program.uninstall_command.clone() else {
                continue;
            };
            let Some((store, uid)) = launcher_of(&sub, program.publisher.as_deref(), &command)
            else {
                continue;
            };
            let Some(folder) = program.install_location.clone() else {
                continue;
            };
            let bytes = program.estimated_bytes.filter(|b| *b > 0).or_else(|| {
                let folder = crate::programs::measurable_folder(&folder, &roots)?;
                let task = crate::Task::new();
                Some(crate::walk::measure(&folder, &crate::walk::Filter::default(), &task).bytes)
            });
            let id = match store {
                Store::Gog => "gog",
                Store::Ea => "ea",
                _ => "battlenet",
            };
            let game = Game {
                id: format!("{id}:{}", program.key),
                name: program.name,
                folder,
                bytes: bytes.unwrap_or(0),
                last_played: uid
                    .as_deref()
                    .and_then(|uid| battlenet_last_played(&config, uid)),
                store,
                uninstaller: Some(command),
            };
            if !games.iter().any(|g| g.id == game.id) {
                games.push(game);
            }
        }
    }
    games
}

/// English messages; translate with `rewind_os_i18n::tr`.
pub const STEAM_ASKS: &str = "Steam asks you to confirm uninstalling the game.";
pub const EPIC_LIBRARY: &str =
    "The Epic Games Launcher opened at your library: choose Uninstall in the game's menu.";
pub const UNINSTALLER_STARTED: &str = "The game's uninstaller was started.";

/// Leaves the game `id`, which must be one of `list()`, to the launcher that installed it.
pub fn uninstall(id: &str) -> Result<&'static str> {
    let game = list()
        .into_iter()
        .find(|g| g.id == id)
        .ok_or_else(|| EngineError::NotFound(format!("game {id}")))?;
    match game.store {
        Store::Steam => {
            let app_id: u32 = game
                .id
                .parse()
                .map_err(|_| EngineError::NotFound(format!("Steam game {id}")))?;
            rewind_os_platform::shell::steam_uninstall(app_id)?;
            Ok(STEAM_ASKS)
        }
        Store::Epic => {
            rewind_os_platform::shell::epic_library()?;
            Ok(EPIC_LIBRARY)
        }
        Store::Gog | Store::Ea | Store::BattleNet => {
            let command = game
                .uninstaller
                .ok_or_else(|| EngineError::NotFound(format!("{id}: no uninstaller")))?;
            crate::programs::launch(&command)?;
            Ok(UNINSTALLER_STARTED)
        }
    }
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

    #[test]
    fn an_epic_manifest_gives_a_game_but_not_an_add_on_or_an_unfinished_install() {
        let item = r#"{"FormatVersion":0,"bIsIncompleteInstall":false,"AppName":"Sugar","MainGameAppName":"Sugar","DisplayName":"Rocket League","InstallLocation":"C:\\Program Files\\Epic Games\\rocketleague","InstallSize":28123456789,"AppCategories":["public","games","applications"]}"#;
        let game = parse_epic_item(item);
        assert_eq!(
            game.as_ref().map(|g| g.name.as_str()),
            Some("Rocket League")
        );
        assert_eq!(game.as_ref().map(|g| g.bytes), Some(28_123_456_789));
        assert_eq!(game.as_ref().map(|g| g.store), Some(Store::Epic));
        let add_on = item.replace(r#""AppName":"Sugar""#, r#""AppName":"SugarDLC""#);
        assert_eq!(parse_epic_item(&add_on), None);
        let unfinished = item.replace(
            r#""bIsIncompleteInstall":false"#,
            r#""bIsIncompleteInstall":true"#,
        );
        assert_eq!(parse_epic_item(&unfinished), None);
        let engine = item.replace(r#""public","games","applications""#, r#""engines""#);
        assert_eq!(parse_epic_item(&engine), None);
    }

    #[test]
    fn only_games_registered_by_a_launcher_are_taken_never_the_launchers() {
        let blizzard = r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=wow_classic_era --displayname="World of Warcraft""#;
        assert_eq!(
            launcher_of("World of Warcraft Classic", None, blizzard),
            Some((Store::BattleNet, Some("wow_classic_era".to_owned())))
        );
        let launcher = blizzard.replace("--uid=wow_classic_era", "--uid=battle.net");
        assert_eq!(launcher_of("Battle.net", None, &launcher), None);
        let ea = r#""C:\Program Files\Common Files\EAInstaller\Battlefield 2042\Cleanup.exe" uninstall_game -autologging"#;
        assert_eq!(launcher_of("{abc}", None, ea), Some((Store::Ea, None)));
        let gog = r#""D:\GOG Games\Disco Elysium\unins000.exe""#;
        assert_eq!(
            launcher_of("1771589310_is1", Some("GOG.com"), gog),
            Some((Store::Gog, None))
        );
        // GOG Galaxy itself, and another publisher's Inno Setup entry, are no GOG games.
        assert_eq!(
            launcher_of(
                "{7258BA11-600C-430E-A759-27E2C691A335}_is1",
                Some("GOG.com"),
                gog
            ),
            None
        );
        assert_eq!(launcher_of("1771589310_is1", Some("Someone"), gog), None);
        assert_eq!(
            launcher_of("Notepad++", None, r"C:\npp\uninstall.exe"),
            None
        );
    }

    #[test]
    fn battle_net_s_record_of_a_last_play_is_read_and_a_missing_one_is_unknown() {
        let config =
            r#"{"Games":{"wowf":{"LastPlayed":"1796915151"},"w3":{"LastActioned":"1793827007"}}}"#;
        assert!(battlenet_last_played(config, "wowf").is_some());
        assert_eq!(battlenet_last_played(config, "w3"), None);
        assert_eq!(battlenet_last_played(config, "fenris"), None);
        assert_eq!(battlenet_last_played("not json", "wowf"), None);
    }
}
