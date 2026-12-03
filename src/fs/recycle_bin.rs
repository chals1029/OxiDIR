//! Read-only Recycle Bin listing (`$I`/`$R` pairs), restore, and empty.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use compact_str::CompactString;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_NOT_SAME_DEVICE, E_UNEXPECTED};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHQueryRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
    SHQUERYRBINFO,
};

use super::batch_rename::move_no_replace;
use super::ops::shell_move_resolving_collision;
use super::{
    extension_info, extension_of, format_filetime_local, format_size, intern_extension, ComApartment, IconCategory,
};

const DRIVE_FIXED: u32 = 3;
const V1_PATH_BYTES: usize = 520;
const MAX_PATH_CHARS: usize = 32_767;

#[derive(Debug, Clone)]
pub struct RecycleItem {
    /// Stable id derived from `meta_path` (FNV-1a).
    pub id: u64,
    pub original_name: CompactString,
    pub original_path: PathBuf,
    pub original_dir: CompactString,
    /// The `$R...` file/folder inside `$Recycle.Bin`.
    pub data_path: PathBuf,
    /// The `$I...` metadata file.
    pub meta_path: PathBuf,
    pub size: u64,
    pub deleted_filetime: u64,
    pub is_dir: bool,
    pub category: IconCategory,
}

impl RecycleItem {
    pub fn deleted_label(&self) -> CompactString {
        format_filetime_local(self.deleted_filetime)
    }

    pub fn size_label(&self) -> CompactString {
        format_size(self.size)
    }

    pub fn type_label(&self) -> CompactString {
        if self.is_dir {
            return CompactString::const_new("File folder");
        }
        match extension_of(&self.original_name) {
            Some(ext) => extension_info(intern_extension(ext)).label,
            None => CompactString::const_new("File"),
        }
    }
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn utf16_until_nul(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect()
}

/// Parses a `$I` file: returns `(size, deleted_filetime, original_path)`.
/// v1 (Vista-8): header + fixed 520-byte path. v2 (Win10+): header + `u32` char count + path.
pub fn parse_recycle_metadata(bytes: &[u8]) -> Option<(u64, u64, PathBuf)> {
    let version = read_u64(bytes, 0)?;
    let size = (read_u64(bytes, 8)? as i64).max(0) as u64;
    let filetime = read_u64(bytes, 16)?;
    let wide = match version {
        1 => utf16_until_nul(bytes.get(24..24 + V1_PATH_BYTES)?),
        2 => {
            let chars = read_u32(bytes, 24)? as usize;
            if chars == 0 || chars > MAX_PATH_CHARS {
                return None;
            }
            utf16_until_nul(bytes.get(28..28 + chars * 2)?)
        }
        _ => return None,
    };
    if wide.is_empty() {
        return None;
    }
    Some((size, filetime, PathBuf::from(OsString::from_wide(&wide))))
}

fn fnv1a(path: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_os_str().as_encoded_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn fixed_drive_roots() -> Vec<PathBuf> {
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .filter_map(|bit| {
            let root = format!("{}:\\", (b'A' + bit) as char);
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: NUL-terminated root path.
            let kind = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
            (kind == DRIVE_FIXED).then(|| PathBuf::from(root))
        })
        .collect()
}

fn item_from_meta(meta_path: PathBuf) -> Option<RecycleItem> {
    let file_name = meta_path.file_name()?.to_str()?;
    let suffix = file_name.strip_prefix("$I")?;
    let bytes = std::fs::read(&meta_path).ok()?;
    let (size, deleted_filetime, original_path) = parse_recycle_metadata(&bytes)?;
    let data_path = meta_path.with_file_name(format!("$R{suffix}"));
    let data_meta = std::fs::symlink_metadata(&data_path).ok()?;
    let is_dir = data_meta.is_dir();
    let size = if size == 0 && !is_dir { data_meta.len() } else { size };

    let original_name = CompactString::from(original_path.file_name()?.to_string_lossy());
    let original_dir = original_path
        .parent()
        .map(|p| CompactString::from(p.to_string_lossy()))
        .unwrap_or_default();
    let category = if is_dir {
        IconCategory::Folder
    } else {
        extension_of(&original_name)
            .map(|ext| extension_info(intern_extension(ext)).category)
            .unwrap_or_default()
    };
    Some(RecycleItem {
        id: fnv1a(&meta_path),
        original_name,
        original_path,
        original_dir,
        data_path,
        meta_path,
        size,
        deleted_filetime,
        is_dir,
        category,
    })
}

/// Blocking: lists Recycle Bin items on all fixed drives in SID folders this user can read,
/// newest deletion first. Call off the UI thread.
pub fn list_recycle_bin_sync() -> Vec<RecycleItem> {
    let mut items = Vec::new();
    for root in fixed_drive_roots() {
        let Ok(sids) = std::fs::read_dir(root.join("$Recycle.Bin")) else {
            continue;
        };
        for sid in sids.flatten() {
            let Ok(files) = std::fs::read_dir(sid.path()) else {
                continue;
            };
            items.extend(
                files
                    .flatten()
                    .filter(|f| f.file_name().to_string_lossy().starts_with("$I"))
                    .filter_map(|f| item_from_meta(f.path())),
            );
        }
    }
    items.sort_by(|a, b| b.deleted_filetime.cmp(&a.deleted_filetime));
    items
}

pub fn list_recycle_bin_async() -> flume::Receiver<Vec<RecycleItem>> {
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("chalz-recycle-list".into())
        .spawn(move || {
            let _ = tx.send(list_recycle_bin_sync());
        })
        .expect("failed to spawn recycle bin thread");
    rx
}

const MAX_RESTORE_ATTEMPTS: u32 = 1000;

/// Destination candidates: `path` itself, then `stem (2).ext`, `stem (3).ext`, ...
/// (folders: `name (2)`).
fn restore_candidates(path: &Path, is_dir: bool) -> impl Iterator<Item = PathBuf> + '_ {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match (is_dir, name.rfind('.')) {
        (false, Some(dot)) if dot > 0 => (name[..dot].to_string(), name[dot..].to_string()),
        _ => (name.clone(), String::new()),
    };
    std::iter::once(path.to_path_buf())
        .chain((2u32..).map(move |n| parent.join(format!("{stem} ({n}){ext}"))))
        .take(MAX_RESTORE_ATTEMPTS as usize)
}

