//! The guard must refuse anything whose loss could stop the computer from working or wipe a
//! user's folders, and still allow what cleanup and the analyzer are for.

use rewind_os_engine::safety::Guard;
use rewind_os_platform::Os;
use rewind_os_platform::paths::Known;
use std::path::{Path, PathBuf};

fn refused_by_hand(guard: &Guard, path: &str) -> bool {
    guard.removal_refusal(Path::new(path)).is_some()
}

fn refused_by_cleanup(guard: &Guard, path: &str) -> bool {
    guard.cleanup_refusal(Path::new(path)).is_some()
}

#[cfg(unix)]
fn unix_guard() -> Guard {
    let home = PathBuf::from("/home/ana");
    Guard::for_system(
        Os::Linux,
        &[
            (Known::Home, home.clone()),
            (Known::Cache, home.join(".cache")),
            (Known::Config, home.join(".config")),
            (Known::Data, home.join(".local/share")),
            (Known::Downloads, home.join("Downloads")),
            (Known::Temp, PathBuf::from("/tmp")),
        ],
    )
}

#[cfg(unix)]
#[test]
fn system_and_user_roots_are_refused_by_hand() {
    let g = unix_guard();
    for path in [
        "/",
        "/usr",
        "/usr/lib/libc.so.6",
        "/etc/fstab",
        "/boot/vmlinuz",
        "/var",
        "/var/lib/dpkg",
        "/home",
        "/home/ana",
        "/home/bob",
        "/home/ana/Documents",
        "/home/ana/.cache",
        "/usr/../usr/bin",
        "/home/ana/../../etc",
    ] {
        assert!(refused_by_hand(&g, path), "{path} was allowed");
    }
}

#[cfg(unix)]
#[test]
fn ordinary_files_and_folders_are_allowed_by_hand() {
    let g = unix_guard();
    for path in [
        "/home/ana/Downloads/big.iso",
        "/home/ana/Documents/old-report.pdf",
        "/home/ana/.cache/thumbnails",
        "/opt/some-app",
        "/tmp/build-output",
    ] {
        assert!(!refused_by_hand(&g, path), "{path} was refused");
    }
}

#[cfg(unix)]
#[test]
fn cleanup_may_enter_curated_system_places_but_never_core_ones_or_personal_folders() {
    let g = unix_guard();
    assert!(!refused_by_cleanup(&g, "/var/cache/apt/archives/x.deb"));
    assert!(!refused_by_cleanup(&g, "/var/lib/systemd/coredump/core.1"));
    assert!(!refused_by_cleanup(
        &g,
        "/home/ana/.cache/thumbnails/normal"
    ));
    for path in [
        "/etc/passwd",
        "/usr/share",
        "/var/lib/dpkg/status",
        "/home/ana/Pictures/cat.jpg",
        "/home/ana",
    ] {
        assert!(refused_by_cleanup(&g, path), "{path} was allowed");
    }
}

#[cfg(windows)]
fn windows_guard() -> Guard {
    let home = PathBuf::from(r"C:\Users\ana");
    Guard::for_system(
        Os::Windows,
        &[
            (Known::Home, home.clone()),
            (Known::LocalAppData, home.join(r"AppData\Local")),
            (Known::RoamingAppData, home.join(r"AppData\Roaming")),
            (Known::Temp, home.join(r"AppData\Local\Temp")),
            (Known::Windows, PathBuf::from(r"C:\Windows")),
            (Known::ProgramFiles, PathBuf::from(r"C:\Program Files")),
            (Known::ProgramData, PathBuf::from(r"C:\ProgramData")),
        ],
    )
}

#[cfg(windows)]
#[test]
fn windows_system_and_user_roots_are_refused_by_hand() {
    let g = windows_guard();
    for path in [
        r"C:\",
        r"C:\Windows",
        r"C:\windows\system32",
        r"C:\Windows\System32\drivers\x.sys",
        r"C:\Windows\WinSxS",
        r"C:\Windows\..\Windows\System32",
        r"C:\Users",
        r"C:\Users\bob",
        r"C:\Users\ana",
        r"C:\Users\ana\Documents",
        r"C:\Program Files",
        r"C:\ProgramData",
        r"C:\pagefile.sys",
        r"C:\bootmgr",
        r"C:\Boot",
        r"C:\Recovery",
    ] {
        assert!(refused_by_hand(&g, path), "{path} was allowed");
    }
}

