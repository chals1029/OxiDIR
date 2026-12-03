//! Cancellable three-stage duplicate finder: size buckets, head/tail partial hash, full SHA-256.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use compact_str::CompactString;
use sha2::{Digest, Sha256};

use super::scanner::for_each_raw_entry;
use super::{
    compare_names, to_extended_path, FsErrorKind, FILE_ATTRIBUTE_DIRECTORY_BIT, FILE_ATTRIBUTE_HIDDEN_BIT,
    FILE_ATTRIBUTE_REPARSE_POINT_BIT,
};

const CHUNK_BYTES: usize = 64 * 1024;
const PARTIAL_BYTES: usize = 4096;
/// Files at or below this size are fully hashed directly (head + tail would cover them anyway).
const PARTIAL_HASH_MIN_SIZE: u64 = 2 * PARTIAL_BYTES as u64;
const WALK_PROGRESS_EVERY: u64 = 256;
const CANCEL_CHECK_INTERVAL: u64 = 512;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);
const CANCELLED_MESSAGE: &str = "Cancelled";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplicateStage {
    #[default]
    Walking,
    PartialHash,
    FullHash,
}

impl DuplicateStage {
    pub fn label(self) -> &'static str {
        match self {
            DuplicateStage::Walking => "Scanning files",
            DuplicateStage::PartialHash => "Comparing file samples",
            DuplicateStage::FullHash => "Verifying contents",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFileEntry {
    pub path: PathBuf,
    /// `\`-separated path relative to the scan root.
    pub rel_path: CompactString,
    pub name: CompactString,
    pub modified_filetime: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub sha256_hex: CompactString,
    pub file_size: u64,
    /// `file_size * (files.len() - 1)`: space freed by keeping a single copy.
    pub reclaimable_bytes: u64,
    /// Oldest first (the natural "original" to keep).
    pub files: Vec<DuplicateFileEntry>,
}

#[derive(Debug, Clone)]
pub enum DuplicateEvent {
    /// Throttled to ~20 Hz. `candidates_*` are 0 while `Walking`.
    Progress {
        stage: DuplicateStage,
        scanned_files: u64,
        candidates_done: u64,
        candidates_total: u64,
        current_path: CompactString,
    },
    /// `total_duplicate_files` counts redundant copies (every file in a group except one).
    Complete {
        groups: Vec<DuplicateGroup>,
        total_duplicate_files: usize,
        total_reclaimable_bytes: u64,
        scanned_files: u64,
        elapsed_ms: u64,
    },
    Cancelled,
    Error {
        message: String,
    },
}

fn hex(digest: &[u8]) -> CompactString {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = CompactString::with_capacity(digest.len() * 2);
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out
}

/// Streams the file through SHA-256 in 64 KB chunks; lowercase hex digest.
pub fn compute_sha256_sync(path: &Path, cancel: Option<&AtomicBool>) -> Result<CompactString, String> {
    let mut file = File::open(to_extended_path(path)).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(CANCELLED_MESSAGE.into());
        }
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(hex(&hasher.finalize()))
}

fn partial_hash(path: &Path) -> std::io::Result<[u8; 32]> {
    let mut file = File::open(to_extended_path(path))?;
    let mut buf = [0u8; PARTIAL_BYTES];
    let mut hasher = Sha256::new();
    file.read_exact(&mut buf)?;
    hasher.update(buf);
    file.seek(SeekFrom::End(-(PARTIAL_BYTES as i64)))?;
    file.read_exact(&mut buf)?;
    hasher.update(buf);
    Ok(hasher.finalize().into())
}

struct Candidate {
    entry: DuplicateFileEntry,
    size: u64,
}

fn walk_files(
    root: &Path,
    show_hidden: bool,
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(DuplicateStage, u64, u64, u64, &str),
) -> Result<(Vec<Candidate>, u64), String> {
    let mut files = Vec::new();
    let mut scanned = 0u64;
    let mut seen = 0u64;
    let mut cancelled = false;
    let mut stack: Vec<(PathBuf, CompactString)> = vec![(to_extended_path(root), CompactString::default())];
    let mut is_root = true;
    while let Some((dir, rel)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED_MESSAGE.into());
        }
        let listed = for_each_raw_entry(&dir, |e| {
            seen += 1;
            if seen % CANCEL_CHECK_INTERVAL == 0 && cancel.load(Ordering::Relaxed) {
                cancelled = true;
                return false;
            }
            if e.attributes & FILE_ATTRIBUTE_REPARSE_POINT_BIT != 0
                || (!show_hidden && e.attributes & FILE_ATTRIBUTE_HIDDEN_BIT != 0)
            {
                return true;
            }
            let name = String::from_utf16_lossy(e.name16);
            let rel_path: CompactString =
                if rel.is_empty() { name.as_str().into() } else { compact_str::format_compact!("{rel}\\{name}") };
            if e.attributes & FILE_ATTRIBUTE_DIRECTORY_BIT != 0 {
                stack.push((dir.join(OsString::from_wide(e.name16)), rel_path));
                return true;
            }
            scanned += 1;
            if scanned % WALK_PROGRESS_EVERY == 0 {
                on_progress(DuplicateStage::Walking, scanned, 0, 0, &rel_path);
            }
            if e.size > 0 {
                files.push(Candidate {
                    entry: DuplicateFileEntry {
                        path: root.join(rel_path.as_str()),
                        rel_path,
                        name: name.into(),
                        modified_filetime: e.modified_filetime,
                    },
                    size: e.size,
                });
            }
            true
        });
        if cancelled {
            return Err(CANCELLED_MESSAGE.into());
        }
        if let Err(code) = listed {
            if is_root {
                let kind = FsErrorKind::from_win32(code);
                let os = std::io::Error::from_raw_os_error(code as i32);
                return Err(format!("{}: {} ({os})", kind.label(), root.display()));
            }
        }
        is_root = false;
    }
    on_progress(DuplicateStage::Walking, scanned, 0, 0, "");
    Ok((files, scanned))
}

