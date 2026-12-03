//! Recursive multi-threaded name search over `FindFirstFileExW`, streamed in batches.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use compact_str::CompactString;

use super::scanner::for_each_raw_entry;
use super::{
    compare_names, to_extended_path, FileEntry, IconCategory, FILE_ATTRIBUTE_DIRECTORY_BIT, FILE_ATTRIBUTE_HIDDEN_BIT,
    FILE_ATTRIBUTE_REPARSE_POINT_BIT,
};

pub const SEARCH_MAX_RESULTS: usize = 200;
pub const SEARCH_BATCH_SIZE: usize = 24;

const MIN_THREADS: usize = 2;
const MAX_THREADS: usize = 4;
const CANCEL_CHECK_INTERVAL: u64 = 512;
const FLUSH_INTERVAL: Duration = Duration::from_millis(100);
const IDLE_WAIT: Duration = Duration::from_millis(50);
const CANCELLED_MESSAGE: &str = "Cancelled";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: PathBuf,
    /// `\`-separated path relative to the search root.
    pub rel_path: CompactString,
    pub name: CompactString,
    pub size: u64,
    pub modified_filetime: u64,
    pub is_dir: bool,
    pub category: IconCategory,
    /// Higher is better: exact name > name prefix > name substring > parent-path match.
    pub score: u32,
}