/// Moves the `$R` data to the first free candidate. Each attempt is an atomic no-replace move,
/// so a file created at the destination after any existence check is never overwritten.
pub(crate) fn restore_one(item: &RecycleItem, com: &mut Option<ComApartment>) -> Result<PathBuf, String> {
    let parent = item
        .original_path
        .parent()
        .ok_or_else(|| format!("{}: no parent folder", item.original_path.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;

    let mut restored = None;
    for dest in restore_candidates(&item.original_path, item.is_dir) {
        match move_no_replace(&item.data_path, &dest) {
            Ok(()) => {
                restored = Some(dest);
                break;
            }
            Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE.0 as i32) => {
                if std::fs::symlink_metadata(&dest).is_ok() {
                    continue;
                }
                com.get_or_insert_with(ComApartment::sta);
                let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                restored = Some(shell_move_resolving_collision(&item.data_path, parent, &name)?);
                break;
            }
            // Moving onto an existing folder can surface as access-denied rather than
            // already-exists, so any failure with an occupied destination tries the next name.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists || std::fs::symlink_metadata(&dest).is_ok() => {
                continue;
            }
            Err(e) => return Err(format!("{}: {e}", item.original_name)),
        }
    }
    let dest = restored.ok_or_else(|| format!("{}: no free name to restore to", item.original_path.display()))?;
    // Only drop the metadata once the data is out of the bin.
    if std::fs::symlink_metadata(&item.data_path).is_err() {
        let _ = std::fs::remove_file(&item.meta_path);
    }
    Ok(dest)
}

