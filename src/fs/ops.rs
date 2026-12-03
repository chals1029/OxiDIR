//! Background file operations on a dedicated COM STA thread via `IFileOperation`.
//!
//! Deletes always go to the Recycle Bin. If the shell reports that an item cannot be recycled
//! (e.g. some network shares), the delete is refused instead of falling back to a permanent one.

use std::collections::{HashMap, HashSet};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use compact_str::CompactString;
use windows::core::{Ref, Result as WinResult, HRESULT, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, E_ABORT, S_OK};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, COPYENGINE_E_USER_CANCELLED, COPYENGINE_S_DONT_PROCESS_CHILDREN,
    COPYENGINE_S_NOT_HANDLED, COPYENGINE_S_USER_IGNORED, FILEOPERATION_FLAGS,
    FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI,
    FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_SILENT, FOF_WANTNUKEWARNING, SIGDN, SIGDN_FILESYSPATH,
    SIGDN_PARENTRELATIVEPARSING, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

use super::ole_drag::{strip_verbatim, strip_verbatim_for_shell};
use super::undo::{current_filetime_u64, UndoEntry};

/// Recycle Bin `$I` timestamps can trail our clock slightly; matches accept items deleted this
/// many 100 ns ticks before the operation started.
pub(crate) const RECYCLE_TIME_SLACK: u64 = 5_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpRequest {
    /// Copies into `dest_dir`; name collisions get Explorer's `"name - Copy"` treatment.
    Copy { sources: Vec<PathBuf>, dest_dir: PathBuf },
    /// Moves into `dest_dir`; name collisions are auto-renamed, never overwritten.
    Move { sources: Vec<PathBuf>, dest_dir: PathBuf },
    Rename { path: PathBuf, new_name: String },
    /// `name: None` creates `"New folder"`, `"New folder (2)"`, ...
    CreateFolder { parent_dir: PathBuf, name: Option<String> },
    DeleteToRecycleBin { targets: Vec<PathBuf> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpEvent {
    /// `bytes_done / total_bytes` is the shell's work-unit progress (bytes for copies/moves);
    /// use it as the progress-bar fraction. Throttled to ~20 Hz.
    Progress {
        op_id: u64,
        op_label: String,
        completed_items: u64,
        total_items: u64,
        bytes_done: u64,
        total_bytes: u64,
        current_name: String,
    },
    /// `affected_dir` should be rescanned. `created_path` is set for `CreateFolder` (select it
    /// and start inline rename) and `Rename` (re-select the renamed item). `undo_entry` is the
    /// history record to push onto the `UndoStack` (`None` when nothing undoable happened).
    Complete {
        op_id: u64,
        op_label: String,
        affected_dir: PathBuf,
        created_path: Option<PathBuf>,
        undo_entry: Option<UndoEntry>,
    },
    Cancelled {
        op_id: u64,
    },
    Error {
        op_id: u64,
        message: String,
    },
}

impl FileOpEvent {
    pub fn op_id(&self) -> u64 {
        match self {
            FileOpEvent::Progress { op_id, .. }
            | FileOpEvent::Complete { op_id, .. }
            | FileOpEvent::Cancelled { op_id }
            | FileOpEvent::Error { op_id, .. } => *op_id,
        }
    }

    /// True for `Complete`, `Cancelled` and `Error`.
    pub fn is_terminal(&self) -> bool {
        !matches!(self, FileOpEvent::Progress { .. })
    }
}

struct Job {
    op_id: u64,
    request: FileOpRequest,
    cancel: Arc<AtomicBool>,
}

type CancelMap = Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>;

/// Owns the STA worker thread. Jobs run sequentially in submission order.
pub struct OpsWorker {
    jobs: flume::Sender<Job>,
    events: flume::Receiver<FileOpEvent>,
    next_id: AtomicU64,
    cancels: CancelMap,
}

impl OpsWorker {
    pub fn spawn() -> Self {
        let (job_tx, job_rx) = flume::unbounded::<Job>();
        let (event_tx, event_rx) = flume::unbounded::<FileOpEvent>();
        let cancels: CancelMap = Arc::default();
        let worker_cancels = cancels.clone();
        std::thread::Builder::new()
            .name("chalz-fileops".into())
            .spawn(move || {
                // SAFETY: this thread owns its apartment for its whole lifetime.
                let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                for job in job_rx.iter() {
                    let event = if com_ok {
                        run_job(&job, &event_tx)
                    } else {
                        FileOpEvent::Error {
                            op_id: job.op_id,
                            message: "COM initialization failed on the file operation thread".into(),
                        }
                    };
                    lock(&worker_cancels).remove(&job.op_id);
                    let _ = event_tx.send(event);
                }
                if com_ok {
                    // SAFETY: balanced with the successful CoInitializeEx above.
                    unsafe { CoUninitialize() };
                }
            })
            .expect("failed to spawn file operation thread");
        OpsWorker {
            jobs: job_tx,
            events: event_rx,
            next_id: AtomicU64::new(1),
            cancels,
        }
    }

    /// Queues an operation and returns its `op_id`.
    pub fn submit(&self, request: FileOpRequest) -> u64 {
        let op_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&self.cancels).insert(op_id, cancel.clone());
        let _ = self.jobs.send(Job { op_id, request, cancel });
        op_id
    }

    /// Shared event stream for all operations (clone is cheap).
    pub fn events(&self) -> flume::Receiver<FileOpEvent> {
        self.events.clone()
    }

    /// Requests cancellation of a queued or running operation.
    pub fn cancel(&self, op_id: u64) {
        if let Some(flag) = lock(&self.cancels).get(&op_id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn cancel_all(&self) {
        for flag in lock(&self.cancels).values() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn cancelled_hresult() -> HRESULT {
    HRESULT::from_win32(ERROR_CANCELLED.0)
}

fn is_cancel_hresult(hr: HRESULT) -> bool {
    hr == cancelled_hresult() || hr == COPYENGINE_E_USER_CANCELLED || hr == E_ABORT
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn shell_item(path: &Path) -> Result<IShellItem, String> {
    let absolute = std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let wide = wide_path(&strip_verbatim_for_shell(&absolute));
    // SAFETY: NUL-terminated path that outlives the call.
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>) }
        .map_err(|e| format!("{}: {}", path.display(), e.message()))
}

fn item_name(item: &IShellItem, sigdn: SIGDN) -> Option<String> {
    // SAFETY: GetDisplayName returns a CoTaskMem string we free after copying.
    unsafe {
        let pwstr = item.GetDisplayName(sigdn).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        s
    }
}

/// Blocking `IFileOperation` move of `src` into `dest_dir` as `new_name`, never overwriting.
/// The calling thread must already be in a COM STA.
pub(crate) fn shell_move_blocking(src: &Path, dest_dir: &Path, new_name: &str) -> Result<(), String> {
    shell_move_resolving_collision(src, dest_dir, new_name).map(|_| ())
}

/// Returns the actual destination reported by the shell, including any collision suffix.
pub(crate) fn shell_move_resolving_collision(
    src: &Path,
    dest_dir: &Path,
    new_name: &str,
) -> Result<PathBuf, String> {
    let name = wide_str(new_name);
    let state = Arc::new(Mutex::new(SinkState {
        top_sources: top_level_keys(&[src.to_path_buf()]),
        ..SinkState::default()
    }));
    let (events, _) = flume::unbounded();
    let sink: IFileOperationProgressSink = ProgressSink {
        op_id: 0,
        op_label: String::new(),
        total_items: 1,
        cancel: Arc::new(AtomicBool::new(false)),
        events,
        state: state.clone(),
    }
    .into();
    // SAFETY: COM calls on the caller's STA; wide strings outlive each call.
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(|e| e.message())?;
        op.SetOperationFlags(FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_NOCONFIRMMKDIR | FOF_RENAMEONCOLLISION)
            .map_err(|e| e.message())?;
        let cookie = op.Advise(&sink).map_err(|e| e.message())?;
        op.MoveItem(
            &shell_item(src)?,
            &shell_item(dest_dir)?,
            PCWSTR(name.as_ptr()),
            None::<&IFileOperationProgressSink>,
        )
        .map_err(|e| e.message())?;
        let performed = op.PerformOperations();
        let _ = op.Unadvise(cookie);
        performed.map_err(|e| e.message())?;
        if op.GetAnyOperationsAborted().map_err(|e| e.message())?.as_bool() {
            return Err(format!("Moving {} was aborted", src.display()));
        }
    }
    let state = lock(&state);
    if let Some(error) = &state.first_error {
        return Err(error.clone());
    }
    landed_moves(&state.moved)
        .into_iter()
        .next()
        .map(|(_, destination)| destination)
        .ok_or_else(|| format!("The shell did not complete the move of {}", src.display()))
}

/// Rejects empty names, reserved characters and `.`/`..`.
pub fn validate_file_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Name cannot be empty".into());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("Name cannot be \".\" or \"..\"".into());
    }
    if let Some(c) = name.chars().find(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (*c as u32) < 32) {
        return Err(format!("Name cannot contain '{}'", c.escape_default()));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("Name cannot end with a space or a period".into());
    }
    Ok(())
}

