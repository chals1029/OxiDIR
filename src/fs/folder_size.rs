//! Cancellable, generation-tagged recursive folder size calculation.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES};
use windows::Win32::Storage::FileSystem::{
    FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};

use super::scanner::{is_dot_or_dotdot, FindGuard};
use super::{to_extended_path, FsErrorKind, FILE_ATTRIBUTE_DIRECTORY_BIT, FILE_ATTRIBUTE_REPARSE_POINT_BIT};

const WORKER_THREADS: usize = 2;
const CANCEL_CHECK_INTERVAL: u64 = 512;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const CANCELLED_MESSAGE: &str = "Cancelled";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderSizeSummary {
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub skipped_reparse_points: u64,
    pub skipped_errors: u64,
}

#[derive(Debug, Clone)]
pub enum FolderSizeEvent {
    /// Emitted at most once every 150ms for large trees.
    Progress {
        job_id: u64,
        generation: u64,
        path: PathBuf,
        bytes: u64,
        files: u64,
        dirs: u64,
    },
    Complete {
        job_id: u64,
        generation: u64,
        path: PathBuf,
        summary: FolderSizeSummary,
        elapsed_ms: u64,
    },
    Cancelled {
        job_id: u64,
        generation: u64,
        path: PathBuf,
    },
    Error {
        job_id: u64,
        generation: u64,
        path: PathBuf,
        kind: FsErrorKind,
        message: String,
    },
}

#[inline]
fn win32_code(e: &windows::core::Error) -> u32 {
    (e.code().0 as u32) & 0xFFFF
}

fn failure(code: u32, path: &Path) -> (FsErrorKind, String) {
    let kind = FsErrorKind::from_win32(code);
    let os = std::io::Error::from_raw_os_error(code as i32);
    (kind, format!("{}: {} ({})", kind.label(), path.display(), os))
}

/// `dir` must already be an extended-length path.
fn pattern_for(dir: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    while wide.len() > 4 && wide.last() == Some(&(b'\\' as u16)) {
        wide.pop();
    }
    wide.extend_from_slice(&[b'\\' as u16, b'*' as u16, 0]);
    wide
}

/// Blocking recursive size of `path`. Directory reparse points (junctions, symlinks) are counted in
/// `skipped_reparse_points` and never followed; unreadable subfolders are counted in
/// `skipped_errors`. Only a failure to open `path` itself is an error.
///
/// `on_progress(bytes, files, dirs)` fires at most every 150ms. When `cancel` becomes `true` the
/// walk stops within 512 entries and returns `Err((FsErrorKind::Other, "Cancelled"))`.
pub fn compute_folder_size_sync(
    path: &Path,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(u64, u64, u64),
) -> Result<FolderSizeSummary, (FsErrorKind, String)> {
    let is_cancelled = || cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    let cancelled = || (FsErrorKind::Other, CANCELLED_MESSAGE.to_string());

    let mut summary = FolderSizeSummary::default();
    let mut stack: Vec<PathBuf> = vec![to_extended_path(path)];
    let mut is_root = true;
    let mut seen: u64 = 0;
    let mut last_progress = Instant::now();
    let mut data = WIN32_FIND_DATAW::default();

    while let Some(dir) = stack.pop() {
        let root = std::mem::replace(&mut is_root, false);
        let pattern = pattern_for(&dir);
        // SAFETY: `pattern` is NUL-terminated and `data` is a valid WIN32_FIND_DATAW buffer.
        let handle = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let handle = match handle {
            Ok(h) => FindGuard(h),
            Err(e) => {
                let code = win32_code(&e);
                if !root {
                    summary.skipped_errors += 1;
                    continue;
                }
                // Empty drive roots have no `.`/`..` entries and report FILE_NOT_FOUND.
                if code == ERROR_FILE_NOT_FOUND.0 && path.is_dir() {
                    return Ok(summary);
                }
                return Err(failure(code, path));
            }
        };

        loop {
            let len = data.cFileName.iter().position(|&c| c == 0).unwrap_or(data.cFileName.len());
            let name16 = &data.cFileName[..len];
            if !name16.is_empty() && !is_dot_or_dotdot(name16) {
                let attrs = data.dwFileAttributes;
                if attrs & FILE_ATTRIBUTE_DIRECTORY_BIT != 0 {
                    if attrs & FILE_ATTRIBUTE_REPARSE_POINT_BIT != 0 {
                        summary.skipped_reparse_points += 1;
                    } else {
                        summary.dir_count += 1;
                        stack.push(dir.join(OsString::from_wide(name16)));
                    }
                } else {
                    summary.file_count += 1;
                    summary.total_bytes += ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64;
                }
            }

            seen += 1;
            if seen % CANCEL_CHECK_INTERVAL == 0 {
                if is_cancelled() {
                    return Err(cancelled());
                }
                if last_progress.elapsed() >= PROGRESS_INTERVAL {
                    on_progress(summary.total_bytes, summary.file_count, summary.dir_count);
                    last_progress = Instant::now();
                }
            }

            // SAFETY: valid open find handle and output buffer.
            if let Err(e) = unsafe { FindNextFileW(handle.0, &mut data) } {
                let code = win32_code(&e);
                if code == ERROR_NO_MORE_FILES.0 {
                    break;
                }
                if root {
                    return Err(failure(code, path));
                }
                summary.skipped_errors += 1;
                break;
            }
        }
    }

    if is_cancelled() {
        return Err(cancelled());
    }
    Ok(summary)
}

