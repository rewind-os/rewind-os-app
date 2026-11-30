//! Old Snap revisions on Linux, against a stand-in `snap` (and `pkexec`, which runs what it is
//! given): only revisions snapd marks disabled are removed, one `snap remove` each, and nothing
//! happens without `--yes`.

#![cfg(target_os = "linux")]

use std::error::Error;
use std::path::Path;
use std::process::{Command, Output};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const LIST: &str = "\
Name     Version    Rev   Tracking       Publisher   Notes
core22   20240111   1122  latest/stable  canonical✓  base,disabled
core22   20240408   1380  latest/stable  canonical✓  base
firefox  124.0.2-1  4090  latest/stable  mozilla✓    disabled
firefox  125.0.1-1  4173  latest/stable  mozilla✓    -
";

fn script(path: &Path, body: &str) -> Result {
    std::fs::write(path, format!("#!/bin/sh\n{body}"))?;
    let mut permissions = std::fs::metadata(path)?.permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(path, permissions)?;
    Ok(())
}

fn cli(bin: &Path, args: &[&str]) -> Result<Output> {
    // A made-up home next to the stand-in tools, so the activity record of a change stays
    // out of the real one.
    let home = bin.parent().unwrap_or(bin).join("home");
    let mut path = std::ffi::OsString::from(bin);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    Ok(Command::new(env!("CARGO_BIN_EXE_rewind-os-cli"))
        .args(args)
        .env("PATH", path)
        .env("HOME", &home)
        .env_remove("XDG_DATA_HOME")
        .output()?)
}

#[test]
fn only_disabled_revisions_are_removed_and_only_with_yes() -> Result {
    let root = tempfile::tempdir()?;
    let bin = root.path().join("bin");
    std::fs::create_dir_all(&bin)?;
    let log = root.path().join("removed.log");
    std::fs::write(root.path().join("list.txt"), LIST)?;
    script(
        &bin.join("snap"),
        &format!(
            "case \"$1\" in list) cat '{}';; remove) echo \"$*\" >> '{}';; esac\n",
            root.path().join("list.txt").display(),
            log.display()
        ),
    )?;
    script(&bin.join("pkexec"), "exec \"$@\"\n")?;

    let listed = cli(&bin, &["snaps", "list"])?;
    assert!(listed.status.success());
    let text = String::from_utf8_lossy(&listed.stdout);
    assert!(text.contains("core22@1122") && text.contains("firefox@4090"));
    assert!(!text.contains("@1380") && !text.contains("@4173"));

    assert!(!cli(&bin, &["snaps", "clean"])?.status.success());
    assert!(!log.exists());

    // A revision in use, asked for by name, is refused and never reaches snap.
    let in_use = cli(&bin, &["snaps", "clean", "firefox@4173", "--yes"])?;
    assert!(!log.exists(), "{}", String::from_utf8_lossy(&in_use.stderr));

    assert!(cli(&bin, &["snaps", "clean", "--yes"])?.status.success());
    let removed = std::fs::read_to_string(&log)?;
    let mut lines: Vec<&str> = removed.lines().collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "remove core22 --revision=1122",
            "remove firefox --revision=4090"
        ]
    );
    Ok(())
}