/// First free name among `base`, `base (2)`, `base (3)`, ... inside `parent`.
pub fn unique_child_name(parent: &Path, base: &str) -> String {
    if std::fs::symlink_metadata(parent.join(base)).is_err() {
        return base.to_string();
    }
    (2u32..)
        .map(|n| format!("{base} ({n})"))
        .find(|candidate| std::fs::symlink_metadata(parent.join(candidate)).is_err())
        .unwrap_or_else(|| base.to_string())
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        "item"
    } else {
        "items"
    }
}

fn op_label(request: &FileOpRequest) -> String {
    match request {
        FileOpRequest::Copy { sources, .. } => format!("Copying {} {}", sources.len(), plural(sources.len())),
        FileOpRequest::Move { sources, .. } => format!("Moving {} {}", sources.len(), plural(sources.len())),
        FileOpRequest::Rename { .. } => "Renaming".into(),
        FileOpRequest::CreateFolder { .. } => "Creating folder".into(),
        FileOpRequest::DeleteToRecycleBin { targets } => {
            format!("Moving {} {} to Recycle Bin", targets.len(), plural(targets.len()))
        }
    }
}

#[derive(Default)]
struct SinkState {
    completed_items: u64,
    work_done: u64,
    work_total: u64,
    current_name: String,
    first_error: Option<String>,
    refused_permanent_delete: Option<String>,
    created_path: Option<PathBuf>,
    moved: Vec<(PathBuf, PathBuf)>,
    copied: Vec<PathBuf>,
    deleted: Vec<PathBuf>,
    /// Folded paths of the submitted Copy/Move sources. The shell also reports every nested
    /// child of a copied or cross-volume-moved folder; only these top-level items are recorded.
    top_sources: HashSet<String>,
    last_emit: Option<Instant>,
}

