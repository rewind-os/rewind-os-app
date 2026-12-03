//! Preinstalled Store apps that can go: a closed list of Microsoft extras and sponsored apps.
//! Removal is for the signed-in person only (`Remove-AppxPackage`, never `-AllUsers` and never
//! deprovisioning), so each app can be installed again from the Microsoft Store. The Store
//! itself, the app installer, system parts, codecs and everyday tools are never in the list.

use crate::{EngineError, Result};
use rewind_os_platform::process;
use serde::{Deserialize, Serialize};

/// One app the list knows. `package` is the package name (`Microsoft.BingNews`), or a prefix
/// when it ends with `*`.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct AppSpec {
    pub package: &'static str,
    /// English; translate with `rewind_os_i18n::tr`.
    pub name: &'static str,
    /// Safe to suggest to anyone: news, tips, games and ads nobody asked for.
    pub recommended: bool,
}

const fn app(package: &'static str, name: &'static str, recommended: bool) -> AppSpec {
    AppSpec {
        package,
        name,
        recommended,
    }
}

pub const CATALOG: &[AppSpec] = &[
    app("Microsoft.BingNews", "News", true),
    app("Microsoft.BingWeather", "Weather", true),
    app("Microsoft.BingFinance", "Money", true),
    app("Microsoft.BingSports", "Sports", true),
    app("Microsoft.GetHelp", "Get Help", true),
    app("Microsoft.Getstarted", "Tips", true),
    app("Microsoft.WindowsFeedbackHub", "Feedback Hub", true),
    app(
        "Microsoft.MicrosoftSolitaireCollection",
        "Solitaire Collection",
        true,
    ),
    app(
        "Microsoft.MicrosoftOfficeHub",
        "Microsoft 365 (Office) hub",
        true,
    ),
    app("Microsoft.PowerAutomateDesktop", "Power Automate", true),
    app("Microsoft.549981C3F5F10", "Cortana", true),
    app(
        "Microsoft.MixedReality.Portal",
        "Mixed Reality Portal",
        true,
    ),
    app("Microsoft.WindowsMaps", "Maps", true),
    app("Microsoft.ZuneVideo", "Movies & TV", true),
    app("Microsoft.People", "People", true),
    app("Microsoft.Windows.DevHome", "Dev Home", true),
    app(
        "MicrosoftCorporationII.MicrosoftFamily",
        "Microsoft Family",
        true,
    ),
    app("MicrosoftCorporationII.Windows365", "Windows 365", true),
    app("Clipchamp.Clipchamp", "Clipchamp", true),
    app("king.com.*", "Candy Crush and other King games", true),
    app("Disney.*", "Disney+", true),
    app("BytedancePte.Ltd.TikTok", "TikTok", true),
    app("Facebook.*", "Facebook and Instagram", true),
    app("AmazonVideo.PrimeVideo", "Prime Video", true),
    // Useful to some people: offered, never suggested.
    app(
        "Microsoft.BingSearch",
        "Bing Search (web results in Start)",
        false,
    ),
    app("Microsoft.Todos", "Microsoft To Do", false),
    app("Microsoft.OutlookForWindows", "Outlook (new)", false),
    app("Microsoft.YourPhone", "Phone Link", false),
    app("Microsoft.GamingApp", "Xbox", false),
    app("Microsoft.SkypeApp", "Skype", false),
    app("SpotifyAB.SpotifyMusic", "Spotify", false),
];

