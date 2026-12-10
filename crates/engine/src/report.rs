//! Reports to keep or share: a scan (its largest folders, largest and old files, file types) or
//! the activity record, written as one self-contained HTML page or as CSV for a spreadsheet.
//!
//! A scan's report comes from the last scan of the same folder in this process (the app's
//! analyzer), kept in short; elsewhere (the CLI) the folder is scanned first. The text is in the
//! app's language. Nothing about the computer is added beyond what the report shows, and an
//! existing file is replaced only when asked.

use crate::scan::{ExtensionStat, FileEntry, ScanTree};
use crate::{EngineError, Result, Task};
use chrono::{DateTime, Utc};
use rewind_os_i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// English reasons; translate with `rewind_os_i18n::tr`.
pub const EXISTS: &str = "A file with that name is already there; choose another name.";

/// Folders listed below the scanned one, and the largest folders inside each.
const FOLDERS: usize = 30;
const INSIDE: usize = 5;
/// Files listed among the largest and the old ones.
const FILES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Html,
    Csv,
}

impl Format {
    /// The file extension for this format.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Csv => "csv",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Source {
    /// The last scan of `root` (scanned now when there is none).
    Scan { root: PathBuf },
    /// What Rewind OS did.
    Activity,
}

/// A report written.
#[derive(Debug, Clone, Serialize)]
pub struct Written {
    pub path: PathBuf,
    pub bytes: u64,
}

/// A folder in a scan's report.
#[derive(Debug, Clone, Serialize)]
pub struct Folder {
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
    /// 1 right inside the scanned folder, 2 inside one of those.
    pub depth: u8,
}

/// A scan, in short: what a report shows.
#[derive(Debug, Clone, Serialize)]
pub struct ScanSummary {
    pub root: PathBuf,
    pub taken: DateTime<Utc>,
    pub bytes: u64,
    pub disk_bytes: u64,
    pub files: u64,
    pub folders: u64,
    pub unreadable_dirs: u64,
    pub cancelled: bool,
    /// Each folder right inside the root, largest first, followed by its largest folders.
    pub top_folders: Vec<Folder>,
    pub top_files: Vec<FileEntry>,
    pub old_files: Vec<FileEntry>,
    pub extensions: Vec<ExtensionStat>,
}

/// The scan in short.
pub fn summarize(tree: &ScanTree, taken: DateTime<Utc>) -> ScanSummary {
    let root = tree.root_node();
    let mut top_folders = Vec::new();
    let mut first: Vec<_> = tree.children(ScanTree::ROOT).collect();
    first.sort_by_key(|(_, n)| std::cmp::Reverse(n.bytes));
    for (id, node) in first.into_iter().take(FOLDERS) {
        top_folders.push(Folder {
            path: tree.path(id),
            bytes: node.bytes,
            files: node.files,
            depth: 1,
        });
        let mut inside: Vec<_> = tree.children(id).collect();
        inside.sort_by_key(|(_, n)| std::cmp::Reverse(n.bytes));
        for (cid, child) in inside.into_iter().take(INSIDE) {
            top_folders.push(Folder {
                path: tree.path(cid),
                bytes: child.bytes,
                files: child.files,
                depth: 2,
            });
        }
    }
    ScanSummary {
        root: tree.root.clone(),
        taken,
        bytes: root.map_or(0, |n| n.bytes),
        disk_bytes: root.map_or(0, |n| n.disk_bytes),
        files: root.map_or(0, |n| n.files),
        folders: tree.dir_count() as u64,
        unreadable_dirs: tree.unreadable_dirs,
        cancelled: tree.cancelled,
        top_folders,
        top_files: tree.top_files.iter().take(FILES).cloned().collect(),
        old_files: tree.old_files.iter().take(FILES).cloned().collect(),
        extensions: tree.extensions.clone(),
    }
}

/// The last scan of this process, in short.
static LAST: parking_lot::Mutex<Option<ScanSummary>> = parking_lot::Mutex::new(None);

