//! Windows metadata and background work for the custom Properties modal.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, SetLastError, ERROR_SUCCESS, FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::{
    FileTimeToLocalFileTime, GetCompressedFileSizeW, GetDiskFreeSpaceExW, GetDiskFreeSpaceW,
    GetDriveTypeW, GetFileAttributesExW, GetFileAttributesW, GetFileExInfoStandard,
    GetVolumeInformationW, GetVolumePathNameW, SetFileAttributesW, FILE_ATTRIBUTE_ARCHIVE,
    FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_SPARSE_FILE, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES,
    INVALID_FILE_ATTRIBUTES, INVALID_FILE_SIZE, WIN32_FILE_ATTRIBUTE_DATA,
};
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES,
};

use super::ole_drag::{strip_verbatim, strip_verbatim_for_shell, OleGuard};
use super::scanner::for_each_raw_entry;
use super::{extension_info, extension_of, intern_extension, to_extended_path};

const CANCELLED: &str = "Cancelled";
const SIZE_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const HASH_CHUNK_BYTES: usize = 256 * 1024;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;
static ATTRIBUTE_WRITES: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertiesKind {
    File,
    Folder,
    Drive,
    Multi {
        file_count: usize,
        folder_count: usize,
    },
}

#[derive(Debug, Clone)]
pub struct ItemProperties {
    pub kind: PropertiesKind,
    pub paths: Vec<PathBuf>,
    pub display_name: String,
    pub can_rename: bool,
    pub type_description: String,
    pub location: String,
    pub extension: Option<String>,
    pub size_bytes: u64,
    pub size_on_disk_bytes: u64,
    pub contains_files: u64,
    pub contains_folders: u64,
    pub needs_recursive_size: bool,
    pub created_filetime: Option<u64>,
    pub modified_filetime: Option<u64>,
    pub accessed_filetime: Option<u64>,
    pub readonly: Option<bool>,
    pub hidden: Option<bool>,
    pub system: bool,
    pub archive: bool,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
    pub drive_filesystem: Option<String>,
    pub drive_total_bytes: Option<u64>,
    pub drive_free_bytes: Option<u64>,
    pub can_edit_attributes: bool,
    pub can_hash: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertiesSizeEvent {
    Progress {
        size_bytes: u64,
        size_on_disk_bytes: u64,
        file_count: u64,
        dir_count: u64,
    },
    Complete {
        size_bytes: u64,
        size_on_disk_bytes: u64,
        file_count: u64,
        dir_count: u64,
        skipped_errors: u64,
        skipped_reparse_points: u64,
    },
    Error(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttributeUpdate {
    pub readonly: Option<bool>,
    pub hidden: Option<bool>,
}

pub fn load_properties_async(
    paths: Vec<PathBuf>,
) -> flume::Receiver<Result<ItemProperties, String>> {
    spawn_request("chalz-properties", move || load_properties(paths))
}

/// A single directory summary excludes the root itself. A multi-selection includes selected
/// directories. Cancellation ends the stream with `Error("Cancelled")`.
pub fn compute_properties_size_async(
    paths: Vec<PathBuf>,
    cancel: Arc<AtomicBool>,
) -> flume::Receiver<PropertiesSizeEvent> {
    let (tx, rx) = flume::unbounded();
    let events = tx.clone();
    let thread = std::thread::Builder::new()
        .name("chalz-properties-size".into())
        .spawn(move || {
            let event = match scan_sizes(&paths, &cancel, &events) {
                Ok(totals) => totals.complete(),
                Err(error) => PropertiesSizeEvent::Error(error),
            };
            let _ = events.send(event);
        });
    if let Err(error) = thread {
        let _ = tx.send(PropertiesSizeEvent::Error(format!(
            "Could not start Properties size scan: {error}"
        )));
    }
    rx
}

/// Applies the requested bits to the selected items and returns the number changed.
pub fn apply_attributes_async(
    paths: Vec<PathBuf>,
    update: AttributeUpdate,
) -> flume::Receiver<Result<usize, String>> {
    spawn_request("chalz-properties-attributes", move || {
        apply_attributes(&paths, update)
    })
}

pub fn compute_file_sha256_async(
    path: PathBuf,
    cancel: Arc<AtomicBool>,
) -> flume::Receiver<Result<String, String>> {
    spawn_request("chalz-properties-sha256", move || hash_file(&path, &cancel))
}

/// Formats the timestamp in local time. Zero and invalid FILETIMEs produce an empty string.
pub fn format_filetime_detailed(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    let utc = FILETIME {
        dwLowDateTime: ft as u32,
        dwHighDateTime: (ft >> 32) as u32,
    };
    let mut local = FILETIME::default();
    let mut date = SYSTEMTIME::default();
    // SAFETY: all pointers reference initialized stack values.
    let valid = unsafe {
        FileTimeToLocalFileTime(&utc, &mut local).is_ok()
            && FileTimeToSystemTime(&local, &mut date).is_ok()
    };
    if !valid {
        return String::new();
    }
    format!(
        "{:04}-{:02}-{:02}  {:02}:{:02}:{:02}",
        date.wYear, date.wMonth, date.wDay, date.wHour, date.wMinute, date.wSecond,
    )
}

fn spawn_request<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> flume::Receiver<Result<T, String>> {
    let (tx, rx) = flume::bounded(1);
    let reply = tx.clone();
    let thread = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if !reply.is_disconnected() {
                let _ = reply.send(work());
            }
        });
    if let Err(error) = thread {
        let _ = tx.send(Err(format!("Could not start {name}: {error}")));
    }
    rx
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn wide_text(buffer: &[u16]) -> &[u16] {
    &buffer[..buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len())]
}

fn extended_path(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() || path.as_os_str().encode_wide().any(|unit| unit == 0) {
        return Err("A Properties path is empty or contains a NUL character".into());
    }
    let absolute = std::path::absolute(path).map_err(|error| path_error(path, error))?;
    Ok(to_extended_path(&absolute))
}

fn path_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", strip_verbatim(path).display())
}

