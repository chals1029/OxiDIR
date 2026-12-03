//! Debounced `ReadDirectoryChangesW` watcher for the folders shown in the panes.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_NOTIFY_ENUM_DIR, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE};

use super::to_extended_path;

const BUFFER_BYTES: usize = 64 * 1024;
const QUIET_WINDOW: Duration = Duration::from_millis(250);
const MAX_DELAY: Duration = Duration::from_millis(600);
const READY_TIMEOUT: Duration = Duration::from_millis(500);
const NOTIFY_FILTER: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_SIZE.0
        | FILE_NOTIFY_CHANGE_LAST_WRITE.0,
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    Changed { path: PathBuf },
}

/// Owned Win32 handle, closed on drop.
struct OwnedHandle(HANDLE);

// SAFETY: kernel handles are process-wide; ownership (and the single close) may move threads.
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    fn manual_reset_event() -> windows::core::Result<Self> {
        // SAFETY: unnamed event with default security; closed in Drop.
        unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map(OwnedHandle)
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and closed exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Raw handle copy handed to a worker thread; the owner keeps it open until after `join`.
#[derive(Clone, Copy)]
struct SendHandle(HANDLE);

// SAFETY: Win32 event handles may be signalled and waited on from any thread.
unsafe impl Send for SendHandle {}

struct DirWatch {
    key: String,
    stop_event: OwnedHandle,
    thread: JoinHandle<()>,
}

impl DirWatch {
    fn signal_stop(&self) {
        // SAFETY: the event stays open until `join` below has returned.
        unsafe {
            let _ = SetEvent(self.stop_event.0);
        }
    }

    fn join(self) {
        let _ = self.thread.join();
        drop(self.stop_event);
    }
}

enum ManagerCommand {
    SetPaths(Vec<PathBuf>),
    /// Acknowledged once every earlier command has been fully applied.
    Flush(mpsc::SyncSender<()>),
    Shutdown,
}

/// Watches up to a few directories (non-recursive) and emits one `WatchEvent::Changed` per burst.
///
/// All blocking work (`is_dir`, `CreateFileW`, thread joins) runs on the `chalz-watch-mgr`
/// thread, so `set_watched_paths` never stalls the caller on slow network paths.
pub struct FolderWatcher {
    watches: Arc<Mutex<Vec<DirWatch>>>,
    suppress_until: Arc<Mutex<Instant>>,
    /// `std` channel: flume's spinlock backs off with `thread::sleep`, which costs a ~16 ms timer
    /// tick on Windows when the manager holds the lock.
    commands: mpsc::Sender<ManagerCommand>,
    manager: Mutex<Option<JoinHandle<()>>>,
    rx: flume::Receiver<WatchEvent>,
}

impl Default for FolderWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for FolderWatcher {
    fn drop(&mut self) {
        let _ = self.commands.send(ManagerCommand::Shutdown);
        let manager = self.manager.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(manager) = manager {
            let _ = manager.join();
        }
        stop_all(std::mem::take(&mut *lock_watches(&self.watches)));
    }
}

fn lock_watches(watches: &Mutex<Vec<DirWatch>>) -> MutexGuard<'_, Vec<DirWatch>> {
    watches.lock().unwrap_or_else(|e| e.into_inner())
}

fn watch_key(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut key = absolute.to_string_lossy().replace('/', "\\").to_lowercase();
    while key.len() > 1 && key.ends_with('\\') {
        key.pop();
    }
    key
}

fn stop_all(watches: Vec<DirWatch>) {
    for watch in &watches {
        watch.signal_stop();
    }
    for watch in watches {
        watch.join();
    }
}

impl FolderWatcher {
    pub fn new() -> Self {
        let (tx, rx) = flume::unbounded();
        let (commands, command_rx) = mpsc::channel();
        let watches = Arc::new(Mutex::new(Vec::new()));
        let suppress_until = Arc::new(Mutex::new(Instant::now()));
        let manager = {
            let watches = watches.clone();
            let suppress_until = suppress_until.clone();
            std::thread::Builder::new()
                .name("chalz-watch-mgr".into())
                .spawn(move || manager_loop(&command_rx, &watches, &suppress_until, &tx))
                .expect("failed to spawn watch manager thread")
        };
        FolderWatcher {
            watches,
            suppress_until,
            commands,
            manager: Mutex::new(Some(manager)),
            rx,
        }
    }

    /// Diff-updates watched directories (deduplicated case-insensitively; ignores non-dirs) on
    /// the manager thread and returns immediately. Rapid calls coalesce: only the latest set is
    /// applied. Unchanged paths keep their running OS watch.
    pub fn set_watched_paths(&self, paths: Vec<PathBuf>) {
        let _ = self.commands.send(ManagerCommand::SetPaths(paths));
    }

    /// Blocks until every command sent so far has been applied.
    fn wait_until_applied(&self) {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self.commands.send(ManagerCommand::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv();
        }
    }