/// The catalog entry for a package name.
pub fn spec(package_name: &str) -> Option<&'static AppSpec> {
    CATALOG.iter().find(|s| match s.package.strip_suffix('*') {
        Some(prefix) => package_name.starts_with(prefix),
        None => package_name.eq_ignore_ascii_case(s.package),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct StoreApp {
    /// Package name (`Microsoft.BingNews`), used by `apps.remove`.
    pub id: String,
    pub name: &'static str,
    pub version: String,
    pub recommended: bool,
}

#[derive(Debug, Deserialize)]
struct RawApp {
    name: String,
    full: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    removable: bool,
}

const LIST_SCRIPT: &str = r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
ConvertTo-Json -Compress -InputObject @(Get-AppxPackage | Where-Object { -not $_.IsFramework } | ForEach-Object {
  [pscustomobject]@{ name = $_.Name; full = $_.PackageFullName; version = [string]$_.Version; removable = -not $_.NonRemovable }
})"#;

fn list_output() -> Option<String> {
    let done = process::run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", LIST_SCRIPT],
    )
    .ok()?;
    done.success().then_some(done.stdout)
}

fn raw_apps() -> Vec<RawApp> {
    list_output().map(|out| parse_raw(&out)).unwrap_or_default()
}

fn parse_raw(json: &str) -> Vec<RawApp> {
    serde_json::from_str(json.trim().trim_start_matches('\u{feff}')).unwrap_or_default()
}

/// The installed apps of the catalog, from `Get-AppxPackage`'s output as the list script
/// prints it. Apps Windows marks as not removable are left out.
pub fn parse(json: &str) -> Vec<StoreApp> {
    let mut apps: Vec<StoreApp> = parse_raw(json)
        .into_iter()
        .filter(|a| a.removable)
        .filter_map(|a| {
            let spec = spec(&a.name)?;
            Some(StoreApp {
                id: a.name,
                name: spec.name,
                version: a.version,
                recommended: spec.recommended,
            })
        })
        .collect();
    apps.sort_by(|a, b| b.recommended.cmp(&a.recommended).then(a.name.cmp(b.name)));
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

pub fn list() -> Vec<StoreApp> {
    list_output().map(|out| parse(&out)).unwrap_or_default()
}

#[derive(Debug, Clone, Serialize)]
pub struct Removal {
    pub id: String,
    pub error: Option<String>,
}

/// Package full names are letters, digits and `._-~`; anything else is refused before it can
/// reach a command line.
fn safe_full_name(full: &str) -> bool {
    !full.is_empty()
        && full
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '~'))
}

/// Removes the apps with these package names for the signed-in person. Names outside the
/// catalog are refused.
pub fn remove(ids: &[String]) -> Result<Vec<Removal>> {
    if let Some(unknown) = ids.iter().find(|id| spec(id).is_none()) {
        return Err(EngineError::NotFound(unknown.clone()));
    }
    let installed = raw_apps();
    Ok(ids
        .iter()
        .map(|id| {
            let error = match installed.iter().find(|a| a.name == *id && a.removable) {
                None => Some("not installed".to_owned()),
                Some(app) if !safe_full_name(&app.full) => {
                    Some("unexpected package name".to_owned())
                }
                Some(app) => {
                    let script = format!(
                        "$ErrorActionPreference = 'Stop'; Remove-AppxPackage -Package '{}'",
                        app.full
                    );
                    match process::run(
                        "powershell",
                        &["-NoProfile", "-NonInteractive", "-Command", &script],
                    ) {
                        Ok(d) if d.success() => None,
                        Ok(d) => Some(
                            d.stderr
                                .lines()
                                .next()
                                .unwrap_or("failed")
                                .trim()
                                .to_owned(),
                        ),
                        Err(e) => Some(e.to_string()),
                    }
                }
            };
            Removal {
                id: id.clone(),
                error,
            }
        })
        .collect())
}

/// Store apps the person installed, for the installed programs list: those in Start, from
/// publishers other than Microsoft (whose apps belong to Windows or are in `CATALOG`), that
/// Windows lets remove. Names are Start's, in the system's language.
const USER_APPS_SCRIPT: &str = r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$start = @{}
Get-StartApps | ForEach-Object { $f = ($_.AppID -split '!')[0]; if (-not $start.ContainsKey($f)) { $start[$f] = $_.Name } }
ConvertTo-Json -Compress -InputObject @(Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable -and [string]$_.SignatureKind -eq 'Store' -and $start.ContainsKey($_.PackageFamilyName) } | ForEach-Object {
  $maker = $null
  try { $maker = [string](Get-AppxPackageManifest -Package $_.PackageFullName).Package.Properties.PublisherDisplayName } catch {}
  [pscustomobject]@{ name = $_.Name; full = $_.PackageFullName; family = $_.PackageFamilyName; version = [string]$_.Version; publisher = [string]$_.Publisher; maker = $maker; title = $start[$_.PackageFamilyName]; location = [string]$_.InstallLocation }
})"#;

#[derive(Debug, Deserialize)]
struct RawUserApp {
    name: String,
    full: String,
    family: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    maker: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    location: String,
}

/// Program keys of Store apps start with this, followed by the package full name.
pub const STORE_KEY: &str = "store|";