fn fold_path(path: &Path) -> String {
    let lowered = strip_verbatim(path).to_string_lossy().to_lowercase();
    lowered.trim_end_matches('\\').to_string()
}

/// Folded forms (as given and canonicalized) of each source, so short or verbatim spellings
/// still match the long paths the shell reports.
fn top_level_keys(sources: &[PathBuf]) -> HashSet<String> {
    sources
        .iter()
        .flat_map(|src| [Some(fold_path(src)), std::fs::canonicalize(src).ok().map(|c| fold_path(&c))])
        .flatten()
        .collect()
}

fn created_item_path(created: &Ref<'_, IShellItem>) -> Option<PathBuf> {
    created.as_ref().and_then(|c| item_name(c, SIGDN_FILESYSPATH)).map(PathBuf::from)
}

/// `PostMoveItem` results meaning the item is (or, for a cross-volume folder whose children follow,
/// will be) at its destination: same-volume renames and moved files report
/// `COPYENGINE_S_DONT_PROCESS_CHILDREN`, cross-volume folders `COPYENGINE_S_NOT_HANDLED`. Skip,
/// merge and other `S_*` codes are excluded.
fn is_move_success(hr: HRESULT) -> bool {
    hr == S_OK || hr == COPYENGINE_S_DONT_PROCESS_CHILDREN || hr == COPYENGINE_S_NOT_HANDLED
}

/// Where a moved item lands: the shell's newly created item, else (same-volume metadata moves may
/// report none) `dest/new_name` or `dest/src_name`. Checked by `landed_moves` once the job ends.
fn move_destination(
    src: &Path,
    dest_folder: &Ref<'_, IShellItem>,
    new_name: &PCWSTR,
    created: &Ref<'_, IShellItem>,
) -> Option<PathBuf> {
    if let Some(path) = created_item_path(created) {
        return Some(path);
    }
    let folder = PathBuf::from(dest_folder.as_ref().and_then(|d| item_name(d, SIGDN_FILESYSPATH))?);
    // SAFETY: the shell passes a valid NUL-terminated string (or null).
    let name = (!new_name.is_null())
        .then(|| unsafe { new_name.to_string() })
        .and_then(|r| r.ok())
        .filter(|n| !n.is_empty());
    match name {
        Some(name) => Some(folder.join(name)),
        None => Some(folder.join(src.file_name()?)),
    }
}

/// Moves whose source is gone and whose destination exists after the operation.
fn landed_moves(moved: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    moved
        .iter()
        .filter(|(src, dst)| {
            std::fs::symlink_metadata(src).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                && std::fs::symlink_metadata(dst).is_ok()
        })
        .cloned()
        .collect()
}

#[windows_core::implement(IFileOperationProgressSink)]
struct ProgressSink {
    op_id: u64,
    op_label: String,
    total_items: u64,
    cancel: Arc<AtomicBool>,
    events: flume::Sender<FileOpEvent>,
    state: Arc<Mutex<SinkState>>,
}

