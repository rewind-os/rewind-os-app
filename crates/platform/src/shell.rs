//! File manager and recycle bin.

use crate::{PlatformError, Result, process};
use std::path::{Path, PathBuf};

/// What the file manager was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revealed {
    /// The path itself, selected (or opened, for a folder).
    Exact,
    /// The path no longer exists; its nearest existing folder was opened instead.
    Nearest(PathBuf),
}

/// Opens the file manager with `path` selected (or opened, for a folder). When `path` no longer
/// exists, opens the nearest folder above it that does, instead of the file manager's default
/// place (explorer.exe falls back to Documents for a path it cannot find).
pub fn reveal(path: &Path) -> Result<Revealed> {
    if std::fs::symlink_metadata(path).is_ok() {
        select(path)?;
        return Ok(Revealed::Exact);
    }
    let folder = nearest_existing(path, |p| p.is_dir()).ok_or_else(|| PlatformError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::from(std::io::ErrorKind::NotFound),
    })?;
    open_folder(&folder)?;
    Ok(Revealed::Nearest(folder))
}

/// The closest folder above `path` for which `is_dir` holds.
fn nearest_existing(path: &Path, is_dir: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|p| !p.as_os_str().is_empty() && is_dir(p))
        .map(Path::to_path_buf)
}

fn spawned(program: &str, result: std::io::Result<std::process::Child>) -> Result<()> {
    result.map(|_| ()).map_err(|source| PlatformError::Spawn {
        program: program.to_owned(),
        source,
    })
}

/// Shows `path`, which exists, selected in the file manager.
fn select(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer.exe parses its own command line and wants `/select,"C:\a b\c"`. Rust's usual
        // quoting wraps the whole argument (`"/select,C:\a b\c"`), which explorer does not
        // understand: it opens Documents instead. Paths cannot contain `"` on Windows.
        // explorer.exe returns 1 even when it works, so only a failure to start counts.
        let arg = format!("/select,\"{}\"", explorer_path(path));
        spawned(
            "explorer.exe",
            process::command("explorer.exe").raw_arg(arg).spawn(),
        )
    }
    #[cfg(not(windows))]
    if cfg!(target_os = "macos") {
        spawned("open", process::command("open").arg("-R").arg(path).spawn())
    } else {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        open_folder(dir)
    }
}

/// Opens the folder `dir` in the file manager.
fn open_folder(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let arg = format!("\"{}\"", explorer_path(dir));
        spawned(
            "explorer.exe",
            process::command("explorer.exe").raw_arg(arg).spawn(),
        )
    }
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        spawned(program, process::command(program).arg(dir).spawn())
    }
}

/// Opens a page of Windows' Settings app (`ms-settings:<page>`). Only on Windows.
pub fn open_settings(page: &str) -> Result<()> {
    if page.is_empty() || !page.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(PlatformError::Unsupported("that settings page"));
    }
    #[cfg(windows)]
    {
        spawned(
            "explorer.exe",
            process::command("explorer.exe")
                .arg(format!("ms-settings:{page}"))
                .spawn(),
        )
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::Unsupported("Windows Settings"))
    }
}

/// Opens `url` in the default web browser. Only `https` addresses are opened.
pub fn open_web(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(PlatformError::Unsupported("web addresses other than https"));
    }
    #[cfg(windows)]
    {
        spawned(
            "explorer.exe",
            process::command("explorer.exe").arg(url).spawn(),
        )
    }
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        spawned(program, process::command(program).arg(url).spawn())
    }
}

/// Asks Steam to uninstall the game `app_id` (`steam://uninstall/<id>`): Steam shows its own
/// confirmation and removes the game. Steam has to be installed.
pub fn steam_uninstall(app_id: u32) -> Result<()> {
    open_launcher_link(&format!("steam://uninstall/{app_id}"))
}

/// Opens the Epic Games Launcher on the games library, where a game is uninstalled from its
/// menu (the launcher has no link that uninstalls one). The launcher has to be installed.
pub fn epic_library() -> Result<()> {
    open_launcher_link("com.epicgames.launcher://store/library")
}

/// Hands a game launcher's own link to the system, which opens the launcher.
fn open_launcher_link(url: &str) -> Result<()> {
    #[cfg(windows)]
    {
        spawned(
            "explorer.exe",
            process::command("explorer.exe").arg(url).spawn(),
        )
    }
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        spawned(program, process::command(program).arg(url).spawn())
    }
}

