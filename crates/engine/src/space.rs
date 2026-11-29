//! Free space over time. Each time the system overview is read, the free space of every fixed
//! drive is kept, one sample a day, in the app's own data folder
//! (`rewind-os/free-space.json`). From the last weeks of samples comes the pace at which a
//! drive fills up, and when it would be full at that pace.
//!
//! Only sizes are kept, nothing about files. Losing the record only loses the trend.

use crate::history::APP_FOLDER;
use crate::system::Drive;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Samples older than this are dropped.
const KEPT_DAYS: i64 = 400;
/// The trend looks at this many days back.
const TREND_DAYS: i64 = 90;
/// Fewer days of samples than this say too little about a pace.
const MIN_SPAN_DAYS: i64 = 14;
const MIN_SAMPLES: usize = 4;
/// Further away than this, "when it fills up" means nothing.
const MAX_FULL_DAYS: f64 = 3650.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub at: DateTime<Utc>,
    pub total: u64,
    pub free: u64,
}

/// How a drive's free space moves.
#[derive(Debug, Clone, Serialize)]
pub struct Trend {
    pub mount: PathBuf,
    /// Change of the free space per day, in bytes: below zero the drive fills up.
    pub per_day: i64,
    /// Days until it is full at this pace, when it fills up at all.
    pub full_in_days: Option<u64>,
    /// Days the samples cover.
    pub days: u64,
}

impl Trend {
    /// Free space lost a week, when the drive fills up noticeably (100 MB a week or more).
    pub fn weekly_loss(&self) -> Option<u64> {
        (self.per_day < 0)
            .then(|| self.per_day.unsigned_abs().saturating_mul(7))
            .filter(|bytes| *bytes >= 100 * 1024 * 1024)
    }

    /// Weeks until it is full at this pace, when that is within a year.
    pub fn full_in_weeks(&self) -> Option<u64> {
        self.full_in_days
            .filter(|days| *days <= 365)
            .map(|days| days.div_ceil(7).max(1))
    }
}

/// Every drive's samples, by mount point.
pub type Record = BTreeMap<String, Vec<Sample>>;

/// Where the record is kept.
pub fn file() -> Option<PathBuf> {
    rewind_os_platform::paths::Known::Data
        .path()
        .map(|data| data.join(APP_FOLDER).join("free-space.json"))
}

/// Adds today's sample of each fixed drive: a later sample the same day replaces the earlier
/// one, and samples older than a little over a year go.
pub fn add(record: &mut Record, drives: &[Drive], now: DateTime<Utc>) {
    for d in drives.iter().filter(|d| !d.removable && d.total > 0) {
        let samples = record.entry(d.mount.display().to_string()).or_default();
        samples.retain(|s| s.at.date_naive() != now.date_naive());
        samples.push(Sample {
            at: now,
            total: d.total,
            free: d.available,
        });
        samples.sort_by_key(|s| s.at);
    }
    let oldest = now - Duration::days(KEPT_DAYS);
    for samples in record.values_mut() {
        samples.retain(|s| s.at >= oldest);
    }
    record.retain(|_, samples| !samples.is_empty());
}

/// The pace of the last weeks: the straight line that fits the samples best. `None` while
/// the samples cover too little time, or the drive changed size (another drive at that mount).
pub fn trend(samples: &[Sample], now: DateTime<Utc>) -> Option<(i64, Option<u64>, u64)> {
    let since = now - Duration::days(TREND_DAYS);
    let recent: Vec<&Sample> = samples.iter().filter(|s| s.at >= since).collect();
    let last = recent.last()?;
    let first = recent.first()?;
    let recent: Vec<&Sample> = recent
        .iter()
        .copied()
        .filter(|s| s.total == last.total)
        .collect();
    let span = (last.at - first.at).num_days();
    if recent.len() < MIN_SAMPLES || span < MIN_SPAN_DAYS {
        return None;
    }
    let days = |s: &Sample| (s.at - first.at).num_seconds() as f64 / 86_400.0;
    let n = recent.len() as f64;
    let mean_x = recent.iter().map(|s| days(s)).sum::<f64>() / n;
    let mean_y = recent.iter().map(|s| s.free as f64).sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for s in &recent {
        let dx = days(s) - mean_x;
        num += dx * (s.free as f64 - mean_y);
        den += dx * dx;
    }
    if den <= 0.0 {
        return None;
    }
    let per_day = num / den;
    let full_in_days = (per_day < 0.0)
        .then(|| last.free as f64 / -per_day)
        .filter(|d| *d <= MAX_FULL_DAYS)
        .map(|d| d.round() as u64);
    Some((per_day.round() as i64, full_in_days, span.max(0) as u64))
}

