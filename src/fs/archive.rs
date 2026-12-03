//! Native `.zip` inspection, compression and Zip-Slip-safe extraction.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use compact_str::CompactString;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use super::batch_rename::{is_reserved_device_name, move_no_replace};
use super::cache::normalize_cache_key;
use super::{extension_of, FILE_ATTRIBUTE_REPARSE_POINT_BIT};

pub const ZIP_LIST_DEFAULT_LIMIT: usize = 300;

const CHUNK_BYTES: usize = 64 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);
const CANCELLED_MESSAGE: &str = "Cancelled";
/// FILETIME ticks between 1601-01-01 and 1970-01-01.
const UNIX_EPOCH_FILETIME: u64 = 116_444_736_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntryInfo {
    pub name: CompactString,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipSummary {
    /// First `limit` entries in archive order.
    pub entries: Vec<ZipEntryInfo>,
    pub total_entries: usize,
    pub total_uncompressed_bytes: u64,
    pub total_compressed_bytes: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveEvent {
    /// Throttled to ~20 Hz; `bytes_done / total_bytes` is the progress-bar fraction.
    Progress {
        op_label: String,
        completed_items: u64,
        total_items: u64,
        bytes_done: u64,
        total_bytes: u64,
        current_name: String,
    },
    /// `affected_dir` should be rescanned; `output_path` is the new `.zip` or extraction folder.
    Complete {
        op_label: String,
        affected_dir: PathBuf,
        output_path: PathBuf,
    },
    Cancelled,
    Error {
        message: String,
    },
}

fn is_reparse(meta: &std::fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT_BIT != 0 || meta.file_type().is_symlink()
}

/// First free `"<stem><suffix>"`, `"<stem> (2)<suffix>"`, ... inside `parent`.
fn unique_name_with_suffix(parent: &Path, stem: &str, suffix: &str) -> PathBuf {
    let first = parent.join(format!("{stem}{suffix}"));
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    (2u32..)
        .map(|n| parent.join(format!("{stem} ({n}){suffix}")))
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .unwrap_or(first)
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    }
}

fn file_name_lossy(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Explorer-style "Send to > Compressed folder" target: named after the first source
/// (`report.docx` -> `report.zip`, folder `src` -> `src.zip`), deduplicated with ` (2)`.
pub fn unique_zip_dest(parent_dir: &Path, sources: &[PathBuf]) -> PathBuf {
    let stem = sources
        .first()
        .map(|src| {
            let name = file_name_lossy(src);
            if src.is_dir() {
                name
            } else {
                split_extension(&name).0.to_string()
            }
        })
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Archive".to_string());
    unique_name_with_suffix(parent_dir, &stem, ".zip")
}

/// "Extract Here" folder named after the archive (`photos.zip` -> `photos`, `photos (2)`, ...).
pub fn unique_extract_subfolder(parent_dir: &Path, zip_path: &Path) -> PathBuf {
    let name = file_name_lossy(zip_path);
    let stem = match extension_of(&name) {
        Some(ext) if ext.eq_ignore_ascii_case("zip") => &name[..name.len() - ext.len() - 1],
        _ => name.as_str(),
    };
    let stem = if stem.trim().is_empty() { "Extracted" } else { stem };
    unique_name_with_suffix(parent_dir, stem, "")
}

fn open_archive(zip_path: &Path) -> Result<ZipArchive<BufReader<File>>, String> {
    let file = File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    ZipArchive::new(BufReader::new(file)).map_err(|e| format!("{}: {e}", zip_path.display()))
}

/// Reads the central directory without decompressing anything.
pub fn inspect_zip_sync(zip_path: &Path, limit: usize) -> Result<ZipSummary, String> {
    let mut archive = open_archive(zip_path)?;
    let total_entries = archive.len();
    let mut summary = ZipSummary {
        entries: Vec::with_capacity(total_entries.min(limit)),
        total_entries,
        total_uncompressed_bytes: 0,
        total_compressed_bytes: 0,
        truncated: total_entries > limit,
    };
    for i in 0..total_entries {
        let file = archive.by_index_raw(i).map_err(|e| e.to_string())?;
        summary.total_uncompressed_bytes = summary.total_uncompressed_bytes.saturating_add(file.size());
        summary.total_compressed_bytes = summary.total_compressed_bytes.saturating_add(file.compressed_size());
        if summary.entries.len() < limit {
            summary.entries.push(ZipEntryInfo {
                name: CompactString::from(file.name()),
                uncompressed_size: file.size(),
                compressed_size: file.compressed_size(),
                is_dir: file.is_dir(),
            });
        }
    }
    Ok(summary)
}

pub fn list_zip_entries_sync(zip_path: &Path, limit: usize) -> Result<Vec<ZipEntryInfo>, String> {
    inspect_zip_sync(zip_path, limit).map(|s| s.entries)
}

fn filetime_to_zip_datetime(filetime: u64) -> Option<DateTime> {
    let utc = FILETIME {
        dwLowDateTime: filetime as u32,
        dwHighDateTime: (filetime >> 32) as u32,
    };
    let mut local = FILETIME::default();
    let mut st = SYSTEMTIME::default();
    // SAFETY: all pointers reference valid stack locals.
    let ok = unsafe { FileTimeToLocalFileTime(&utc, &mut local).is_ok() && FileTimeToSystemTime(&local, &mut st).is_ok() };
    if !ok {
        return None;
    }
    DateTime::from_date_and_time(
        st.wYear,
        st.wMonth as u8,
        st.wDay as u8,
        st.wHour as u8,
        st.wMinute as u8,
        (st.wSecond as u8).min(58) & !1,
    )
    .ok()
}

fn zip_datetime_to_system_time(dt: DateTime) -> Option<SystemTime> {
    let local = SYSTEMTIME {
        wYear: dt.year(),
        wMonth: dt.month() as u16,
        wDay: dt.day() as u16,
        wHour: dt.hour() as u16,
        wMinute: dt.minute() as u16,
        wSecond: dt.second() as u16,
        ..Default::default()
    };
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    // SAFETY: all pointers reference valid stack locals.
    let ok = unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_ok() && SystemTimeToFileTime(&utc, &mut ft).is_ok()
    };
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (ok && ticks >= UNIX_EPOCH_FILETIME)
        .then(|| SystemTime::UNIX_EPOCH + Duration::from_nanos((ticks - UNIX_EPOCH_FILETIME) * 100))
}

struct PlannedItem {
    path: PathBuf,
    /// `/`-separated archive name; directories end with `/`.
    name: String,
    is_dir: bool,
    size: u64,
    modified_filetime: u64,
}

fn system_time_to_filetime(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| UNIX_EPOCH_FILETIME + (d.as_nanos() / 100) as u64)
        .unwrap_or(0)
}

