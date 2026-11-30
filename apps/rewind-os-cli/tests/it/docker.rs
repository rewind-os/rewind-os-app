//! Docker against a stand-in `docker` that logs what it is asked: the report reads Docker's
//! own figures, and cleaning runs only the two prunes, and only with `--yes`.

#![cfg(unix)]

use std::error::Error;
use std::path::Path;
use std::process::{Command, Output};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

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
        .env("NO_COLOR", "1")
        .output()?)
}

#[test]
fn cleaning_runs_only_the_two_prunes_and_only_with_yes() -> Result {
    let root = tempfile::tempdir()?;
    let bin = root.path().join("bin");
    std::fs::create_dir_all(&bin)?;
    let log = root.path().join("docker.log");
    let script = bin.join("docker");
    std::fs::write(
        &script,
        format!(
            r#"#!/bin/sh
echo "$*" >> '{log}'
case "$*" in
  "system df"*) echo '{{"Reclaimable":"3GB (100%)","Size":"3GB","Type":"Build Cache"}}'
                echo '{{"Reclaimable":"9GB (90%)","Size":"10GB","Type":"Images"}}';;
  "image ls"*) echo '{{"Size":"1GB"}}';;
  "builder prune"*) echo "Total reclaimed space: 3GB";;
  "image prune"*) echo "Total reclaimed space: 1GB";;
esac
"#,
            log = log.display()
        ),
    )?;
    let mut permissions = std::fs::metadata(&script)?.permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&script, permissions)?;

    let report = cli(&bin, &["docker", "report"])?;
    assert!(report.status.success());
    // The build cache and the nameless image (4 × 10⁹ bytes, 3.73 GB as the app counts), not
    // the 9 GB Docker counts for every unused image.
    assert!(String::from_utf8_lossy(&report.stdout).contains("3.73 GB"));

    assert!(!cli(&bin, &["docker", "clean"])?.status.success());
    let asked = std::fs::read_to_string(&log)?;
    assert!(!asked.contains("prune"));

    assert!(cli(&bin, &["docker", "clean", "--yes"])?.status.success());
    let prunes: Vec<String> = std::fs::read_to_string(&log)?
        .lines()
        .filter(|l| l.contains("prune"))
        .map(str::to_owned)
        .collect();
    assert_eq!(
        prunes,
        ["builder prune --all --force", "image prune --force"]
    );
    Ok(())
}
