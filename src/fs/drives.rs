//! Sidebar roots (known folders + logical drives) and shell launch helpers.

use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use compact_str::{format_compact, CompactString};
use windows::core::{GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Profile, FOLDERID_SkyDrive, FOLDERID_Videos, SHGetKnownFolderPath, SHObjectProperties,
    SHOpenWithDialog, ShellExecuteW, KF_FLAG_DEFAULT, OAIF_EXEC, OPENASINFO, SHOP_FILEPATH,
};

use super::ole_drag::{strip_verbatim_for_shell, OleGuard};
use super::to_extended_path;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER, SW_SHOWNORMAL,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownFolder {
    /// Stable id: `desktop`, `downloads`, `documents`, `pictures`, `music`, `videos`,
    /// `profile`, `onedrive`.
    pub id: &'static str,
    pub name: CompactString,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    /// e.g. `C:\`
    pub root: PathBuf,
    /// e.g. `C:`
    pub letter: CompactString,
    /// e.g. `Windows (C:)` or `Local Disk (C:)`
    pub display_name: CompactString,
    /// e.g. `NTFS`; empty when the volume is not mounted / not ready.
    pub fs_name: CompactString,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_removable: bool,
}

impl DriveInfo {
    /// Used fraction in `0.0..=1.0` (0 when the size is unknown).
    pub fn used_fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.total_bytes.saturating_sub(self.free_bytes) as f64 / self.total_bytes as f64) as f32
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SidebarRoots {
    /// `%USERPROFILE%` (or `FOLDERID_Profile`) if it exists on disk.
    pub home_dir: Option<PathBuf>,
    /// `KnownFolder { id: "profile", name: "<leaf username>", path }` for `This PC`.
    pub user_profile: Option<KnownFolder>,
    /// `KnownFolder { id: "onedrive", name: "OneDrive", path }` if present and a directory.
    pub onedrive: Option<KnownFolder>,
    /// Known folders in 3×2 order: desktop, downloads, documents, pictures, music, videos.
    pub pinned: Vec<KnownFolder>,
    pub drives: Vec<DriveInfo>,
}

fn wide_nul(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn known_folder_path(id: &GUID) -> Option<PathBuf> {
    // SAFETY: valid GUID pointer; the returned buffer is freed with CoTaskMemFree.
    unsafe {
        let pwstr = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = pwstr.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path
    }
}

fn load_known_folders() -> Vec<KnownFolder> {
    let table: [(&'static str, &str, GUID); 6] = [
        ("desktop", "Desktop", FOLDERID_Desktop),
        ("downloads", "Downloads", FOLDERID_Downloads),
        ("documents", "Documents", FOLDERID_Documents),
        ("pictures", "Pictures", FOLDERID_Pictures),
        ("music", "Music", FOLDERID_Music),
        ("videos", "Videos", FOLDERID_Videos),
    ];
    table
        .iter()
        .filter_map(|(id, name, guid)| {
            known_folder_path(guid).map(|path| KnownFolder {
                id,
                name: CompactString::new(name),
                path,
            })
        })
        .collect()
}

fn existing_dir(path: PathBuf) -> Option<PathBuf> {
    (!path.as_os_str().is_empty() && path.is_dir()).then_some(path)
}

fn load_home_dir() -> Option<PathBuf> {
    known_folder_path(&FOLDERID_Profile)
        .and_then(existing_dir)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).and_then(existing_dir))
}

fn load_onedrive() -> Option<KnownFolder> {
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .find_map(|var| std::env::var_os(var).map(PathBuf::from).and_then(existing_dir))
        .or_else(|| known_folder_path(&FOLDERID_SkyDrive).and_then(existing_dir))
        .map(|path| KnownFolder {
            id: "onedrive",
            name: CompactString::const_new("OneDrive"),
            path,
        })
}

