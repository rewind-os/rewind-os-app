use rewind_os_engine::Task;
use rewind_os_engine::cleanup::{self, Places};
use std::fs;
use std::path::Path;

fn write(path: &Path, bytes: usize) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, vec![3u8; bytes])
}

/// A fake home with a Linux-style cache, so the whole path from template to deletion runs.
fn places(root: &Path) -> Places {
    Places::from_pairs([
        ("home", root.join("home")),
        ("cache", root.join("home/.cache")),
        ("config", root.join("home/.config")),
        ("data", root.join("home/.local/share")),
        ("downloads", root.join("home/Downloads")),
    ])
}

#[test]
fn a_category_is_measured_and_cleaned_inside_its_folder_only() {
    let root = tempfile::tempdir().unwrap();
    let places = places(root.path());
    write(
        &root.path().join("home/.cache/thumbnails/normal/a.png"),
        4000,
    )
    .unwrap();
    write(
        &root.path().join("home/.cache/thumbnails/large/b.png"),
        6000,
    )
    .unwrap();
    write(&root.path().join("home/.cache/other-app/keep.bin"), 9000).unwrap();

    let reports = cleanup::analyze_in(cleanup::LINUX, &places, false, &Task::new());
    let thumbs = reports
        .iter()
        .find(|r| r.category.id == "linux.thumbnails")
        .unwrap();
    assert!(thumbs.present);
    assert!(thumbs.bytes >= 10_000);

    let ids = vec!["linux.thumbnails".to_owned()];
    let done = cleanup::run_in(cleanup::LINUX, &places, false, &ids, &Task::new()).unwrap();
    assert_eq!(done[0].bytes, thumbs.bytes);
    assert!(
        root.path().join("home/.cache/thumbnails").is_dir(),
        "the folder itself stays"
    );
    assert!(
        !root
            .path()
            .join("home/.cache/thumbnails/normal/a.png")
            .exists()
    );
    assert!(root.path().join("home/.cache/other-app/keep.bin").exists());
}

#[test]
fn categories_whose_folders_are_missing_are_not_present() {
    let root = tempfile::tempdir().unwrap();
    let reports = cleanup::analyze_in(cleanup::LINUX, &places(root.path()), false, &Task::new());
    let chrome = reports
        .iter()
        .find(|r| r.category.id == "browsers.chrome")
        .unwrap();
    assert!(!chrome.present);
    assert_eq!(chrome.bytes, 0);
}

#[test]
fn categories_needing_rights_are_reported_and_left_alone() {
    let root = tempfile::tempdir().unwrap();
    let ids = vec!["linux.package_downloads".to_owned()];
    let done = cleanup::run_in(
        cleanup::LINUX,
        &places(root.path()),
        false,
        &ids,
        &Task::new(),
    )
    .unwrap();
    assert!(done[0].skipped.is_some());
    assert_eq!(done[0].bytes, 0);
}

#[test]
fn every_system_has_its_own_list_with_unique_ids() {
    for list in [cleanup::WINDOWS, cleanup::LINUX, cleanup::MACOS] {
        let mut ids: Vec<_> = list.iter().map(|c| c.id).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "duplicate category id");
    }
}