    #[cfg(test)]
    pub(crate) fn flush_sync(&self) {
        self.wait_until_applied();
    }

    /// Suppresses outgoing `WatchEvent::Changed` for `duration` (prevents self-spam during/after
    /// OpsWorker jobs).
    pub fn suppress_for(&self, duration: Duration) {
        let until = Instant::now() + duration;
        let mut current = self.suppress_until.lock().unwrap_or_else(|e| e.into_inner());
        if until > *current {
            *current = until;
        }
    }

    /// Blocking: stops every watch and closes all directory handles before returning.
    pub fn unwatch_all(&self) {
        self.set_watched_paths(Vec::new());
        self.wait_until_applied();
    }

    pub fn events(&self) -> flume::Receiver<WatchEvent> {
        self.rx.clone()
    }

    #[cfg(test)]
    pub(crate) fn watched_count(&self) -> usize {
        lock_watches(&self.watches).iter().filter(|w| !w.thread.is_finished()).count()
    }
}

fn manager_loop(
    commands: &mpsc::Receiver<ManagerCommand>,
    watches: &Mutex<Vec<DirWatch>>,
    suppress_until: &Arc<Mutex<Instant>>,
    tx: &flume::Sender<WatchEvent>,
) {
    while let Ok(first) = commands.recv() {
        let mut latest = None;
        let mut acks = Vec::new();
        let mut shutdown = false;
        for command in std::iter::once(first).chain(commands.try_iter()) {
            match command {
                ManagerCommand::SetPaths(paths) => latest = Some(paths),
                ManagerCommand::Flush(ack) => acks.push(ack),
                ManagerCommand::Shutdown => shutdown = true,
            }
        }
        if shutdown {
            stop_all(std::mem::take(&mut *lock_watches(watches)));
            return;
        }
        if let Some(paths) = latest {
            apply_paths(paths, watches, suppress_until, tx);
        }
        for ack in acks {
            let _ = ack.send(());
        }
    }
}

fn apply_paths(
    paths: Vec<PathBuf>,
    watches: &Mutex<Vec<DirWatch>>,
    suppress_until: &Arc<Mutex<Instant>>,
    tx: &flume::Sender<WatchEvent>,
) {
    let mut wanted: Vec<(String, PathBuf)> = Vec::with_capacity(paths.len());
    for path in paths {
        if !path.is_dir() {
            continue;
        }
        let key = watch_key(&path);
        if !wanted.iter().any(|(k, _)| *k == key) {
            wanted.push((key, path));
        }
    }

    let (kept, removed): (Vec<DirWatch>, Vec<DirWatch>) = std::mem::take(&mut *lock_watches(watches))
        .into_iter()
        .partition(|w| !w.thread.is_finished() && wanted.iter().any(|(k, _)| *k == w.key));
    stop_all(removed);
    lock_watches(watches).extend(kept);

    for (key, path) in wanted {
        if lock_watches(watches).iter().any(|w| w.key == key) {
            continue;
        }
        if let Some(watch) = start_watch(key, path, suppress_until, tx) {
            lock_watches(watches).push(watch);
        }
    }
}

/// Spawns the worker and waits (bounded) until its first `ReadDirectoryChangesW` is queued, so
/// changes made right after a flush are observed.
fn start_watch(
    key: String,
    path: PathBuf,
    suppress_until: &Arc<Mutex<Instant>>,
    tx: &flume::Sender<WatchEvent>,
) -> Option<DirWatch> {
    let stop_event = OwnedHandle::manual_reset_event().ok()?;
    let stop = SendHandle(stop_event.0);
    let tx = tx.clone();
    let suppress_until = suppress_until.clone();
    let (ready_tx, ready_rx) = flume::bounded::<bool>(1);
    let thread = std::thread::Builder::new()
        .name("chalz-watch".into())
        .spawn(move || {
            let stop = stop;
            watch_loop(&path, stop.0, &tx, &suppress_until, &ready_tx);
        })
        .ok()?;
    let watch = DirWatch {
        key,
        stop_event,
        thread,
    };
    match ready_rx.recv_timeout(READY_TIMEOUT) {
        Ok(false) | Err(flume::RecvTimeoutError::Disconnected) => {
            watch.join();
            None
        }
        Ok(true) | Err(flume::RecvTimeoutError::Timeout) => Some(watch),
    }
}

fn is_suppressed(suppress_until: &Mutex<Instant>) -> bool {
    Instant::now() < *suppress_until.lock().unwrap_or_else(|e| e.into_inner())
}

