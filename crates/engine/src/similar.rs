//! Photos that look alike: bursts, edited or resized copies of one picture. Each JPEG or PNG is
//! shrunk to 9 × 8 grey pixels and described by 64 bits, one per pair of neighbours (lighter
//! or not: a "difference hash"). Pictures whose descriptions differ in only a few bits look
//! alike to the eye, whatever their size or compression; any two of a set are linked through
//! such neighbours.
//!
//! Similar photos are never chosen for the person: unlike identical files, which one to keep
//! is a matter of taste. Removing still goes through the recycle bin and keeps one of each set.

use crate::Task;
use crate::duplicates::{Copy, DuplicateSet};
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// Bits two descriptions may differ by and still look alike.
const NEAR: u32 = 6;
/// More photos than this are not compared with each other (a few seconds already).
pub const MOST: usize = 50_000;
/// Photos larger than this are not decoded: no camera writes them, and decoding takes memory.
const LARGEST: u64 = 200 * 1024 * 1024;

/// Whether `path` names a photo this can compare (JPEG or PNG).
pub fn is_photo(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["jpg", "jpeg", "png"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// The difference hash of 9 × 8 grey pixels, row by row: bit set where a pixel is lighter than
/// its right-hand neighbour.
pub fn difference_hash(grey: &[u8]) -> Option<u64> {
    if grey.len() != 72 {
        return None;
    }
    let mut hash = 0u64;
    for row in grey.as_chunks::<9>().0 {
        for pair in row.windows(2) {
            hash <<= 1;
            if let [left, right] = pair
                && left > right
            {
                hash |= 1;
            }
        }
    }
    Some(hash)
}

/// Whether two descriptions look alike.
pub fn near(a: u64, b: u64) -> bool {
    (a ^ b).count_ones() <= NEAR
}

/// Groups of indexes into `hashes` linked by `near` pairs, each of two or more.
pub fn groups(hashes: &[u64]) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..hashes.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while let Some(&p) = parent.get(i) {
            if p == i {
                break;
            }
            // Halve the path as it is walked.
            let grand = parent.get(p).copied().unwrap_or(p);
            if let Some(slot) = parent.get_mut(i) {
                *slot = grand;
            }
            i = grand;
        }
        i
    }
    let pairs: Vec<(usize, usize)> = (0..hashes.len())
        .into_par_iter()
        .flat_map_iter(|i| {
            let a = hashes.get(i).copied().unwrap_or(0);
            hashes
                .iter()
                .enumerate()
                .skip(i + 1)
                .filter(move |(_, b)| near(a, **b))
                .map(move |(j, _)| (i, j))
        })
        .collect();
    for (i, j) in pairs {
        let (a, b) = (root(&mut parent, i), root(&mut parent, j));
        if a != b
            && let Some(slot) = parent.get_mut(a.max(b))
        {
            *slot = a.min(b);
        }
    }
    let mut by_root: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..hashes.len() {
        let r = root(&mut parent, i);
        by_root.entry(r).or_default().push(i);
    }
    by_root.into_values().filter(|g| g.len() > 1).collect()
}

/// A photo's description and its size in pixels, or `None` when it cannot be decoded.
fn describe(path: &Path) -> Option<(u64, (u32, u32))> {
    let picture = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let pixels = (picture.width(), picture.height());
    let grey = picture
        .resize_exact(9, 8, image::imageops::FilterType::Triangle)
        .into_luma8();
    difference_hash(grey.as_raw()).map(|hash| (hash, pixels))
}

/// The sets of photos that look alike among `photos` (path, size, modified), largest first in
/// each set and sets with the most to free first. Also returns how many could not be decoded.
pub fn sets(
    photos: Vec<(PathBuf, u64, Option<DateTime<Utc>>)>,
    task: &Task,
) -> (Vec<DuplicateSet>, u64) {
    let mut photos = photos;
    photos.retain(|(_, bytes, _)| *bytes <= LARGEST);
    photos.truncate(MOST);
    let described: Vec<Option<(u64, (u32, u32))>> = photos
        .par_iter()
        .map(|(path, bytes, _)| {
            if task.is_cancelled() {
                return None;
            }
            let found = describe(path);
            task.add(1, *bytes);
            found
        })
        .collect();
    if task.is_cancelled() {
        return (Vec::new(), 0);
    }
    let mut failed = 0;
    let mut kept = Vec::new();
    let mut hashes = Vec::new();
    for (photo, found) in photos.into_iter().zip(described) {
        match found {
            Some((hash, pixels)) => {
                hashes.push(hash);
                kept.push((photo, pixels));
            }
            None => failed += 1,
        }
    }
    let mut sets: Vec<DuplicateSet> = groups(&hashes)
        .into_iter()
        .map(|members| {
            let mut copies: Vec<Copy> = members
                .into_iter()
                .filter_map(|i| kept.get(i))
                .map(|((path, bytes, modified), pixels)| Copy {
                    path: path.clone(),
                    modified: *modified,
                    bytes: *bytes,
                    pixels: Some(*pixels),
                })
                .collect();
            copies.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
            DuplicateSet {
                bytes: copies.first().map_or(0, |c| c.bytes),
                copies,
                similar: true,
            }
        })
        .collect();
    sets.sort_by_key(|s| std::cmp::Reverse(s.reclaimable()));
    (sets, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 9 × 8 grey picture: a soft slope from left to right, darker towards the bottom.
    fn slope(shift: i32) -> Vec<u8> {
        (0..8)
            .flat_map(|y| {
                (0..9).map(move |x| {
                    let v = 200 - x * 18 - y * 4 + shift;
                    u8::try_from(v.clamp(0, 255)).unwrap_or(0)
                })
            })
            .collect()
    }

    #[test]
    fn a_lighter_copy_looks_alike_and_a_mirrored_picture_does_not() {
        let original = difference_hash(&slope(0));
        // The same picture a little lighter: every neighbour keeps its order.
        let lighter = difference_hash(&slope(20));
        assert!(original.zip(lighter).is_some_and(|(a, b)| near(a, b)));
        // The same picture mirrored: every neighbour is the other way round.
        let mirrored: Vec<u8> = slope(0)
            .as_chunks::<9>()
            .0
            .iter()
            .flat_map(|row| row.iter().rev().copied().collect::<Vec<_>>())
            .collect();
        let mirrored = difference_hash(&mirrored);
        assert!(original.zip(mirrored).is_some_and(|(a, b)| !near(a, b)));
        assert_eq!(difference_hash(&[0; 10]), None);
    }

    #[test]
    fn photos_are_grouped_through_their_neighbours_and_a_lone_one_is_left_out() {
        let a = 0u64;
        let b = 0b111; // three bits from a
        let c = 0b111_111; // three bits from b, six from a
        let far = u64::MAX;
        let found = groups(&[a, far, b, c]);
        assert_eq!(found, vec![vec![0, 2, 3]]);
        assert!(groups(&[a, far]).is_empty());
    }

    #[test]
    fn only_jpeg_and_png_files_are_compared() {
        assert!(is_photo(Path::new("IMG_0001.JPG")));
        assert!(is_photo(Path::new("scan.png")));
        assert!(!is_photo(Path::new("IMG_0001.HEIC")));
        assert!(!is_photo(Path::new("notes.txt")));
    }
}