/// Case-folded volume key from the path prefix (`C:` or `\\server\share`).
fn prefix_volume_key(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let Some(Component::Prefix(prefix)) = absolute.components().next() else {
        return None;
    };
    let key = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => format!("{}:", letter.to_ascii_uppercase() as char),
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
            r"\\{}\{}",
            server.to_string_lossy().to_lowercase(),
            share.to_string_lossy().to_lowercase()
        ),
        Prefix::DeviceNS(name) => format!(r"\\.\{}", name.to_string_lossy().to_lowercase()),
        Prefix::Verbatim(name) => format!(r"\\?\{}", name.to_string_lossy().to_lowercase()),
    };
    Some(key)
}

/// Case-folded mount point from `GetVolumePathNameW`, e.g. `c:\` or `\\server\share\`.
fn mount_point_key(path: &Path) -> Option<String> {
    let input = wide_nul(to_extended_path(path).as_os_str());
    let mut buf = vec![0u16; 1024];
    // SAFETY: NUL-terminated input; output buffer is valid for its full length.
    unsafe { GetVolumePathNameW(PCWSTR(input.as_ptr()), &mut buf) }.ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let raw = String::from_utf16_lossy(&buf[..len]);
    let plain = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw
    };
    if plain.is_empty() {
        return None;
    }
    let mut key = plain.to_lowercase();
    if !key.ends_with('\\') {
        key.push('\\');
    }
    Some(key)
}

/// True when `a` and `b` resolve to the same Windows volume mount point
/// (`GetVolumePathNameW` case-insensitive root match, falling back to `std::path::Prefix`).
pub fn same_volume(a: &Path, b: &Path) -> bool {
    if let (Some(ka), Some(kb)) = (mount_point_key(a), mount_point_key(b)) {
        return ka == kb;
    }
    match (prefix_volume_key(a), prefix_volume_key(b)) {
        (Some(ka), Some(kb)) => ka == kb,
        _ => false,
    }
}

fn load_drive(letter: char) -> Option<DriveInfo> {
    let root = format!("{letter}:\\");
    let root_w = wide_str(&root);
    // SAFETY: NUL-terminated root path.
    let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
    if !matches!(
        drive_type,
        DRIVE_REMOVABLE | DRIVE_FIXED | DRIVE_REMOTE | DRIVE_CDROM | DRIVE_RAMDISK
    ) {
        return None;
    }

    let mut label_buf = [0u16; 261];
    let mut fs_buf = [0u16; 261];
    // SAFETY: buffers are valid for their full length.
    let has_volume = unsafe {
        GetVolumeInformationW(
            PCWSTR(root_w.as_ptr()),
            Some(&mut label_buf),
            None,
            None,
            None,
            Some(&mut fs_buf),
        )
        .is_ok()
    };
    let from_buf = |buf: &[u16]| {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        CompactString::from_utf16_lossy(&buf[..len])
    };
    let (label, fs_name) = if has_volume {
        (from_buf(&label_buf), from_buf(&fs_buf))
    } else {
        (CompactString::default(), CompactString::default())
    };

    let (mut total, mut free) = (0u64, 0u64);
    if has_volume {
        // SAFETY: output pointers reference stack locals.
        unsafe {
            let _ = GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut free),
                Some(&mut total),
                None,
            );
        }
    }

    let letter_str = format_compact!("{letter}:");
    let fallback = match drive_type {
        DRIVE_REMOVABLE => "USB Drive",
        DRIVE_REMOTE => "Network Drive",
        DRIVE_CDROM => "DVD Drive",
        _ => "Local Disk",
    };
    let shown = if label.is_empty() { fallback } else { label.as_str() };
    Some(DriveInfo {
        root: PathBuf::from(root),
        display_name: format_compact!("{shown} ({letter_str})"),
        letter: letter_str,
        fs_name,
        total_bytes: total,
        free_bytes: free,
        is_removable: matches!(drive_type, DRIVE_REMOVABLE | DRIVE_CDROM),
    })
}

/// Blocking: queries known folders and every logical drive. Call off the UI thread.
pub fn load_sidebar_roots_sync() -> SidebarRoots {
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    let drives = (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .filter_map(|bit| load_drive((b'A' + bit) as char))
        .collect();
    let home_dir = load_home_dir();
    let user_profile = home_dir.as_ref().map(|path| KnownFolder {
        id: "profile",
        name: path
            .file_name()
            .map(|n| CompactString::new(n.to_string_lossy()))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| CompactString::const_new("User")),
        path: path.clone(),
    });
    SidebarRoots {
        home_dir,
        user_profile,
        onedrive: load_onedrive(),
        pinned: load_known_folders(),
        drives,
    }
}