fn read_metadata(path: &Path) -> Result<WIN32_FILE_ATTRIBUTE_DATA, String> {
    let wide = wide_path(path);
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: the input is NUL-terminated and the output matches GetFileExInfoStandard.
    unsafe {
        GetFileAttributesExW(
            PCWSTR(wide.as_ptr()),
            GetFileExInfoStandard,
            (&mut data as *mut WIN32_FILE_ATTRIBUTE_DATA).cast(),
        )
    }
    .map_err(|error| path_error(path, error.message()))?;
    Ok(data)
}

fn join_words(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn optional_filetime(time: FILETIME) -> Option<u64> {
    let time = join_words(time.dwHighDateTime, time.dwLowDateTime);
    (time != 0).then_some(time)
}

fn has_attr(attrs: u32, flag: FILE_FLAGS_AND_ATTRIBUTES) -> bool {
    attrs & flag.0 != 0
}

fn drive_letter(path: &Path) -> Option<char> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    let (Some(Component::RootDir), None) = (components.next(), components.next()) else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            Some(char::from(letter.to_ascii_uppercase()))
        }
        _ => None,
    }
}

fn drive_type(path: &Path) -> Option<&'static str> {
    let root = wide_path(&strip_verbatim_for_shell(path));
    // SAFETY: the input is a NUL-terminated drive root with its trailing slash.
    match unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } {
        DRIVE_REMOVABLE => Some("Removable Drive"),
        DRIVE_FIXED => Some("Local Disk"),
        DRIVE_REMOTE => Some("Network Drive"),
        DRIVE_CDROM => Some("Optical Drive"),
        DRIVE_RAMDISK => Some("RAM Disk"),
        _ => None,
    }
}

#[derive(Default)]
struct DriveDetails {
    label: String,
    filesystem: Option<String>,
    total_bytes: Option<u64>,
    free_bytes: Option<u64>,
}

fn drive_details(path: &Path) -> DriveDetails {
    let root = wide_path(&strip_verbatim_for_shell(path));
    let mut label = [0u16; 261];
    let mut filesystem = [0u16; 261];
    let (mut total, mut free) = (0, 0);
    let mut details = DriveDetails::default();
    // SAFETY: the input is NUL-terminated, and the buffers and counters are writable.
    unsafe {
        if GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            Some(&mut label),
            None,
            None,
            None,
            Some(&mut filesystem),
        )
        .is_ok()
        {
            details.label = String::from_utf16_lossy(wide_text(&label));
            if !wide_text(&filesystem).is_empty() {
                details.filesystem = Some(String::from_utf16_lossy(wide_text(&filesystem)));
            }
        }
        if GetDiskFreeSpaceExW(
            PCWSTR(root.as_ptr()),
            None,
            Some(&mut total),
            Some(&mut free),
        )
        .is_ok()
        {
            details.total_bytes = Some(total);
            details.free_bytes = Some(free);
        }
    }
    details
}