#[test]
fn only_the_caches_of_older_ide_versions_go_and_the_newest_of_each_stays() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let places = places(root.path());
    let jetbrains = root.path().join("home/.cache/JetBrains");
    write(&jetbrains.join("PyCharm2023.1/caches/a.bin"), 5000)?;
    write(&jetbrains.join("PyCharm2024.2/caches/b.bin"), 7000)?;
    // 2024.10 is newer than 2024.9, although it sorts before it as text.
    write(&jetbrains.join("IntelliJIdea2024.9/index/c.bin"), 3000)?;
    write(&jetbrains.join("IntelliJIdea2024.10/index/d.bin"), 1000)?;
    // One version only, or no version at all: never offered.
    write(&jetbrains.join("Rider2024.3/caches/e.bin"), 2000)?;
    write(&jetbrains.join("Toolbox/cache/f.bin"), 2000)?;

    let reports = cleanup::analyze_in(cleanup::LINUX, &places, false, &Task::new());
    let old = reports
        .iter()
        .find(|r| r.category.id == "developer.old_ide_versions")
        .map(|r| r.bytes)
        .unwrap_or_default();
    assert!((8000..9000).contains(&old), "{old}");

    let ids = vec!["developer.old_ide_versions".to_owned()];
    cleanup::run_in(cleanup::LINUX, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert!(!jetbrains.join("PyCharm2023.1/caches/a.bin").exists());
    assert!(!jetbrains.join("IntelliJIdea2024.9/index/c.bin").exists());
    for kept in [
        "PyCharm2024.2/caches/b.bin",
        "IntelliJIdea2024.10/index/d.bin",
        "Rider2024.3/caches/e.bin",
        "Toolbox/cache/f.bin",
    ] {
        assert!(jetbrains.join(kept).exists(), "{kept}");
    }
    Ok(())
}

#[test]
fn self_updating_apps_keep_their_newest_version_and_other_apps_are_left_alone()
-> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let local = root.path().join("Local");
    let places = Places::from_pairs([("local_app_data", local.clone())]);
    // Two Squirrel apps: Discord's only version is older than Postman's newest.
    write(&local.join("Discord/Update.exe"), 10)?;
    write(&local.join("Discord/app-1.0.9270/Discord.exe"), 4000)?;
    write(
        &local.join("Discord/packages/Discord-1.0.9175-full.nupkg"),
        3000,
    )?;
    write(&local.join("Postman/Update.exe"), 10)?;
    write(&local.join("Postman/app-11.43.4/Postman.exe"), 5000)?;
    write(&local.join("Postman/app-11.80.0/Postman.exe"), 6000)?;
    // Not a Squirrel app (no Update.exe): its versions and packages are its own business.
    write(&local.join("Other/app-1.0/x.bin"), 7000)?;
    write(&local.join("Other/app-2.0/x.bin"), 7000)?;
    write(&local.join("Other/packages/thing.nupkg"), 7000)?;

    let ids = vec![
        "apps.old_versions".to_owned(),
        "apps.update_packages".to_owned(),
    ];
    cleanup::run_in(cleanup::WINDOWS, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert!(!local.join("Postman/app-11.43.4").exists());
    assert!(
        !local
            .join("Discord/packages/Discord-1.0.9175-full.nupkg")
            .exists()
    );
    for kept in [
        "Discord/app-1.0.9270/Discord.exe",
        "Postman/app-11.80.0/Postman.exe",
        "Discord/Update.exe",
        "Other/app-1.0/x.bin",
        "Other/packages/thing.nupkg",
    ] {
        assert!(local.join(kept).exists(), "{kept}");
    }
    Ok(())
}

#[test]
fn a_version_is_only_a_trailing_number_with_a_dot() {
    use rewind_os_engine::cleanup::product_version;
    assert_eq!(
        product_version("PyCharmCE2024.1"),
        Some(("PyCharmCE", vec![2024, 1]))
    );
    assert_eq!(product_version("Toolbox"), None);
    assert_eq!(product_version("cache2"), None);
    assert_eq!(product_version("2024.1"), None);
    assert_eq!(product_version("Rider2024."), None);
}

#[test]
fn the_preview_lists_exactly_what_cleaning_removes_largest_first() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let places = places(root.path());
    let thumbs = root.path().join("home/.cache/thumbnails");
    write(&thumbs.join("normal/small.png"), 1000)?;
    write(&thumbs.join("large/big.png"), 9000)?;
    write(&root.path().join("home/.cache/other-app/keep.bin"), 50_000)?;

    let preview = cleanup::preview_in(
        cleanup::LINUX,
        &places,
        false,
        "linux.thumbnails",
        &Task::new(),
    )
    .map_err(std::io::Error::other)?;
    assert_eq!(preview.total_files, 2);
    let sizes: Vec<u64> = preview.files.iter().map(|(_, b)| *b).collect();
    assert_eq!(sizes, [9000, 1000]);
    assert!(preview.files.iter().all(|(p, _)| p.starts_with(&thumbs)));

    let ids = vec!["linux.thumbnails".to_owned()];
    let done = cleanup::run_in(cleanup::LINUX, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert_eq!(done[0].bytes, preview.total_bytes);
    assert_eq!(done[0].files, preview.total_files);
    // An unknown category is an error, not an empty list.
    assert!(cleanup::preview_in(cleanup::LINUX, &places, false, "nope", &Task::new()).is_err());
    Ok(())
}