impl ProgressSink {
    fn check_cancel(&self) -> WinResult<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(cancelled_hresult().into())
        } else {
            Ok(())
        }
    }

    fn emit(&self, force: bool) {
        let mut st = lock(&self.state);
        let now = Instant::now();
        if !force && st.last_emit.is_some_and(|t| now.duration_since(t).as_millis() < 50) {
            return;
        }
        st.last_emit = Some(now);
        let _ = self.events.send(FileOpEvent::Progress {
            op_id: self.op_id,
            op_label: self.op_label.clone(),
            completed_items: st.completed_items,
            total_items: self.total_items,
            bytes_done: st.work_done,
            total_bytes: st.work_total,
            current_name: st.current_name.clone(),
        });
    }

    fn pre(&self, item: &Ref<'_, IShellItem>) -> WinResult<()> {
        self.check_cancel()?;
        if let Some(name) = item.as_ref().and_then(|i| item_name(i, SIGDN_PARENTRELATIVEPARSING)) {
            lock(&self.state).current_name = name;
        }
        self.emit(false);
        Ok(())
    }

    fn post(&self, item: &Ref<'_, IShellItem>, hr: HRESULT, created: Option<&Ref<'_, IShellItem>>) -> WinResult<()> {
        {
            let mut st = lock(&self.state);
            st.completed_items += 1;
            if (hr.is_err() || hr == COPYENGINE_S_USER_IGNORED) && !is_cancel_hresult(hr) && st.first_error.is_none() {
                let name = item
                    .as_ref()
                    .and_then(|i| item_name(i, SIGDN_PARENTRELATIVEPARSING))
                    .unwrap_or_default();
                st.first_error = Some(if hr == COPYENGINE_S_USER_IGNORED {
                    format!("The shell skipped {name}")
                } else {
                    format!("{name}: {}", windows_core::Error::from(hr).message())
                });
            }
            if hr.is_ok() {
                if let Some(path) = created
                    .and_then(|c| c.as_ref())
                    .and_then(|c| item_name(c, SIGDN_FILESYSPATH))
                {
                    st.created_path = Some(PathBuf::from(path));
                }
            }
        }
        self.emit(false);
        self.check_cancel()
    }
}

fn source_path(item: &Ref<'_, IShellItem>) -> Option<PathBuf> {
    item.as_ref().and_then(|i| item_name(i, SIGDN_FILESYSPATH)).map(PathBuf::from)
}

impl ProgressSink {
    /// The item's path when it is one of the submitted top-level sources.
    fn top_level_source(&self, item: &Ref<'_, IShellItem>) -> Option<PathBuf> {
        let src = source_path(item)?;
        lock(&self.state).top_sources.contains(&fold_path(&src)).then_some(src)
    }
}

impl IFileOperationProgressSink_Impl for ProgressSink_Impl {
    fn StartOperations(&self) -> WinResult<()> {
        self.check_cancel()
    }

    fn FinishOperations(&self, hrresult: HRESULT) -> WinResult<()> {
        if hrresult.is_err() && !is_cancel_hresult(hrresult) {
            lock(&self.state).first_error.get_or_insert_with(|| windows_core::Error::from(hrresult).message());
        }
        self.emit(true);
        Ok(())
    }

    fn PreRenameItem(&self, _dwflags: u32, psiitem: Ref<'_, IShellItem>, _psznewname: &PCWSTR) -> WinResult<()> {
        self.pre(&psiitem)
    }

    fn PostRenameItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<'_, IShellItem>,
        _psznewname: &PCWSTR,
        hrrename: HRESULT,
        psinewlycreated: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        self.post(&psiitem, hrrename, Some(&psinewlycreated))
    }

    fn PreMoveItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<'_, IShellItem>,
        _psidestinationfolder: Ref<'_, IShellItem>,
        _psznewname: &PCWSTR,
    ) -> WinResult<()> {
        self.pre(&psiitem)
    }

    fn PostMoveItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<'_, IShellItem>,
        psidestinationfolder: Ref<'_, IShellItem>,
        psznewname: &PCWSTR,
        hrmove: HRESULT,
        psinewlycreated: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        if is_move_success(hrmove) {
            if let Some(src) = self.top_level_source(&psiitem) {
                if let Some(dst) = move_destination(&src, &psidestinationfolder, psznewname, &psinewlycreated) {
                    lock(&self.state).moved.push((src, dst));
                }
            }
        }
        self.post(&psiitem, hrmove, None)
    }

    fn PreCopyItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<'_, IShellItem>,
        _psidestinationfolder: Ref<'_, IShellItem>,
        _psznewname: &PCWSTR,
    ) -> WinResult<()> {
        self.pre(&psiitem)
    }

    fn PostCopyItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<'_, IShellItem>,
        _psidestinationfolder: Ref<'_, IShellItem>,
        _psznewname: &PCWSTR,
        hrcopy: HRESULT,
        psinewlycreated: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        if hrcopy == S_OK && self.top_level_source(&psiitem).is_some() {
            if let Some(dst) = created_item_path(&psinewlycreated) {
                lock(&self.state).copied.push(dst);
            }
        }
        self.post(&psiitem, hrcopy, None)
    }

    fn PreDeleteItem(&self, dwflags: u32, psiitem: Ref<'_, IShellItem>) -> WinResult<()> {
        if dwflags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            let name = psiitem
                .as_ref()
                .and_then(|i| item_name(i, SIGDN_PARENTRELATIVEPARSING))
                .unwrap_or_default();
            let mut st = lock(&self.state);
            st.refused_permanent_delete.get_or_insert_with(|| {
                format!("\"{name}\" cannot be moved to the Recycle Bin; refusing to delete it permanently")
            });
            return Err(cancelled_hresult().into());
        }
        self.pre(&psiitem)
    }

    fn PostDeleteItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<'_, IShellItem>,
        hrdelete: HRESULT,
        _psinewlycreated: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        if hrdelete.is_ok() {
            if let Some(path) = source_path(&psiitem) {
                lock(&self.state).deleted.push(path);
            }
        }
        self.post(&psiitem, hrdelete, None)
    }

    fn PreNewItem(&self, _dwflags: u32, _psidestinationfolder: Ref<'_, IShellItem>, psznewname: &PCWSTR) -> WinResult<()> {
        self.check_cancel()?;
        // SAFETY: the shell passes a valid NUL-terminated string (or null).
        if let Some(name) = (!psznewname.is_null()).then(|| unsafe { psznewname.to_string() }).and_then(|r| r.ok()) {
            lock(&self.state).current_name = name;
        }
        Ok(())
    }

    fn PostNewItem(
        &self,
        _dwflags: u32,
        psidestinationfolder: Ref<'_, IShellItem>,
        _psznewname: &PCWSTR,
        _psztemplatename: &PCWSTR,
        _dwfileattributes: u32,
        hrnew: HRESULT,
        psinewitem: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        self.post(&psidestinationfolder, hrnew, Some(&psinewitem))
    }

    fn UpdateProgress(&self, iworktotal: u32, iworksofar: u32) -> WinResult<()> {
        {
            let mut st = lock(&self.state);
            st.work_total = iworktotal as u64;
            st.work_done = iworksofar as u64;
        }
        self.emit(false);
        self.check_cancel()
    }

    fn ResetTimer(&self) -> WinResult<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> WinResult<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> WinResult<()> {
        Ok(())
    }
}