/// Spawns a thread that sends one `SidebarRoots` and closes the channel.
pub fn load_sidebar_roots_async() -> flume::Receiver<SidebarRoots> {
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("chalz-drives".into())
        .spawn(move || {
            let _ = tx.send(load_sidebar_roots_sync());
        })
        .expect("failed to spawn drive loader thread");
    rx
}

fn shell_open(target: &[u16]) -> anyhow::Result<()> {
    let _com = super::ComApartment::sta();
    let verb = wide_str("open");
    // SAFETY: NUL-terminated wide strings that outlive the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(anyhow!("ShellExecuteW failed with code {code}"))
    }
}

/// Opens a file/folder with its default handler (`ShellExecuteW "open"`).
pub fn open_item(path: &Path) -> anyhow::Result<()> {
    let clean = strip_verbatim_for_shell(path);
    shell_open(&wide_nul(clean.as_os_str())).with_context(|| format!("Could not open {}", path.display()))
}

/// Opens Explorer with `path` selected.
pub fn open_in_explorer(path: &Path) -> anyhow::Result<()> {
    let clean = strip_verbatim_for_shell(&std::path::absolute(path)?);
    let mut args = OsString::from("/select,\"");
    args.push(clean.as_os_str());
    args.push("\"");
    std::process::Command::new("explorer.exe")
        .raw_arg(args)
        .spawn()
        .with_context(|| format!("Could not reveal {} in Explorer", path.display()))?;
    Ok(())
}

pub fn open_recycle_bin() -> anyhow::Result<()> {
    shell_open(&wide_str("shell:RecycleBinFolder")).context("Could not open the Recycle Bin")
}

/// Opens the native Windows "Open with" dialog for `path` on a background STA thread,
/// reporting validation or native dialog errors asynchronously over the returned channel.
pub fn open_with_dialog_async(path: PathBuf) -> flume::Receiver<Result<(), String>> {
    let (tx, rx) = flume::bounded(1);
    let worker_tx = tx.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("chalz-open-with".into())
        .spawn(move || {
            let result = (|| -> Result<(), String> {
                let absolute =
                    std::path::absolute(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let metadata =
                    std::fs::metadata(&absolute).map_err(|e| format!("{}: {e}", path.display()))?;
                if !metadata.is_file() {
                    return Err(format!("Open with requires a file: {}", path.display()));
                }
                let clean = strip_verbatim_for_shell(&absolute);
                let ole = OleGuard::init();
                if !ole.is_initialized() {
                    return Err("Could not initialize OLE for the Open with dialog".into());
                }
                let file = wide_nul(clean.as_os_str());
                let info = OPENASINFO {
                    pcszFile: PCWSTR(file.as_ptr()),
                    oaifInFlags: OAIF_EXEC,
                    ..Default::default()
                };
                // SAFETY: the modal dialog runs on this OLE STA; the file buffer outlives the call.
                if let Err(e) = unsafe { SHOpenWithDialog(None, &info) } {
                    if e.code() != HRESULT::from_win32(ERROR_CANCELLED.0) {
                        return Err(format!(
                            "Could not open the Open with dialog for {}: {e}",
                            clean.display()
                        ));
                    }
                }
                Ok(())
            })();
            let _ = worker_tx.send(result);
        })
    {
        let _ = tx.send(Err(format!("Could not start the Open with dialog: {e}")));
    }
    rx
}

/// Opens the native Windows File/Folder Properties dialog for `path` (`SHObjectProperties`).
///
/// Returns immediately: the shell hosts the modeless property sheet on its own thread inside
/// this process, so it lives as long as the process does.
pub fn show_properties_dialog(path: &Path) -> Result<(), String> {
    let clean = strip_verbatim_for_shell(path);
    let _com = super::ComApartment::sta();
    let file = wide_nul(clean.as_os_str());
    // SAFETY: `file` is a NUL-terminated buffer that outlives the call.
    let ok = unsafe { SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(file.as_ptr()), PCWSTR::null()) };
    if ok.as_bool() {
        Ok(())
    } else {
        Err(format!("Could not show properties for {}", clean.display()))
    }
}