/// Keeps a finished scan in short, for a report of it.
pub(crate) fn remember(tree: &ScanTree) {
    *LAST.lock() = Some(summarize(tree, Utc::now()));
}

/// Text for one HTML element: `<`, `>`, `&` and quotes written as entities.
pub fn html_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// One CSV field: quoted when it holds a separator, a quote or a line break, and with a leading
/// `'` when a spreadsheet would read it as a formula (`=`, `+`, `-`, `@`).
pub fn csv_field(text: &str) -> String {
    let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

fn csv_row(fields: &[String]) -> String {
    let mut line = fields
        .iter()
        .map(|f| csv_field(f))
        .collect::<Vec<_>>()
        .join(",");
    line.push_str("\r\n");
    line
}

fn date(at: Option<DateTime<Utc>>) -> String {
    at.map(crate::format::local_date).unwrap_or_default()
}

/// The share of `part` in `whole`, in whole percent.
fn percent(part: u64, whole: u64) -> u64 {
    if whole == 0 {
        return 0;
    }
    ((part as u128 * 100) / whole as u128).min(100) as u64
}

const STYLE: &str = "body{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;margin:32px;color:#1f2328;background:#fff}\
h1{font-size:22px;margin:0 0 4px}h2{font-size:16px;margin:28px 0 8px}p{color:#59636e;margin:4px 0}\
table{border-collapse:collapse;width:100%;font-size:13px}th,td{text-align:left;padding:6px 8px;border-bottom:1px solid #eaeef2}\
th{color:#59636e;font-weight:600}td.n{text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums}\
td.in{padding-left:28px;color:#59636e}.bar{background:#eaeef2;border-radius:3px;height:8px;width:120px}\
.bar span{display:block;background:#0969da;border-radius:3px;height:8px}.warn{color:#9a6700}";

fn page(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title><style>{STYLE}</style></head><body>\n{body}</body></html>\n",
        html_text(rewind_os_i18n::language()),
        html_text(title)
    )
}

fn files_table(out: &mut String, heading: &str, files: &[FileEntry]) {
    if files.is_empty() {
        return;
    }
    let _ = write!(
        out,
        "<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th>{}</th></tr>",
        html_text(heading),
        html_text(tr("File")),
        html_text(tr("Size")),
        html_text(tr("Changed"))
    );
    for f in files {
        let _ = write!(
            out,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            html_text(&f.path.display().to_string()),
            html_text(&crate::format::bytes(f.bytes)),
            html_text(&date(f.modified))
        );
    }
    out.push_str("</table>\n");
}

