//! When each installed program was last opened, where the system keeps it.
//!
//! - Windows: `UserAssist` in the current user's registry, which Explorer fills when a program
//!   starts from the Start menu, the taskbar or a shortcut. Each name is ROT13 text, a path that
//!   may begin with a known folder's id; each value holds the last start as a FILETIME at
//!   byte 60. Programs started otherwise (services, other programs, a terminal) are not in it,
//!   so a program without a record has an unknown last use, never "never".
//! - macOS: Spotlight's `kMDItemLastUsedDate` of the app bundle.
//! - Linux (GNOME): GNOME Shell's own record of the apps in use (`gnome-shell/application_state` in
//!   the user's data folder), with when each app's window was last in use. Its desktop file
//!   names the package: a Flatpak's id, a Snap's name before `_`, or the package that owns the
//!   file (`dpkg -S`, `rpm -qf`, `pacman -Qo`). Other desktops keep no such record, so the last
//!   use stays unknown there.

use chrono::{DateTime, TimeZone, Utc};
use std::path::{Path, PathBuf};

/// Explorer's own lists: programs started, and shortcuts opened (the Start menu's and the
/// taskbar's), each name being where the shortcut lives.
#[cfg(windows)]
const USER_ASSIST: [&str; 2] = [
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}\Count",
];

/// ROT13 of the letters; the rest stays (how UserAssist writes its names).
pub fn rot13(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
            other => other,
        })
        .collect()
}

/// A FILETIME (100 ns since 1601) as a date; `None` for zero or nonsense.
pub fn filetime(ticks: u64) -> Option<DateTime<Utc>> {
    const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
    let since_unix = ticks.checked_sub(UNIX_EPOCH_TICKS)?;
    let seconds = i64::try_from(since_unix / 10_000_000).ok()?;
    let date = Utc.timestamp_opt(seconds, 0).single()?;
    // Before 2000 or in the future is not a real last start.
    (date.timestamp() > 946_684_800 && date <= Utc::now() + chrono::Duration::days(1))
        .then_some(date)
}

/// One UserAssist value: the program's path (its known-folder id turned into the folder by
/// `folder`) and when it last started, when the value says.
pub fn parse_user_assist(
    encoded_name: &str,
    data: &[u8],
    folder: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<(PathBuf, DateTime<Utc>)> {
    let name = rot13(encoded_name);
    let path = match name.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
        Some((id, tail)) => folder(id)?.join(tail.trim_start_matches(['\\', '/'])),
        None => PathBuf::from(&name),
    };
    // Only real paths of programs: not the store apps' ids or Explorer's own counters.
    let looks_like_a_path =
        name.len() > 3 && (name.as_bytes().get(1) == Some(&b':') || name.starts_with('{'));
    if !looks_like_a_path {
        return None;
    }
    let ticks = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    Some((path, filetime(ticks)?))
}

/// One UserAssist value of a Store app (`<package family>!<app>`): the package family and when
/// the app last started.
pub fn parse_user_assist_app(encoded_name: &str, data: &[u8]) -> Option<(String, DateTime<Utc>)> {
    let name = rot13(encoded_name);
    let (family, app) = name.split_once('!')?;
    let shaped = family.contains('_')
        && !app.is_empty()
        && family
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !shaped {
        return None;
    }
    let ticks = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    Some((family.to_owned(), filetime(ticks)?))
}

/// The newest use among `uses` of a program installed in `location` (any program inside it).
pub fn last_use_in(location: &Path, uses: &[(PathBuf, DateTime<Utc>)]) -> Option<DateTime<Utc>> {
    let norm = |p: &Path| {
        let text = p.to_string_lossy().replace('/', "\\");
        let text = text.trim_end_matches('\\').to_owned();
        if cfg!(windows) || text.contains('\\') {
            text.to_lowercase()
        } else {
            text
        }
    };
    let root = norm(location);
    if root.len() < 4 {
        return None;
    }
    let inside = format!("{root}\\");
    uses.iter()
        .filter(|(path, _)| norm(path).starts_with(&inside))
        .map(|(_, at)| *at)
        .max()
}