/// Sets `path` as the desktop wallpaper via `SystemParametersInfoW(SPI_SETDESKWALLPAPER)`.
pub fn set_desktop_wallpaper(path: &Path) -> Result<(), String> {
    let absolute = std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let clean = strip_verbatim_for_shell(&absolute);
    match std::fs::metadata(&absolute) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(format!("Wallpaper image is not a file: {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("Wallpaper image not found: {}", path.display()));
        }
        Err(e) => return Err(format!("Could not read wallpaper image {}: {e}", path.display())),
    }
    let mut wide = wide_nul(clean.as_os_str());
    // SAFETY: `wide` is a NUL-terminated buffer that outlives the call.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_mut_ptr().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|e| format!("Could not set {} as wallpaper: {e}", clean.display()))
}

/// Background `set_desktop_wallpaper`: `SPIF_SENDCHANGE` broadcasts to every top-level window and
/// can stall on hung apps, so it must never run on the UI thread.
pub fn set_desktop_wallpaper_async(path: PathBuf) -> flume::Receiver<Result<(), String>> {
    let (tx, rx) = flume::bounded(1);
    let worker_tx = tx.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("chalz-wallpaper".into())
        .spawn(move || {
            let _ = worker_tx.send(set_desktop_wallpaper(&path));
        })
    {
        let _ = tx.send(Err(format!("Could not start the wallpaper thread: {e}")));
    }
    rx
}

/// Creates an empty `New Text Document.txt` in `dir`, deduping to `New Text Document (N).txt`.
/// Never overwrites an existing file.
pub fn create_new_text_file(dir: &Path) -> Result<PathBuf, String> {
    if dir.as_os_str().is_empty() {
        return Err("Could not create a text document without a destination folder".into());
    }
    let clean_dir = strip_verbatim_for_shell(dir);
    for n in 1..=10_000u32 {
        let name = if n == 1 {
            "New Text Document.txt".to_string()
        } else {
            format!("New Text Document ({n}).txt")
        };
        let candidate = dir.join(&name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(_) => return Ok(clean_dir.join(name)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not create {}: {e}", candidate.display())),
        }
    }
    Err(format!("Too many \"New Text Document\" files in {}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    #[test]
    fn create_text_file_preserves_existing_content_and_returns_plain_paths() {
        let temp = TempDir::new("new_text");
        let dir = temp.path();
        let extended = to_extended_path(dir);
        let first = create_new_text_file(dir).unwrap();
        assert_eq!(first, dir.join("New Text Document.txt"));
        std::fs::write(&first, "existing").unwrap();
        let mut permissions = std::fs::metadata(&first).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&first, permissions).unwrap();

        let (left, right) = std::thread::scope(|scope| {
            let left = scope.spawn(|| create_new_text_file(&extended).unwrap());
            let right = scope.spawn(|| create_new_text_file(&extended).unwrap());
            (left.join().unwrap(), right.join().unwrap())
        });
        let mut paths = [left, right];
        paths.sort();
        assert_eq!(paths, [
            dir.join("New Text Document (2).txt"),
            dir.join("New Text Document (3).txt"),
        ]);
        assert!(paths.iter().all(|p| std::fs::metadata(p).unwrap().len() == 0));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "existing");
        let mut permissions = std::fs::metadata(&first).unwrap().permissions();
        permissions.set_readonly(false);
        std::fs::set_permissions(&first, permissions).unwrap();
    }

    #[test]
    fn create_text_file_reports_invalid_parent() {
        let temp = TempDir::new("new_text_invalid");
        let file = temp.path().join("file.txt");
        std::fs::write(&file, "existing").unwrap();
        assert!(create_new_text_file(Path::new("")).is_err());
        for invalid in [file, temp.path().join("missing")] {
            let error = create_new_text_file(&to_extended_path(&invalid)).unwrap_err();
            assert!(error.contains("Could not create"), "{error}");
            assert!(error.contains("New Text Document.txt"), "{error}");
        }
    }
}