fn read(path: &Path) -> Record {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Keeps today's sample of `drives` and returns how each one's free space moves. Failing to
/// keep the record only leaves the trend out.
pub fn observe(drives: &[Drive]) -> Vec<Trend> {
    let now = Utc::now();
    let Some(path) = file() else {
        return Vec::new();
    };
    let mut record = read(&path);
    add(&mut record, drives, now);
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_ok()
        && let Ok(json) = serde_json::to_vec(&record)
    {
        // Written whole next to it, then moved over, so a crash never leaves half a file.
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, json).is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }
    drives
        .iter()
        .filter_map(|d| {
            let samples = record.get(&d.mount.display().to_string())?;
            let (per_day, full_in_days, days) = trend(samples, now)?;
            Some(Trend {
                mount: d.mount.clone(),
                per_day,
                full_in_days,
                days,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    fn at(days: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default() + Duration::days(days)
    }

    fn samples(free: &[(i64, u64)]) -> Vec<Sample> {
        free.iter()
            .map(|&(day, gb)| Sample {
                at: at(day),
                total: 500 * GB,
                free: gb * GB,
            })
            .collect()
    }

    #[test]
    fn a_drive_losing_a_gigabyte_a_day_fills_up_when_its_free_space_runs_out() {
        let s = samples(&[(0, 60), (10, 50), (20, 40), (30, 30)]);
        let (per_day, full, days) = trend(&s, at(30)).unwrap_or_default();
        assert!(per_day < 0);
        assert_eq!(full, Some(30));
        assert_eq!(days, 30);
    }

    #[test]
    fn a_drive_that_frees_space_never_fills_up() {
        let s = samples(&[(0, 30), (10, 40), (20, 50), (30, 60)]);
        let (per_day, full, _) = trend(&s, at(30)).unwrap_or_default();
        assert!(per_day > 0);
        assert_eq!(full, None);
    }

    #[test]
    fn too_few_days_or_samples_give_no_pace() {
        assert!(trend(&samples(&[(0, 60), (3, 50), (6, 40), (9, 30)]), at(9)).is_none());
        assert!(trend(&samples(&[(0, 60), (30, 30)]), at(30)).is_none());
    }

    #[test]
    fn samples_older_than_the_trend_window_do_not_count() {
        // Months ago it filled up fast; lately it holds steady.
        let s = samples(&[
            (0, 200),
            (20, 100),
            (100, 50),
            (110, 50),
            (120, 50),
            (130, 50),
        ]);
        let (per_day, full, _) = trend(&s, at(130)).unwrap_or_default();
        assert_eq!((per_day, full), (0, None));
    }

    #[test]
    fn one_sample_a_day_is_kept_and_old_ones_go() {
        let drive = |free| Drive {
            mount: PathBuf::from("C:\\"),
            label: String::new(),
            file_system: String::new(),
            kind: crate::system::DriveKind::Ssd,
            removable: false,
            total: 500 * GB,
            available: free,
        };
        let mut record = Record::new();
        add(&mut record, &[drive(10)], at(0));
        add(&mut record, &[drive(20)], at(0) + Duration::hours(1));
        add(&mut record, &[drive(30)], at(1));
        let kept = record.values().next().cloned().unwrap_or_default();
        assert_eq!(kept.iter().map(|s| s.free).collect::<Vec<_>>(), [20, 30]);
        add(&mut record, &[drive(40)], at(KEPT_DAYS + 1));
        let kept = record.values().next().cloned().unwrap_or_default();
        assert!(kept.iter().all(|s| s.at > at(0)));
    }
}