/// A program's name as a folder would carry it: without its version or architecture words
/// (`DaVinci Resolve 21.0 (x64)` -> `davinci resolve`).
pub fn bare_name(name: &str) -> String {
    name.split_whitespace()
        // Notes in brackets ("(User)", "(x64)") are not part of the name.
        .filter(|w| !w.starts_with('(') && !w.starts_with('['))
        .filter(|w| {
            let w = w.trim_matches(|c: char| "()[],".contains(c)).to_lowercase();
            !w.is_empty()
                && !w.chars().any(|c| c.is_ascii_digit())
                && !matches!(w.as_str(), "x64" | "x86" | "version" | "64-bit" | "32-bit")
        })
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The newest use among `uses` whose path has a folder named exactly like the program
/// (`…\DaVinci Resolve\Resolve.exe` for "DaVinci Resolve 21.0"), for programs whose entry does
/// not say where they live. Short names are never matched, so `Go` does not take every path
/// with a `go` folder.
pub fn last_use_named(name: &str, uses: &[(PathBuf, DateTime<Utc>)]) -> Option<DateTime<Utc>> {
    let key = bare_name(name);
    if key.len() < 5 {
        return None;
    }
    uses.iter()
        .filter(|(path, _)| {
            // A shortcut named like the program ("Google Chrome.lnk"), or like it without its
            // maker's name in front ("Visual Studio Code.lnk" for "Microsoft Visual Studio
            // Code"), when that name has two words at least.
            // The last part of the path, whichever separator it uses (Windows writes `\`).
            let text = path.to_string_lossy().replace('/', "\\");
            let file = text.rsplit('\\').next().unwrap_or_default();
            let lower = file.to_lowercase();
            if let Some(stem) = lower.strip_suffix(".lnk") {
                let stem = bare_name(stem);
                return stem == key
                    || (stem.split(' ').count() >= 2 && key.ends_with(&format!(" {stem}")));
            }
            let folders: Vec<&str> = text.split('\\').collect();
            // The folders only: not the program's file at the end.
            folders[..folders.len().saturating_sub(1)]
                .iter()
                .any(|f| f.to_lowercase() == key)
        })
        .map(|(_, at)| *at)
        .max()
}

/// The folders UserAssist names by their known-folder id.
#[cfg(windows)]
fn known_folder(id: &str) -> Option<PathBuf> {
    use rewind_os_platform::paths::Known;
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    match id.to_ascii_uppercase().as_str() {
        "6D809377-6AF0-444B-8957-A3773F02200E" => {
            env("ProgramW6432").or_else(|| Known::ProgramFiles.path())
        }
        "7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E" => Known::ProgramFilesX86.path(),
        "1AC14E77-02E7-4E5D-B744-2EB1AE5198B7" => Known::Windows.path().map(|w| w.join("System32")),
        "D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27" => Known::Windows.path().map(|w| w.join("SysWOW64")),
        "F38BF404-1D43-42F2-9305-67DE0B28FC23" => Known::Windows.path(),
        "F1B32785-6FBA-4FCF-9D55-7B8E7F157091" => Known::LocalAppData.path(),
        "3EB685DB-65F9-4CF6-A03A-E3EF65729F3D" => Known::RoamingAppData.path(),
        "5CD7AEE2-2219-4A67-B85D-6C9CE15660CB" => {
            Known::LocalAppData.path().map(|l| l.join("Programs"))
        }
        "5E6C858F-0E22-4760-9AFE-EA3317B67173" => Known::Home.path(),
        "374DE290-123F-4565-9164-39C4925E467B" => Known::Downloads.path(),
        "B4BFCC3A-DB2C-424C-B029-7FE99A87C641" => Known::Home.path().map(|h| h.join("Desktop")),
        // Where shortcuts live: the Start menu (the person's and everyone's) and the taskbar.
        "A77F5D77-2E2B-44C3-A6A2-ABA601054A51" => Known::RoamingAppData
            .path()
            .map(|r| r.join(r"Microsoft\Windows\Start Menu\Programs")),
        "0139D44E-6AFE-49F2-8690-3DAFCAE6FFB8" => Known::ProgramData
            .path()
            .map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs")),
        "9E3995AB-1F9C-4F13-B827-48B24B6C7174" => Known::RoamingAppData
            .path()
            .map(|r| r.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned")),
        _ => None,
    }
}

/// Every program start Windows recorded for the current user: path and last start.
#[cfg(windows)]
pub fn windows_uses() -> Vec<(PathBuf, DateTime<Utc>)> {
    use rewind_os_platform::registry::{self, Hive, Value};
    USER_ASSIST
        .iter()
        .flat_map(|key| registry::values(Hive::CurrentUser, key))
        .filter_map(|(name, value)| match value {
            Value::Binary(bytes) => parse_user_assist(&name, &bytes, &known_folder),
            _ => None,
        })
        .collect()
}

#[cfg(not(windows))]
pub fn windows_uses() -> Vec<(PathBuf, DateTime<Utc>)> {
    Vec::new()
}

/// Every Store app start Windows recorded for the current user: package family and last start.
#[cfg(windows)]
pub fn windows_store_uses() -> Vec<(String, DateTime<Utc>)> {
    use rewind_os_platform::registry::{self, Hive, Value};
    USER_ASSIST
        .iter()
        .flat_map(|key| registry::values(Hive::CurrentUser, key))
        .filter_map(|(name, value)| match value {
            Value::Binary(bytes) => parse_user_assist_app(&name, &bytes),
            _ => None,
        })
        .collect()
}

#[cfg(not(windows))]
pub fn windows_store_uses() -> Vec<(String, DateTime<Utc>)> {
    Vec::new()
}

/// GNOME Shell's record of the apps in use: each desktop file id with the newest time its
/// window was in use (`<application id="…" … last-seen="<unix seconds>"/>`, once per context).
pub fn parse_gnome_state(xml: &str) -> Vec<(String, DateTime<Utc>)> {
    let attribute = |tag: &str, name: &str| -> Option<String> {
        let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
        let rest = tag.get(start..)?;
        Some(rest.get(..rest.find('"')?)?.to_owned())
    };
    let mut all: Vec<(String, DateTime<Utc>)> = Vec::new();
    for tag in xml.split("<application").skip(1) {
        let Some(tag) = tag.split('>').next() else {
            continue;
        };
        let Some(id) = attribute(tag, "id").filter(|i| i.ends_with(".desktop")) else {
            continue;
        };
        let Some(at) = attribute(tag, "last-seen")
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|s| *s > 0)
            .and_then(|s| Utc.timestamp_opt(s, 0).single())
        else {
            continue;
        };
        match all.iter_mut().find(|(i, _)| *i == id) {
            Some((_, newest)) => *newest = (*newest).max(at),
            None => all.push((id, at)),
        }
    }
    all
}

/// The program key (`programs.rs`) a desktop file id may name by itself: a Flatpak's id, or a
/// Snap's name before `_`. Other packages need the desktop file's owner. A key no installed
/// program has matches nothing.
pub fn key_of_desktop_id(id: &str) -> Option<String> {
    let stem = id.strip_suffix(".desktop")?;
    if let Some((snap, _app)) = stem.split_once('_') {
        return Some(format!("snap|{snap}"));
    }
    // Flatpak ids are reverse domain names, at least three parts.
    (stem.split('.').filter(|p| !p.is_empty()).count() >= 3).then(|| format!("flatpak|{stem}"))
}

/// The package that owns each file, read from `dpkg -S`, `rpm -qf --qf '%{NAME}\n'` or
/// `pacman -Qo` output (`manager` names which), as `(path, program key)`.
pub fn parse_owners(manager: &str, paths: &[PathBuf], out: &str) -> Vec<(PathBuf, String)> {
    match manager {
        // `pkg[:arch][, other]: /path`; diversions are explained on lines of their own.
        "apt" => out
            .lines()
            .filter_map(|line| {
                let (packages, path) = line.split_once(": /")?;
                let package = packages.split(',').next()?.trim();
                let name = package.split(':').next()?;
                (!name.contains(' ') && !name.is_empty())
                    .then(|| (PathBuf::from(format!("/{path}")), format!("apt|{name}")))
            })
            .collect(),
        // One line per path, in order; a path no package owns gets a sentence.
        "rpm" => paths
            .iter()
            .zip(out.lines())
            .filter(|(_, name)| !name.trim().is_empty() && !name.trim().contains(' '))
            .map(|(path, name)| (path.clone(), format!("rpm|{}", name.trim())))
            .collect(),
        // `/path is owned by pkg version`.
        "pacman" => out
            .lines()
            .filter_map(|line| {
                let (path, rest) = line.split_once(" is owned by ")?;
                let name = rest.split_whitespace().next()?;
                Some((PathBuf::from(path), format!("pacman|{name}")))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// When each Linux program (by its key in `programs.rs`) was last in use, from GNOME Shell's
/// record. Empty on other desktops.
pub fn linux_uses() -> Vec<(String, DateTime<Utc>)> {
    // Inside the Flatpak bundle the data folder is the sandbox's; GNOME's is the host's.
    let data = if rewind_os_platform::process::in_flatpak() {
        std::env::var_os("HOST_XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                rewind_os_platform::paths::Known::Home
                    .path()
                    .map(|h| h.join(".local/share"))
            })
    } else {
        rewind_os_platform::paths::Known::Data.path()
    };
    let Some(state) = data.map(|d| d.join("gnome-shell").join("application_state")) else {
        return Vec::new();
    };
    let Ok(xml) = std::fs::read_to_string(state) else {
        return Vec::new();
    };
    let seen = parse_gnome_state(&xml);
    let mut uses = Vec::new();
    let mut files: Vec<(PathBuf, DateTime<Utc>)> = Vec::new();
    for (id, at) in seen {
        if let Some(key) = key_of_desktop_id(&id) {
            uses.push((key, at));
        }
        // Also for those: an id shaped like a Flatpak's or a Snap's may be a package's.
        if let Some(file) = desktop_file(&id) {
            files.push((file, at));
        }
    }
    if files.is_empty() {
        return uses;
    }
    let paths: Vec<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
    let args: Vec<&str> = paths.iter().filter_map(|p| p.to_str()).collect();
    if args.len() != paths.len() {
        return uses;
    }
    // In the C locale, and read even when the tool fails: it fails when one file has no
    // owner, and still answers for the others.
    let ask = |manager: &str, tool: &str, flags: &[&str]| {
        let mut all = vec!["LC_ALL=C", tool];
        all.extend_from_slice(flags);
        all.extend_from_slice(&args);
        rewind_os_platform::process::run("env", &all)
            .map(|done| parse_owners(manager, &paths, &done.stdout))
            .unwrap_or_default()
    };
    let mut owners = ask("apt", "dpkg", &["-S"]);
    if owners.is_empty() {
        owners = ask("rpm", "rpm", &["-qf", "--qf", "%{NAME}\\n"]);
    }
    if owners.is_empty() {
        owners = ask("pacman", "pacman", &["-Qo"]);
    }
    for (path, key) in owners {
        if let Some((_, at)) = files.iter().find(|(p, _)| *p == path) {
            uses.push((key, *at));
        }
    }
    uses
}

/// Where the desktop file with id `id` is, in the system's application folders.
fn desktop_file(id: &str) -> Option<PathBuf> {
    if id.contains('/') || id.contains("..") {
        return None;
    }
    // Inside the Flatpak bundle the host's folders are seen under `/run/host`, and the package
    // tools (run on the host) take the host's own paths.
    let sandboxed = rewind_os_platform::process::in_flatpak();
    let dirs = if sandboxed {
        "/usr/local/share:/usr/share".to_owned()
    } else {
        std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned())
    };
    dirs.split(':')
        .filter(|d| d.starts_with('/'))
        .map(|d| Path::new(d).join("applications").join(id))
        .find(|p| {
            let seen = if sandboxed {
                Path::new("/run/host").join(p.strip_prefix("/").unwrap_or(p))
            } else {
                p.clone()
            };
            std::fs::symlink_metadata(seen).is_ok_and(|m| m.is_file())
        })
}

/// The newest use recorded for the program with `key`.
pub fn last_use_keyed(key: &str, uses: &[(String, DateTime<Utc>)]) -> Option<DateTime<Utc>> {
    uses.iter()
        .filter(|(k, _)| k == key)
        .map(|(_, at)| *at)
        .max()
}

/// Spotlight's last use of a macOS app bundle (`mdls -raw -name kMDItemLastUsedDate`, which
/// prints `2026-11-30 10:15:30 +0000`, or `(null)`).
pub fn parse_mdls_date(out: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_str(out.trim(), "%Y-%m-%d %H:%M:%S %z")
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// When the app bundle at `app` was last opened, as Spotlight knows it (macOS).
pub fn mac_last_used(app: &Path) -> Option<DateTime<Utc>> {
    let path = app.to_str()?;
    let done =
        rewind_os_platform::process::run("mdls", &["-raw", "-name", "kMDItemLastUsedDate", path])
            .ok()?;
    done.success()
        .then(|| parse_mdls_date(&done.stdout))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_assist_names_and_times_are_read() {
        // "{6D809377-…}\Mozilla Firefox\firefox.exe" in ROT13, as Windows writes it.
        let name = rot13(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Mozilla Firefox\firefox.exe");
        let mut data = vec![0u8; 72];
        // 2026-11-30 10:00:00 UTC as a FILETIME.
        let ticks: u64 = (1_796_032_800 + 11_644_473_600) * 10_000_000;
        data[60..68].copy_from_slice(&ticks.to_le_bytes());
        let folder = |id: &str| {
            (id == "6D809377-6AF0-444B-8957-A3773F02200E")
                .then(|| PathBuf::from(r"C:\Program Files"))
        };
        let (path, at) = parse_user_assist(&name, &data, &folder).unwrap_or_default();
        assert_eq!(
            path,
            PathBuf::from(r"C:\Program Files").join(r"Mozilla Firefox\firefox.exe")
        );
        assert_eq!(at.timestamp(), 1_796_032_800);
        // A store app's id, Explorer's counters, a zero time or a short value: nothing.
        assert!(
            parse_user_assist(
                &rot13("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
                &data,
                &folder
            )
            .is_none()
        );
        assert!(parse_user_assist(&rot13(r"C:\x\y.exe"), &[0u8; 72], &folder).is_none());
        // A store app's start names its package family.
        let app =
            parse_user_assist_app(&rot13("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"), &data);
        assert_eq!(
            app.map(|(family, _)| family).as_deref(),
            Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm")
        );
        assert!(parse_user_assist_app(&rot13(r"C:\x\y.exe"), &data).is_none());
        assert!(parse_user_assist(&rot13(r"C:\x\y.exe"), &data[..40], &folder).is_none());
    }

    #[test]
    fn a_program_s_last_use_is_its_newest_start_inside_its_folder() {
        let at = |s: i64| Utc.timestamp_opt(s, 0).single().unwrap_or_default();
        let uses = vec![
            (
                PathBuf::from(r"C:\Program Files\App\app.exe"),
                at(1_000_000_000),
            ),
            (
                PathBuf::from(r"C:\Program Files\App\tools\helper.exe"),
                at(1_700_000_000),
            ),
            (
                PathBuf::from(r"C:\Program Files\Application\other.exe"),
                at(1_800_000_000),
            ),
        ];
        // The sibling whose name only starts the same does not count.
        assert_eq!(
            last_use_in(Path::new(r"C:\Program Files\App"), &uses),
            Some(at(1_700_000_000))
        );
        assert_eq!(
            last_use_in(Path::new(r"C:\Program Files\Nothing"), &uses),
            None
        );
        // A drive or a too short place never takes every program's starts.
        assert_eq!(last_use_in(Path::new(r"C:\"), &uses), None);
    }

    #[test]
    fn a_program_without_a_folder_is_matched_only_by_a_folder_named_exactly_like_it() {
        let at = |s: i64| Utc.timestamp_opt(s, 0).single().unwrap_or_default();
        let uses = vec![
            (
                PathBuf::from(r"C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe"),
                at(1_700_000_000),
            ),
            (
                PathBuf::from(r"C:\Users\a\Downloads\DaVinci_Resolve_21.0_Windows.exe"),
                at(1_800_000_000),
            ),
            (PathBuf::from(r"C:\Tools\go\bin\go.exe"), at(1_800_000_000)),
        ];
        assert_eq!(
            last_use_named("DaVinci Resolve 21.0 (x64)", &uses),
            Some(at(1_700_000_000))
        );
        // Its installer in Downloads is not the program; a short name matches nothing.
        assert_eq!(
            last_use_named("Go Programming Language amd64 go1.23", &uses),
            None
        );
        assert_eq!(last_use_named("Go", &uses), None);
        assert_eq!(bare_name("7-Zip 25.01 (x64)"), "");
        // Shortcuts from the Start menu and the taskbar.
        let links = vec![
            (
                PathBuf::from(r"C:\Start Menu\Programs\Google Chrome.lnk"),
                at(1_700_000_000),
            ),
            (
                PathBuf::from(r"C:\User Pinned\TaskBar\Visual Studio Code.lnk"),
                at(1_750_000_000),
            ),
            (
                PathBuf::from(r"C:\Start Menu\Programs\Code.lnk"),
                at(1_800_000_000),
            ),
        ];
        assert_eq!(
            last_use_named("Google Chrome", &links),
            Some(at(1_700_000_000))
        );
        assert_eq!(
            last_use_named("Microsoft Visual Studio Code (User)", &links),
            Some(at(1_750_000_000))
        );
        // One word without the maker's name is too little to tell programs apart.
        assert_eq!(last_use_named("Microsoft Code Runner", &links), None);
    }

    #[test]
    fn gnome_s_record_gives_each_app_its_newest_use() {
        let xml = r#"<?xml version="1.0"?>
<application-state>
  <context id="">
    <application id="org.mozilla.firefox.desktop" open-window-count="0" score="5" last-seen="1700000000"/>
    <application id="code_code.desktop" open-window-count="1" score="9" last-seen="1800000000"/>
    <application id="window:3" open-window-count="1" score="1" last-seen="1900000000"/>
    <application id="broken.desktop" score="1" last-seen="soon"/>
  </context>
  <context id="work">
    <application id="org.mozilla.firefox.desktop" open-window-count="0" score="2" last-seen="1750000000"/>
  </context>
</application-state>"#;
        let seen = parse_gnome_state(xml);
        let at = |s: i64| Utc.timestamp_opt(s, 0).single().unwrap_or_default();
        // Windows without a desktop file and unreadable times are left out.
        assert_eq!(
            seen,
            vec![
                ("org.mozilla.firefox.desktop".to_owned(), at(1_750_000_000)),
                ("code_code.desktop".to_owned(), at(1_800_000_000)),
            ]
        );
        assert_eq!(
            key_of_desktop_id("code_code.desktop").as_deref(),
            Some("snap|code")
        );
        assert_eq!(
            key_of_desktop_id("org.mozilla.firefox.desktop").as_deref(),
            Some("flatpak|org.mozilla.firefox")
        );
        assert_eq!(key_of_desktop_id("gimp.desktop"), None);
    }

    #[test]
    fn desktop_files_are_matched_to_the_package_that_owns_them() {
        let paths = vec![
            PathBuf::from("/usr/share/applications/gimp.desktop"),
            PathBuf::from("/usr/share/applications/stray.desktop"),
        ];
        let dpkg = "gimp:amd64: /usr/share/applications/gimp.desktop\n\
                    dpkg-query: no path found matching pattern /usr/share/applications/stray.desktop\n";
        assert_eq!(
            parse_owners("apt", &paths, dpkg),
            vec![(paths[0].clone(), "apt|gimp".to_owned())]
        );
        // rpm answers line by line; an unowned file gets a sentence, not a name.
        let rpm = "gimp\nfile /usr/share/applications/stray.desktop is not owned by any package\n";
        assert_eq!(
            parse_owners("rpm", &paths, rpm),
            vec![(paths[0].clone(), "rpm|gimp".to_owned())]
        );
        let pacman = "/usr/share/applications/gimp.desktop is owned by gimp 2.10.38-1\n";
        assert_eq!(
            parse_owners("pacman", &paths, pacman),
            vec![(paths[0].clone(), "pacman|gimp".to_owned())]
        );
        let at = |s: i64| Utc.timestamp_opt(s, 0).single().unwrap_or_default();
        let uses = vec![
            ("apt|gimp".to_owned(), at(1)),
            ("apt|gimp".to_owned(), at(5)),
        ];
        assert_eq!(last_use_keyed("apt|gimp", &uses), Some(at(5)));
        assert_eq!(last_use_keyed("apt|gimp-data", &uses), None);
    }

    #[test]
    fn spotlight_dates_are_read_and_null_is_unknown() {
        assert!(parse_mdls_date("2026-11-30 10:15:30 +0000").is_some());
        assert!(parse_mdls_date("(null)").is_none());
    }
}