struct SelectedItem {
    path: PathBuf,
    data: WIN32_FILE_ATTRIBUTE_DATA,
    drive: Option<(char, &'static str)>,
}

impl SelectedItem {
    fn load(path: &Path) -> Result<Self, String> {
        let path = extended_path(path)?;
        let drive =
            drive_letter(&path).and_then(|letter| drive_type(&path).map(|kind| (letter, kind)));
        let data = match read_metadata(&path) {
            Ok(data) => data,
            Err(_) if drive.is_some() => WIN32_FILE_ATTRIBUTE_DATA::default(),
            Err(error) => return Err(error),
        };
        Ok(Self { path, data, drive })
    }

    fn is_folder(&self) -> bool {
        self.drive.is_some() || has_attr(self.data.dwFileAttributes, FILE_ATTRIBUTE_DIRECTORY)
    }

    fn size_bytes(&self) -> u64 {
        if self.is_folder() {
            0
        } else {
            join_words(self.data.nFileSizeHigh, self.data.nFileSizeLow)
        }
    }

    fn type_description(&self) -> String {
        if let Some((_, kind)) = self.drive {
            return kind.into();
        }
        if self.is_folder() {
            return "File folder".into();
        }
        // SHGFI_USEFILEATTRIBUTES only looks up the type association. A base name works for
        // long paths and avoids resolving a link or opening the file a second time.
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        let wide: Vec<u16> = name.encode_wide().chain(std::iter::once(0)).collect();
        let mut info = SHFILEINFOW::default();
        // SAFETY: caller holds an STA; input is NUL-terminated and output matches SHFILEINFOW.
        let result = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut info),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
            )
        };
        let description = wide_text(&info.szTypeName);
        if result != 0 && !description.is_empty() {
            return String::from_utf16_lossy(description);
        }
        let name = name.to_string_lossy();
        extension_info(intern_extension(extension_of(&name).unwrap_or_default()))
            .label
            .into()
    }
}