/// Shows a system notification with `title` and `body`: a toast on Windows, Notification
/// Center on macOS, the desktop's notifications (`notify-send`) on Linux.
pub fn notify(title: &str, body: &str) -> Result<()> {
    #[cfg(windows)]
    {
        process::run_checked(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &toast_script(title, body),
            ],
        )
        .map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        // The texts reach AppleScript as arguments, never as part of the script.
        process::run_checked(
            "osascript",
            &[
                "-e",
                "on run argv",
                "-e",
                "display notification (item 2 of argv) with title (item 1 of argv)",
                "-e",
                "end run",
                title,
                body,
            ],
        )
        .map(|_| ())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        process::run_checked("notify-send", &["--app-name=Rewind OS", title, body]).map(|_| ())
    }
}

/// The PowerShell that shows a toast with `title` and `body`, each text in single quotes
/// (a quote doubled) and added as a text node, so no text can change the script or the XML.
#[cfg(any(windows, test))]
fn toast_script(title: &str, body: &str) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    format!(
        "$ErrorActionPreference = 'Stop'; \
         [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
         $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
         $text = $xml.GetElementsByTagName('text'); \
         $text.Item(0).AppendChild($xml.CreateTextNode({})) | Out-Null; \
         $text.Item(1).AppendChild($xml.CreateTextNode({})) | Out-Null; \
         $app = '{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe'; \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($xml))",
        quote(title),
        quote(body)
    )
}

/// The path as explorer.exe understands it: backslashes, without the `\\?\` prefix.
#[cfg(any(windows, test))]
fn explorer_path(path: &Path) -> String {
    let text = path.display().to_string().replace('/', "\\");
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
    }
}

/// Result of moving one path to the recycle bin.
#[derive(Debug)]
pub struct TrashOutcome {
    pub path: PathBuf,
    pub error: Option<String>,
}

/// Moves each path to the recycle bin and reports every path separately, so one locked file
/// does not hide what did move.
pub fn move_to_trash(paths: &[PathBuf]) -> Vec<TrashOutcome> {
    paths
        .iter()
        .map(|path| TrashOutcome {
            path: path.clone(),
            error: trash::delete(path).err().map(|e| e.to_string()),
        })
        .collect()
}

/// What putting items back from the recycle bin did.
#[derive(Debug, Clone, Default)]
pub struct Restored {
    pub restored: Vec<PathBuf>,
    /// No longer in the recycle bin (it was emptied, or they were put back already).
    pub missing: Vec<PathBuf>,
    /// Something is at their place again, so they stay in the recycle bin.
    pub occupied: Vec<PathBuf>,
}

/// Whether two paths name the same place: as written, or once their folders are resolved
/// (Windows may write one with short names, `RUNNER~1`), without case on Windows.
fn same_place(a: &Path, b: &Path) -> bool {
    let text = |p: &Path| {
        let t = p.to_string_lossy().replace('/', "\\");
        let t = t.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(t);
        if cfg!(windows) { t.to_lowercase() } else { t }
    };
    if text(a) == text(b) {
        return true;
    }
    let resolved = |p: &Path| {
        let parent = std::fs::canonicalize(p.parent()?).ok()?;
        Some(text(&parent.join(p.file_name()?)))
    };
    matches!((resolved(a), resolved(b)), (Some(x), Some(y)) if x == y)
}

/// Puts `paths` back where they were, from the recycle bin: for each, the newest item there
/// that came from that place. Nothing is overwritten.
pub fn restore_from_trash(paths: &[PathBuf]) -> Result<Restored> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let items = trash::os_limited::list().map_err(|e| PlatformError::Trash(e.to_string()))?;
        let mut done = Restored::default();
        let mut chosen = Vec::new();
        for path in paths {
            let newest = items
                .iter()
                .filter(|i| same_place(&i.original_path(), path))
                .max_by_key(|i| i.time_deleted);
            match newest {
                None => done.missing.push(path.clone()),
                Some(_) if std::fs::symlink_metadata(path).is_ok() => {
                    done.occupied.push(path.clone())
                }
                Some(item) => chosen.push(item.clone()),
            }
        }
        let wanted: Vec<PathBuf> = chosen.iter().map(trash::TrashItem::original_path).collect();
        if !chosen.is_empty() {
            trash::os_limited::restore_all(chosen)
                .map_err(|e| PlatformError::Trash(e.to_string()))?;
        }
        done.restored = wanted;
        Ok(done)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (paths, same_place as fn(&Path, &Path) -> bool);
        Err(PlatformError::Unsupported(
            "putting items back from the Trash",
        ))
    }
}

