//! Docker: what it keeps that can be made again. Builds leave a cache of every step, and each
//! rebuild of an image leaves the previous one untagged (a "dangling" image, `<none>` in
//! `docker images`). Both grow without end and are reported by Docker itself.
//!
//! Only these two go, through Docker's own commands: `docker builder prune --all --force`
//! (the next build runs its steps again) and `docker image prune --force` (only images with no
//! name; tagged images stay). Containers and volumes, which hold data, are never touched.
//!
//! On Windows and macOS the space comes back inside Docker Desktop's virtual disk; on Windows,
//! compacting that disk afterwards gives it back to Windows.

use crate::task::Task;
use crate::{EngineError, Result};
use rewind_os_platform::process;
use serde::{Deserialize, Serialize};

/// English reasons; translate with `rewind_os_i18n::tr`.
pub const NOT_INSTALLED: &str = "Docker is not installed.";
pub const NOT_RUNNING: &str = "Docker is not running. Start it to see what it keeps.";
pub const NOT_ALLOWED: &str =
    "Rewind OS only removes Docker's build cache and images without a name.";
pub const NO_ACCESS: &str =
    "This account may not use Docker. Add it to the docker group, or use sudo.";

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// What the build cache takes, and what of it no image uses.
    pub build_cache: u64,
    pub build_cache_reclaimable: u64,
    /// Images without a name, and what they take.
    pub dangling_images: usize,
    pub dangling_bytes: u64,
    /// All images, containers and volumes, for context only: none of them is removed.
    pub images: u64,
    pub containers: u64,
    pub volumes: u64,
}

impl Report {
    /// What cleaning would free, about.
    pub fn reclaimable(&self) -> u64 {
        self.build_cache_reclaimable + self.dangling_bytes
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Cleaned {
    /// What Docker says it freed.
    pub bytes: u64,
    /// Docker's own output.
    pub output: String,
}

/// Whether `docker` is on the PATH, so the app shows Docker only to those who have it.
pub fn installed() -> bool {
    let names: &[&str] = if cfg!(windows) {
        &["docker.exe"]
    } else {
        &["docker"]
    };
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| names.iter().any(|n| dir.join(n).is_file()))
    })
}

/// One line of `docker system df --format '{{json .}}'`.
#[derive(Debug, Deserialize)]
struct DfLine {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "Size")]
    size: String,
    #[serde(rename = "Reclaimable")]
    reclaimable: String,
}

/// One line of `docker image ls --format '{{json .}}'`.
#[derive(Debug, Deserialize)]
struct ImageLine {
    #[serde(rename = "Size")]
    size: String,
}

/// A size as Docker writes it (`1.2GB`, `512.3MB`, `12.5kB`, `0B`, `1.2GB (50%)`), in bytes.
/// Docker counts in thousands.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.split_whitespace().next()?;
    let at = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = text.split_at(at);
    let number: f64 = number.parse().ok()?;
    let factor: f64 = match unit.to_ascii_lowercase().as_str() {
        "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "pb" => 1e15,
        _ => return None,
    };
    (number >= 0.0).then(|| (number * factor).round() as u64)
}

/// The report from `docker system df` and the dangling images' list.
pub fn parse_report(df: &str, dangling: &str) -> Report {
    let mut report = Report::default();
    for line in df.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(l) = serde_json::from_str::<DfLine>(line) else {
            continue;
        };
        let size = parse_size(&l.size).unwrap_or(0);
        match l.kind.as_str() {
            "Images" => report.images = size,
            "Containers" => report.containers = size,
            "Local Volumes" => report.volumes = size,
            "Build Cache" => {
                report.build_cache = size;
                report.build_cache_reclaimable = parse_size(&l.reclaimable).unwrap_or(0);
            }
            _ => {}
        }
    }
    for line in dangling.lines().filter(|l| !l.trim().is_empty()) {
        if let Ok(image) = serde_json::from_str::<ImageLine>(line) {
            report.dangling_images += 1;
            report.dangling_bytes += parse_size(&image.size).unwrap_or(0);
        }
    }
    report
}

/// "Total reclaimed space: 1.2GB" in Docker's output, in bytes.
pub fn parse_reclaimed(output: &str) -> u64 {
    output
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Total reclaimed space:"))
        .filter_map(parse_size)
        .sum()
}

