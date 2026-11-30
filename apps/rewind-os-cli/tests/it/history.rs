//! The activity record on Linux, against a made-up home: a cleanup is kept with what it freed,
//! and a request run by the administrator helper is left to the app that asked for it.

#![cfg(target_os = "linux")]

use std::error::Error;
use std::path::Path;
use std::process::{Command, Output};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn cli(home: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_rewind-os-cli"))
        .args(args)
        .env("HOME", home)
        .env("NO_COLOR", "1")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()?)
}

fn history(home: &Path) -> Result<String> {
    Ok(String::from_utf8(cli(home, &["history"])?.stdout)?)
}

#[test]
fn a_cleanup_is_kept_with_what_it_freed_and_the_helper_keeps_nothing() -> Result {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let thumbnails = home.join(".cache/thumbnails/normal");
    std::fs::create_dir_all(&thumbnails)?;
    std::fs::write(thumbnails.join("a.png"), vec![0u8; 2_000_000])?;

    assert!(history(home)?.contains("not changed anything"));
    // Measuring changes nothing, so it is not kept.
    assert!(cli(home, &["clean", "analyze"])?.status.success());
    assert!(history(home)?.contains("not changed anything"));

    let done = cli(home, &["clean", "run", "linux.thumbnails", "--yes"])?;
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let kept = history(home)?;
    assert!(kept.contains("Cleaned junk files"), "{kept}");
    assert!(kept.contains("1.91 MB"), "{kept}");

    let request = r#"{"tool":"cleanup.run","categories":["linux.thumbnails"]}"#;
    assert!(cli(home, &["run", "--elevated", request])?.status.success());
    let lines = history(home)?
        .lines()
        .filter(|l| l.contains("Cleaned junk files"))
        .count();
    assert_eq!(lines, 1);
    Ok(())
}