/// The Store apps of `USER_APPS_SCRIPT`'s output as installed programs. Microsoft's own apps
/// are left out: Windows' parts, and the extras `apps.list` offers.
pub fn parse_user_apps(json: &str) -> Vec<crate::programs::InstalledProgram> {
    let raw: Vec<RawUserApp> =
        serde_json::from_str(json.trim().trim_start_matches('\u{feff}')).unwrap_or_default();
    let mut apps: Vec<crate::programs::InstalledProgram> = raw
        .into_iter()
        .filter(|a| {
            let microsoft = a.publisher.starts_with("CN=Microsoft Corporation,")
                || a.publisher.starts_with("CN=Microsoft Windows,")
                || a.publisher == "CN=Microsoft Corporation"
                || a.publisher == "CN=Microsoft Windows";
            !microsoft && safe_full_name(&a.full) && !a.family.is_empty()
        })
        .map(|a| crate::programs::InstalledProgram {
            key: format!("{STORE_KEY}{}", a.full),
            name: a
                .title
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| a.name.clone()),
            publisher: a
                .maker
                .filter(|m| !m.trim().is_empty() && !m.starts_with("ms-resource:")),
            version: Some(a.version).filter(|v| !v.is_empty()),
            install_location: Some(std::path::PathBuf::from(a.location))
                .filter(|l| !l.as_os_str().is_empty()),
            display_icon: None,
            uninstall_command: None,
            estimated_bytes: None,
            installed_on: None,
            scope: crate::programs::Scope::User,
            manager: Some("Microsoft Store"),
            last_used: None,
            measured_bytes: None,
        })
        .collect();
    apps.sort_by(|a, b| a.key.cmp(&b.key));
    apps.dedup_by(|a, b| a.key == b.key);
    apps
}

/// The Store apps the person installed (Windows).
pub fn user_apps() -> Vec<crate::programs::InstalledProgram> {
    process::run(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            USER_APPS_SCRIPT,
        ],
    )
    .ok()
    .filter(|d| d.success())
    .map(|d| parse_user_apps(&d.stdout))
    .unwrap_or_default()
}

/// The package family name in a package full name: `<name>_<version>_<arch>_<resource>_<id>`
/// gives `<name>_<id>`.
pub fn family_of(full: &str) -> Option<String> {
    let parts: Vec<&str> = full.split('_').collect();
    match parts.as_slice() {
        [name, _version, _arch, _resource, id] if !name.is_empty() && !id.is_empty() => {
            Some(format!("{name}_{id}"))
        }
        _ => None,
    }
}

/// English reason; translate with `rewind_os_i18n::tr`.
pub const HOLDS_A_DISK: &str = "This app keeps a virtual disk in its data (a WSL Linux distribution does), and uninstalling it would delete the disk with everything inside. Rewind OS does not uninstall it; if you want to, export what you need first and use wsl --unregister.";

/// English message; translate with `rewind_os_i18n::tr`.
pub const STORE_REMOVED: &str =
    "The app was removed. It can be installed again from the Microsoft Store.";