#[derive(Debug, Clone)]
pub enum SearchEvent {
    /// New hits in discovery order (may be empty: progress only).
    Batch {
        generation: u64,
        hits: Vec<SearchHit>,
        scanned_dirs: u64,
        scanned_items: u64,
    },
    Complete {
        generation: u64,
        total_hits: usize,
        scanned_items: u64,
        truncated: bool,
        elapsed_ms: u64,
    },
    Cancelled {
        generation: u64,
    },
    Error {
        generation: u64,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct SearchSpec {
    pub root: PathBuf,
    /// Whitespace-separated tokens; every token must appear (case-insensitively) in the
    /// item's path relative to `root`.
    pub query: CompactString,
    pub show_hidden: bool,
    pub max_results: usize,
}

const TIER_EXACT: u32 = 4;
const TIER_PREFIX: u32 = 3;
const TIER_NAME: u32 = 2;
const TIER_PATH: u32 = 1;

struct Query {
    tokens: Vec<String>,
    full: String,
}

impl Query {
    fn new(query: &str) -> Self {
        let tokens: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let full = tokens.join(" ");
        Query { tokens, full }
    }

    fn score(&self, name_lower: &str, rel_lower: &str) -> Option<u32> {
        if !self.tokens.iter().all(|t| rel_lower.contains(t.as_str())) {
            return None;
        }
        let stem = match name_lower.rfind('.') {
            Some(dot) if dot > 0 => &name_lower[..dot],
            _ => name_lower,
        };
        let all_in_name = self.tokens.iter().all(|t| name_lower.contains(t.as_str()));
        let tier = if name_lower == self.full || stem == self.full {
            TIER_EXACT
        } else if all_in_name && name_lower.starts_with(self.tokens[0].as_str()) {
            TIER_PREFIX
        } else if all_in_name {
            TIER_NAME
        } else {
            TIER_PATH
        };
        let brevity = 200 - name_lower.chars().count().min(200) as u32;
        Some(tier * 1000 + brevity)
    }
}

#[derive(Default)]
struct WalkQueue {
    dirs: VecDeque<(PathBuf, CompactString)>,
    active: usize,
}

struct Walk<'a> {
    spec: &'a SearchSpec,
    query: &'a Query,
    queue: Mutex<WalkQueue>,
    wake: Condvar,
    stop: AtomicBool,
    scanned_dirs: AtomicU64,
    scanned_items: AtomicU64,
    is_cancelled: &'a (dyn Fn() -> bool + Sync),
}

impl Walk<'_> {
    fn lock(&self) -> MutexGuard<'_, WalkQueue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn halted(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || (self.is_cancelled)()
    }

    fn next_dir(&self) -> Option<(PathBuf, CompactString)> {
        let mut q = self.lock();
        loop {
            if self.halted() {
                return None;
            }
            if let Some(dir) = q.dirs.pop_front() {
                q.active += 1;
                return Some(dir);
            }
            if q.active == 0 {
                return None;
            }
            q = self.wake.wait_timeout(q, IDLE_WAIT).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn run_worker(&self, hits: &flume::Sender<SearchHit>) {
        while let Some((dir, rel)) = self.next_dir() {
            let mut subdirs = Vec::new();
            let mut seen = 0u64;
            // Unreadable subfolders are skipped; the root was validated up front.
            let _ = for_each_raw_entry(&dir, |e| {
                seen += 1;
                if seen % CANCEL_CHECK_INTERVAL == 0 && self.halted() {
                    return false;
                }
                if !self.spec.show_hidden && e.attributes & FILE_ATTRIBUTE_HIDDEN_BIT != 0 {
                    return true;
                }
                let name = String::from_utf16_lossy(e.name16);
                let rel_path: CompactString =
                    if rel.is_empty() { name.as_str().into() } else { compact_str::format_compact!("{rel}\\{name}") };
                let is_dir = e.attributes & FILE_ATTRIBUTE_DIRECTORY_BIT != 0;
                if let Some(score) = self.query.score(&name.to_lowercase(), &rel_path.to_lowercase()) {
                    let entry = FileEntry::from_win32(name.as_str().into(), e.attributes, e.size, e.modified_filetime);
                    let _ = hits.send(SearchHit {
                        path: self.spec.root.join(rel_path.as_str()),
                        rel_path: rel_path.clone(),
                        name: entry.name,
                        size: entry.size,
                        modified_filetime: e.modified_filetime,
                        is_dir,
                        category: entry.category,
                        score,
                    });
                }
                if is_dir && e.attributes & FILE_ATTRIBUTE_REPARSE_POINT_BIT == 0 {
                    subdirs.push((dir.join(OsString::from_wide(e.name16)), rel_path));
                }
                true
            });
            self.scanned_dirs.fetch_add(1, Ordering::Relaxed);
            self.scanned_items.fetch_add(seen, Ordering::Relaxed);
            let mut q = self.lock();
            q.dirs.extend(subdirs);
            q.active -= 1;
            drop(q);
            self.wake.notify_all();
        }
        self.wake.notify_all();
    }
}

/// Blocking recursive search. Junctions and symlinked folders are never descended into; hidden
/// items (and their subtrees) are skipped unless `spec.show_hidden`. Stops once more than
/// `spec.max_results` matches are found (`truncated = true`).
///
/// `on_batch(new_hits, scanned_dirs, scanned_items)` streams hits in discovery order. The
/// returned hits are sorted best-first. Returns `(hits, scanned_items, truncated)`, or
/// `Err("Cancelled")` when `cancel_check` reports a newer generation.
pub fn search_recursive_sync(
    spec: &SearchSpec,
    cancel_check: Option<(&AtomicU64, u64)>,
    mut on_batch: impl FnMut(&[SearchHit], u64, u64),
) -> Result<(Vec<SearchHit>, u64, bool), String> {
    let is_cancelled = || cancel_check.is_some_and(|(g, want)| g.load(Ordering::Relaxed) != want);
    let query = Query::new(&spec.query);
    if query.tokens.is_empty() {
        return Ok((Vec::new(), 0, false));
    }
    match std::fs::metadata(&spec.root) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(format!("Not a folder: {}", spec.root.display())),
        Err(e) => return Err(format!("{}: {e}", spec.root.display())),
    }

    let walk = Walk {
        spec,
        query: &query,
        queue: Mutex::new(WalkQueue::default()),
        wake: Condvar::new(),
        stop: AtomicBool::new(false),
        scanned_dirs: AtomicU64::new(0),
        scanned_items: AtomicU64::new(0),
        is_cancelled: &is_cancelled,
    };
    walk.lock().dirs.push_back((to_extended_path(&spec.root), CompactString::default()));
    let threads = std::thread::available_parallelism().map_or(MIN_THREADS, |n| n.get()).clamp(MIN_THREADS, MAX_THREADS);

    let mut hits: Vec<SearchHit> = Vec::new();
    let mut pending = 0usize;
    let mut truncated = false;
    let mut last_flush = Instant::now();
    let mut flush = |hits: &[SearchHit], pending: &mut usize, last_flush: &mut Instant| {
        on_batch(
            &hits[hits.len() - *pending..],
            walk.scanned_dirs.load(Ordering::Relaxed),
            walk.scanned_items.load(Ordering::Relaxed),
        );
        *pending = 0;
        *last_flush = Instant::now();
    };
    std::thread::scope(|s| {
        let (tx, rx) = flume::unbounded::<SearchHit>();
        for _ in 0..threads {
            let tx = tx.clone();
            let walk = &walk;
            s.spawn(move || walk.run_worker(&tx));
        }
        drop(tx);
        loop {
            match rx.recv_timeout(FLUSH_INTERVAL) {
                Ok(_) if hits.len() >= spec.max_results => {
                    truncated = true;
                    walk.stop.store(true, Ordering::Relaxed);
                }
                Ok(hit) => {
                    hits.push(hit);
                    pending += 1;
                    if pending >= SEARCH_BATCH_SIZE {
                        flush(&hits, &mut pending, &mut last_flush);
                    }
                }
                Err(flume::RecvTimeoutError::Timeout) => {}
                Err(flume::RecvTimeoutError::Disconnected) => break,
            }
            if last_flush.elapsed() >= FLUSH_INTERVAL && !is_cancelled() {
                flush(&hits, &mut pending, &mut last_flush);
            }
        }
    });
    if is_cancelled() {
        return Err(CANCELLED_MESSAGE.into());
    }
    if pending > 0 {
        flush(&hits, &mut pending, &mut last_flush);
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| compare_names(a.rel_path.as_bytes(), b.rel_path.as_bytes())));
    Ok((hits, walk.scanned_items.load(Ordering::Relaxed), truncated))
}