/// A scan's report as an HTML page.
pub fn scan_html(s: &ScanSummary) -> String {
    let title = trf(
        "Disk report of {folder}",
        &[("folder", &s.root.display().to_string())],
    );
    let mut out = String::new();
    let _ = write!(
        out,
        "<h1>{}</h1><p>{}</p><p>{}</p>",
        html_text(&title),
        html_text(&trf(
            "Scanned {date} with Rewind OS.",
            &[("date", &crate::format::local_time(s.taken))]
        )),
        html_text(&trf(
            "{size} in {files} files and {folders} folders.",
            &[
                ("size", &crate::format::bytes(s.bytes)),
                ("files", &crate::format::count(s.files)),
                ("folders", &crate::format::count(s.folders)),
            ]
        ))
    );
    if s.cancelled {
        let _ = write!(
            out,
            "<p class=\"warn\">{}</p>",
            html_text(tr(
                "The scan was stopped before the end; sizes are lower bounds."
            ))
        );
    }
    if s.unreadable_dirs > 0 {
        let _ = write!(
            out,
            "<p class=\"warn\">{}</p>",
            html_text(&trf(
                "{n} folders could not be read.",
                &[("n", &crate::format::count(s.unreadable_dirs))]
            ))
        );
    }
    if !s.top_folders.is_empty() {
        let _ = write!(
            out,
            "<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th></th><th>{}</th></tr>",
            html_text(tr("Largest folders")),
            html_text(tr("Folder")),
            html_text(tr("Size")),
            html_text(tr("Files"))
        );
        for f in &s.top_folders {
            let share = percent(f.bytes, s.bytes);
            let class = if f.depth > 1 { " class=\"in\"" } else { "" };
            let _ = write!(
                out,
                "<tr><td{class}>{}</td><td class=\"n\">{}</td><td><div class=\"bar\" role=\"img\" aria-label=\"{share}%\"><span style=\"width:{share}%\"></span></div></td><td class=\"n\">{}</td></tr>",
                html_text(&f.path.display().to_string()),
                html_text(&crate::format::bytes(f.bytes)),
                html_text(&crate::format::count(f.files))
            );
        }
        out.push_str("</table>\n");
    }
    files_table(&mut out, tr("Largest files"), &s.top_files);
    files_table(&mut out, tr("Old large files"), &s.old_files);
    if !s.extensions.is_empty() {
        let _ = write!(
            out,
            "<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th>{}</th></tr>",
            html_text(tr("File types")),
            html_text(tr("Type")),
            html_text(tr("Size")),
            html_text(tr("Files"))
        );
        for e in &s.extensions {
            let name = if e.extension.is_empty() {
                tr("No extension").to_owned()
            } else {
                format!(".{}", e.extension)
            };
            let _ = write!(
                out,
                "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
                html_text(&name),
                html_text(&crate::format::bytes(e.bytes)),
                html_text(&crate::format::count(e.files))
            );
        }
        out.push_str("</table>\n");
    }
    page(&title, &out)
}

/// A scan's report as CSV: one row per folder, file and file type, sizes in bytes.
pub fn scan_csv(s: &ScanSummary) -> String {
    let mut out = csv_row(&[
        "kind".into(),
        "path".into(),
        "bytes".into(),
        "files".into(),
        "modified".into(),
    ]);
    for f in &s.top_folders {
        out.push_str(&csv_row(&[
            format!("folder{}", f.depth),
            f.path.display().to_string(),
            f.bytes.to_string(),
            f.files.to_string(),
            String::new(),
        ]));
    }
    for (kind, files) in [("file", &s.top_files), ("old_file", &s.old_files)] {
        for f in files {
            out.push_str(&csv_row(&[
                kind.into(),
                f.path.display().to_string(),
                f.bytes.to_string(),
                String::new(),
                f.modified.map(|m| m.to_rfc3339()).unwrap_or_default(),
            ]));
        }
    }
    for e in &s.extensions {
        out.push_str(&csv_row(&[
            "type".into(),
            e.extension.clone(),
            e.bytes.to_string(),
            e.files.to_string(),
            String::new(),
        ]));
    }
    out
}

fn activity_label(e: &crate::activity::Entry) -> String {
    let mut text = tr(e.label()).to_owned();
    if e.by_assistant() {
        text.push_str(" · ");
        text.push_str(tr("by an assistant"));
    }
    text
}

/// The activity record as an HTML page.
pub fn activity_html(report: &crate::activity::Report, now: DateTime<Utc>) -> String {
    let title = tr("What Rewind OS did");
    let mut out = String::new();
    let _ = write!(
        out,
        "<h1>{}</h1><p>{}</p><p>{}</p>",
        html_text(title),
        html_text(&trf(
            "Written {date} with Rewind OS.",
            &[("date", &crate::format::local_time(now))]
        )),
        html_text(&trf(
            "{size} freed so far",
            &[("size", &crate::format::bytes(report.freed))]
        ))
    );
    let _ = write!(
        out,
        "<table><tr><th>{}</th><th>{}</th><th>{}</th></tr>",
        html_text(tr("When")),
        html_text(tr("What")),
        html_text(tr("Freed"))
    );
    for e in &report.entries {
        let _ = write!(
            out,
            "<tr><td class=\"n\">{}</td><td>{}</td><td class=\"n\">{}</td></tr>",
            html_text(&crate::format::local_time(e.at)),
            html_text(&activity_label(e)),
            html_text(
                &e.freed
                    .filter(|b| *b > 0)
                    .map(crate::format::bytes)
                    .unwrap_or_default()
            )
        );
    }
    out.push_str("</table>\n");
    page(title, &out)
}