fn plan_sources(sources: &[PathBuf], skip_keys: &[String], cancel: &AtomicBool) -> Result<Vec<PlannedItem>, String> {
    let skipped = |p: &Path| skip_keys.contains(&normalize_cache_key(p));
    let mut items = Vec::new();
    let mut top_names: HashSet<String> = HashSet::new();
    for src in sources {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED_MESSAGE.into());
        }
        let meta = std::fs::symlink_metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
        if is_reparse(&meta) || skipped(src) {
            continue;
        }
        let name = file_name_lossy(src);
        if name.is_empty() {
            return Err(format!("Cannot compress {}", src.display()));
        }
        let (stem, ext) = if meta.is_dir() { (name.as_str(), "") } else { split_extension(&name) };
        let mut top = name.clone();
        let mut n = 2;
        while !top_names.insert(top.to_lowercase()) {
            top = format!("{stem} ({n}){ext}");
            n += 1;
        }
        let modified = meta.modified().map(system_time_to_filetime).unwrap_or(0);
        if !meta.is_dir() {
            items.push(PlannedItem { path: src.clone(), name: top, is_dir: false, size: meta.len(), modified_filetime: modified });
            continue;
        }
        items.push(PlannedItem { path: src.clone(), name: format!("{top}/"), is_dir: true, size: 0, modified_filetime: modified });
        let mut stack = vec![(src.clone(), format!("{top}/"))];
        while let Some((dir, prefix)) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED_MESSAGE.into());
            }
            let mut children: Vec<_> = std::fs::read_dir(&dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .collect::<Result<_, _>>()
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            children.sort_by_key(|c| c.file_name());
            let mut subdirs = Vec::new();
            for child in children {
                let path = child.path();
                let meta = child.metadata().map_err(|e| format!("{}: {e}", path.display()))?;
                if is_reparse(&meta) || skipped(&path) {
                    continue;
                }
                let name = format!("{prefix}{}", child.file_name().to_string_lossy());
                let modified = meta.modified().map(system_time_to_filetime).unwrap_or(0);
                if meta.is_dir() {
                    let dir_name = format!("{name}/");
                    items.push(PlannedItem { path: path.clone(), name: dir_name.clone(), is_dir: true, size: 0, modified_filetime: modified });
                    subdirs.push((path, dir_name));
                } else {
                    items.push(PlannedItem { path, name, is_dir: false, size: meta.len(), modified_filetime: modified });
                }
            }
            stack.extend(subdirs.into_iter().rev());
        }
    }
    Ok(items)
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Zips `sources` (files and folders, recursively) into `dest_zip`. Reparse points are skipped.
/// Writes to a temp file beside `dest_zip` and renames it into place only on success; never
/// overwrites an existing `dest_zip`.
///
/// `on_progress(completed_items, total_items, bytes_done, total_bytes, current_name)`.
pub fn compress_to_zip_sync(
    sources: &[PathBuf],
    dest_zip: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64, u64, u64, &str),
) -> Result<PathBuf, String> {
    if sources.is_empty() {
        return Err("Nothing to compress".into());
    }
    if std::fs::symlink_metadata(dest_zip).is_ok() {
        return Err(format!("\"{}\" already exists", dest_zip.display()));
    }
    let parent = dest_zip
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("Invalid destination {}", dest_zip.display()))?;
    let temp = parent.join(format!(
        ".{}.{}-{}.chalz-tmp",
        file_name_lossy(dest_zip),
        std::process::id(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let skip_keys = [normalize_cache_key(dest_zip), normalize_cache_key(&temp)];
    let items = plan_sources(sources, &skip_keys, cancel)?;
    if items.is_empty() {
        return Err("No files or folders could be added to the ZIP archive".into());
    }

    let file = File::create_new(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
    let result = write_zip(file, &items, cancel, &mut on_progress)
        .and_then(|()| move_no_replace(&temp, dest_zip).map_err(|e| format!("{}: {e}", dest_zip.display())));
    match result {
        Ok(()) => Ok(dest_zip.to_path_buf()),
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            Err(e)
        }
    }
}

fn write_zip(
    file: File,
    items: &[PlannedItem],
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(u64, u64, u64, u64, &str),
) -> Result<(), String> {
    let total_items = items.len() as u64;
    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
    let mut bytes_done = 0u64;
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut zip = ZipWriter::new(BufWriter::with_capacity(256 * 1024, file));
    for (done, item) in items.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED_MESSAGE.into());
        }
        on_progress(done as u64, total_items, bytes_done, total_bytes, &item.name);
        let mut options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(item.size >= u32::MAX as u64);
        if let Some(dt) = filetime_to_zip_datetime(item.modified_filetime) {
            options = options.last_modified_time(dt);
        }
        if item.is_dir {
            zip.add_directory(item.name.as_str(), options).map_err(|e| e.to_string())?;
            continue;
        }
        let mut src = File::open(&item.path).map_err(|e| format!("{}: {e}", item.path.display()))?;
        zip.start_file(item.name.as_str(), options).map_err(|e| e.to_string())?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED_MESSAGE.into());
            }
            let n = match src.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("{}: {e}", item.path.display())),
            };
            zip.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            bytes_done += n as u64;
            on_progress(done as u64, total_items, bytes_done, total_bytes, &item.name);
        }
    }
    let writer = zip.finish().map_err(|e| e.to_string())?;
    writer.into_inner().map_err(|e| e.error().to_string())?;
    on_progress(total_items, total_items, bytes_done, total_bytes, "");
    Ok(())
}