/// True when the notification buffer holds at least one record that is not `thumbs.db` noise.
fn has_relevant_change(buffer: &[u8]) -> bool {
    let read_u32 = |at: usize| -> Option<u32> {
        buffer.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut offset = 0usize;
    loop {
        let (Some(next), Some(name_len)) = (read_u32(offset), read_u32(offset + 8)) else {
            return false;
        };
        let start = offset + 12;
        let Some(raw) = buffer.get(start..start + name_len as usize) else {
            return false;
        };
        let name: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let name = String::from_utf16_lossy(&name);
        let leaf = name.rsplit('\\').next().unwrap_or(&name);
        if !leaf.eq_ignore_ascii_case("thumbs.db") {
            return true;
        }
        if next == 0 {
            return false;
        }
        offset += next as usize;
    }
}

fn watch_loop(
    path: &Path,
    stop_event: HANDLE,
    tx: &flume::Sender<WatchEvent>,
    suppress_until: &Mutex<Instant>,
    ready: &flume::Sender<bool>,
) {
    let wide: Vec<u16> = to_extended_path(path)
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: NUL-terminated path; share flags never block rename/delete of the folder.
    let dir = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
    };
    let Ok(dir) = dir.map(OwnedHandle) else {
        let _ = ready.send(false);
        return;
    };
    let Ok(io_event) = OwnedHandle::manual_reset_event() else {
        let _ = ready.send(false);
        return;
    };

    // `buffer` and `overlapped` must outlive any pending read; `drain_pending` guarantees that
    // before either is dropped.
    let mut buffer: Vec<u32> = vec![0; BUFFER_BYTES / 4];
    let mut overlapped = Box::new(OVERLAPPED {
        hEvent: io_event.0,
        ..Default::default()
    });

    let issue = |buffer: &mut Vec<u32>, overlapped: &mut OVERLAPPED| -> bool {
        // SAFETY: the buffer is DWORD-aligned, 64 KB, and stays alive until the read completes or
        // is cancelled and drained.
        unsafe {
            let _ = ResetEvent(io_event.0);
            ReadDirectoryChangesW(
                dir.0,
                buffer.as_mut_ptr() as *mut _,
                BUFFER_BYTES as u32,
                false,
                NOTIFY_FILTER,
                None,
                Some(overlapped as *mut OVERLAPPED),
                None,
            )
            .is_ok()
        }
    };

    if !issue(&mut buffer, &mut overlapped) {
        let _ = ready.send(false);
        return;
    }
    let mut pending = true;
    let _ = ready.send(true);

    let mut burst: Option<(Instant, Instant)> = None;
    let handles = [stop_event, io_event.0];
    loop {
        let wait_ms = match burst {
            Some((first, last)) => {
                let deadline = (last + QUIET_WINDOW).min(first + MAX_DELAY);
                deadline.saturating_duration_since(Instant::now()).as_millis() as u32
            }
            None => INFINITE,
        };
        // SAFETY: both handles stay open for the whole loop.
        let result = unsafe { WaitForMultipleObjects(&handles, false, wait_ms) };

        if result == WAIT_OBJECT_0 {
            break;
        }
        if result == WAIT_TIMEOUT {
            burst = None;
            if !is_suppressed(suppress_until) {
                let _ = tx.send(WatchEvent::Changed { path: path.to_path_buf() });
            }
            continue;
        }
        if result.0 != WAIT_OBJECT_0.0 + 1 {
            break;
        }

        let mut bytes = 0u32;
        // SAFETY: the read signalled completion; `overlapped` belongs to `dir`.
        let completed = unsafe { GetOverlappedResult(dir.0, &*overlapped, &mut bytes, false) };
        pending = false;
        let relevant = match &completed {
            // Zero bytes means the kernel buffer overflowed: treat as a change.
            Ok(()) => {
                bytes == 0 || {
                    // SAFETY: the kernel wrote `bytes` (<= 64 KB) bytes into the u32 buffer.
                    let raw = unsafe {
                        std::slice::from_raw_parts(buffer.as_ptr() as *const u8, (bytes as usize).min(BUFFER_BYTES))
                    };
                    has_relevant_change(raw)
                }
            }
            Err(e) => (e.code().0 as u32) & 0xFFFF == ERROR_NOTIFY_ENUM_DIR.0,
        };
        if relevant && !is_suppressed(suppress_until) {
            let now = Instant::now();
            burst = Some(burst.map_or((now, now), |(first, _)| (first, now)));
        }

        if completed.is_err() && !relevant {
            // The folder was deleted or became inaccessible: report once and stop watching.
            if !is_suppressed(suppress_until) {
                let _ = tx.send(WatchEvent::Changed { path: path.to_path_buf() });
            }
            break;
        }
        if !issue(&mut buffer, &mut overlapped) {
            if burst.is_some() && !is_suppressed(suppress_until) {
                let _ = tx.send(WatchEvent::Changed { path: path.to_path_buf() });
            }
            break;
        }
        pending = true;
    }

    if pending {
        let mut bytes = 0u32;
        // SAFETY: cancels our own outstanding read, then blocks until the kernel has released
        // `buffer` and `overlapped`.
        unsafe {
            let _ = CancelIoEx(dir.0, Some(&*overlapped as *const OVERLAPPED));
            let _ = GetOverlappedResult(dir.0, &*overlapped, &mut bytes, true);
        }
    }
    drop(buffer);
    drop(overlapped);
    drop(io_event);
    drop(dir);
}
