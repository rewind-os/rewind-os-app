//! `rewind-os-cli mcp`: a Model Context Protocol server on stdin/stdout, so an assistant can
//! use the same engine tools as the app.
//!
//! Limits, so an assistant can never do more than the person allowed:
//! - Tools that read a path only accept paths inside a `--automation-read-root` (or a write
//!   root). Without roots, they are refused.
//! - `files.trash`, `files.trash_empty` and `dev.clean` only accept paths inside a `--automation-write-root`, and
//!   the engine's safety guard still checks every path.
//! - Other tools that change the computer (cleanup, startup, settings, apps, uninstall,
//!   maintenance) are offered only with `--allow-system-changes`.
//! - Restarting the app as administrator is never offered, nor anything that opens a window on
//!   the person's desktop (settings pages, Device Manager, the file manager): an assistant
//!   should not put windows in front of someone who did not ask for them.
//!
//! Every session is logged, on stderr (which MCP clients keep in their own logs) and in
//! `<data>/rewind-os/mcp.log`: when it started and with which limits, the client that connected,
//! and each tool call with its arguments (shortened), how it went and how long it took. What
//! it changed is also kept in the activity record, marked as done by an assistant.

use rewind_os_engine::{Engine, Request, TOOLS, Task, ToolSpec};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Policy {
    pub read_roots: Vec<PathBuf>,
    pub write_roots: Vec<PathBuf>,
    pub allow_system_changes: bool,
}

/// Tools never offered, whatever the flags.
const NEVER: &[&str] = &[
    "system.relaunch_elevated",
    "system.run_elevated",
    // They open a window on the desktop.
    "power.settings",
    "drivers.device_manager",
    "upgrade.settings",
    "files.reveal",
];
/// Tools whose arguments name paths to read.
const READS_PATHS: &[&str] = &[
    "disk.scan",
    "disk.list_files",
    "disk.duplicates",
    "dev.find",
];
/// Tools whose arguments name paths to remove.
const WRITES_PATHS: &[&str] = &["files.trash", "files.trash_empty", "dev.clean"];

/// MCP tool names allow letters, digits, `_` and `-`: `disk.scan` is offered as `disk_scan`.
pub fn mcp_name(id: &str) -> String {
    id.replace('.', "_")
}

fn engine_id(mcp: &str) -> Option<&'static str> {
    TOOLS.iter().map(|t| t.id).find(|id| mcp_name(id) == mcp)
}

impl Policy {
    /// Whether the tool is offered at all on this computer, with these flags.
    pub fn offers(&self, tool: &ToolSpec) -> bool {
        if NEVER.contains(&tool.id) || !tool.available() {
            return false;
        }
        if WRITES_PATHS.contains(&tool.id) {
            return !self.write_roots.is_empty();
        }
        if READS_PATHS.contains(&tool.id) {
            return !self.read_roots.is_empty() || !self.write_roots.is_empty();
        }
        !tool.changes_system || self.allow_system_changes
    }

    /// Why the call may not run, if it may not.
    pub fn refusal(&self, tool: &str, arguments: &Value) -> Option<String> {
        let paths = |key: &str| -> Vec<PathBuf> {
            match arguments.get(key) {
                Some(Value::String(s)) => vec![PathBuf::from(s)],
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(PathBuf::from)
                    .collect(),
                _ => Vec::new(),
            }
        };
        let (wanted, roots, kind): (Vec<PathBuf>, Vec<&PathBuf>, &str) = match tool {
            "disk.scan" | "disk.duplicates" | "dev.find" => (
                paths("root"),
                self.read_roots.iter().chain(&self.write_roots).collect(),
                "--automation-read-root",
            ),
            "disk.list_files" => (
                paths("dir"),
                self.read_roots.iter().chain(&self.write_roots).collect(),
                "--automation-read-root",
            ),
            "files.trash" | "files.trash_empty" | "dev.clean" => (
                paths("paths"),
                self.write_roots.iter().collect(),
                "--automation-write-root",
            ),
            _ => return None,
        };
        if wanted.is_empty() {
            return Some("a path is required".to_owned());
        }
        wanted
            .iter()
            .find(|p| !roots.iter().any(|root| inside(p, root)))
            .map(|p| format!("{} is outside every {kind}", p.display()))
    }
}