struct ExtractItem {
    index: usize,
    components: Vec<String>,
    is_dir: bool,
    size: u64,
}

fn unsafe_path_error(name: &str) -> String {
    format!("Unsafe archive path \"{name}\"; nothing was extracted")
}

/// Lexically resolves an entry name into plain path components that stay inside the target.
fn safe_components(name: &str, enclosed: Option<PathBuf>) -> Result<Vec<String>, String> {
    let enclosed = enclosed.ok_or_else(|| unsafe_path_error(name))?;
    let mut out: Vec<String> = Vec::new();
    for component in enclosed.components() {
        match component {
            Component::Normal(part) => {
                let part = part.to_string_lossy();
                let invalid = part.ends_with(['.', ' '])
                    || part
                        .chars()
                        .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || (c as u32) < 32);
                if invalid || is_reserved_device_name(&part) {
                    return Err(unsafe_path_error(name));
                }
                out.push(part.into_owned());
            }
            Component::ParentDir => {
                out.pop().ok_or_else(|| unsafe_path_error(name))?;
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => return Err(unsafe_path_error(name)),
        }
    }
    Ok(out)
}

/// Walks/creates `components` under `base`, refusing to pass through any reparse point or file.
fn ensure_real_dirs(base: &Path, components: &[String]) -> Result<PathBuf, String> {
    let mut cur = base.to_path_buf();
    for part in components {
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) if is_reparse(&meta) => {
                return Err(format!("Refusing to extract through link {}", cur.display()));
            }
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{} already exists as a file", cur.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&cur).map_err(|e| format!("{}: {e}", cur.display()))?;
            }
            Err(e) => return Err(format!("{}: {e}", cur.display())),
        }
    }
    Ok(cur)
}