fn load_properties(paths: Vec<PathBuf>) -> Result<ItemProperties, String> {
    let ole = OleGuard::init();
    if !ole.is_initialized() {
        return Err("Could not initialize the Properties STA".into());
    }
    let items = paths
        .iter()
        .map(|path| SelectedItem::load(path))
        .collect::<Result<Vec<_>, _>>()?;
    let first = items.first().ok_or("No items selected for Properties")?;
    let single = items.len() == 1;
    let file_count = items.iter().filter(|item| !item.is_folder()).count();
    let folder_count = items.len() - file_count;
    let kind = if !single {
        PropertiesKind::Multi {
            file_count,
            folder_count,
        }
    } else if first.drive.is_some() {
        PropertiesKind::Drive
    } else if first.is_folder() {
        PropertiesKind::Folder
    } else {
        PropertiesKind::File
    };

    let displayed_path = strip_verbatim(&first.path);
    let file_name = displayed_path
        .file_name()
        .unwrap_or(displayed_path.as_os_str())
        .to_string_lossy();
    let drive = if kind == PropertiesKind::Drive {
        drive_details(&first.path)
    } else {
        DriveDetails::default()
    };
    let display_name = match (single, first.drive) {
        (true, Some((letter, drive_type))) => {
            let label = if drive.label.is_empty() {
                drive_type
            } else {
                &drive.label
            };
            format!("{label} ({letter}:)")
        }
        (true, None) => file_name.to_string(),
        (false, _) => format!("{} items", items.len()),
    };
    let location = if kind == PropertiesKind::Drive {
        "This PC".into()
    } else if let Some(parent) = first
        .path
        .parent()
        .filter(|parent| items.iter().all(|item| item.path.parent() == Some(parent)))
    {
        strip_verbatim(parent).to_string_lossy().into_owned()
    } else if single {
        displayed_path.to_string_lossy().into_owned()
    } else {
        "Multiple Locations".into()
    };

    let first_type = first.type_description();
    let type_description = if items[1..]
        .iter()
        .all(|item| item.type_description() == first_type)
    {
        first_type
    } else {
        "Multiple Types".into()
    };
    let size_bytes = items
        .iter()
        .fold(0u64, |size, item| size.saturating_add(item.size_bytes()));
    let is_reparse = single && has_attr(first.data.dwFileAttributes, FILE_ATTRIBUTE_REPARSE_POINT);
    let symlink_target = if is_reparse {
        std::fs::read_link(&first.path)
            .ok()
            .map(|target| strip_verbatim(&target).to_string_lossy().into_owned())
    } else {
        None
    };
    let is_symlink = symlink_target.is_some()
        || (is_reparse
            && std::fs::symlink_metadata(&first.path).is_ok_and(|data| data.is_symlink()));
    let size_on_disk_bytes = if kind == PropertiesKind::File && !is_reparse {
        let allocated = compressed_size(&first.path).unwrap_or(size_bytes);
        round_to_cluster(allocated, cluster_size(&first.path, &mut HashMap::new()))
    } else {
        0
    };
    let can_edit_attributes = items.iter().all(|item| item.drive.is_none());
    let common_attribute = |flag| {
        let value = has_attr(first.data.dwFileAttributes, flag);
        (can_edit_attributes
            && items
                .iter()
                .all(|item| has_attr(item.data.dwFileAttributes, flag) == value))
        .then_some(value)
    };
    let timestamp = |time| {
        if single {
            optional_filetime(time)
        } else {
            None
        }
    };

    Ok(ItemProperties {
        kind,
        paths,
        display_name,
        can_rename: single && first.drive.is_none(),
        type_description,
        location,
        extension: (kind == PropertiesKind::File)
            .then(|| extension_of(&file_name).map(str::to_owned))
            .flatten(),
        size_bytes,
        size_on_disk_bytes,
        contains_files: if single { 0 } else { file_count as u64 },
        contains_folders: if single { 0 } else { folder_count as u64 },
        needs_recursive_size: matches!(kind, PropertiesKind::Folder | PropertiesKind::Multi { .. }),
        created_filetime: timestamp(first.data.ftCreationTime),
        modified_filetime: timestamp(first.data.ftLastWriteTime),
        accessed_filetime: timestamp(first.data.ftLastAccessTime),
        readonly: common_attribute(FILE_ATTRIBUTE_READONLY),
        hidden: common_attribute(FILE_ATTRIBUTE_HIDDEN),
        system: common_attribute(FILE_ATTRIBUTE_SYSTEM) == Some(true),
        archive: common_attribute(FILE_ATTRIBUTE_ARCHIVE) == Some(true),
        is_symlink,
        symlink_target,
        drive_filesystem: drive.filesystem,
        drive_total_bytes: drive.total_bytes,
        drive_free_bytes: drive.free_bytes,
        can_edit_attributes,
        can_hash: kind == PropertiesKind::File && !is_reparse,
    })
}

fn compressed_size(path: &Path) -> Option<u64> {
    let wide = wide_path(path);
    let mut high = 0;
    // SAFETY: the input is NUL-terminated and `high` is writable. A low word of all ones can
    // also be part of a successful result; clear last error before calling to distinguish it.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let low = GetCompressedFileSizeW(PCWSTR(wide.as_ptr()), Some(&mut high));
        (low != INVALID_FILE_SIZE || GetLastError() == ERROR_SUCCESS).then(|| join_words(high, low))
    }
}

fn query_cluster_size(directory: &[u16]) -> u64 {
    let (mut sectors, mut bytes) = (0, 0);
    // SAFETY: directory is NUL-terminated and both output counters are writable.
    if unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(directory.as_ptr()),
            Some(&mut sectors),
            Some(&mut bytes),
            None,
            None,
        )
    }
    .is_ok()
    {
        (u64::from(sectors) * u64::from(bytes)).max(1)
    } else {
        1
    }
}

fn cluster_size(path: &Path, volumes: &mut HashMap<Vec<u16>, u64>) -> u64 {
    let wide = wide_path(path);
    let mut volume = vec![0u16; wide.len().max(261) + 1];
    // SAFETY: input is NUL-terminated and the volume buffer is writable.
    if unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut volume) }.is_ok() {
        let len = wide_text(&volume).len();
        if len != 0 {
            volume.truncate(len + 1);
            return *volumes
                .entry(volume.clone())
                .or_insert_with(|| query_cluster_size(&volume));
        }
    }
    // The disk-space API also accepts a directory. If neither query is supported, use the
    // measured bytes without rounding by an assumed cluster size.
    query_cluster_size(&wide_path(path.parent().unwrap_or(path)))
}