/// Prunes with `docker`, only as `safety::is_allowed_docker_prune` allows.
fn prune(args: &[&str]) -> Result<String> {
    if !crate::safety::is_allowed_docker_prune(args) {
        return Err(EngineError::Refused(NOT_ALLOWED));
    }
    docker(args)
}

/// Runs `docker`, turning its usual failures into reasons a person can act on.
fn docker(args: &[&str]) -> Result<String> {
    let done = process::run("docker", args).map_err(|_| EngineError::Refused(NOT_INSTALLED))?;
    if done.success() {
        return Ok(done.stdout);
    }
    let said = done.stderr.to_ascii_lowercase();
    if said.contains("permission denied") {
        return Err(EngineError::Refused(NO_ACCESS));
    }
    if said.contains("daemon") || said.contains("connect") || said.contains("pipe") {
        return Err(EngineError::Refused(NOT_RUNNING));
    }
    Err(rewind_os_platform::PlatformError::Command {
        program: "docker".to_owned(),
        code: done.code,
        detail: done.stderr.trim().to_owned(),
    }
    .into())
}

/// What Docker keeps, and what of it can go.
pub fn report(task: &Task) -> Result<Report> {
    task.set_stage("Asking Docker what it keeps");
    let df = docker(&["system", "df", "--format", "{{json .}}"])?;
    let dangling = docker(&[
        "image",
        "ls",
        "--filter",
        "dangling=true",
        "--format",
        "{{json .}}",
    ])?;
    Ok(parse_report(&df, &dangling))
}

/// Removes the build cache and the images without a name, nothing else.
pub fn clean(task: &Task) -> Result<Cleaned> {
    task.set_stage("Removing Docker's build cache");
    let mut output = prune(&["builder", "prune", "--all", "--force"])?;
    if task.is_cancelled() {
        let bytes = parse_reclaimed(&output);
        return Ok(Cleaned { bytes, output });
    }
    task.set_stage("Removing images without a name");
    output.push_str(&prune(&["image", "prune", "--force"])?);
    let bytes = parse_reclaimed(&output);
    task.add(1, bytes);
    Ok(Cleaned { bytes, output })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_read_as_docker_writes_them() {
        assert_eq!(parse_size("0B"), Some(0));
        assert_eq!(parse_size("12.5kB"), Some(12_500));
        assert_eq!(parse_size("1.2GB (50%)"), Some(1_200_000_000));
        assert_eq!(parse_size("512.3MB"), Some(512_300_000));
        assert_eq!(parse_size("lots"), None);
        assert_eq!(parse_size(""), None);
    }

    #[test]
    fn the_report_counts_only_the_build_cache_and_nameless_images_as_reclaimable() {
        let df = r#"{"Active":"3","Reclaimable":"4GB (40%)","Size":"10GB","TotalCount":"12","Type":"Images"}
{"Active":"1","Reclaimable":"0B (0%)","Size":"20MB","TotalCount":"2","Type":"Containers"}
{"Active":"1","Reclaimable":"2GB (100%)","Size":"2GB","TotalCount":"3","Type":"Local Volumes"}
{"Active":"0","Reclaimable":"3.5GB","Size":"3.5GB","TotalCount":"40","Type":"Build Cache"}
"#;
        let dangling = r#"{"Repository":"<none>","Tag":"<none>","Size":"700MB"}
{"Repository":"<none>","Tag":"<none>","Size":"300MB"}
"#;
        let r = parse_report(df, dangling);
        assert_eq!(r.dangling_images, 2);
        assert_eq!(r.reclaimable(), 3_500_000_000 + 1_000_000_000);
        // Unused tagged images and volumes are reported by Docker as reclaimable, but stay.
        assert!(r.reclaimable() < r.build_cache + r.images + r.volumes);
    }

    #[test]
    fn what_docker_freed_is_read_from_its_output() {
        let out = "Deleted build cache objects:\nabc\n\nTotal reclaimed space: 3.5GB\nDeleted Images:\ndeleted: sha256:1\n\nTotal reclaimed space: 1GB\n";
        assert_eq!(parse_reclaimed(out), 4_500_000_000);
    }
}