struct PendingSearch {
    generation: u64,
    spec: SearchSpec,
    tx: flume::Sender<SearchEvent>,
}

#[derive(Default)]
struct SearchSlot {
    pending: Option<PendingSearch>,
    shutdown: bool,
}

struct SearchShared {
    slot: Mutex<SearchSlot>,
    wake: Condvar,
}

impl SearchShared {
    fn lock(&self) -> MutexGuard<'_, SearchSlot> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Latest-wins search coordinator (`chalz-search`). A new `request` (or `cancel_current`)
/// supersedes the running search, which then ends with `Cancelled` on its own channel.
pub struct SearchWorker {
    active_gen: Arc<AtomicU64>,
    shared: Arc<SearchShared>,
    thread: Option<JoinHandle<()>>,
}

impl SearchWorker {
    pub fn spawn() -> Self {
        let active_gen = Arc::new(AtomicU64::new(0));
        let shared = Arc::new(SearchShared { slot: Mutex::new(SearchSlot::default()), wake: Condvar::new() });
        let worker_gen = active_gen.clone();
        let worker_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("chalz-search".into())
            .spawn(move || search_loop(&worker_shared, &worker_gen))
            .expect("failed to spawn search thread");
        SearchWorker { active_gen, shared, thread: Some(thread) }
    }

    pub fn cancel_current(&self) {
        self.active_gen.fetch_add(1, Ordering::Relaxed);
        if let Some(job) = self.shared.lock().pending.take() {
            let _ = job.tx.send(SearchEvent::Cancelled { generation: job.generation });
        }
    }