/// Restores items to their original locations (auto-renaming instead of overwriting).
/// Sends `Ok(restored_count)` when all succeed, otherwise `Err` describing the first failure.
pub fn restore_recycle_items_async(items: Vec<RecycleItem>) -> flume::Receiver<Result<usize, String>> {
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("chalz-recycle-restore".into())
        .spawn(move || {
            let mut com = None;
            let mut restored = 0usize;
            let mut first_error = None;
            for item in &items {
                match restore_one(item, &mut com) {
                    Ok(_) => restored += 1,
                    Err(e) => {
                        first_error.get_or_insert(e);
                    }
                }
            }
            let result = match first_error {
                None => Ok(restored),
                Some(e) => Err(format!("Restored {restored} of {} items. {e}", items.len())),
            };
            let _ = tx.send(result);
        })
        .expect("failed to spawn restore thread");
    rx
}

/// Permanently empties the Recycle Bin on all drives (no UI). An already-empty bin is `Ok`.
pub fn empty_recycle_bin_async() -> flume::Receiver<Result<(), String>> {
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("chalz-recycle-empty".into())
        .spawn(move || {
            let _com = ComApartment::sta();
            // SAFETY: null root path means all drives; no window handle.
            let result = unsafe {
                SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)
            };
            let _ = tx.send(match result {
                Ok(()) => Ok(()),
                Err(e) if e.code() == E_UNEXPECTED && recycle_bin_is_empty() => Ok(()),
                Err(e) => Err(format!("Could not empty the Recycle Bin: {}", e.message())),
            });
        })
        .expect("failed to spawn empty recycle bin thread");
    rx
}

fn recycle_bin_is_empty() -> bool {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: null root queries all drives, and info is sized for the API.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok() && info.i64NumItems == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    fn binned(bin: &Path, suffix: &str, original_path: PathBuf, is_dir: bool) -> RecycleItem {
        let data_path = bin.join(format!("$R{suffix}"));
        let meta_path = bin.join(format!("$I{suffix}"));
        if is_dir {
            std::fs::create_dir_all(data_path.join("inner")).unwrap();
            std::fs::write(data_path.join("inner").join("x.txt"), b"restored dir").unwrap();
        } else {
            std::fs::write(&data_path, b"restored").unwrap();
        }
        std::fs::write(&meta_path, b"meta").unwrap();
        RecycleItem {
            id: 0,
            original_name: CompactString::from(original_path.file_name().unwrap().to_string_lossy()),
            original_dir: CompactString::from(original_path.parent().unwrap().to_string_lossy()),
            original_path,
            data_path,
            meta_path,
            size: 0,
            deleted_filetime: 0,
            is_dir,
            category: IconCategory::default(),
        }
    }

    #[test]
    fn test_restore_never_overwrites_existing_destination() {
        let tmp = TempDir::new("recycle_restore");
        let bin = tmp.path().join("bin");
        let home = tmp.path().join("home");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let original = home.join("report.txt");
        std::fs::write(&original, b"keep me").unwrap();
        std::fs::write(home.join("report (2).txt"), b"keep me too").unwrap();
        let mut com = None;

        let item = binned(&bin, "ABC.txt", original.clone(), false);
        let dest = restore_one(&item, &mut com).unwrap();
        assert_eq!(dest, home.join("report (3).txt"));
        assert_eq!(std::fs::read(&original).unwrap(), b"keep me");
        assert_eq!(std::fs::read(home.join("report (2).txt")).unwrap(), b"keep me too");
        assert_eq!(std::fs::read(&dest).unwrap(), b"restored");
        assert!(!item.data_path.exists() && !item.meta_path.exists());

        let folder = home.join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("existing.jpg"), b"old").unwrap();
        let item = binned(&bin, "DEF", folder.clone(), true);
        let dest = restore_one(&item, &mut com).unwrap();
        assert_eq!(dest, home.join("photos (2)"));
        assert_eq!(std::fs::read(folder.join("existing.jpg")).unwrap(), b"old");
        assert!(!folder.join("inner").exists(), "restored folder must not merge into the existing one");
        assert_eq!(std::fs::read(dest.join("inner").join("x.txt")).unwrap(), b"restored dir");

        let missing_parent = home.join("gone").join("notes.md");
        let item = binned(&bin, "GHI.md", missing_parent.clone(), false);
        assert_eq!(restore_one(&item, &mut com).unwrap(), missing_parent);
        assert_eq!(std::fs::read(&missing_parent).unwrap(), b"restored");
    }
}