/// Extracts every entry into `dest_dir` (created if missing). Every entry name is validated
/// before anything is written, so an archive containing an escaping path (`../x`, `C:\x`) is
/// rejected with zero files written. Existing links under `dest_dir` are never traversed and
/// existing files are never overwritten (collisions become `name (2).ext`). Symlink entries are
/// skipped. If `dest_dir` was created by this call it is removed on cancel or error.
///
/// `on_progress(completed_items, total_items, bytes_done, total_bytes, current_name)`.
pub fn extract_zip_sync(
    zip_path: &Path,
    dest_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64, u64, u64, &str),
) -> Result<PathBuf, String> {
    let mut archive = open_archive(zip_path)?;
    let mut plan = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive.by_index_raw(index).map_err(|e| e.to_string())?;
        let components = safe_components(file.name(), file.enclosed_name())?;
        if file.is_symlink() || components.is_empty() {
            continue;
        }
        plan.push(ExtractItem { index, components, is_dir: file.is_dir(), size: file.size() });
    }

    let mut created_dest = false;
    let dest_meta = match std::fs::symlink_metadata(dest_dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = dest_dir.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            // Claim the final directory atomically so cancellation only removes our own directory.
            match std::fs::create_dir(dest_dir) {
                Ok(()) => created_dest = true,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("{}: {e}", dest_dir.display())),
            }
            std::fs::symlink_metadata(dest_dir)
        }
        meta => meta,
    };
    let dest_meta = dest_meta.map_err(|e| format!("{}: {e}", dest_dir.display()))?;
    if is_reparse(&dest_meta) {
        return Err(format!("Refusing to extract into link {}", dest_dir.display()));
    }
    if !dest_meta.is_dir() {
        return Err(format!("{} is not a folder", dest_dir.display()));
    }
    let result = extract_planned(&mut archive, &plan, dest_dir, cancel, &mut on_progress);
    if result.is_err() && created_dest {
        let _ = std::fs::remove_dir_all(dest_dir);
    }
    result.map(|()| dest_dir.to_path_buf())
}

