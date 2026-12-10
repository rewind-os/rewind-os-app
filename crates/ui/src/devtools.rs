//! Hooks for checking the interface without a person at the screen. Only active when the
//! environment asks for them:
//!
//! - `REWIND_OS_PAGE=<overview|analyzer|duplicates|cleanup|leftovers|buildfolders|virtualdisks|machines|models|devtools|backups|onedrive|programs|games|startup|lighten|maintenance|disks|processes>`
//!   opens that page first.
//! - `REWIND_OS_SIZE=<width>x<height>` opens the window at that size (at least the smallest the
//!   app allows), without restoring or keeping the size it was last closed with.
//! - `REWIND_OS_THEME=<light|dark>` shows that theme instead of following the system.
//! - `REWIND_OS_SCAN=<path>` starts a disk scan of `path` (a search on the duplicates and build
//!   folders pages).
//! - `REWIND_OS_VIEW=<folders|files|types|changes>` opens that view of the analyzer after a scan;
//!   `REWIND_OS_VIEW=speed` opens the startup page's startup speed.
//! - `REWIND_OS_SELECT=<n>` selects the n-th item (from 0) on the programs and startup pages.
//! - `REWIND_OS_NEWER=<version>` shows the notice of a newer version without asking GitHub.
//! - `REWIND_OS_SCREENSHOT=<file.ppm>` saves the window as a PPM image once background work has
//!   settled (or after 20 seconds) and closes the app.

use std::path::PathBuf;

/// The window size `REWIND_OS_SIZE` asks for (`760x520`), when it is a size.
pub fn size() -> Option<[f32; 2]> {
    parse_size(&std::env::var("REWIND_OS_SIZE").ok()?)
}

fn parse_size(text: &str) -> Option<[f32; 2]> {
    let (w, h) = text.trim().split_once(['x', 'X'])?;
    let (w, h): (f32, f32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w > 0.0 && h > 0.0).then_some([w, h])
}
use std::time::{Duration, Instant};

pub struct Devtools {
    screenshot: Option<PathBuf>,
    requested: bool,
    started: Instant,
    quiet_since: Option<Instant>,
    /// `REWIND_OS_SIZE`, until the window was given it.
    size: Option<[f32; 2]>,
}

pub fn start_page() -> Option<String> {
    std::env::var("REWIND_OS_PAGE").ok()
}

pub fn apply_theme(ctx: &egui::Context) {
    match std::env::var("REWIND_OS_THEME").as_deref() {
        Ok("light") => ctx.set_theme(egui::ThemePreference::Light),
        Ok("dark") => ctx.set_theme(egui::ThemePreference::Dark),
        _ => {}
    }
}

pub fn scan_path() -> Option<PathBuf> {
    std::env::var_os("REWIND_OS_SCAN").map(PathBuf::from)
}

/// The item to select on the programs and startup pages, counting from 0, so the screenshot
/// shows its detail panel.
pub fn selected_item() -> Option<usize> {
    std::env::var("REWIND_OS_SELECT").ok()?.parse().ok()
}

/// A version to announce as newer, instead of asking GitHub.
pub fn newer_version() -> Option<String> {
    std::env::var("REWIND_OS_NEWER").ok()
}

/// The view asked for (of the analyzer, or `speed` on the startup page), as the variable spells
/// it.
pub fn analyzer_view() -> Option<String> {
    std::env::var("REWIND_OS_VIEW").ok()
}

impl Devtools {
    pub fn from_env() -> Self {
        Self {
            screenshot: std::env::var_os("REWIND_OS_SCREENSHOT").map(PathBuf::from),
            requested: false,
            started: Instant::now(),
            quiet_since: None,
            size: size(),
        }
    }

    /// Call once per frame with whether any background job is still running.
    pub fn frame(&mut self, ctx: &egui::Context, busy: bool) {
        // eframe restores the size the window was closed with whatever the window is opened
        // with, so the size asked for is set once it is open.
        if let Some([w, h]) = self.size.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
        }
        let Some(path) = self.screenshot.clone() else {
            return;
        };
        if self.requested {
            return;
        }
        let now = Instant::now();
        let quiet = if busy {
            None
        } else {
            Some(*self.quiet_since.get_or_insert(now))
        };
        if busy {
            self.quiet_since = None;
        }
        let settled =
            quiet.is_some_and(|since| now.duration_since(since) > Duration::from_millis(1200));
        if settled || now.duration_since(self.started) > Duration::from_secs(20) {
            self.requested = true;
            let done = ctx.clone();
            let callback = egui::ScreenshotCallback::new(move |image| {
                if let Err(err) = write_ppm(&path, &image) {
                    eprintln!("screenshot: {err}");
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

fn write_ppm(path: &std::path::Path, image: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = image.size;
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.reserve(w * h * 3);
    for p in &image.pixels {
        out.extend_from_slice(&[p.r(), p.g(), p.b()]);
    }
    std::fs::write(path, out)
}