/// Runs one request on the current (COM-initialized STA) thread and returns the terminal event.
fn run_job(job: &Job, events: &flume::Sender<FileOpEvent>) -> FileOpEvent {
    let op_id = job.op_id;
    let label = op_label(&job.request);
    if job.cancel.load(Ordering::Relaxed) {
        return FileOpEvent::Cancelled { op_id };
    }
    let error = |message: String| FileOpEvent::Error { op_id, message };

    let base = FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE | FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI;
    let (flags, total_items, affected_dir, mut created_path): (FILEOPERATION_FLAGS, u64, PathBuf, Option<PathBuf>) =
        match &job.request {
            FileOpRequest::Copy { sources, dest_dir } | FileOpRequest::Move { sources, dest_dir } => {
                if sources.is_empty() {
                    return error("Nothing to transfer".into());
                }
                (base | FOF_RENAMEONCOLLISION, sources.len() as u64, dest_dir.clone(), None)
            }
            FileOpRequest::Rename { path, new_name } => {
                if let Err(msg) = validate_file_name(new_name) {
                    return error(msg);
                }
                let Some(parent) = path.parent() else {
                    return error(format!("Cannot rename {}", path.display()));
                };
                let target = parent.join(new_name);
                let same_item = path
                    .file_name()
                    .is_some_and(|old| old.to_string_lossy().eq_ignore_ascii_case(new_name));
                if !same_item && std::fs::symlink_metadata(&target).is_ok() {
                    return error(format!("An item named \"{new_name}\" already exists"));
                }
                (base, 1, parent.to_path_buf(), Some(target))
            }
            FileOpRequest::CreateFolder { parent_dir, name } => {
                let base_name = name.as_deref().unwrap_or("New folder");
                if let Err(msg) = validate_file_name(base_name) {
                    return error(msg);
                }
                (base | FOF_RENAMEONCOLLISION, 1, parent_dir.clone(), None)
            }
            FileOpRequest::DeleteToRecycleBin { targets } => {
                if targets.is_empty() {
                    return error("Nothing to delete".into());
                }
                let dir = targets[0].parent().map(Path::to_path_buf).unwrap_or_default();
                (base | FOF_WANTNUKEWARNING, targets.len() as u64, dir, None)
            }
        };

    let top_sources = match &job.request {
        FileOpRequest::Copy { sources, .. } | FileOpRequest::Move { sources, .. } => top_level_keys(sources),
        _ => HashSet::new(),
    };
    let state = Arc::new(Mutex::new(SinkState { top_sources, ..SinkState::default() }));
    let sink: IFileOperationProgressSink = ProgressSink {
        op_id,
        op_label: label.clone(),
        total_items,
        cancel: job.cancel.clone(),
        events: events.clone(),
        state: state.clone(),
    }
    .into();

    let mut started_filetime = 0u64;
    // SAFETY: all COM calls happen on this STA thread; wide strings outlive each call.
    let outcome: Result<bool, String> = unsafe {
        (|| -> Result<bool, String> {
            let op: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(|e| e.message())?;
            op.SetOperationFlags(flags).map_err(|e| e.message())?;
            let cookie = op.Advise(&sink).map_err(|e| e.message())?;
            let none_sink = None::<&IFileOperationProgressSink>;

            match &job.request {
                FileOpRequest::Copy { sources, dest_dir } => {
                    let dest = shell_item(dest_dir)?;
                    for src in sources {
                        op.CopyItem(&shell_item(src)?, &dest, PCWSTR::null(), none_sink)
                            .map_err(|e| e.message())?;
                    }
                }
                FileOpRequest::Move { sources, dest_dir } => {
                    let dest = shell_item(dest_dir)?;
                    for src in sources {
                        op.MoveItem(&shell_item(src)?, &dest, PCWSTR::null(), none_sink)
                            .map_err(|e| e.message())?;
                    }
                }
                FileOpRequest::Rename { path, new_name } => {
                    let name = wide_str(new_name);
                    op.RenameItem(&shell_item(path)?, PCWSTR(name.as_ptr()), none_sink)
                        .map_err(|e| e.message())?;
                }
                FileOpRequest::CreateFolder { parent_dir, name } => {
                    let unique = unique_child_name(parent_dir, name.as_deref().unwrap_or("New folder"));
                    let wide = wide_str(&unique);
                    op.NewItem(
                        &shell_item(parent_dir)?,
                        FILE_ATTRIBUTE_DIRECTORY.0,
                        PCWSTR(wide.as_ptr()),
                        PCWSTR::null(),
                        none_sink,
                    )
                    .map_err(|e| e.message())?;
                }
                FileOpRequest::DeleteToRecycleBin { targets } => {
                    for target in targets {
                        op.DeleteItem(&shell_item(target)?, none_sink).map_err(|e| e.message())?;
                    }
                }
            }

            started_filetime = current_filetime_u64().saturating_sub(RECYCLE_TIME_SLACK);
            let performed = op.PerformOperations();
            let _ = op.Unadvise(cookie);
            match performed {
                Ok(()) => op.GetAnyOperationsAborted().map(|b| b.as_bool()).map_err(|e| e.message()),
                Err(e) if is_cancel_hresult(e.code()) => Ok(true),
                Err(e) => Err(e.message()),
            }
        })()
    };
    drop(sink);

    let st = lock(&state);
    if let Some(msg) = &st.refused_permanent_delete {
        return error(msg.clone());
    }
    if job.cancel.load(Ordering::Relaxed) {
        return FileOpEvent::Cancelled { op_id };
    }
    match outcome {
        Err(msg) => error(msg),
        Ok(_) if st.first_error.is_some() => error(st.first_error.clone().unwrap_or_default()),
        Ok(true) => FileOpEvent::Cancelled { op_id },
        Ok(false) => {
            if matches!(job.request, FileOpRequest::CreateFolder { .. }) {
                let Some(reported) = &st.created_path else {
                    return error("The shell did not create a folder".into());
                };
                created_path = Some(reported.clone());
            }
            let undo_entry = undo_entry_for(&job.request, &st, created_path.as_deref(), started_filetime);
            FileOpEvent::Complete {
                op_id,
                op_label: label,
                affected_dir,
                created_path,
                undo_entry,
            }
        }
    }
}