/// Writes a file last changed `days` ago.
fn write_old(path: &Path, bytes: usize, days: u64) -> std::io::Result<()> {
    write(path, bytes)?;
    let when = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
    fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(when)
}

#[test]
fn only_the_driver_installers_go_as_administrator_and_the_nvidia_app_keeps_the_rest()
-> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let drive = root.path().join("C");
    let program_data = drive.join("ProgramData");
    let places = Places::from_pairs([
        ("system_drive", drive.clone()),
        ("program_data", program_data.clone()),
    ]);
    let ota = program_data.join("NVIDIA Corporation/NVIDIA app/UpdateFramework/ota-artifacts");
    write_old(&drive.join("AMD/Chipset_Software/setup.exe"), 5000, 60)?;
    write_old(&ota.join("grd/1973/621.14-driver.exe"), 8000, 30)?;
    write_old(&ota.join("grd/post-processing/1973/setup.exe"), 9000, 30)?;
    // Just unpacked: an installation may still be running.
    write(&drive.join("AMD/Fresh/setup.exe"), 4000)?;
    // The NVIDIA app's own parts stay.
    write_old(&ota.join("nvapp/state.json"), 100, 30)?;
    write_old(
        &program_data.join("NVIDIA Corporation/NVIDIA app/UpdateFramework/plugins/p.dll"),
        100,
        30,
    )?;

    let ids = vec!["system.driver_installers".to_owned()];
    // Without administrator rights nothing is touched.
    cleanup::run_in(cleanup::WINDOWS, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert!(drive.join("AMD/Chipset_Software/setup.exe").exists());

    cleanup::run_in(cleanup::WINDOWS, &places, true, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert!(!drive.join("AMD/Chipset_Software/setup.exe").exists());
    assert!(!ota.join("grd/1973/621.14-driver.exe").exists());
    assert!(!ota.join("grd/post-processing/1973/setup.exe").exists());
    for kept in [
        drive.join("AMD/Fresh/setup.exe"),
        ota.join("nvapp/state.json"),
        program_data.join("NVIDIA Corporation/NVIDIA app/UpdateFramework/plugins/p.dll"),
    ] {
        assert!(kept.exists(), "{}", kept.display());
    }
    Ok(())
}

#[test]
fn stremio_s_cache_goes_and_its_settings_stay() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let places = places(root.path());
    let server = root.path().join("home/.stremio-server");
    write(&server.join("stremio-cache/01ea0ae4/0"), 6000)?;
    write(&server.join("server-settings.json"), 100)?;
    let ids = vec!["apps.streaming_cache".to_owned()];
    cleanup::run_in(cleanup::LINUX, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert!(!server.join("stremio-cache/01ea0ae4/0").exists());
    assert!(server.join("server-settings.json").exists());
    Ok(())
}

#[test]
fn only_extension_versions_the_editor_replaced_go() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let places = places(root.path());
    let ext = root.path().join("home/.vscode/extensions");
    fs::create_dir_all(&ext)?;
    fs::write(
        ext.join("extensions.json"),
        r#"[{"identifier":{"id":"ms-python.vscode-pylance"},"version":"2024.2.1","relativeLocation":"ms-python.vscode-pylance-2024.2.1"},
            {"identifier":{"id":"anthropic.claude-code"},"version":"2.1.340","location":{"path":"/c:/Users/a/.vscode/extensions/anthropic.claude-code-2.1.340-win32-x64"}}]"#,
    )?;
    let old = [
        "ms-python.vscode-pylance-2024.1.0",
        "anthropic.claude-code-2.1.333-win32-x64",
    ];
    let kept = [
        "ms-python.vscode-pylance-2024.2.1",
        "anthropic.claude-code-2.1.340-win32-x64",
        // Newer than the installed one: perhaps being installed right now.
        "ms-python.vscode-pylance-2024.3.0",
        // An extension the list does not know.
        "someone.custom-1.0.0",
        ".04f0805b-6608-4b4a-af06-7234a603240e",
    ];
    for name in old.iter().chain(kept.iter()) {
        write(&ext.join(name).join("package.json"), 2000)?;
    }
    // An editor without its list: nothing of it goes.
    let cursor = root.path().join("home/.cursor/extensions");
    write(&cursor.join("a.b-1.0.0/package.json"), 2000)?;
    write(&cursor.join("a.b-2.0.0/package.json"), 2000)?;

    let ids = vec!["developer.old_extensions".to_owned()];
    cleanup::run_in(cleanup::LINUX, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    for name in old {
        assert!(!ext.join(name).exists(), "{name}");
    }
    for name in kept {
        assert!(ext.join(name).exists(), "{name}");
    }
    assert!(ext.join("extensions.json").exists());
    assert!(cursor.join("a.b-1.0.0/package.json").exists());
    Ok(())
}

