//! An MCP session on Linux, against a made-up home: it is logged (the client, each call and
//! how it went), and what it changed is kept in the activity record as done by an assistant.

#![cfg(target_os = "linux")]

use std::error::Error;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn command(home: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_rewind-os-cli"));
    c.env("HOME", home)
        .env("NO_COLOR", "1")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME");
    c
}

fn session(home: &Path, args: &[&str], messages: &[&str]) -> Result<Output> {
    let mut child = command(home)
        .arg("mcp")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        for m in messages {
            writeln!(stdin, "{m}")?;
        }
    }
    Ok(child.wait_with_output()?)
}

#[test]
fn a_session_is_logged_and_its_changes_are_marked_as_an_assistants() -> Result {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let thumbnails = home.join(".cache/thumbnails/normal");
    std::fs::create_dir_all(&thumbnails)?;
    std::fs::write(thumbnails.join("a.png"), vec![0u8; 3000])?;

    let done = session(
        home,
        &["--allow-system-changes"],
        &[
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"Test client","version":"1.2"}}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"disk_scan","arguments":{"path":"/"}}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"cleanup_run","arguments":{"categories":["linux.thumbnails"]}}}"#,
        ],
    )?;
    assert!(done.status.success());
    // The client sees the same lines on the server's stderr.
    assert!(String::from_utf8_lossy(&done.stderr).contains("Test client"));

    let log = String::from_utf8(command(home).args(["mcp", "--log"]).output()?.stdout)?;
    for expected in [
        "session started",
        "system changes: allowed",
        "client connected: Test client 1.2 (protocol 2025-06-18)",
        "tools",
        "disk_scan",
        "failed",
        "cleanup_run",
        "-> ok",
        "session ended",
        "2 tool calls",
    ] {
        assert!(log.contains(expected), "{expected} not in:\n{log}");
    }

    let history = String::from_utf8(command(home).arg("history").output()?.stdout)?;
    assert!(history.contains("by an assistant"), "{history}");
    Ok(())
}