fn undo_entry_for(request: &FileOpRequest, st: &SinkState, created_path: Option<&Path>, started_filetime: u64) -> Option<UndoEntry> {
    match request {
        FileOpRequest::Copy { .. } => (!st.copied.is_empty()).then(|| UndoEntry::Copy {
            created: st.copied.clone(),
            recycled_after_filetime: None,
        }),
        FileOpRequest::Move { .. } => {
            let items = landed_moves(&st.moved);
            (!items.is_empty()).then_some(UndoEntry::Move { items })
        }
        FileOpRequest::Rename { path, new_name } => Some(UndoEntry::Rename {
            dir: path.parent()?.to_path_buf(),
            from_name: CompactString::from(path.file_name()?.to_string_lossy()),
            to_name: CompactString::from(new_name.as_str()),
        }),
        FileOpRequest::CreateFolder { .. } => Some(UndoEntry::CreateFolder {
            path: created_path?.to_path_buf(),
            recycled_after_filetime: None,
        }),
        FileOpRequest::DeleteToRecycleBin { .. } => (!st.deleted.is_empty()).then(|| UndoEntry::DeleteToRecycleBin {
            original_paths: st.deleted.clone(),
            deleted_after_filetime: started_filetime,
        }),
    }
}

/// Blocking `IFileOperation` delete of `targets` into the Recycle Bin. Items that cannot be
/// recycled are refused rather than deleted permanently. The calling thread must already be in
/// a COM STA.
pub(crate) fn shell_recycle_blocking(targets: &[PathBuf]) -> Result<(), String> {
    if targets.is_empty() {
        return Ok(());
    }
    let state = Arc::new(Mutex::new(SinkState::default()));
    let (events, _) = flume::unbounded();
    let sink: IFileOperationProgressSink = ProgressSink {
        op_id: 0,
        op_label: String::new(),
        total_items: targets.len() as u64,
        cancel: Arc::new(AtomicBool::new(false)),
        events,
        state: state.clone(),
    }
    .into();
    let flags = FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_WANTNUKEWARNING;
    // SAFETY: COM calls on the caller's STA; the sink outlives PerformOperations.
    let outcome: Result<bool, String> = unsafe {
        (|| -> Result<bool, String> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(|e| e.message())?;
            op.SetOperationFlags(flags).map_err(|e| e.message())?;
            let cookie = op.Advise(&sink).map_err(|e| e.message())?;
            for target in targets {
                op.DeleteItem(&shell_item(target)?, None::<&IFileOperationProgressSink>)
                    .map_err(|e| e.message())?;
            }
            let performed = op.PerformOperations();
            let _ = op.Unadvise(cookie);
            match performed {
                Ok(()) => op.GetAnyOperationsAborted().map(|b| b.as_bool()).map_err(|e| e.message()),
                Err(e) if is_cancel_hresult(e.code()) => Ok(true),
                Err(e) => Err(e.message()),
            }
        })()
    };
    drop(sink);
    let st = lock(&state);
    if let Some(msg) = &st.refused_permanent_delete {
        return Err(msg.clone());
    }
    if let Some(msg) = &st.first_error {
        return Err(msg.clone());
    }
    match outcome {
        Err(msg) => Err(msg),
        Ok(true) => Err("Moving items to the Recycle Bin was aborted".into()),
        Ok(false) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use crate::fs::drives::same_volume;
    use crate::fs::undo::run_undo_step_sync;
    use std::time::Duration;

    fn run(request: FileOpRequest) -> FileOpEvent {
        let worker = OpsWorker::spawn();
        let events = worker.events();
        let id = worker.submit(request);
        loop {
            let event = events.recv_timeout(Duration::from_secs(60)).expect("file operation timed out");
            if event.op_id() == id && event.is_terminal() {
                return event;
            }
        }
    }

    fn undo_entry(event: FileOpEvent) -> UndoEntry {
        match event {
            FileOpEvent::Complete { undo_entry: Some(entry), .. } => entry,
            other => panic!("expected an undoable completion, got {other:?}"),
        }
    }

    /// `root/proj` holding `a.txt` and `sub/b.txt`.
    fn make_project(root: &Path) -> PathBuf {
        let proj = root.join("proj");
        std::fs::create_dir_all(proj.join("sub")).unwrap();
        std::fs::write(proj.join("a.txt"), "a").unwrap();
        std::fs::write(proj.join("sub").join("b.txt"), "b").unwrap();
        proj
    }

    fn assert_project(proj: &Path) {
        assert_eq!(std::fs::read_to_string(proj.join("a.txt")).unwrap(), "a", "{}", proj.display());
        assert_eq!(std::fs::read_to_string(proj.join("sub").join("b.txt")).unwrap(), "b", "{}", proj.display());
    }

    fn move_and_undo(src_root: &Path, dest: &Path) {
        let proj = make_project(src_root);
        std::fs::create_dir_all(dest).unwrap();
        let entry = undo_entry(run(FileOpRequest::Move { sources: vec![proj.clone()], dest_dir: dest.to_path_buf() }));
        let UndoEntry::Move { items } = &entry else { panic!("{entry:?}") };
        assert_eq!(items.len(), 1, "only the top-level folder is recorded: {items:?}");
        assert_eq!(fold_path(&items[0].0), fold_path(&proj));
        assert_eq!(fold_path(&items[0].1), fold_path(&dest.join("proj")));
        assert!(!proj.exists());
        assert_project(&dest.join("proj"));

        run_undo_step_sync(entry).unwrap();
        assert_project(&proj);
        assert!(!dest.join("proj").exists());
    }

    struct ScratchDir(PathBuf);

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_create_folder_reports_actual_path_for_verbatim_parent() {
        let tmp = TempDir::new("ops_create");
        let occupied = tmp.path().join("New folder");
        std::fs::create_dir(&occupied).unwrap();
        let request = FileOpRequest::CreateFolder {
            parent_dir: crate::fs::to_extended_path(tmp.path()),
            name: None,
        };
        let event = run(request);
        let FileOpEvent::Complete { created_path: Some(path), .. } = event else {
            panic!("{event:?}");
        };
        assert_eq!(path, tmp.path().join("New folder (2)"));
        assert!(path.is_dir() && occupied.is_dir());
    }

    #[test]
    fn test_copy_nested_folder_records_only_top_level() {
        let tmp = TempDir::new("ops_copy_nested");
        let proj = make_project(&tmp.path().join("src"));
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&dest).unwrap();

        let entry = undo_entry(run(FileOpRequest::Copy {
            sources: vec![crate::fs::to_extended_path(&proj)],
            dest_dir: crate::fs::to_extended_path(&dest),
        }));
        let UndoEntry::Copy { created, recycled_after_filetime: None } = entry else { panic!("{entry:?}") };
        assert_eq!(created.len(), 1, "only the top-level folder is recorded: {created:?}");
        assert_eq!(fold_path(&created[0]), fold_path(&dest.join("proj")));
        assert_project(&created[0]);
        assert_project(&proj);
    }

    #[test]
    fn test_move_nested_folder_same_volume_records_only_top_level_and_undoes() {
        let tmp = TempDir::new("ops_move_nested");
        move_and_undo(&tmp.path().join("src"), &tmp.path().join("dest"));
    }

    /// Runs when `%TEMP%` and the crate's `target` folder live on different volumes.
    #[test]
    fn test_move_nested_folder_cross_volume_records_only_top_level_and_undoes() {
        let tmp = TempDir::new("ops_move_xvol");
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        if same_volume(tmp.path(), &target) {
            eprintln!("skipping: {} and {} share a volume", tmp.path().display(), target.display());
            return;
        }
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let scratch = ScratchDir(target.join(format!("oxidir_ops_xvol_{}_{nanos}", std::process::id())));
        std::fs::create_dir_all(&scratch.0).unwrap();
        move_and_undo(&tmp.path().join("src"), &scratch.0);
    }

    #[test]
    fn test_move_with_collisions_records_renamed_targets_and_undoes() {
        let tmp = TempDir::new("ops_move_collide");
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        let proj = make_project(&src);
        std::fs::write(src.join("f.txt"), "f").unwrap();
        std::fs::create_dir_all(dest.join("proj")).unwrap();
        std::fs::write(dest.join("f.txt"), "existing").unwrap();
        let sources = vec![src.join("f.txt"), proj.clone()];

        let entry = undo_entry(run(FileOpRequest::Move { sources: sources.clone(), dest_dir: dest.clone() }));
        let UndoEntry::Move { items } = &entry else { panic!("{entry:?}") };
        assert_eq!(items.len(), 2, "{items:?}");
        assert!(items.iter().zip(&sources).all(|((s, _), want)| fold_path(s) == fold_path(want)));
        assert!(items.iter().all(|(_, d)| d.parent() == Some(dest.as_path()) && !d.ends_with("f.txt") && !d.ends_with("proj")));
        assert_eq!(std::fs::read_to_string(dest.join("f.txt")).unwrap(), "existing");

        run_undo_step_sync(entry).unwrap();
        assert_eq!(std::fs::read_to_string(src.join("f.txt")).unwrap(), "f");
        assert_project(&proj);
        let mut left: Vec<String> =
            std::fs::read_dir(&dest).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["f.txt", "proj"], "pre-existing items are untouched");
    }

    #[test]
    fn test_move_success_codes_and_landing_check() {
        use windows::Win32::UI::Shell::{COPYENGINE_S_ALREADY_DONE, COPYENGINE_S_MERGE, COPYENGINE_S_USER_IGNORED};
        assert!(is_move_success(S_OK));
        assert!(is_move_success(COPYENGINE_S_DONT_PROCESS_CHILDREN));
        assert!(is_move_success(COPYENGINE_S_NOT_HANDLED));
        for skipped in [COPYENGINE_S_MERGE, COPYENGINE_S_USER_IGNORED, COPYENGINE_S_ALREADY_DONE, E_ABORT] {
            assert!(!is_move_success(skipped), "{skipped:?}");
        }

        let tmp = TempDir::new("ops_landed");
        let gone = tmp.path().join("gone");
        let here = tmp.path().join("here");
        std::fs::write(&here, "x").unwrap();
        let moved = vec![(gone.clone(), here.clone()), (here.clone(), here.clone()), (gone.clone(), tmp.path().join("missing"))];
        assert_eq!(landed_moves(&moved), [(gone, here)]);
    }

    #[test]
    fn test_top_level_keys_fold_case_verbatim_and_trailing_separator() {
        let keys = top_level_keys(&[PathBuf::from(r"\\?\C:\Data\Proj\")]);
        assert!(keys.contains(&fold_path(Path::new(r"c:\data\PROJ"))));
        assert!(!keys.contains(&fold_path(Path::new(r"C:\Data\Proj\a.txt"))));
    }

    #[test]
    fn test_strip_verbatim_binding_vs_comparison() {
        assert_eq!(strip_verbatim_for_shell(Path::new(r"\\?\C:\Data\report.txt")), PathBuf::from(r"C:\Data\report.txt"));
        assert_eq!(strip_verbatim_for_shell(Path::new(r"\\?\C:\Data\report.")), PathBuf::from(r"\\?\C:\Data\report."));
        assert_eq!(strip_verbatim_for_shell(Path::new(r"\\?\C:\Data\report ")), PathBuf::from(r"\\?\C:\Data\report "));
        assert_eq!(strip_verbatim_for_shell(Path::new(r"\\?\C:\dir \file.txt")), PathBuf::from(r"\\?\C:\dir \file.txt"));
        let long_dos = format!(r"C:\{}\file.txt", "a".repeat(250));
        let long_verbatim = format!(r"\\?\{long_dos}");
        assert_eq!(strip_verbatim_for_shell(Path::new(&long_verbatim)), PathBuf::from(&long_verbatim));
        assert_eq!(fold_path(Path::new(&long_dos)), fold_path(Path::new(&long_verbatim)));
    }
}
