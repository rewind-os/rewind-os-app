//! Saving a report (`report.export`): the system's save dialog picks the file and, from its
//! extension, HTML or CSV. The dialog asks before replacing a file, so the engine may replace it.

use rewind_os_engine::Response;
use rewind_os_engine::format::bytes;
use rewind_os_engine::report::Format;
use rewind_os_i18n::trf;
use std::path::PathBuf;

/// Asks where to save a report named `name` by default; `None` when the person cancels.
pub fn pick(name: &str) -> Option<(PathBuf, Format)> {
    let file = rfd::FileDialog::new()
        .set_file_name(format!("{name}.html"))
        .add_filter("HTML", &["html"])
        .add_filter("CSV", &["csv"])
        .save_file()?;
    let format = match file
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("csv") => Format::Csv,
        _ => Format::Html,
    };
    let file = if file.extension().is_none() {
        file.with_extension(format.extension())
    } else {
        file
    };
    Some((file, format))
}

/// What a finished export says.
pub fn written(response: &Response) -> Option<String> {
    match response {
        Response::ReportWritten(w) => Some(trf(
            "Report written to {path} ({size}).",
            &[
                ("path", &w.path.display().to_string()),
                ("size", &bytes(w.bytes)),
            ],
        )),
        _ => None,
    }
}