/// Groups `ids` by `key`, keeping only groups with at least two members.
fn regroup<K: std::hash::Hash + Eq>(groups: impl IntoIterator<Item = (K, usize)>) -> Vec<Vec<usize>> {
    let mut map: HashMap<K, Vec<usize>> = HashMap::new();
    for (key, id) in groups {
        map.entry(key).or_default().push(id);
    }
    map.into_values().filter(|g| g.len() >= 2).collect()
}

/// Blocking duplicate search under `root`. Zero-byte files and all reparse points are ignored;
/// unreadable files are silently dropped from consideration. Groups are sorted by
/// `reclaimable_bytes` (largest first).
///
/// `on_progress(stage, scanned_files, candidates_done, candidates_total, current_rel_path)`.
pub fn find_duplicates_sync(
    root: &Path,
    show_hidden: bool,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(DuplicateStage, u64, u64, u64, &str),
) -> Result<Vec<DuplicateGroup>, String> {
    let is_cancelled = || cancel.load(Ordering::Relaxed);
    let (files, scanned) = walk_files(root, show_hidden, cancel, &mut on_progress)?;

    let size_groups = regroup(files.iter().enumerate().map(|(i, f)| (f.size, i)));

    let (needs_partial, small): (Vec<Vec<usize>>, Vec<Vec<usize>>) =
        size_groups.into_iter().partition(|g| files[g[0]].size > PARTIAL_HASH_MIN_SIZE);
    let partial_total: u64 = needs_partial.iter().map(|g| g.len() as u64).sum();
    let mut partial_done = 0u64;
    let mut candidates = small;
    for group in needs_partial {
        let mut keyed = Vec::with_capacity(group.len());
        for id in group {
            if is_cancelled() {
                return Err(CANCELLED_MESSAGE.into());
            }
            on_progress(DuplicateStage::PartialHash, scanned, partial_done, partial_total, &files[id].entry.rel_path);
            if let Ok(digest) = partial_hash(&files[id].entry.path) {
                keyed.push((digest, id));
            }
            partial_done += 1;
        }
        candidates.extend(regroup(keyed));
    }

    let full_total: u64 = candidates.iter().map(|g| g.len() as u64).sum();
    let mut full_done = 0u64;
    let mut groups = Vec::new();
    for group in candidates {
        let mut keyed = Vec::with_capacity(group.len());
        for id in group {
            on_progress(DuplicateStage::FullHash, scanned, full_done, full_total, &files[id].entry.rel_path);
            match compute_sha256_sync(&files[id].entry.path, Some(cancel)) {
                Ok(digest) => keyed.push((digest, id)),
                Err(_) if is_cancelled() => return Err(CANCELLED_MESSAGE.into()),
                Err(_) => {}
            }
            full_done += 1;
        }
        let mut by_hash: HashMap<CompactString, Vec<usize>> = HashMap::new();
        for (digest, id) in keyed {
            by_hash.entry(digest).or_default().push(id);
        }
        for (sha256_hex, ids) in by_hash.into_iter().filter(|(_, ids)| ids.len() >= 2) {
            let file_size = files[ids[0]].size;
            let mut entries: Vec<DuplicateFileEntry> = ids.iter().map(|&id| files[id].entry.clone()).collect();
            entries.sort_by(|a, b| {
                a.modified_filetime
                    .cmp(&b.modified_filetime)
                    .then_with(|| compare_names(a.rel_path.as_bytes(), b.rel_path.as_bytes()))
            });
            groups.push(DuplicateGroup {
                sha256_hex,
                file_size,
                reclaimable_bytes: file_size * (entries.len() as u64 - 1),
                files: entries,
            });
        }
    }
    on_progress(DuplicateStage::FullHash, scanned, full_done, full_total, "");
    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| b.file_size.cmp(&a.file_size))
            .then_with(|| a.sha256_hex.cmp(&b.sha256_hex))
    });
    Ok(groups)
}