/// Whether `path` is `root` or below it, after resolving links and `..`.
pub fn inside(path: &Path, root: &Path) -> bool {
    let resolve = |p: &Path| std::fs::canonicalize(p).ok();
    match (resolve(path), resolve(root)) {
        (Some(p), Some(r)) => p.starts_with(r),
        // A path that does not exist yet cannot be read or removed; refuse it.
        _ => false,
    }
}

/// JSON Schema of each tool's arguments.
fn input_schema(id: &str) -> Value {
    let string = json!({ "type": "string" });
    let strings = json!({ "type": "array", "items": { "type": "string" } });
    let boolean = json!({ "type": "boolean" });
    let object = |props: Value, required: &[&str]| json!({ "type": "object", "properties": props, "required": required });
    match id {
        "disk.scan" => object(json!({ "root": string }), &["root"]),
        "disk.list_files" => object(json!({ "dir": string }), &["dir"]),
        "disk.duplicates" => object(
            json!({ "root": string, "min_bytes": { "type": "integer", "minimum": 1 } }),
            &["root"],
        ),
        "files.trash" | "files.trash_empty" | "dev.clean" => {
            object(json!({ "paths": strings }), &["paths"])
        }
        "dev.find" => object(json!({ "root": string }), &["root"]),
        "files.reveal" => object(json!({ "path": string }), &["path"]),
        "cleanup.run" => object(json!({ "categories": strings }), &["categories"]),
        "programs.uninstall" => object(json!({ "key": string }), &["key"]),
        "startup.set" => object(
            json!({ "id": string, "enabled": boolean }),
            &["id", "enabled"],
        ),
        "tweaks.set" => object(
            json!({ "id": string, "applied": boolean }),
            &["id", "applied"],
        ),
        "apps.remove" => object(json!({ "ids": strings }), &["ids"]),
        "power.set" => object(json!({ "id": string }), &["id"]),
        "vdisk.compact" => object(json!({ "path": string }), &["path"]),
        "processes.close" => object(
            json!({
                "name": string,
                "pids": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                "force": boolean
            }),
            &["name", "pids"],
        ),
        "maintenance.hibernation" => object(json!({ "enabled": boolean }), &["enabled"]),
        _ => object(json!({}), &[]),
    }
}

fn tools_list(policy: &Policy) -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .filter(|t| policy.offers(t))
        .map(|t| {
            json!({
                "name": mcp_name(t.id),
                "description": t.summary,
                "inputSchema": input_schema(t.id),
                "annotations": {
                    "readOnlyHint": !t.changes_system,
                    "destructiveHint": t.changes_system,
                },
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Why a tool is not offered in this session, and what the person would start the server with
/// to allow it.
pub fn why_not_offered(tool: &ToolSpec) -> String {
    let id = tool.id;
    if NEVER.contains(&id) {
        return format!("{id} is never offered to assistants.");
    }
    if !tool.available() {
        return format!("{id} does not work on this system.");
    }
    if WRITES_PATHS.contains(&id) {
        return format!(
            "{id} needs a folder it may change: the person starts the server with --automation-write-root <folder>."
        );
    }
    if READS_PATHS.contains(&id) {
        return format!(
            "{id} needs a folder it may read: the person starts the server with --automation-read-root <folder>."
        );
    }
    format!("{id} changes the system: the person starts the server with --allow-system-changes.")
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

fn call(engine: &Engine, policy: &Policy, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let Some(id) = engine_id(name) else {
        return text_result(format!("unknown tool: {name}"), true);
    };
    let Some(spec) = rewind_os_engine::tool(id) else {
        return text_result(format!("unknown tool: {name}"), true);
    };
    if !policy.offers(spec) {
        return text_result(why_not_offered(spec), true);
    }
    if let Some(why) = policy.refusal(id, &arguments) {
        return text_result(format!("refused: {why}"), true);
    }
    let mut request = match arguments {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    request.insert("tool".to_owned(), Value::String(id.to_owned()));
    let request: Request = match serde_json::from_value(Value::Object(request)) {
        Ok(r) => r,
        Err(err) => return text_result(format!("invalid arguments: {err}"), true),
    };
    match engine.run(request, &Task::new()) {
        Ok(response) => match serde_json::to_string_pretty(&response) {
            Ok(text) => text_result(text, false),
            Err(err) => text_result(err.to_string(), true),
        },
        Err(err) => text_result(err.to_string(), true),
    }
}

/// Answers one JSON-RPC message. `None` for notifications, which get no answer.
pub fn handle(engine: &Engine, policy: &Policy, line: &str) -> Option<Value> {
    let message: Value = match serde_json::from_str(line) {
        Ok(m) => m,
        Err(err) => {
            return Some(json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": format!("parse error: {err}") },
            }));
        }
    };
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "rewind-os", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Rewind OS: disk analysis, junk cleanup, leftovers, startup programs and settings. Changes go through the app's safety guard; removed files go to the recycle bin.",
        }),
        "ping" => json!({}),
        "tools/list" => tools_list(policy),
        "tools/call" => call(engine, policy, &params),
        other => {
            return Some(json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": format!("method not found: {other}") },
            }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Past this size the log starts again, keeping the previous one as `mcp.log.1`.
const LOG_LIMIT: u64 = 1024 * 1024;
/// Arguments are shortened to this many characters in the log.
const LOGGED_ARGUMENTS: usize = 200;

/// Where sessions are logged.
pub fn log_file() -> Option<PathBuf> {
    // Next to the activity record, in the app's own data folder.
    rewind_os_engine::activity::file().map(|f| f.with_file_name("mcp.log"))
}

/// One session's log: each line on stderr and in [`log_file`].
struct Log {
    file: Option<std::fs::File>,
}

impl Log {
    fn open() -> Self {
        let file = log_file().and_then(|path| {
            std::fs::create_dir_all(path.parent()?).ok()?;
            if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
                let _ = std::fs::rename(&path, path.with_extension("log.1"));
            }
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok()
        });
        Log { file }
    }

    fn line(&mut self, text: &str) {
        let at = rewind_os_engine::format::now_local();
        eprintln!("rewind-os mcp: {text}");
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{at}  {text}");
        }
    }
}

/// Text shortened to `max` characters, on one line.
fn short(text: &str, max: usize) -> String {
    let one_line = text.replace(['\n', '\r'], " ");
    match one_line.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &one_line[..at]),
        None => one_line,
    }
}