/// The activity record as CSV, sizes in bytes.
pub fn activity_csv(report: &crate::activity::Report) -> String {
    let mut out = csv_row(&[
        "at".into(),
        "tool".into(),
        "what".into(),
        "freed_bytes".into(),
        "by".into(),
    ]);
    for e in &report.entries {
        out.push_str(&csv_row(&[
            e.at.to_rfc3339(),
            e.tool.clone(),
            activity_label(e),
            e.freed.map(|b| b.to_string()).unwrap_or_default(),
            e.via.clone().unwrap_or_default(),
        ]));
    }
    out
}

/// Where a report named `name` goes when no one picks a place (the terminal interface): the
/// Downloads folder, or else the home folder, as `<name>-<date>-<time>.<ext>`, never a file
/// already there.
pub fn suggested(name: &str, format: Format) -> Option<PathBuf> {
    use rewind_os_platform::paths::Known;
    let folder = Known::Downloads.path().or_else(|| Known::Home.path())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M");
    (1..100).find_map(|n| {
        let file = if n == 1 {
            format!("{name}-{stamp}.{}", format.extension())
        } else {
            format!("{name}-{stamp}-{n}.{}", format.extension())
        };
        let path = folder.join(file);
        std::fs::symlink_metadata(&path).is_err().then_some(path)
    })
}

fn scan_summary(root: &Path, task: &Task) -> Result<ScanSummary> {
    let kept = LAST.lock().clone();
    if let Some(summary) = kept.filter(|s| s.root == root && !s.cancelled) {
        return Ok(summary);
    }
    let tree = crate::scan::scan(root, task)?;
    if task.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    Ok(summarize(&tree, Utc::now()))
}

/// Writes the report of `source` to `out`, replacing a file there only with `overwrite`.
pub fn export(
    source: &Source,
    format: Format,
    out: &Path,
    overwrite: bool,
    task: &Task,
) -> Result<Written> {
    if !overwrite && std::fs::symlink_metadata(out).is_ok() {
        return Err(EngineError::Refused(EXISTS));
    }
    let text = match source {
        Source::Scan { root } => {
            task.set_stage("Scanning");
            let summary = scan_summary(root, task)?;
            task.set_stage("Writing the report");
            match format {
                Format::Html => scan_html(&summary),
                Format::Csv => scan_csv(&summary),
            }
        }
        Source::Activity => {
            let report = crate::activity::report();
            match format {
                Format::Html => activity_html(&report, Utc::now()),
                Format::Csv => activity_csv(&report),
            }
        }
    };
    // A spreadsheet reads UTF-8 CSV only with its byte order mark.
    let bytes = match format {
        Format::Csv => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Format::Html => text.into_bytes(),
    };
    std::fs::write(out, &bytes).map_err(|source| EngineError::Io {
        path: out.to_path_buf(),
        source,
    })?;
    Ok(Written {
        path: out.to_path_buf(),
        bytes: bytes.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_become_markup_in_the_html_report() {
        let text = html_text(r#"<script>alert("x")</script> & 'co'"#);
        assert!(!text.contains('<') && !text.contains('>') && !text.contains('"'));
        assert!(text.contains("&lt;script&gt;") && text.contains("&amp;"));
    }

    #[test]
    fn a_csv_field_stays_one_field_and_never_a_formula() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("two\nlines"), "\"two\nlines\"");
        // A spreadsheet would run these as formulas.
        assert_eq!(csv_field("=1+1"), "'=1+1");
        assert_eq!(csv_field("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_field("-2,3"), "\"'-2,3\"");
    }
}