fn extract_planned(
    archive: &mut ZipArchive<BufReader<File>>,
    plan: &[ExtractItem],
    dest_dir: &Path,
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(u64, u64, u64, u64, &str),
) -> Result<(), String> {
    let total_items = plan.len() as u64;
    let total_bytes: u64 = plan.iter().map(|i| i.size).sum();
    let mut bytes_done = 0u64;
    let mut buf = vec![0u8; CHUNK_BYTES];
    for (done, item) in plan.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED_MESSAGE.into());
        }
        let display_name = item.components.join("\\");
        on_progress(done as u64, total_items, bytes_done, total_bytes, &display_name);
        if item.is_dir {
            ensure_real_dirs(dest_dir, &item.components)?;
            continue;
        }
        let (file_name, parents) = item.components.split_last().expect("non-empty components");
        let parent = ensure_real_dirs(dest_dir, parents)?;
        let (stem, ext) = split_extension(file_name);
        let target = unique_name_with_suffix(&parent, stem, ext);
        let mut entry = archive.by_index(item.index).map_err(|e| format!("{display_name}: {e}"))?;
        let modified = entry.last_modified().and_then(zip_datetime_to_system_time);
        let mut out = File::create_new(&target).map_err(|e| format!("{}: {e}", target.display()))?;
        let copied = (|| -> Result<(), String> {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(CANCELLED_MESSAGE.into());
                }
                let n = match entry.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(format!("{display_name}: {e}")),
                };
                out.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", target.display()))?;
                bytes_done += n as u64;
                on_progress(done as u64, total_items, bytes_done, total_bytes, &display_name);
            }
            if let Some(t) = modified {
                let _ = out.set_modified(t);
            }
            Ok(())
        })();
        if let Err(e) = copied {
            drop(out);
            let _ = std::fs::remove_file(&target);
            return Err(e);
        }
    }
    on_progress(total_items, total_items, bytes_done, total_bytes, "");
    Ok(())
}

type ArchiveJob = Box<dyn FnOnce(&AtomicBool, &mut dyn FnMut(u64, u64, u64, u64, &str)) -> Result<PathBuf, String> + Send>;

fn spawn_archive_job(op_label: String, affected_dir: PathBuf, cancel: Arc<AtomicBool>, job: ArchiveJob) -> flume::Receiver<ArchiveEvent> {
    let (tx, rx) = flume::unbounded();
    std::thread::Builder::new()
        .name("chalz-archive".into())
        .spawn(move || {
            let mut last_emit: Option<Instant> = None;
            let mut progress = |completed_items: u64, total_items: u64, bytes_done: u64, total_bytes: u64, current_name: &str| {
                let now = Instant::now();
                let finished = completed_items == total_items;
                if !finished && last_emit.is_some_and(|t| now.duration_since(t) < PROGRESS_INTERVAL) {
                    return;
                }
                last_emit = Some(now);
                let _ = tx.send(ArchiveEvent::Progress {
                    op_label: op_label.clone(),
                    completed_items,
                    total_items,
                    bytes_done,
                    total_bytes,
                    current_name: current_name.to_string(),
                });
            };
            let result = job(&cancel, &mut progress);
            let event = match result {
                Ok(output_path) => ArchiveEvent::Complete { op_label: op_label.clone(), affected_dir, output_path },
                Err(_) if cancel.load(Ordering::Relaxed) => ArchiveEvent::Cancelled,
                Err(message) => ArchiveEvent::Error { message },
            };
            let _ = tx.send(event);
        })
        .expect("failed to spawn archive thread");
    rx
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        "item"
    } else {
        "items"
    }
}

/// Background `compress_to_zip_sync`; ends with exactly one `Complete`, `Cancelled` or `Error`.
pub fn compress_to_zip_async(sources: Vec<PathBuf>, dest_zip: PathBuf, cancel: Arc<AtomicBool>) -> flume::Receiver<ArchiveEvent> {
    let label = format!("Compressing {} {}", sources.len(), plural(sources.len()));
    let affected_dir = dest_zip.parent().map(Path::to_path_buf).unwrap_or_default();
    spawn_archive_job(
        label,
        affected_dir,
        cancel,
        Box::new(move |cancel, progress| compress_to_zip_sync(&sources, &dest_zip, cancel, progress)),
    )
}