/// What a session was allowed, for its first line.
fn limits(policy: &Policy) -> String {
    let roots = |list: &[PathBuf]| {
        if list.is_empty() {
            "none".to_owned()
        } else {
            list.iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    let offered = TOOLS.iter().filter(|t| policy.offers(t)).count();
    format!(
        "read roots: {}; write roots: {}; system changes: {}; {offered} tools offered",
        roots(&policy.read_roots),
        roots(&policy.write_roots),
        if policy.allow_system_changes {
            "allowed"
        } else {
            "not allowed"
        },
    )
}

/// The log line for one message and its answer; `None` for what is not worth a line.
fn describe(message: &Value, answer: Option<&Value>, millis: u128) -> Option<String> {
    let params = &message["params"];
    match message["method"].as_str()? {
        "initialize" => Some(format!(
            "client connected: {} {} (protocol {})",
            params["clientInfo"]["name"].as_str().unwrap_or("unknown"),
            params["clientInfo"]["version"].as_str().unwrap_or(""),
            params["protocolVersion"].as_str().unwrap_or("?"),
        )),
        "tools/list" => {
            let n = answer
                .and_then(|a| a["result"]["tools"].as_array())
                .map_or(0, Vec::len);
            Some(format!("listed {n} tools"))
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("?");
            let arguments = short(&params["arguments"].to_string(), LOGGED_ARGUMENTS);
            let result = answer.map(|a| &a["result"]);
            let failed = result.is_some_and(|r| r["isError"] == true);
            let outcome = if failed {
                let text = result
                    .and_then(|r| r["content"][0]["text"].as_str())
                    .unwrap_or("");
                format!("failed: {}", short(text, LOGGED_ARGUMENTS))
            } else {
                "ok".to_owned()
            };
            Some(format!("{name} {arguments} -> {outcome} ({millis} ms)"))
        }
        _ => None,
    }
}

/// Serves until stdin closes. Every line in is one JSON-RPC message; every answer is one line.
pub fn serve(policy: &Policy) -> std::io::Result<()> {
    let engine = Engine::new();
    rewind_os_engine::activity::set_via("assistant");
    let mut log = Log::open();
    let started = std::time::Instant::now();
    let mut calls = 0u64;
    log.line(&format!(
        "session started (Rewind OS {}, process {}); {}",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        limits(policy)
    ));
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let began = std::time::Instant::now();
        let answer = handle(&engine, policy, &line);
        if let Ok(message) = serde_json::from_str::<Value>(&line) {
            if message["method"] == "tools/call" {
                calls += 1;
            }
            if let Some(text) = describe(&message, answer.as_ref(), began.elapsed().as_millis()) {
                log.line(&text);
            }
        }
        if let Some(answer) = answer {
            writeln!(stdout, "{answer}")?;
            stdout.flush()?;
        }
    }
    log.line(&format!(
        "session ended after {} s, {calls} tool calls",
        started.elapsed().as_secs()
    ));
    Ok(())
}

/// The last `lines` of the log, for `rewind-os-cli mcp --log`.
pub fn tail(lines: usize) -> Vec<String> {
    let text = log_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|l| (*l).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(policy: &Policy, message: Value) -> Value {
        handle(&Engine::new(), policy, &message.to_string()).unwrap_or(Value::Null)
    }

    fn offered(policy: &Policy) -> Vec<String> {
        ask(
            policy,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
        )["result"]["tools"]
            .as_array()
            .map(|t| {
                t.iter()
                    .filter_map(|x| x["name"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn by_default_only_tools_that_change_nothing_are_offered() {
        let names = offered(&Policy::default());
        assert!(names.contains(&"system_overview".to_owned()));
        for never in [
            "files_trash",
            "cleanup_run",
            "disk_scan",
            "system_relaunch_elevated",
        ] {
            assert!(
                !names.contains(&never.to_owned()),
                "{never} offered by default"
            );
        }
    }

    #[test]
    fn nothing_that_opens_a_window_or_changes_a_setting_is_offered_without_permission() {
        let everything = Policy {
            read_roots: vec![PathBuf::from("/")],
            write_roots: vec![PathBuf::from("/tmp")],
            allow_system_changes: true,
        };
        let all = offered(&everything);
        for window in [
            "power_settings",
            "drivers_device_manager",
            "upgrade_settings",
            "files_reveal",
        ] {
            assert!(!all.contains(&window.to_owned()), "{window} opens a window");
        }
        // Turning off the check for new versions changes a setting.
        assert!(!offered(&Policy::default()).contains(&"update_auto".to_owned()));
    }

    #[test]
    fn a_refusal_names_the_option_that_would_allow_it() {
        let policy = Policy::default();
        let answer = |name: &str| {
            ask(
                &policy,
                json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":{}}}),
            )["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        assert!(answer("disk_scan").contains("--automation-read-root"));
        assert!(answer("files_trash").contains("--automation-write-root"));
        assert!(answer("cleanup_run").contains("--allow-system-changes"));
        assert!(answer("system_run_elevated").contains("never"));
    }

    #[test]
    fn changes_need_their_own_permission_and_relaunching_never_appears() {
        let dir = tempfile::tempdir().unwrap();
        let policy = Policy {
            write_roots: vec![dir.path().to_path_buf()],
            allow_system_changes: true,
            ..Policy::default()
        };
        let names = offered(&policy);
        assert!(names.contains(&"files_trash".to_owned()));
        assert!(names.contains(&"disk_scan".to_owned()));
        assert!(!names.contains(&"system_relaunch_elevated".to_owned()));
        assert!(names.iter().all(|n| {
            n.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        }));
    }

    #[test]
    fn paths_outside_the_roots_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("a.txt"), "x").unwrap();
        let policy = Policy {
            read_roots: vec![root.path().to_path_buf()],
            ..Policy::default()
        };
        let inner = root.path().join("a.txt");
        assert!(
            policy
                .refusal("disk.list_files", &json!({"dir": root.path()}))
                .is_none()
        );
        assert!(
            policy
                .refusal("disk.scan", &json!({"root": outside.path()}))
                .is_some()
        );
        let sneaky = root
            .path()
            .join("..")
            .join(outside.path().file_name().unwrap());
        assert!(
            policy
                .refusal("disk.scan", &json!({"root": sneaky}))
                .is_some()
        );
        // Reading somewhere is not leave to delete there.
        assert!(
            policy
                .refusal("files.trash", &json!({"paths": [inner]}))
                .is_some()
        );
    }

    #[test]
    fn a_tool_call_runs_through_the_engine() {
        let answer = ask(
            &Policy::default(),
            json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"system_overview","arguments":{}}}),
        );
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["result"]["isError"], false);
        let refused = ask(
            &Policy::default(),
            json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"cleanup_run","arguments":{"categories":[]}}}),
        );
        assert_eq!(refused["result"]["isError"], true);
    }

    #[test]
    fn notifications_get_no_answer() {
        let none = handle(
            &Engine::new(),
            &Policy::default(),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert!(none.is_none());
    }
}