    pub fn request(&self, spec: SearchSpec) -> (u64, flume::Receiver<SearchEvent>) {
        let generation = self.active_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = flume::unbounded();
        let replaced = self.shared.lock().pending.replace(PendingSearch { generation, spec, tx });
        if let Some(job) = replaced {
            let _ = job.tx.send(SearchEvent::Cancelled { generation: job.generation });
        }
        self.shared.wake.notify_one();
        (generation, rx)
    }
}

impl Drop for SearchWorker {
    fn drop(&mut self) {
        {
            let mut slot = self.shared.lock();
            slot.shutdown = true;
            slot.pending = None;
        }
        self.active_gen.fetch_add(1, Ordering::Relaxed);
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn search_loop(shared: &SearchShared, active_gen: &AtomicU64) {
    loop {
        let job = {
            let mut slot = shared.lock();
            loop {
                if slot.shutdown {
                    return;
                }
                if let Some(job) = slot.pending.take() {
                    break job;
                }
                slot = shared.wake.wait(slot).unwrap_or_else(|e| e.into_inner());
            }
        };
        let PendingSearch { generation, spec, tx } = job;
        let start = Instant::now();
        let result = search_recursive_sync(&spec, Some((active_gen, generation)), |hits, scanned_dirs, scanned_items| {
            let _ = tx.send(SearchEvent::Batch { generation, hits: hits.to_vec(), scanned_dirs, scanned_items });
        });
        let event = match result {
            _ if active_gen.load(Ordering::Relaxed) != generation => SearchEvent::Cancelled { generation },
            Ok((hits, scanned_items, truncated)) => SearchEvent::Complete {
                generation,
                total_hits: hits.len(),
                scanned_items,
                truncated,
                elapsed_ms: start.elapsed().as_millis() as u64,
            },
            Err(message) => SearchEvent::Error { generation, message },
        };
        let _ = tx.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use std::path::Path;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    fn spec(root: &Path, query: &str, max_results: usize) -> SearchSpec {
        SearchSpec { root: root.to_path_buf(), query: query.into(), show_hidden: false, max_results }
    }

    #[test]
    fn test_search_multi_token_recursive_and_ranking() {
        let tmp = TempDir::new("search_tokens");
        let root = tmp.path();
        touch(&root.join("Report.txt"));
        touch(&root.join("docs").join("2024").join("annual_report_final.pdf"));
        touch(&root.join("docs").join("annual").join("summary.txt"));
        touch(&root.join("report_notes.md"));
        touch(&root.join("unrelated.txt"));

        let mut streamed = 0;
        let (hits, scanned, truncated) =
            search_recursive_sync(&spec(root, "REPORT", SEARCH_MAX_RESULTS), None, |batch, _, _| streamed += batch.len()).unwrap();
        assert!(!truncated);
        assert!(scanned >= 8);
        assert_eq!(streamed, hits.len());
        let names: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["Report.txt", "report_notes.md", "annual_report_final.pdf"], "exact > prefix > substring");
        assert_eq!(hits[2].rel_path, r"docs\2024\annual_report_final.pdf");
        assert_eq!(hits[2].path, root.join(r"docs\2024\annual_report_final.pdf"));
        assert_eq!(hits[2].category, IconCategory::Document);

        // Every token must match somewhere in the relative path; parent-only matches rank last.
        let (hits, _, _) = search_recursive_sync(&spec(root, "annual  txt", 10), None, |_, _, _| {}).unwrap();
        let rels: Vec<&str> = hits.iter().map(|h| h.rel_path.as_str()).collect();
        assert_eq!(rels, [r"docs\annual\summary.txt"]);
        assert!(hits[0].score < TIER_NAME * 1000);

        let (hits, _, _) = search_recursive_sync(&spec(root, "annual", 10), None, |_, _, _| {}).unwrap();
        assert!(hits.iter().any(|h| h.is_dir && h.name == "annual"));

        let (hits, _, _) = search_recursive_sync(&spec(root, "   ", 10), None, |_, _, _| {}).unwrap();
        assert!(hits.is_empty());
        assert!(search_recursive_sync(&spec(&root.join("missing"), "x", 10), None, |_, _, _| {}).is_err());
    }

    #[test]
    fn test_search_truncates_at_max_results() {
        let tmp = TempDir::new("search_trunc");
        for i in 0..40 {
            touch(&tmp.path().join(format!("sub{}", i % 4)).join(format!("match_{i}.log")));
        }
        let (hits, _, truncated) = search_recursive_sync(&spec(tmp.path(), "match", 7), None, |_, _, _| {}).unwrap();
        assert_eq!(hits.len(), 7);
        assert!(truncated);
        let (hits, _, truncated) = search_recursive_sync(&spec(tmp.path(), "match", 40), None, |_, _, _| {}).unwrap();
        assert_eq!(hits.len(), 40);
        assert!(!truncated);
    }

    #[test]
    fn test_search_junction_loop_terminates() {
        let tmp = TempDir::new("search_junction");
        let root = tmp.path();
        touch(&root.join("a").join("b").join("needle.txt"));
        let link = root.join("a").join("b").join("loop");
        let out = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(root).output().unwrap();
        assert!(out.status.success(), "mklink /J failed: {out:?}");

        let start = Instant::now();
        let (hits, _, truncated) = search_recursive_sync(&spec(root, "needle", 1000), None, |_, _, _| {}).unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(!truncated);
        assert_eq!(hits.len(), 1, "junction must not be followed: {hits:?}");
        let (hits, _, _) = search_recursive_sync(&spec(root, "loop", 1000), None, |_, _, _| {}).unwrap();
        assert_eq!(hits.len(), 1, "the junction itself is still listed");
        let _ = std::fs::remove_dir(&link);
    }

    #[test]
    fn test_search_worker_latest_wins_and_hidden() {
        let tmp = TempDir::new("search_worker");
        touch(&tmp.path().join("alpha.txt"));
        touch(&tmp.path().join(".hidden_dir").join("alpha_secret.txt"));
        let hidden_dir = tmp.path().join(".hidden_dir");
        let out = std::process::Command::new("attrib").arg("+H").arg(&hidden_dir).output().unwrap();
        assert!(out.status.success());

        let worker = SearchWorker::spawn();
        let (stale_gen, stale_rx) = worker.request(spec(tmp.path(), "alpha", 10));
        let (generation, rx) = worker.request(SearchSpec { show_hidden: true, ..spec(tmp.path(), "alpha", 10) });
        assert!(generation > stale_gen);
        let stale_last = stale_rx.iter().last().unwrap();
        assert!(matches!(stale_last, SearchEvent::Cancelled { generation } if generation == stale_gen), "{stale_last:?}");

        let mut batch_hits = 0;
        let mut complete = None;
        for event in rx.iter() {
            match event {
                SearchEvent::Batch { hits, .. } => batch_hits += hits.len(),
                SearchEvent::Complete { total_hits, truncated, .. } => {
                    complete = Some((total_hits, truncated));
                    break;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(complete, Some((2, false)), "show_hidden includes the hidden subtree");
        assert_eq!(batch_hits, 2);

        let (_, rx) = worker.request(spec(tmp.path(), "alpha", 10));
        let last = rx.iter().find(|e| !matches!(e, SearchEvent::Batch { .. })).unwrap();
        assert!(matches!(last, SearchEvent::Complete { total_hits: 1, .. }), "{last:?}");
        drop(worker);
    }
}
