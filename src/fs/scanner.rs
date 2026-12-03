//! Off-thread Win32 directory scanner with generation-based cancellation.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use compact_str::CompactString;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    FIND_FIRST_EX_LARGE_FETCH, WIN32_FIND_DATAW,
};

use super::{FileEntry, FsErrorKind};

const CANCEL_CHECK_INTERVAL: usize = 1024;
const PROGRESS_INTERVAL: usize = 16_384;
const PROGRESS_MIN_ELAPSED_MS: u128 = 80;

#[derive(Debug, Clone)]
pub enum ScanEvent {
    Progress {
        generation: u64,
        scanned: usize,
    },
    Complete {
        generation: u64,
        path: PathBuf,
        entries: Arc<Vec<FileEntry>>,
        elapsed_ms: u64,
    },
    Error {
        generation: u64,
        path: PathBuf,
        kind: FsErrorKind,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub enum ScanError {
    Cancelled,
    Failed { kind: FsErrorKind, message: String },
}

/// Starts background scans. A new `scan` (or `cancel_current`) supersedes the previous one;
/// superseded scans stop within 1,024 entries and drop their channel without a `Complete`.
#[derive(Debug, Clone, Default)]
pub struct ScannerHandle {
    active_gen: Arc<AtomicU64>,
}

impl ScannerHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_generation(&self) -> u64 {
        self.active_gen.load(Ordering::Relaxed)
    }

    pub fn scan(&self, path: PathBuf) -> (u64, flume::Receiver<ScanEvent>) {
        let generation = self.active_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = flume::unbounded();
        let active_gen = self.active_gen.clone();
        std::thread::Builder::new()
            .name("chalz-scan".into())
            .spawn(move || {
                let start = Instant::now();
                let result = scan_dir_sync(&path, Some((&active_gen, generation)), |scanned| {
                    let _ = tx.send(ScanEvent::Progress { generation, scanned });
                });
                let event = match result {
                    Ok(entries) => ScanEvent::Complete {
                        generation,
                        path,
                        entries: Arc::new(entries),
                        elapsed_ms: start.elapsed().as_millis() as u64,
                    },
                    Err(ScanError::Cancelled) => return,
                    Err(ScanError::Failed { kind, message }) => ScanEvent::Error {
                        generation,
                        path,
                        kind,
                        message,
                    },
                };
                if active_gen.load(Ordering::Relaxed) == generation {
                    let _ = tx.send(event);
                }
            })
            .expect("failed to spawn scanner thread");
        (generation, rx)
    }

    pub fn cancel_current(&self) {
        self.active_gen.fetch_add(1, Ordering::Relaxed);
    }
}

/// Converts any absolute/relative Windows path into an extended-length (`\\?\`) path.
pub fn to_extended_path(path: &Path) -> PathBuf {
    let raw = path.as_os_str().to_string_lossy();
    if raw.starts_with(r"\\?\") {
        return path.to_path_buf();
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let abs = absolute.as_os_str().to_string_lossy().replace('/', "\\");
    if let Some(rest) = abs.strip_prefix(r"\\?\") {
        return PathBuf::from(format!(r"\\?\{rest}"));
    }
    if let Some(unc) = abs.strip_prefix(r"\\.\") {
        return PathBuf::from(format!(r"\\.\{unc}"));
    }
    if let Some(unc) = abs.strip_prefix(r"\\") {
        return PathBuf::from(format!(r"\\?\UNC\{unc}"));
    }
    PathBuf::from(format!(r"\\?\{abs}"))
}

fn search_pattern(path: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = to_extended_path(path).as_os_str().encode_wide().collect();
    while wide.len() > 4 && wide.last() == Some(&(b'\\' as u16)) {
        wide.pop();
    }
    wide.extend_from_slice(&[b'\\' as u16, b'*' as u16, 0]);
    wide
}

pub(super) struct FindGuard(pub(super) HANDLE);

impl Drop for FindGuard {
    fn drop(&mut self) {
        // SAFETY: handle came from a successful FindFirstFileExW and is closed exactly once.
        unsafe {
            let _ = FindClose(self.0);
        }
    }
}

#[inline]
pub(super) fn is_dot_or_dotdot(name: &[u16]) -> bool {
    const DOT: u16 = b'.' as u16;
    matches!(name, [DOT] | [DOT, DOT])
}

#[inline]
fn entry_from_find_data(data: &WIN32_FIND_DATAW) -> Option<FileEntry> {
    let len = data.cFileName.iter().position(|&c| c == 0).unwrap_or(data.cFileName.len());
    let name16 = &data.cFileName[..len];
    if name16.is_empty() || is_dot_or_dotdot(name16) {
        return None;
    }
    let name = CompactString::from_utf16_lossy(name16);
    let size = ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64;
    let modified = ((data.ftLastWriteTime.dwHighDateTime as u64) << 32)
        | data.ftLastWriteTime.dwLowDateTime as u64;
    Some(FileEntry::from_win32(name, data.dwFileAttributes, size, modified))
}

/// One raw `FindFirstFileExW` row (never `.` / `..`).
pub(super) struct RawFindEntry<'a> {
    pub name16: &'a [u16],
    pub attributes: u32,
    pub size: u64,
    pub modified_filetime: u64,
}

/// Lists `dir` with `FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`. `visit` returns `false` to
/// stop early. Errors are raw Win32 codes; an empty drive root is `Ok`.
pub(super) fn for_each_raw_entry(
    dir: &Path,
    mut visit: impl FnMut(&RawFindEntry<'_>) -> bool,
) -> Result<(), u32> {
    let pattern = search_pattern(dir);
    let mut data = WIN32_FIND_DATAW::default();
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
            let code = (e.code().0 as u32) & 0xFFFF;
            if code == ERROR_FILE_NOT_FOUND.0 && dir.is_dir() {
                return Ok(());
            }
            return Err(code);
        }
    };
    loop {
        let len = data.cFileName.iter().position(|&c| c == 0).unwrap_or(data.cFileName.len());
        let name16 = &data.cFileName[..len];
        if !name16.is_empty() && !is_dot_or_dotdot(name16) {
            let entry = RawFindEntry {
                name16,
                attributes: data.dwFileAttributes,
                size: ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64,
                modified_filetime: ((data.ftLastWriteTime.dwHighDateTime as u64) << 32)
                    | data.ftLastWriteTime.dwLowDateTime as u64,
            };
            if !visit(&entry) {
                return Ok(());
            }
        }
        // SAFETY: valid open find handle and output buffer.
        if let Err(e) = unsafe { FindNextFileW(handle.0, &mut data) } {
            let code = (e.code().0 as u32) & 0xFFFF;
            return if code == ERROR_NO_MORE_FILES.0 { Ok(()) } else { Err(code) };
        }
    }
}