fn round_to_cluster(size: u64, cluster: u64) -> u64 {
    size.div_ceil(cluster).saturating_mul(cluster)
}

#[derive(Default)]
struct SizeTotals {
    size_bytes: u64,
    size_on_disk_bytes: u64,
    file_count: u64,
    dir_count: u64,
    skipped_errors: u64,
    skipped_reparse_points: u64,
}

impl SizeTotals {
    fn add_file(&mut self, size: u64, allocated: u64, cluster: u64) {
        self.file_count += 1;
        self.size_bytes = self.size_bytes.saturating_add(size);
        self.size_on_disk_bytes = self
            .size_on_disk_bytes
            .saturating_add(round_to_cluster(allocated, cluster));
    }

    fn progress(&self) -> PropertiesSizeEvent {
        PropertiesSizeEvent::Progress {
            size_bytes: self.size_bytes,
            size_on_disk_bytes: self.size_on_disk_bytes,
            file_count: self.file_count,
            dir_count: self.dir_count,
        }
    }

    fn complete(self) -> PropertiesSizeEvent {
        PropertiesSizeEvent::Complete {
            size_bytes: self.size_bytes,
            size_on_disk_bytes: self.size_on_disk_bytes,
            file_count: self.file_count,
            dir_count: self.dir_count,
            skipped_errors: self.skipped_errors,
            skipped_reparse_points: self.skipped_reparse_points,
        }
    }
}

fn scan_sizes(
    paths: &[PathBuf],
    cancel: &AtomicBool,
    events: &flume::Sender<PropertiesSizeEvent>,
) -> Result<SizeTotals, String> {
    if paths.is_empty() {
        return Err("No items selected for Properties".into());
    }
    let stopped = || cancel.load(Ordering::Relaxed) || events.is_disconnected();
    let mut totals = SizeTotals::default();
    let mut volumes = HashMap::new();
    let mut pending = Vec::new();
    let mut first_error = None;
    let mut last_progress = Instant::now();
    let mut report = |totals: &SizeTotals| {
        if last_progress.elapsed() >= SIZE_PROGRESS_INTERVAL {
            let _ = events.send(totals.progress());
            last_progress = Instant::now();
        }
    };

    for path in paths {
        if stopped() {
            return Err(CANCELLED.into());
        }
        match extended_path(path).and_then(|path| read_metadata(&path).map(|data| (path, data))) {
            Ok((path, data)) => {
                let attrs = data.dwFileAttributes;
                if has_attr(attrs, FILE_ATTRIBUTE_REPARSE_POINT) {
                    totals.skipped_reparse_points += 1;
                } else {
                    let cluster = cluster_size(&path, &mut volumes);
                    if has_attr(attrs, FILE_ATTRIBUTE_DIRECTORY) {
                        if paths.len() > 1 {
                            totals.dir_count += 1;
                        }
                        pending.push((path, cluster, true));
                    } else {
                        let size = join_words(data.nFileSizeHigh, data.nFileSizeLow);
                        let allocated = compressed_size(&path).unwrap_or(size);
                        totals.add_file(size, allocated, cluster);
                    }
                }
            }
            Err(error) => {
                first_error.get_or_insert(error);
                totals.skipped_errors += 1;
            }
        }
        report(&totals);
    }
    if totals.skipped_errors == paths.len() as u64 {
        return Err(
            first_error.unwrap_or_else(|| "No readable items selected for Properties".into())
        );
    }

    while let Some((dir, cluster, selected_root)) = pending.pop() {
        if stopped() {
            return Err(CANCELLED.into());
        }
        // Check again before opening the directory in case an entry was replaced while queued.
        let listed = match read_metadata(&dir) {
            Ok(data) if has_attr(data.dwFileAttributes, FILE_ATTRIBUTE_REPARSE_POINT) => {
                totals.skipped_reparse_points += 1;
                continue;
            }
            Ok(_) => for_each_raw_entry(&dir, |entry| {
                if stopped() {
                    return false;
                }
                if has_attr(entry.attributes, FILE_ATTRIBUTE_REPARSE_POINT) {
                    totals.skipped_reparse_points += 1;
                } else if has_attr(entry.attributes, FILE_ATTRIBUTE_DIRECTORY) {
                    totals.dir_count += 1;
                    pending.push((dir.join(OsString::from_wide(entry.name16)), cluster, false));
                } else {
                    let allocated = if entry.attributes
                        & (FILE_ATTRIBUTE_COMPRESSED.0 | FILE_ATTRIBUTE_SPARSE_FILE.0)
                        != 0
                    {
                        compressed_size(&dir.join(OsString::from_wide(entry.name16)))
                            .unwrap_or(entry.size)
                    } else {
                        entry.size
                    };
                    totals.add_file(entry.size, allocated, cluster);
                }
                report(&totals);
                true
            })
            .map_err(|code| path_error(&dir, std::io::Error::from_raw_os_error(code as i32))),
            Err(error) => Err(error),
        };
        if let Err(error) = listed {
            if selected_root && paths.len() == 1 {
                return Err(error);
            }
            totals.skipped_errors += 1;
        }
        report(&totals);
    }
    if stopped() {
        Err(CANCELLED.into())
    } else {
        Ok(totals)
    }
}