struct Job {
    job_id: u64,
    generation: u64,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
}

struct ActiveJob {
    job_id: u64,
    generation: u64,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Job>,
    active: Vec<ActiveJob>,
    shutdown: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Two background threads (`chalz-dirsize-0..1`) serving a FIFO queue. Every request ends with
/// exactly one `Complete`, `Cancelled` or `Error` event.
pub struct FolderSizeWorker {
    shared: Arc<Shared>,
    next_job_id: AtomicU64,
    tx: flume::Sender<FolderSizeEvent>,
    rx: flume::Receiver<FolderSizeEvent>,
    threads: Vec<JoinHandle<()>>,
}

impl FolderSizeWorker {
    pub fn spawn() -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
        });
        let (tx, rx) = flume::unbounded();
        let threads = (0..WORKER_THREADS)
            .map(|i| {
                let shared = shared.clone();
                let tx = tx.clone();
                std::thread::Builder::new()
                    .name(format!("chalz-dirsize-{i}"))
                    .spawn(move || worker_loop(&shared, &tx))
                    .expect("failed to spawn folder size thread")
            })
            .collect();
        FolderSizeWorker {
            shared,
            next_job_id: AtomicU64::new(1),
            tx,
            rx,
            threads,
        }
    }

    /// Queues a size calculation and returns its job id.
    pub fn request(&self, path: PathBuf, generation: u64) -> u64 {
        let job_id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        self.shared.lock().queue.push_back(Job {
            job_id,
            generation,
            path,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        self.shared.wake.notify_one();
        job_id
    }

    pub fn cancel_job(&self, job_id: u64) {
        self.cancel_where(|id, _| id == job_id);
    }

    pub fn cancel_generation(&self, generation: u64) {
        self.cancel_where(|_, g| g == generation);
    }

    pub fn cancel_all(&self) {
        self.cancel_where(|_, _| true);
    }

    pub fn events(&self) -> flume::Receiver<FolderSizeEvent> {
        self.rx.clone()
    }

    /// Queued matches are dropped with an immediate `Cancelled`; running matches are flagged and
    /// report `Cancelled` from their worker thread.
    fn cancel_where(&self, matches: impl Fn(u64, u64) -> bool) {
        let dropped: VecDeque<Job> = {
            let mut state = self.shared.lock();
            for active in state.active.iter().filter(|a| matches(a.job_id, a.generation)) {
                active.cancel.store(true, Ordering::Relaxed);
            }
            let (dropped, kept) = std::mem::take(&mut state.queue)
                .into_iter()
                .partition(|j| matches(j.job_id, j.generation));
            state.queue = kept;
            dropped
        };
        for job in dropped {
            let _ = self.tx.send(FolderSizeEvent::Cancelled {
                job_id: job.job_id,
                generation: job.generation,
                path: job.path,
            });
        }
    }
}

impl Drop for FolderSizeWorker {
    fn drop(&mut self) {
        {
            let mut state = self.shared.lock();
            state.shutdown = true;
            state.queue.clear();
            for active in &state.active {
                active.cancel.store(true, Ordering::Relaxed);
            }
        }
        self.shared.wake.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn worker_loop(shared: &Shared, tx: &flume::Sender<FolderSizeEvent>) {
    loop {
        let job = {
            let mut state = shared.lock();
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(job) = state.queue.pop_front() {
                    state.active.push(ActiveJob {
                        job_id: job.job_id,
                        generation: job.generation,
                        cancel: job.cancel.clone(),
                    });
                    break job;
                }
                state = shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        };

        let Job {
            job_id,
            generation,
            path,
            cancel,
        } = job;
        let start = Instant::now();
        let result = compute_folder_size_sync(&path, Some(&cancel), |bytes, files, dirs| {
            let _ = tx.send(FolderSizeEvent::Progress {
                job_id,
                generation,
                path: path.clone(),
                bytes,
                files,
                dirs,
            });
        });
        shared.lock().active.retain(|a| a.job_id != job_id);

        let event = if cancel.load(Ordering::Relaxed) {
            FolderSizeEvent::Cancelled { job_id, generation, path }
        } else {
            match result {
                Ok(summary) => FolderSizeEvent::Complete {
                    job_id,
                    generation,
                    path,
                    summary,
                    elapsed_ms: start.elapsed().as_millis() as u64,
                },
                Err((kind, message)) => FolderSizeEvent::Error {
                    job_id,
                    generation,
                    path,
                    kind,
                    message,
                },
            }
        };
        let _ = tx.send(event);
    }
}