/// Removes the Store app with this package full name for the signed-in person, with its data
/// on this computer. Refused when the app is not one `user_apps` lists, or when its data holds
/// a virtual disk.
pub fn remove_user_app(full: &str) -> Result<&'static str> {
    if !safe_full_name(full)
        || !user_apps()
            .iter()
            .any(|a| a.key == format!("{STORE_KEY}{full}"))
    {
        return Err(EngineError::NotFound(full.to_owned()));
    }
    let family = family_of(full).ok_or_else(|| EngineError::NotFound(full.to_owned()))?;
    let data = rewind_os_platform::paths::Known::LocalAppData
        .path()
        .map(|l| l.join("Packages").join(&family));
    if data
        .as_deref()
        .is_some_and(crate::safety::holds_a_virtual_disk)
    {
        return Err(EngineError::Refused(HOLDS_A_DISK));
    }
    let script = format!("$ErrorActionPreference = 'Stop'; Remove-AppxPackage -Package '{full}'");
    let done = process::run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )?;
    if done.success() {
        Ok(STORE_REMOVED)
    } else {
        Err(rewind_os_platform::PlatformError::Command {
            program: "Remove-AppxPackage".to_owned(),
            code: done.code,
            detail: done.stderr.lines().next().unwrap_or("").trim().to_owned(),
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_apps_the_person_installed_become_programs_and_microsoft_s_do_not() {
        let json = r#"[
          {"name":"SpotifyAB.SpotifyMusic","full":"SpotifyAB.SpotifyMusic_1.311.2657.0_x64__zpdnekdrzrea0","family":"SpotifyAB.SpotifyMusic_zpdnekdrzrea0","version":"1.311.2657.0","publisher":"CN=453637B3-4E12-4CDF-B0D3-2A3C863BF6EF","maker":"Spotify AB","title":"Spotify","location":"C:\\Program Files\\WindowsApps\\SpotifyAB.SpotifyMusic_1.311.2657.0_x64__zpdnekdrzrea0"},
          {"name":"Microsoft.WindowsCalculator","full":"Microsoft.WindowsCalculator_11.2607.0.0_x64__8wekyb3d8bbwe","family":"Microsoft.WindowsCalculator_8wekyb3d8bbwe","publisher":"CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US","title":"Calculator"},
          {"name":"Evil.App","full":"Evil.App_1.0'; Remove-Item C:\\ -Recurse; '_x64__abc","family":"Evil.App_abc","publisher":"CN=X","title":"Evil"}
        ]"#;
        let apps = parse_user_apps(json);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Spotify"]);
        assert!(apps.iter().all(|a| a.key.starts_with(STORE_KEY)));
        assert_eq!(
            family_of("SpotifyAB.SpotifyMusic_1.311.2657.0_x64__zpdnekdrzrea0").as_deref(),
            Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0")
        );
        assert_eq!(family_of("not-a-full-name"), None);
    }

    #[test]
    fn an_app_whose_data_holds_a_virtual_disk_is_never_uninstalled() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir
            .path()
            .join("TheDebianProject.DebianGNULinux_76v4gfsz19hv4");
        std::fs::create_dir_all(data.join("LocalState")).unwrap();
        std::fs::write(data.join("LocalState").join("notes.txt"), "x").unwrap();
        assert!(!crate::safety::holds_a_virtual_disk(&data));
        std::fs::write(data.join("LocalState").join("ext4.vhdx"), "disk").unwrap();
        assert!(crate::safety::holds_a_virtual_disk(&data));
    }

    #[test]
    fn essentials_are_never_in_the_catalog() {
        for keep in [
            "Microsoft.WindowsStore",
            "Microsoft.StorePurchaseApp",
            "Microsoft.DesktopAppInstaller",
            "Microsoft.SecHealthUI",
            "Microsoft.WindowsCalculator",
            "Microsoft.WindowsNotepad",
            "Microsoft.WindowsTerminal",
            "Microsoft.Windows.Photos",
            "Microsoft.Paint",
            "Microsoft.HEVCVideoExtension",
            "Microsoft.Xbox.TCUI",
            "Microsoft.XboxIdentityProvider",
            "Microsoft.MicrosoftEdge.Stable",
            "MicrosoftWindows.Client.WebExperience",
        ] {
            assert!(spec(keep).is_none(), "{keep} must never be offered");
        }
    }

    #[test]
    fn only_installed_removable_catalog_apps_are_listed() {
        let json = r#"[
          {"name":"Microsoft.BingNews","full":"Microsoft.BingNews_4.55.62231.0_x64__8wekyb3d8bbwe","version":"4.55","removable":true},
          {"name":"Microsoft.WindowsStore","full":"Microsoft.WindowsStore_22410_x64__8wekyb3d8bbwe","version":"22410","removable":true},
          {"name":"Microsoft.Todos","full":"Microsoft.Todos_2.1_x64__8wekyb3d8bbwe","version":"2.1","removable":true},
          {"name":"king.com.CandyCrushSaga","full":"king.com.CandyCrushSaga_1.0_x86__kgqvnymyfvs32","version":"1.0","removable":false}
        ]"#;
        let apps = parse(json);
        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["Microsoft.BingNews", "Microsoft.Todos"]);
        assert!(apps[0].recommended && !apps[1].recommended);
    }

    #[test]
    fn package_names_that_could_break_a_command_are_refused() {
        assert!(safe_full_name(
            "Microsoft.BingNews_4.55.62231.0_x64__8wekyb3d8bbwe"
        ));
        assert!(!safe_full_name("x'; Remove-Item C:\\ -Recurse; '"));
        assert!(!safe_full_name(""));
    }

    #[test]
    fn names_outside_the_catalog_are_refused_before_anything_runs() {
        assert!(remove(&["Microsoft.WindowsStore".to_owned()]).is_err());
    }
}