/// What the recycle bin holds.
#[derive(Debug, Clone, Copy, Default)]
pub struct BinSummary {
    pub items: u64,
    pub bytes: u64,
}

/// Counts the recycle bin's items and their size.
pub fn recycle_bin_summary() -> Result<BinSummary> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let items = trash::os_limited::list().map_err(|e| PlatformError::Trash(e.to_string()))?;
        let mut summary = BinSummary {
            items: items.len() as u64,
            bytes: 0,
        };
        for item in &items {
            if let Ok(meta) = trash::os_limited::metadata(item)
                && let trash::TrashItemSize::Bytes(b) = meta.size
            {
                summary.bytes += b;
            }
        }
        Ok(summary)
    }
    #[cfg(target_os = "macos")]
    {
        let bin = mac_trash()?;
        let entries =
            std::fs::read_dir(&bin).map_err(|source| PlatformError::Io { path: bin, source })?;
        let mut summary = BinSummary::default();
        for entry in entries.flatten() {
            summary.items += 1;
            summary.bytes += size_of(&entry.path());
        }
        Ok(summary)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    Err(PlatformError::Unsupported("recycle bin size"))
}

/// Permanently deletes everything in the recycle bin. Returns how many items were removed.
pub fn empty_recycle_bin() -> Result<u64> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let items = trash::os_limited::list().map_err(|e| PlatformError::Trash(e.to_string()))?;
        let count = items.len() as u64;
        if count > 0 {
            trash::os_limited::purge_all(items).map_err(|e| PlatformError::Trash(e.to_string()))?;
        }
        Ok(count)
    }
    #[cfg(target_os = "macos")]
    {
        let bin = mac_trash()?;
        let entries =
            std::fs::read_dir(&bin).map_err(|source| PlatformError::Io { path: bin, source })?;
        let mut removed = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let done = match entry.file_type() {
                Ok(t) if t.is_dir() => std::fs::remove_dir_all(&path),
                _ => std::fs::remove_file(&path),
            };
            if done.is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    Err(PlatformError::Unsupported("empty recycle bin"))
}

/// The user's Trash on macOS. Reading it may need Full Disk Access; the error says so.
#[cfg(target_os = "macos")]
fn mac_trash() -> Result<PathBuf> {
    crate::paths::Known::Home
        .path()
        .map(|h| h.join(".Trash"))
        .ok_or(PlatformError::Unsupported("home folder not set"))
}

/// Total size below `path`, never following links.
#[cfg(target_os = "macos")]
fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    std::fs::read_dir(path)
        .map(|rd| rd.flatten().map(|e| size_of(&e.path())).sum())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{explorer_path, nearest_existing, toast_script};
    use std::path::Path;

    #[test]
    fn a_notification_s_text_cannot_leave_its_quotes() {
        let script = toast_script(r"C:\ is almost full", "It's'; Remove-Item x; '");
        assert!(script.contains(r"CreateTextNode('C:\ is almost full')"));
        // The quotes in the text are doubled, so it stays one PowerShell string.
        assert!(script.contains("CreateTextNode('It''s''; Remove-Item x; ''')"));
    }

    #[test]
    fn explorer_gets_a_plain_path() {
        assert_eq!(
            explorer_path(Path::new(r"\\?\C:\Program Files\App")),
            r"C:\Program Files\App"
        );
        assert_eq!(
            explorer_path(Path::new(r"\\?\UNC\server\share\f")),
            r"\\server\share\f"
        );
        assert_eq!(
            explorer_path(Path::new("C:/Users/me/a b")),
            r"C:\Users\me\a b"
        );
    }

    #[test]
    fn a_missing_path_leads_to_its_nearest_existing_folder() {
        let existing = [Path::new("/home/ana"), Path::new("/home"), Path::new("/")];
        let is_dir = |p: &Path| existing.contains(&p);
        assert_eq!(
            nearest_existing(Path::new("/home/ana/gone/deeper/file.txt"), is_dir),
            Some(Path::new("/home/ana").to_path_buf())
        );
        // Never the path itself, even when it is a folder: it is the one that went missing.
        assert_eq!(
            nearest_existing(Path::new("/home/ana"), is_dir),
            Some(Path::new("/home").to_path_buf())
        );
        assert_eq!(nearest_existing(Path::new("gone"), |_| false), None);
    }
}