/// Background `find_duplicates_sync`; ends with exactly one `Complete`, `Cancelled` or `Error`.
pub fn find_duplicates_async(root: PathBuf, show_hidden: bool, cancel: Arc<AtomicBool>) -> flume::Receiver<DuplicateEvent> {
    let (tx, rx) = flume::unbounded();
    std::thread::Builder::new()
        .name("chalz-duplicates".into())
        .spawn(move || {
            let start = Instant::now();
            let mut last_emit: Option<Instant> = None;
            let mut scanned_files = 0u64;
            let result = find_duplicates_sync(&root, show_hidden, &cancel, |stage, scanned, done, total, current| {
                scanned_files = scanned;
                let now = Instant::now();
                if last_emit.is_some_and(|t| now.duration_since(t) < PROGRESS_INTERVAL) {
                    return;
                }
                last_emit = Some(now);
                let _ = tx.send(DuplicateEvent::Progress {
                    stage,
                    scanned_files: scanned,
                    candidates_done: done,
                    candidates_total: total,
                    current_path: current.into(),
                });
            });
            let event = match result {
                _ if cancel.load(Ordering::Relaxed) => DuplicateEvent::Cancelled,
                Ok(groups) => DuplicateEvent::Complete {
                    total_duplicate_files: groups.iter().map(|g| g.files.len() - 1).sum(),
                    total_reclaimable_bytes: groups.iter().map(|g| g.reclaimable_bytes).sum(),
                    groups,
                    scanned_files,
                    elapsed_ms: start.elapsed().as_millis() as u64,
                },
                Err(message) => DuplicateEvent::Error { message },
            };
            let _ = tx.send(event);
        })
        .expect("failed to spawn duplicate finder thread");
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use std::time::SystemTime;

    fn write(path: &Path, bytes: &[u8], age_secs: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age_secs)).unwrap();
    }

    #[test]
    fn test_sha256_abc_vector() {
        let tmp = TempDir::new("dup_sha");
        let path = tmp.path().join("abc.txt");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            compute_sha256_sync(&path, None).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            compute_sha256_sync(&path, Some(&AtomicBool::new(true))).unwrap_err(),
            CANCELLED_MESSAGE
        );
        assert!(compute_sha256_sync(&tmp.path().join("missing"), None).is_err());
    }

    #[test]
    fn test_find_duplicates_three_stages() {
        let tmp = TempDir::new("dup_pipeline");
        let root = tmp.path();
        // Zero-byte files are never duplicates.
        write(&root.join("empty1.txt"), b"", 0);
        write(&root.join("sub").join("empty2.txt"), b"", 0);
        // Unique size.
        write(&root.join("unique.bin"), &[7u8; 5000], 0);
        // 24 KB with identical 4 KB head and tail but different middles: rejected at full hash.
        let mut tricky_a = vec![1u8; 24 * 1024];
        let mut tricky_b = tricky_a.clone();
        tricky_a[12_000] = 0xAA;
        tricky_b[12_000] = 0xBB;
        write(&root.join("tricky_a.dat"), &tricky_a, 0);
        write(&root.join("nested").join("tricky_b.dat"), &tricky_b, 0);
        // Same size, different head: rejected at partial hash.
        let mut head_diff = vec![1u8; 24 * 1024];
        head_diff[0] = 9;
        write(&root.join("head_diff.dat"), &head_diff, 0);
        // True duplicates across subfolders (large) with distinct ages.
        let big: Vec<u8> = (0..50_000u32).map(|i| (i * 31 % 256) as u8).collect();
        write(&root.join("photos").join("copy.jpg"), &big, 100);
        write(&root.join("backup").join("2023").join("original.jpg"), &big, 10_000);
        write(&root.join("z_latest.jpg"), &big, 1);
        // Small true duplicates skip the partial stage.
        write(&root.join("a.txt"), b"same small", 50);
        write(&root.join("docs").join("b.txt"), b"same small", 500);

        let mut stages = Vec::new();
        let groups = find_duplicates_sync(root, false, &AtomicBool::new(false), |stage, _, _, _, _| {
            if stages.last() != Some(&stage) {
                stages.push(stage);
            }
        })
        .unwrap();
        assert_eq!(stages, [DuplicateStage::Walking, DuplicateStage::PartialHash, DuplicateStage::FullHash]);
        assert_eq!(groups.len(), 2, "{groups:#?}");

        let large = &groups[0];
        assert_eq!(large.file_size, big.len() as u64);
        assert_eq!(large.reclaimable_bytes, 2 * big.len() as u64);
        let rels: Vec<&str> = large.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(rels, [r"backup\2023\original.jpg", r"photos\copy.jpg", "z_latest.jpg"], "oldest first");
        assert_eq!(large.sha256_hex, compute_sha256_sync(&root.join("z_latest.jpg"), None).unwrap());
        assert_eq!(large.files[0].path, root.join(r"backup\2023\original.jpg"));

        let small = &groups[1];
        let rels: Vec<&str> = small.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(rels, [r"docs\b.txt", "a.txt"]);
        assert_eq!(small.reclaimable_bytes, 10);

        let events: Vec<_> = find_duplicates_async(root.to_path_buf(), false, Arc::new(AtomicBool::new(false))).iter().collect();
        match events.last() {
            Some(DuplicateEvent::Complete { groups, total_duplicate_files, total_reclaimable_bytes, scanned_files, .. }) => {
                assert_eq!(groups.len(), 2);
                assert_eq!(*total_duplicate_files, 3);
                assert_eq!(*total_reclaimable_bytes, 2 * big.len() as u64 + 10);
                assert_eq!(*scanned_files, 11);
            }
            other => panic!("unexpected {other:?}"),
        }

        let events: Vec<_> = find_duplicates_async(root.to_path_buf(), false, Arc::new(AtomicBool::new(true))).iter().collect();
        assert!(matches!(events.last(), Some(DuplicateEvent::Cancelled)));
        assert!(find_duplicates_sync(&root.join("missing"), false, &AtomicBool::new(false), |_, _, _, _, _| {}).is_err());
    }
}