/// Background `extract_zip_sync`; ends with exactly one `Complete`, `Cancelled` or `Error`.
pub fn extract_zip_async(zip_path: PathBuf, dest_dir: PathBuf, cancel: Arc<AtomicBool>) -> flume::Receiver<ArchiveEvent> {
    let label = format!("Extracting {}", file_name_lossy(&zip_path));
    let affected_dir = dest_dir.parent().map(Path::to_path_buf).unwrap_or_else(|| dest_dir.clone());
    spawn_archive_job(
        label,
        affected_dir,
        cancel,
        Box::new(move |cancel, progress| extract_zip_sync(&zip_path, &dest_dir, cancel, progress)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn no_progress(_: u64, _: u64, _: u64, _: u64, _: &str) {}

    #[test]
    fn test_zip_round_trip_compress_list_extract() {
        let tmp = TempDir::new("zip_roundtrip");
        let src = tmp.path().join("project");
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        write(&src.join("readme.txt"), b"hello zip");
        write(&src.join("nested").join("deep").join("data.bin"), &big);
        std::fs::create_dir_all(src.join("empty")).unwrap();
        let loose = tmp.path().join("loose.md");
        write(&loose, b"# notes");

        let dest = unique_zip_dest(tmp.path(), &[src.clone(), loose.clone()]);
        assert_eq!(dest, tmp.path().join("project.zip"));
        let cancel = AtomicBool::new(false);
        let mut progress_calls = 0;
        let extended_dest = crate::fs::to_extended_path(&dest);
        let extended_src = crate::fs::to_extended_path(&src);
        let out = compress_to_zip_sync(&[extended_src, loose], &extended_dest, &cancel, |_, _, _, _, _| progress_calls += 1).unwrap();
        assert_eq!(out, extended_dest);
        assert!(progress_calls > 0);
        assert_eq!(unique_zip_dest(tmp.path(), &[src.clone()]), tmp.path().join("project (2).zip"));

        let summary = inspect_zip_sync(&dest, ZIP_LIST_DEFAULT_LIMIT).unwrap();
        let names: Vec<&str> = summary.entries.iter().map(|e| e.name.as_str()).collect();
        for expected in ["project/", "project/readme.txt", "project/empty/", "project/nested/deep/data.bin", "loose.md"] {
            assert!(names.contains(&expected), "missing {expected} in {names:?}");
        }
        assert_eq!(summary.total_uncompressed_bytes, 9 + big.len() as u64 + 7);
        assert!(summary.total_compressed_bytes < summary.total_uncompressed_bytes);
        assert!(!summary.truncated);
        let limited = inspect_zip_sync(&dest, 2).unwrap();
        assert_eq!(limited.entries.len(), 2);
        assert!(limited.truncated);
        assert_eq!(list_zip_entries_sync(&dest, 3).unwrap().len(), 3);

        let target = unique_extract_subfolder(tmp.path(), &dest);
        assert_eq!(target, tmp.path().join("project (2)"));
        extract_zip_sync(&extended_dest, &crate::fs::to_extended_path(&target), &cancel, no_progress).unwrap();
        assert_eq!(std::fs::read(target.join("project").join("readme.txt")).unwrap(), b"hello zip");
        assert_eq!(std::fs::read(target.join("project").join("nested").join("deep").join("data.bin")).unwrap(), big);
        assert!(target.join("project").join("empty").is_dir());
        assert_eq!(std::fs::read(target.join("loose.md")).unwrap(), b"# notes");

        // Extracting again into the same folder never overwrites: collisions get " (2)".
        extract_zip_sync(&dest, &target, &cancel, no_progress).unwrap();
        assert_eq!(std::fs::read(target.join("loose (2).md")).unwrap(), b"# notes");
        assert!(target.join("project").join("readme (2).txt").is_file());
    }

    #[test]
    fn test_zip_slip_rejected_with_zero_writes() {
        let tmp = TempDir::new("zip_slip");
        let evil = tmp.path().join("evil.zip");
        {
            let mut zip = ZipWriter::new(File::create(&evil).unwrap());
            let opts = SimpleFileOptions::default();
            zip.start_file("good.txt", opts).unwrap();
            zip.write_all(b"fine").unwrap();
            zip.start_file("../escaped.txt", opts).unwrap();
            zip.write_all(b"pwned").unwrap();
            zip.finish().unwrap();
        }
        let dest = tmp.path().join("out");
        let cancel = AtomicBool::new(false);
        let err = extract_zip_sync(&evil, &dest, &cancel, no_progress).unwrap_err();
        assert!(err.starts_with("Unsafe archive path"), "{err}");
        assert!(!tmp.path().join("escaped.txt").exists());
        assert!(!dest.exists(), "nothing may be written when an entry is unsafe");

        let rx = extract_zip_async(evil.clone(), dest.clone(), Arc::new(AtomicBool::new(false)));
        let last = rx.iter().last().unwrap();
        assert!(matches!(last, ArchiveEvent::Error { .. }), "{last:?}");
        assert!(!tmp.path().join("escaped.txt").exists());
    }

    #[test]
    fn test_zip_trailing_dot_or_space_rejected_with_zero_writes() {
        let tmp = TempDir::new("zip_trailing");
        for (i, bad) in ["badname./file.txt", "badspace /file.txt", "dir/trailing.", "dir/trailing "].into_iter().enumerate() {
            let archive = tmp.path().join(format!("bad{i}.zip"));
            {
                let mut zip = ZipWriter::new(File::create(&archive).unwrap());
                let opts = SimpleFileOptions::default();
                zip.start_file("good.txt", opts).unwrap();
                zip.write_all(b"fine").unwrap();
                zip.start_file(bad, opts).unwrap();
                zip.write_all(b"undeletable").unwrap();
                zip.finish().unwrap();
            }
            let dest = tmp.path().join(format!("out{i}"));
            let err = extract_zip_sync(&archive, &dest, &AtomicBool::new(false), no_progress).unwrap_err();
            assert!(err.starts_with("Unsafe archive path"), "{bad}: {err}");
            assert!(!dest.exists(), "{bad}: nothing may be written");
        }
    }

    #[test]
    fn test_archive_complete_wins_over_late_cancel() {
        let tmp = TempDir::new("zip_late_cancel");
        let out = tmp.path().join("done.zip");
        let expected = out.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = spawn_archive_job(
            "late".into(),
            tmp.path().to_path_buf(),
            cancel,
            Box::new(move |cancel, _| {
                cancel.store(true, Ordering::Relaxed);
                Ok(out)
            }),
        );
        let last = rx.iter().last().unwrap();
        assert!(matches!(&last, ArchiveEvent::Complete { output_path, .. } if *output_path == expected), "{last:?}");
    }

    #[test]
    fn test_zip_extract_refuses_existing_junction() {
        let tmp = TempDir::new("zip_junction");
        let archive = tmp.path().join("a.zip");
        {
            let mut zip = ZipWriter::new(File::create(&archive).unwrap());
            zip.start_file("link/payload.txt", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
            zip.finish().unwrap();
        }
        let outside = tmp.path().join("outside");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(dest.join("link"))
            .arg(&outside)
            .output()
            .unwrap();
        assert!(status.status.success(), "mklink /J failed: {status:?}");
        let err = extract_zip_sync(&archive, &dest, &AtomicBool::new(false), no_progress).unwrap_err();
        assert!(err.contains("link"), "{err}");
        assert!(!outside.join("payload.txt").exists());
    }

    #[test]
    fn test_zip_cancel_cleans_up() {
        let tmp = TempDir::new("zip_cancel");
        let src = tmp.path().join("src");
        for i in 0..4 {
            write(&src.join(format!("f{i}.bin")), &vec![i as u8; 200_000]);
        }
        let dest = tmp.path().join("src.zip");
        let cancel = AtomicBool::new(false);
        let err = compress_to_zip_sync(&[src.clone()], &dest, &cancel, |_, _, bytes, _, _| {
            if bytes > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap_err();
        assert_eq!(err, CANCELLED_MESSAGE);
        assert!(!dest.exists());
        let leftovers: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().filter_map(Result::ok).map(|e| e.file_name()).collect();
        assert_eq!(leftovers, vec![std::ffi::OsString::from("src")], "temp file must be deleted");

        let pre_cancelled = Arc::new(AtomicBool::new(true));
        let events: Vec<_> = compress_to_zip_async(vec![src.clone()], dest.clone(), pre_cancelled).iter().collect();
        assert_eq!(events.last(), Some(&ArchiveEvent::Cancelled));
        assert!(!dest.exists());

        let events: Vec<_> = compress_to_zip_async(vec![src.clone()], dest.clone(), Arc::new(AtomicBool::new(false))).iter().collect();
        assert!(matches!(events.last(), Some(ArchiveEvent::Complete { output_path, .. }) if *output_path == dest));

        let out = tmp.path().join("extracted");
        let cancel = AtomicBool::new(false);
        let err = extract_zip_sync(&dest, &out, &cancel, |_, _, bytes, _, _| {
            if bytes > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap_err();
        assert_eq!(err, CANCELLED_MESSAGE);
        assert!(!out.exists(), "folder created by a cancelled extract is removed");
    }
}