fn apply_attributes(paths: &[PathBuf], update: AttributeUpdate) -> Result<usize, String> {
    let paths = paths
        .iter()
        .map(|path| extended_path(path))
        .collect::<Result<Vec<_>, _>>()?;
    if paths.is_empty() {
        return Err("No items selected for Properties".into());
    }
    if paths.iter().any(|path| drive_letter(path).is_some()) {
        return Err("Drive attributes cannot be edited".into());
    }
    if update == AttributeUpdate::default() {
        return Ok(0);
    }

    // Serialize read/modify/write across Properties updates so independent attribute changes
    // cannot overwrite one another. File I/O and the lock both stay off the UI thread.
    let _guard = ATTRIBUTE_WRITES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut changed = 0;
    for path in paths {
        let wide = wide_path(&path);
        // SAFETY: the input is NUL-terminated and stays alive for both calls.
        let current = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
        if current == INVALID_FILE_ATTRIBUTES {
            return Err(format!(
                "{changed} item(s) changed. {}",
                path_error(&path, std::io::Error::last_os_error())
            ));
        }
        let mut attrs = current;
        for (value, flag) in [
            (update.readonly, FILE_ATTRIBUTE_READONLY),
            (update.hidden, FILE_ATTRIBUTE_HIDDEN),
        ] {
            if let Some(value) = value {
                attrs = if value {
                    attrs | flag.0
                } else {
                    attrs & !flag.0
                };
            }
        }
        if attrs != current {
            // FILE_ATTRIBUTE_NORMAL is only valid by itself.
            attrs &= !FILE_ATTRIBUTE_NORMAL.0;
            if attrs == 0 {
                attrs = FILE_ATTRIBUTE_NORMAL.0;
            }
            // SAFETY: the path buffer is still live and attributes are a Win32 bitmask.
            unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)) }
                .map_err(|error| {
                    format!(
                        "{changed} item(s) changed. {}",
                        path_error(&path, error.message())
                    )
                })?;
            changed += 1;
        }
    }
    Ok(changed)
}

fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let extended = extended_path(path)?;
    let attrs = read_metadata(&extended)?.dwFileAttributes;
    if attrs & (FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
        return Err(path_error(path, "Select a regular file to compute SHA-256"));
    }
    let mut file = File::open(extended).map_err(|error| path_error(path, error))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; HASH_CHUNK_BYTES];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => hasher.update(&buffer[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(path_error(path, error)),
        }
    }
    if cancel.load(Ordering::Relaxed) {
        Err(CANCELLED.into())
    } else {
        Ok(format!("{:x}", hasher.finalize()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    const TIMEOUT: Duration = Duration::from_secs(10);

    fn load(paths: Vec<PathBuf>) -> ItemProperties {
        load_properties_async(paths)
            .recv_timeout(TIMEOUT)
            .unwrap()
            .unwrap()
    }

    fn size_result(rx: flume::Receiver<PropertiesSizeEvent>) -> PropertiesSizeEvent {
        loop {
            let event = rx.recv_timeout(TIMEOUT).unwrap();
            if !matches!(event, PropertiesSizeEvent::Progress { .. }) {
                return event;
            }
        }
    }

    #[test]
    fn single_file_reports_metadata_and_cluster_aligned_size() {
        let tmp = TempDir::new("properties_file");
        let file = tmp.path().join("example.txt");
        std::fs::write(&file, b"abc").unwrap();
        let file = to_extended_path(&file);

        let props = load(vec![file.clone()]);

        assert_eq!(props.kind, PropertiesKind::File);
        assert_eq!(props.paths, vec![file.clone()]);
        assert_eq!(props.display_name, "example.txt");
        assert_eq!(props.location, tmp.path().to_string_lossy());
        assert_eq!(props.extension.as_deref(), Some("txt"));
        assert!(!props.type_description.is_empty());
        assert_eq!(props.size_bytes, 3);
        let cluster = cluster_size(&file, &mut HashMap::new());
        assert!(cluster > 1);
        assert_eq!(props.size_on_disk_bytes, round_to_cluster(3, cluster));
        assert!(props.created_filetime.is_some());
        assert!(props.accessed_filetime.is_some());
        let modified = format_filetime_detailed(props.modified_filetime.unwrap());
        assert_eq!(modified.len(), 20);
        assert_eq!(&modified[10..12], "  ");
        assert_eq!(&modified[17..18], ":");
        assert!(format_filetime_detailed(0).is_empty());
        assert_eq!(props.readonly, Some(false));
        assert_eq!(props.hidden, Some(false));
        assert!(props.can_rename && props.can_hash && props.can_edit_attributes);
        assert!(!props.needs_recursive_size);
    }

    #[test]
    fn recursive_size_counts_files_and_folders_without_following_junctions() {
        let tmp = TempDir::new("properties_size");
        let nested = tmp.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        std::fs::write(tmp.path().join("a.txt"), b"abc").unwrap();
        std::fs::write(nested.join("b.txt"), b"0123456789").unwrap();
        std::fs::write(nested.join("empty.txt"), b"").unwrap();
        let link = nested.join("loop");
        let fixture = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(tmp.path())
            .output()
            .unwrap();
        assert!(fixture.status.success(), "{fixture:?}");

        let root = vec![tmp.path().to_path_buf()];
        let props = load(root.clone());
        let link_props = load(vec![link.clone()]);
        let result = size_result(compute_properties_size_async(
            root,
            Arc::new(AtomicBool::new(false)),
        ));
        let link_result = size_result(compute_properties_size_async(
            vec![link.clone()],
            Arc::new(AtomicBool::new(false)),
        ));
        std::fs::remove_dir(&link).unwrap();

        assert_eq!(props.kind, PropertiesKind::Folder);
        assert!(props.needs_recursive_size);
        assert_eq!(props.size_on_disk_bytes, 0);
        assert!(link_props.is_symlink);
        assert!(link_props.symlink_target.is_some());
        let cluster = cluster_size(&to_extended_path(tmp.path()), &mut HashMap::new());
        assert_eq!(
            result,
            PropertiesSizeEvent::Complete {
                size_bytes: 13,
                size_on_disk_bytes: round_to_cluster(3, cluster) + round_to_cluster(10, cluster),
                file_count: 3,
                dir_count: 1,
                skipped_errors: 0,
                skipped_reparse_points: 1,
            }
        );
        assert_eq!(
            link_result,
            PropertiesSizeEvent::Complete {
                size_bytes: 0,
                size_on_disk_bytes: 0,
                file_count: 0,
                dir_count: 0,
                skipped_errors: 0,
                skipped_reparse_points: 1,
            }
        );
    }

    #[test]
    fn recursive_size_cancels_before_touching_the_path() {
        let rx =
            compute_properties_size_async(vec![PathBuf::new()], Arc::new(AtomicBool::new(true)));
        assert_eq!(
            rx.recv_timeout(TIMEOUT).unwrap(),
            PropertiesSizeEvent::Error(CANCELLED.into())
        );
        assert_eq!(
            rx.recv_timeout(TIMEOUT),
            Err(flume::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn multi_selection_reports_mixed_attributes_and_counts_files_and_folders() {
        let tmp = TempDir::new("properties_multi");
        let file = tmp.path().join("one.txt");
        let folder = tmp.path().join("two");
        std::fs::write(&file, b"abc").unwrap();
        std::fs::create_dir(&folder).unwrap();
        let set = |hidden| AttributeUpdate {
            readonly: None,
            hidden: Some(hidden),
        };
        apply_attributes_async(vec![file.clone()], set(true))
            .recv_timeout(TIMEOUT)
            .unwrap()
            .unwrap();

        let selection = vec![file.clone(), folder];
        let props = load(selection.clone());
        let result = size_result(compute_properties_size_async(
            selection,
            Arc::new(AtomicBool::new(false)),
        ));
        apply_attributes_async(vec![file], set(false))
            .recv_timeout(TIMEOUT)
            .unwrap()
            .unwrap();

        assert_eq!(
            props.kind,
            PropertiesKind::Multi {
                file_count: 1,
                folder_count: 1
            }
        );
        assert_eq!(props.display_name, "2 items");
        assert_eq!(props.type_description, "Multiple Types");
        assert_eq!(props.location, tmp.path().to_string_lossy());
        assert_eq!(props.hidden, None);
        assert_eq!(props.readonly, Some(false));
        assert_eq!((props.contains_files, props.contains_folders), (1, 1));
        assert_eq!((props.size_bytes, props.size_on_disk_bytes), (3, 0));
        assert!(props.needs_recursive_size && props.can_edit_attributes);
        assert!(!props.can_hash && !props.can_rename);
        assert!(matches!(
            result,
            PropertiesSizeEvent::Complete {
                size_bytes: 3,
                file_count: 1,
                dir_count: 1,
                skipped_errors: 0,
                skipped_reparse_points: 0,
                ..
            }
        ));
    }

    #[test]
    fn attribute_updates_toggle_only_requested_bits_and_are_idempotent() {
        let tmp = TempDir::new("properties_attributes");
        let file = tmp.path().join("attrs.txt");
        std::fs::write(&file, b"keep this file").unwrap();
        let before = read_metadata(&to_extended_path(&file))
            .unwrap()
            .dwFileAttributes;
        let update = |readonly, hidden| AttributeUpdate { readonly, hidden };
        let apply = |change| {
            apply_attributes_async(vec![file.clone()], change)
                .recv_timeout(TIMEOUT)
                .unwrap()
                .unwrap()
        };

        let first = apply(update(Some(true), Some(true)));
        let repeated = apply(update(Some(true), Some(true)));
        let both = load(vec![file.clone()]);
        let second = apply(update(None, Some(false)));
        let hidden_cleared = load(vec![file.clone()]);
        let third = apply(update(Some(false), None));
        let after = read_metadata(&to_extended_path(&file))
            .unwrap()
            .dwFileAttributes;

        assert_eq!((first, repeated, second, third), (1, 0, 1, 1));
        assert_eq!((both.readonly, both.hidden), (Some(true), Some(true)));
        assert_eq!(
            (hidden_cleared.readonly, hidden_cleared.hidden),
            (Some(true), Some(false))
        );
        assert_eq!(before, after);
    }

    #[test]
    fn sha256_matches_abc_and_honors_cancellation() {
        let tmp = TempDir::new("properties_sha256");
        let file = tmp.path().join("abc.txt");
        std::fs::write(&file, b"abc").unwrap();
        let compute = |cancel| {
            compute_file_sha256_async(file.clone(), Arc::new(AtomicBool::new(cancel)))
                .recv_timeout(TIMEOUT)
                .unwrap()
        };

        assert_eq!(
            compute(false).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(compute(true), Err(CANCELLED.into()));
    }

    #[test]
    fn drive_properties_expose_volume_details_without_edit_actions() {
        let props = load(vec![PathBuf::from(r"C:\")]);

        assert_eq!(props.kind, PropertiesKind::Drive);
        assert!(props.display_name.ends_with(" (C:)"));
        assert_eq!(props.location, "This PC");
        assert!(props
            .drive_filesystem
            .as_deref()
            .is_some_and(|name| !name.is_empty()));
        let total = props.drive_total_bytes.unwrap();
        assert!(total > 0 && props.drive_free_bytes.unwrap() <= total);
        assert!(
            !props.can_hash
                && !props.can_rename
                && !props.can_edit_attributes
                && !props.needs_recursive_size
        );
    }
}