#[test]
fn only_the_downloads_of_an_app_s_updater_go() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let local = root.path().join("Local");
    let places = Places::from_pairs([("local_app_data", local.clone())]);
    let updater = local.join("termius-updater");
    write_old(&updater.join("installer.exe"), 8000, 30)?;
    write_old(&updater.join("current.blockmap"), 100, 30)?;
    write_old(&updater.join("pending/Install Termius.exe"), 9000, 3)?;
    write_old(&updater.join("pending/update-info.json"), 100, 3)?;
    // Downloaded today: perhaps being installed right now.
    write(&local.join("canva-updater/installer.exe"), 7000)?;
    // The app itself, and a folder that is not an updater's.
    write_old(&local.join("Programs/Termius/Termius.exe"), 5000, 30)?;
    write_old(&local.join("Termius/installer.exe"), 5000, 30)?;

    let ids = vec!["apps.updater_downloads".to_owned()];
    cleanup::run_in(cleanup::WINDOWS, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    for gone in [
        "installer.exe",
        "current.blockmap",
        "pending/Install Termius.exe",
    ] {
        assert!(!updater.join(gone).exists(), "{gone}");
    }
    for kept in [
        local.join("canva-updater/installer.exe"),
        local.join("Programs/Termius/Termius.exe"),
        local.join("Termius/installer.exe"),
    ] {
        assert!(kept.exists(), "{}", kept.display());
    }
    Ok(())
}

#[test]
fn on_linux_only_the_pending_update_of_an_app_s_updater_goes() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    let cache = root.path().join("cache");
    let places = Places::from_pairs([("cache", cache.clone())]);
    let updater = cache.join("joplin-updater");
    write_old(&updater.join("pending/Joplin.AppImage"), 9000, 3)?;
    write_old(&updater.join("pending/update-info.json"), 100, 3)?;
    // Downloaded today: perhaps being installed right now.
    write(&cache.join("obsidian-updater/pending/obsidian.deb"), 7000)?;
    // What the updater keeps outside `pending`, and a cache that is not an updater's.
    write_old(&updater.join("update-info.json"), 100, 30)?;
    write_old(&cache.join("joplin/pending/notes.json"), 5000, 30)?;

    let ids = vec!["apps.updater_downloads".to_owned()];
    cleanup::run_in(cleanup::LINUX, &places, false, &ids, &Task::new())
        .map_err(std::io::Error::other)?;
    assert!(!updater.join("pending/Joplin.AppImage").exists());
    assert!(!updater.join("pending/update-info.json").exists());
    for kept in [
        cache.join("obsidian-updater/pending/obsidian.deb"),
        updater.join("update-info.json"),
        cache.join("joplin/pending/notes.json"),
    ] {
        assert!(kept.exists(), "{}", kept.display());
    }
    Ok(())
}
