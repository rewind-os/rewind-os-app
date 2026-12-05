//! The activity record against a made-up home: a cleanup is kept with what it freed (Linux),
//! a request run by the administrator helper is left to the app that asked for it, and what
//! went to the recycle bin is put back (Linux and Windows).

#![cfg(any(target_os = "linux", windows))]

use std::error::Error;
use std::path::Path;
use std::process::{Command, Output};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn cli(home: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_rewind-os-cli"))
        .args(args)
        .env("HOME", home)
        // Windows keeps the record in LOCALAPPDATA.
        .env("LOCALAPPDATA", home.join("AppData/Local"))
        .env("NO_COLOR", "1")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()?)
}

fn history(home: &Path) -> Result<String> {
    Ok(String::from_utf8(cli(home, &["history"])?.stdout)?)
}

#[cfg(target_os = "linux")]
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

#[test]
fn what_went_to_the_recycle_bin_is_put_back_once_and_never_over_a_new_file() -> Result {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let documents = home.join("Documents");
    std::fs::create_dir_all(&documents)?;
    let old = documents.join("old.txt");
    let other = documents.join("other.txt");
    std::fs::write(&old, b"keep me")?;
    std::fs::write(&other, b"me too")?;
    let paths = [old.display().to_string(), other.display().to_string()];

    let trashed = cli(home, &["trash", &paths[0], &paths[1], "--yes"])?;
    assert!(
        trashed.status.success(),
        "{}",
        String::from_utf8_lossy(&trashed.stderr)
    );
    assert!(!old.exists() && !other.exists());
    assert!(history(home)?.contains("[1]"));

    // Something new took the place of one of them: it stays, and the other comes back.
    std::fs::write(&other, b"a new file")?;
    assert!(
        !cli(home, &["history", "--undo", "1"])?.status.success(),
        "needs --yes"
    );
    let undone = cli(home, &["history", "--undo", "1", "--yes"])?;
    assert!(
        undone.status.success(),
        "{}",
        String::from_utf8_lossy(&undone.stderr)
    );
    assert_eq!(std::fs::read(&old)?, b"keep me");
    assert_eq!(std::fs::read(&other)?, b"a new file");

    // Putting back is kept too, as the newest entry; the first still offers what waits.
    let kept = history(home)?;
    assert!(kept.contains("[2]"), "{kept}");
    assert!(
        !kept.contains("[1]"),
        "putting back is not put back itself: {kept}"
    );
    // What came back no longer counts as freed: only the 6 bytes still in the bin.
    assert!(kept.contains("6 B freed so far"), "{kept}");
    std::fs::remove_file(&other)?;
    assert!(
        cli(home, &["history", "--undo", "2", "--yes"])?
            .status
            .success()
    );
    assert_eq!(std::fs::read(&other)?, b"me too");
    // Nothing is left to put back.
    assert!(
        !cli(home, &["history", "--undo", "2", "--yes"])?
            .status
            .success()
    );
    Ok(())
}

#[test]
fn an_action_that_partly_failed_ends_with_an_error() -> Result {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let missing = home.join("not-here.txt");
    let missing = missing.to_str().ok_or("path")?;
    // Nothing to move: the item fails, and so does the command, for a script to see.
    let out = cli(home, &["trash", missing, "--yes"])?;
    assert!(!out.status.success());
    let json = cli(home, &["--json", "trash", missing, "--yes"])?;
    assert!(!json.status.success());
    assert!(String::from_utf8(json.stdout)?.contains("\"error\""));
    // A folder that is not a build folder is refused, and that is no success either.
    let src = home.join("project/src");
    std::fs::create_dir_all(&src)?;
    let refused = cli(
        home,
        &["dev", "clean", src.to_str().ok_or("path")?, "--yes"],
    )?;
    assert!(!refused.status.success());
    assert!(src.exists());
    Ok(())
}
