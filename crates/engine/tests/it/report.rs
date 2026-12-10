use rewind_os_engine::report::{self, Format, Source};
use rewind_os_engine::{EngineError, Task};
use std::fs;

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_scan_report_names_its_folders_safely_and_never_replaces_a_file_unasked() -> Outcome {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))?;
    let scanned = dir.path().join("scanned");
    let odd = if cfg!(windows) {
        "a & b"
    } else {
        "<b>a & b</b>"
    };
    fs::create_dir_all(scanned.join(odd))?;
    fs::write(scanned.join(odd).join("big.bin"), vec![0u8; 50_000])?;
    fs::write(scanned.join("small.txt"), b"hi")?;
    let source = Source::Scan {
        root: scanned.clone(),
    };

    let html = dir.path().join("report.html");
    let written = report::export(&source, Format::Html, &html, false, &Task::new())?;
    let page = fs::read_to_string(&written.path)?;
    assert!(page.contains("&amp;") && page.contains("big.bin"));
    assert!(!page.contains("<b>a"));

    let csv = dir.path().join("report.csv");
    report::export(&source, Format::Csv, &csv, false, &Task::new())?;
    let table = fs::read_to_string(&csv)?;
    // The largest folder comes first, before the files.
    let folder = table.find(odd).unwrap_or(usize::MAX);
    let file = table.find("small.txt").unwrap_or(0);
    assert!(folder < file);

    // A file already there stays unless replacing it was asked for.
    let refused = report::export(&source, Format::Html, &html, false, &Task::new());
    assert!(matches!(refused, Err(EngineError::Refused(report::EXISTS))));
    assert_eq!(fs::read_to_string(&html)?, page);
    report::export(&Source::Activity, Format::Html, &html, true, &Task::new())?;
    assert_ne!(fs::read_to_string(&html)?, page);
    Ok(())
}