#[cfg(windows)]
#[test]
fn windows_ordinary_places_are_allowed() {
    let g = windows_guard();
    for path in [
        r"C:\Users\ana\Downloads\setup.exe",
        r"C:\Program Files\Old Game",
        r"C:\ProgramData\Old Vendor",
        r"C:\Users\ana\AppData\Local\Temp\x",
    ] {
        assert!(!refused_by_hand(&g, path), "{path} was refused");
    }
    assert!(!refused_by_cleanup(&g, r"C:\Windows\Temp\old.tmp"));
    assert!(!refused_by_cleanup(
        &g,
        r"C:\Windows\SoftwareDistribution\Download\abc"
    ));
    assert!(refused_by_cleanup(&g, r"C:\Windows\System32\config"));
    assert!(refused_by_cleanup(&g, r"C:\Users\ana\Documents\x.docx"));
}

/// A protected folder reached through a link must stay protected even for paths inside it that
/// do not exist yet (on macOS `/etc` is a link to `/private/etc`).
#[cfg(unix)]
#[test]
fn links_to_protected_folders_are_seen_through_for_missing_paths() {
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("real-home");
    std::fs::create_dir_all(real.join("Documents")).unwrap();
    let link = root.path().join("home-link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let g = Guard::for_system(Os::Linux, &[(Known::Home, link.clone())]);
    for path in [
        real.join("Documents/not-yet.txt"),
        link.join("Documents/not-yet.txt"),
    ] {
        assert!(
            g.cleanup_refusal(&path).is_some(),
            "{} was allowed",
            path.display()
        );
    }
    assert!(
        g.removal_refusal(&real).is_some(),
        "the real home behind the link was allowed"
    );
}

/// macOS mounts user data at /System/Volumes/Data and resolving /home or /Users can lead there;
/// that is user data, not the protected /System.
#[cfg(unix)]
#[test]
fn the_macos_data_volume_counts_as_the_root_it_mirrors() {
    let g = unix_guard();
    assert!(!refused_by_hand(
        &g,
        "/System/Volumes/Data/home/ana/Downloads/big.iso"
    ));
    assert!(refused_by_hand(&g, "/System/Library/CoreServices"));
    assert!(refused_by_hand(&g, "/System/Volumes/Data/home/ana"));
}

/// Keys and saved passwords are refused by hand and by cleanup, in any user's home.
#[cfg(unix)]
#[test]
fn keys_and_password_stores_are_kept() {
    let g = unix_guard();
    for path in [
        "/home/ana/.ssh/id_ed25519",
        "/home/bob/.gnupg",
        "/home/ana/.local/share/keyrings/login.keyring",
        "/Users/ana/Library/Keychains/login.keychain-db",
    ] {
        assert!(refused_by_hand(&g, path), "{path} was allowed by hand");
        assert!(
            refused_by_cleanup(&g, path),
            "{path} was allowed by cleanup"
        );
    }
    assert!(!refused_by_hand(&g, "/home/ana/.local/share/old-app"));
}

/// Files of programs and projects are never offered as duplicates; personal files are.
#[test]
fn program_and_project_folders_are_told_apart_from_personal_ones() {
    let home = if cfg!(windows) {
        PathBuf::from(r"C:\Users\ana")
    } else {
        PathBuf::from("/home/ana")
    };
    let os = if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
    let g = Guard::for_system(
        os,
        &[
            (Known::Home, home.clone()),
            (Known::Config, home.join(".config")),
            (Known::ProgramFiles, PathBuf::from(r"C:\Program Files")),
        ],
    );
    for inside in [
        "projects/site/node_modules/react/index.js",
        "code/repo/.git/objects/pack/pack-1.pack",
        "code/tool/.venv/lib/x.so",
        "Games/SteamLibrary/steamapps/common/Game/data.pak",
        "Apps/Editor.app/Contents/Frameworks/x.dylib",
        ".config/some-app/settings.json",
    ] {
        assert!(
            g.is_program_folder(&home.join(inside)),
            "{inside} was not a program folder"
        );
    }
    for inside in [
        "Downloads/photo.jpg",
        "Pictures/myapp/screen.png",
        "Documents/venvs.txt",
    ] {
        assert!(
            !g.is_program_folder(&home.join(inside)),
            "{inside} was a program folder"
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_parts_outside_the_windows_folder_are_kept() {
    let g = windows_guard();
    for path in [
        r"C:\Users\ana\NTUSER.DAT",
        r"C:\Users\bob\ntuser.dat.LOG1",
        r"C:\Users\ana\AppData\Local\Microsoft\Windows\UsrClass.dat",
        r"C:\Users\ana\AppData\Roaming\Microsoft\Protect",
        r"C:\Users\bob\AppData\Roaming\Microsoft\Credentials\x",
        r"C:\Users\ana\AppData\Local\Packages\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy",
        r"C:\ProgramData\Microsoft\Windows\Start Menu",
        r"C:\ProgramData\Package Cache\{1234}\setup.exe",
        r"C:\Program Files\Windows NT",
        r"C:\Program Files\dotnet",
        r"D:\Windows",
        r"D:\bootmgr",
        r"E:\EFI",
    ] {
        assert!(refused_by_hand(&g, path), "{path} was allowed");
    }
    // The user's keys stay out of cleanup too, while its curated places stay open.
    assert!(refused_by_cleanup(
        &g,
        r"C:\Users\ana\AppData\Roaming\Microsoft\Protect\x"
    ));
    assert!(!refused_by_cleanup(
        &g,
        r"C:\ProgramData\Microsoft\Windows\WER\ReportQueue\x"
    ));
    assert!(!refused_by_cleanup(
        &g,
        r"C:\Users\ana\AppData\Local\Microsoft\Windows\Explorer\thumbcache_32.db"
    ));
    for path in [
        r"D:\Games\old",
        r"D:\Windows backup.zip",
        r"C:\Users\ana\AppData\Local\Old App",
    ] {
        assert!(!refused_by_hand(&g, path), "{path} was refused");
    }
}

#[test]
fn only_driver_packages_windows_added_can_reach_pnputil() {
    use rewind_os_engine::safety::is_oem_driver_name;
    for name in ["oem0.inf", "oem12.inf", "OEM123.INF"] {
        assert!(is_oem_driver_name(name), "{name}");
    }
    for name in [
        "oem.inf",
        "oem12.inf /force",
        "oem1.inf;del",
        "nvlddmkm.inf",
        "oem1234567.inf",
        "../oem1.inf",
        "",
    ] {
        assert!(!is_oem_driver_name(name), "{name}");
    }
}

#[test]
fn the_running_kernel_and_the_newest_are_never_removable() {
    use rewind_os_engine::safety::is_removable_kernel;
    let (running, newest) = ("6.8.0-45-generic", "6.8.0-100-generic");
    assert!(is_removable_kernel("6.8.0-31-generic", running, newest));
    for release in [
        running,
        newest,
        "",
        "-6.8.0-31",
        "6.8.0-31 --purge",
        "6.8.0-31;rm",
    ] {
        assert!(!is_removable_kernel(release, running, newest), "{release}");
    }
    // Without knowing which kernel runs, or which is newest, none is removable.
    assert!(!is_removable_kernel("6.8.0-31-generic", "", newest));
    assert!(!is_removable_kernel("6.8.0-31-generic", running, ""));
}

#[test]
fn only_a_disabled_snap_revision_with_a_plain_name_and_number_is_removable() {
    use rewind_os_engine::safety::is_removable_snap_revision;
    assert!(is_removable_snap_revision("firefox", "4090", "disabled"));
    assert!(is_removable_snap_revision(
        "core22",
        "1122",
        "base,disabled"
    ));
    // The revision in use, or one whose notes only contain the word inside another.
    for notes in ["-", "base", "", "not-disabled"] {
        assert!(
            !is_removable_snap_revision("firefox", "4090", notes),
            "{notes}"
        );
    }
    // Nothing that could reach `snap` as an option, or another snap's files.
    for (name, revision) in [
        ("-firefox", "4090"),
        ("firefox", "--purge"),
        ("firefox", "x1"),
        ("", "4090"),
        ("Fire fox", "4090"),
        ("../core", "1"),
    ] {
        assert!(
            !is_removable_snap_revision(name, revision, "disabled"),
            "{name} {revision}"
        );
    }
}

#[test]
fn docker_prunes_only_the_build_cache_and_nameless_images() {
    use rewind_os_engine::safety::is_allowed_docker_prune;
    assert!(is_allowed_docker_prune(&[
        "builder", "prune", "--all", "--force"
    ]));
    assert!(is_allowed_docker_prune(&["image", "prune", "--force"]));
    for args in [
        &["system", "prune", "--force"][..],
        &["system", "prune", "--all", "--volumes", "--force"],
        &["volume", "prune", "--force"],
        &["container", "prune", "--force"],
        &["image", "prune", "--all", "--force"],
        &["image", "prune", "--force", "--all"],
        &["network", "prune", "--force"],
        &["rmi", "--force", "ubuntu"],
    ] {
        assert!(!is_allowed_docker_prune(args), "{args:?}");
    }
}

#[test]
fn only_the_update_folders_themselves_are_measured_never_a_link() -> std::io::Result<()> {
    use rewind_os_engine::upgrade::present;
    let root = tempfile::tempdir()?;
    std::fs::create_dir(root.path().join("Windows.old"))?;
    std::fs::create_dir(root.path().join("Windows"))?;
    std::fs::write(root.path().join("$Windows.~BT"), b"a file, not the folder")?;
    let found = present(root.path());
    assert_eq!(found, [root.path().join("Windows.old")]);
    #[cfg(unix)]
    {
        let elsewhere = tempfile::tempdir()?;
        std::os::unix::fs::symlink(elsewhere.path(), root.path().join("$Windows.~WS"))?;
        assert_eq!(present(root.path()).len(), 1, "a link is never followed");
    }
    Ok(())
}

#[test]
fn only_a_time_machine_date_reaches_tmutil() {
    use rewind_os_engine::safety::is_time_machine_date;
    assert!(is_time_machine_date("2026-11-30-101530"));
    for bad in [
        "",
        "2026-11-30",
        "2026-11-30-10153",
        "-d /Volumes/Backup",
        "2026-11-30-101530 /",
        "2026_11_30_101530",
        "../2026-11-30-1015",
    ] {
        assert!(!is_time_machine_date(bad), "{bad}");
    }
}

#[test]
fn only_files_inside_a_onedrive_folder_can_be_made_online_only() {
    let folders = vec![
        std::path::PathBuf::from("/users/me/OneDrive"),
        std::path::PathBuf::from("/users/me/OneDrive - Work"),
    ];
    let inside =
        |p: &str| rewind_os_engine::safety::is_inside_onedrive(&folders, std::path::Path::new(p));
    assert!(inside("/users/me/OneDrive/Pictures/trip.jpg"));
    assert!(inside("/users/me/OneDrive - Work/report.pdf"));
    // The folder itself, a sibling whose name only starts the same, and a way out.
    assert!(!inside("/users/me/OneDrive"));
    assert!(!inside("/users/me/OneDrive backup/old.zip"));
    assert!(!inside("/users/me/OneDrive/../Documents/cv.pdf"));
    assert!(!inside("/users/me/Documents/cv.pdf"));
}

#[test]
fn only_a_version_folder_right_inside_a_tool_s_versions_is_offered() {
    let versions = std::path::Path::new("/home/me/.rustup/toolchains");
    let offered =
        |p: &str| rewind_os_engine::safety::is_tool_version(versions, std::path::Path::new(p));
    assert!(offered(
        "/home/me/.rustup/toolchains/nightly-x86_64-unknown-linux-gnu"
    ));
    // The folder itself, something deeper, a hidden one, a way out and another folder.
    assert!(!offered("/home/me/.rustup/toolchains"));
    assert!(!offered("/home/me/.rustup/toolchains/stable/lib"));
    assert!(!offered("/home/me/.rustup/toolchains/.tmp"));
    assert!(!offered("/home/me/.rustup/toolchains/../settings.toml"));
    assert!(!offered("/home/me/.cargo/bin"));
}

#[test]
fn only_a_whole_system_image_of_the_android_sdk_is_offered() {
    let sdk = std::path::Path::new("/home/me/Android/Sdk");
    let offered =
        |p: &str| rewind_os_engine::safety::is_android_image(sdk, std::path::Path::new(p));
    assert!(offered(
        "/home/me/Android/Sdk/system-images/android-34/google_apis/x86_64"
    ));
    // A level above or below, a way out, and the SDK's other parts.
    assert!(!offered(
        "/home/me/Android/Sdk/system-images/android-34/google_apis"
    ));
    assert!(!offered(
        "/home/me/Android/Sdk/system-images/android-34/google_apis/x86_64/data"
    ));
    assert!(!offered(
        "/home/me/Android/Sdk/system-images/android-34/../../platforms/x"
    ));
    assert!(!offered("/home/me/Android/Sdk/platforms/android-34/x/y"));
}