fn win32_failure(code: u32, path: &Path) -> ScanError {
    let kind = FsErrorKind::from_win32(code);
    let os = std::io::Error::from_raw_os_error(code as i32);
    ScanError::Failed {
        kind,
        message: format!("{}: {} ({})", kind.label(), path.display(), os),
    }
}

/// Synchronously lists one directory (non-recursive). `on_progress` receives the running count
/// every 16,384 entries once more than 80 ms has elapsed since the last report.
pub fn scan_dir_sync(
    path: &Path,
    cancel: Option<(&AtomicU64, u64)>,
    mut on_progress: impl FnMut(usize),
) -> Result<Vec<FileEntry>, ScanError> {
    let is_cancelled = || cancel.is_some_and(|(g, want)| g.load(Ordering::Relaxed) != want);
    let pattern = search_pattern(path);
    let mut data = WIN32_FIND_DATAW::default();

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
            let code = (e.code().0 as u32) & 0xFFFF;
            // Empty drive roots have no `.`/`..` entries and report FILE_NOT_FOUND.
            if code == ERROR_FILE_NOT_FOUND.0 && path.is_dir() {
                return Ok(Vec::new());
            }
            return Err(win32_failure(code, path));
        }
    };

    let mut entries: Vec<FileEntry> = Vec::with_capacity(256);
    let mut seen: usize = 0;
    let mut last_progress = Instant::now();

    loop {
        if let Some(entry) = entry_from_find_data(&data) {
            entries.push(entry);
        }
        seen += 1;
        if seen % CANCEL_CHECK_INTERVAL == 0 && is_cancelled() {
            return Err(ScanError::Cancelled);
        }
        if seen % PROGRESS_INTERVAL == 0 && last_progress.elapsed().as_millis() > PROGRESS_MIN_ELAPSED_MS {
            on_progress(entries.len());
            last_progress = Instant::now();
        }
        // SAFETY: valid open find handle and output buffer.
        if let Err(e) = unsafe { FindNextFileW(handle.0, &mut data) } {
            let code = (e.code().0 as u32) & 0xFFFF;
            if code == ERROR_NO_MORE_FILES.0 {
                break;
            }
            return Err(win32_failure(code, path));
        }
    }
    drop(handle);

    if is_cancelled() {
        return Err(ScanError::Cancelled);
    }
    Ok(entries)
}