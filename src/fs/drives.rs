//! Sidebar roots, portable devices, device changes, and shell launch helpers.

use std::cell::Cell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use compact_str::{format_compact, CompactString};
use windows::core::{w, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW,
};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER};
use windows::Win32::UI::Shell::{
    IEnumShellItems, IShellItem, SHGetKnownFolderItem, SHGetKnownFolderPath, SHObjectProperties,
    SHOpenWithDialog, ShellExecuteW, BHID_EnumItems, FOLDERID_ComputerFolder, FOLDERID_Desktop,
    FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
    FOLDERID_SkyDrive, FOLDERID_Videos, FOLDERID_Windows, KF_FLAG_DEFAULT, OAIF_EXEC, OPENASINFO,
    SHOP_FILEPATH, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};

use super::ole_drag::{strip_verbatim_for_shell, OleGuard};
use super::to_extended_path;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    RegisterClassW, RegisterDeviceNotificationW, SetTimer, SystemParametersInfoW,
    UnregisterDeviceNotification, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED,
    DBT_DEVTYP_DEVICEINTERFACE, DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W, MSG,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER, SW_SHOWNORMAL, WINDOW_EX_STYLE,
    WM_DEVICECHANGE, WM_TIMER, WNDCLASSW, WS_POPUP,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;
const WPD_DEVICE_INTERFACE: GUID = GUID::from_u128(0x6ac27878_a6fa_4155_ba85_f98f491d4f33);

const DEVICE_WATCHER_CLASS: PCWSTR = w!("OxiDIR_DeviceChangeWatcher_v1");
const DEVICE_WATCHER_TITLE: &str = "OxiDIR Device Change Watcher";
const DEVICE_DEBOUNCE_TIMER: usize = 1;
const DEVICE_LIVENESS_TIMER: usize = 2;
const DEVICE_DEBOUNCE_MS: u32 = 400;
const DEVICE_LIVENESS_MS: u32 = 250;
static DEVICE_WATCHER_CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();

thread_local! {
    static DEVICE_CHANGE_DUE: Cell<Option<Instant>> = const { Cell::new(None) };
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableDevice {
    /// Friendly display name from Windows Shell.
    pub name: CompactString,
    /// Shell parsing path using SIGDN_DESKTOPABSOLUTEPARSING.
    pub parsing_name: String,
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
    pub portable_devices: Vec<PortableDevice>,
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

fn is_portable_device_path(path: &str) -> bool {
    const THIS_PC: &str = "::{20d04fe0-3aea-1069-a2d8-08002b30309d}";
    const PORTABLE_DEVICES: &str = "::{35786d3c-b075-49b9-88dd-029876e11c01}";
    const WPD_INTERFACE_SUFFIX: &str = "#{6ac27878-a6fa-4155-ba85-f98f491d4f33}";
    let path = path.to_ascii_lowercase();
    let local = path
        .strip_prefix(THIS_PC)
        .or_else(|| path.strip_prefix(PORTABLE_DEVICES))
        .unwrap_or(&path);
    // A namespace prefix can contribute one separator before the device interface path.
    let device = local.strip_prefix(r"\\?\").or_else(|| local.strip_prefix(r"\\\?\"));
    if device.is_some_and(|id| id.starts_with("usb#") || id.ends_with(WPD_INTERFACE_SUFFIX)) {
        return true;
    }
    let id = device.unwrap_or_else(|| local.strip_prefix('\\').unwrap_or(local));
    id.starts_with("wpdbusenum#")
        || id.starts_with("swd#wpdbusenum#")
        || id.starts_with("root#wpdbusenum#")
}

fn shell_item_display_name(item: &IShellItem, format: SIGDN) -> Option<String> {
    // SAFETY: the item is live on this STA and Shell allocates the returned name with CoTaskMemAlloc.
    unsafe {
        let name = item.GetDisplayName(format).ok()?;
        let result = if name.is_null() { None } else { name.to_string().ok() };
        CoTaskMemFree(Some(name.0.cast()));
        result.filter(|name| !name.is_empty())
    }
}

fn portable_device_from_shell_item(item: &IShellItem) -> Option<PortableDevice> {
    // SAFETY: this shell item is used only from the STA on which it was enumerated.
    let attrs = unsafe { item.GetAttributes(SFGAO_FILESYSTEM | SFGAO_FOLDER) }.ok()?;
    if attrs.contains(SFGAO_FILESYSTEM) || !attrs.contains(SFGAO_FOLDER) {
        return None;
    }
    let parsing_name = shell_item_display_name(item, SIGDN_DESKTOPABSOLUTEPARSING)?;
    if !is_portable_device_path(&parsing_name) {
        return None;
    }
    let name = shell_item_display_name(item, SIGDN_NORMALDISPLAY)?;
    Some(PortableDevice {
        name: CompactString::new(name),
        parsing_name,
    })
}

fn enumerate_portable_devices() -> windows::core::Result<Vec<PortableDevice>> {
    let sta = super::ComApartment::sta();
    if !sta.initialized {
        return Ok(Vec::new());
    }
    // SAFETY: Shell interfaces and output items are created and released on this STA.
    let items = unsafe {
        let computer: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_ComputerFolder, KF_FLAG_DEFAULT, None)?;
        computer.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems)?
    };
    let mut devices = Vec::new();
    let mut seen = HashSet::new();
    loop {
        let mut batch = [None];
        let mut fetched = 0;
        // SAFETY: the array has one initialized output slot and the count is writable.
        unsafe { items.Next(&mut batch, Some(&mut fetched)) }?;
        let [Some(item)] = batch else { break };
        if let Some(device) = portable_device_from_shell_item(&item) {
            if seen.insert(device.parsing_name.to_ascii_lowercase()) {
                devices.push(device);
            }
        }
    }
    devices.sort_by_cached_key(|device| device.name.to_lowercase());
    Ok(devices)
}

/// Blocking: queries known folders, logical drives, and Shell portable devices. Call off the UI thread.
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
        portable_devices: enumerate_portable_devices().unwrap_or_default(),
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

/// Receives a refresh signal after a burst of device changes. Drop the receiver to stop the watcher.
pub fn start_device_change_watcher() -> flume::Receiver<()> {
    spawn_device_change_watcher(DEVICE_WATCHER_TITLE).0
}

fn spawn_device_change_watcher(title: &str) -> (flume::Receiver<()>, std::io::Result<JoinHandle<()>>) {
    let (tx, rx) = flume::bounded(1);
    let title = wide_str(title);
    let thread = std::thread::Builder::new()
        .name("oxidir-devwatch".into())
        .spawn(move || run_device_change_watcher(&title, &tx));
    (rx, thread)
}

fn run_device_change_watcher(title: &[u16], tx: &flume::Sender<()>) {
    // SAFETY: the class name is static; this thread creates, pumps and destroys its own window.
    unsafe {
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else {
            return;
        };
        let instance = HINSTANCE(module.0);
        let registered = DEVICE_WATCHER_CLASS_REGISTERED.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(device_change_wndproc),
                hInstance: instance,
                lpszClassName: DEVICE_WATCHER_CLASS,
                ..Default::default()
            }) != 0
        });
        if !registered {
            return;
        }

        // A hidden top-level window receives system broadcasts such as volume and devnode changes.
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(), DEVICE_WATCHER_CLASS, PCWSTR(title.as_ptr()),
            WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None,
        ) else {
            return;
        };
        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_classguid: WPD_DEVICE_INTERFACE,
            ..Default::default()
        };
        // Interface events cover WPD availability as well as the default top-level broadcasts.
        let wpd = RegisterDeviceNotificationW(
            HANDLE(hwnd.0),
            (&filter as *const DEV_BROADCAST_DEVICEINTERFACE_W).cast(),
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        if SetTimer(Some(hwnd), DEVICE_LIVENESS_TIMER, DEVICE_LIVENESS_MS, None) != 0 {
            let mut msg = MSG::default();
            while !tx.is_disconnected() && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.hwnd == hwnd
                    && msg.message == WM_TIMER
                    && matches!(msg.wParam.0, DEVICE_DEBOUNCE_TIMER | DEVICE_LIVENESS_TIMER)
                {
                    let refresh = DEVICE_CHANGE_DUE.with(|due| {
                        if due.get().is_some_and(|deadline| Instant::now() >= deadline) {
                            due.set(None);
                            true
                        } else {
                            false
                        }
                    });
                    if refresh {
                        let _ = KillTimer(Some(hwnd), DEVICE_DEBOUNCE_TIMER);
                        let _ = tx.try_send(());
                    }
                } else {
                    DispatchMessageW(&msg);
                }
            }
        }
        if let Ok(wpd) = wpd {
            let _ = UnregisterDeviceNotification(wpd);
        }
        let _ = DestroyWindow(hwnd);
    }
}

extern "system" fn device_change_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the callback runs on the thread that owns the window; only the event code is used.
    unsafe {
        if msg == WM_DEVICECHANGE
            && matches!(
                wparam.0 as u32,
                DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE | DBT_DEVNODES_CHANGED
            )
        {
            let debounce = Duration::from_millis(u64::from(DEVICE_DEBOUNCE_MS));
            DEVICE_CHANGE_DUE.with(|due| due.set(Some(Instant::now() + debounce)));
            // Setting an existing timer restarts the debounce period after the newest event.
            SetTimer(Some(hwnd), DEVICE_DEBOUNCE_TIMER, DEVICE_DEBOUNCE_MS, None);
            return LRESULT(1);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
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

/// Resolves the absolute Windows Explorer path via `SHGetKnownFolderPath(FOLDERID_Windows)`
/// so `Command::new` never trusts environment overrides or searches beside a portable `OxiDIR.exe`.
fn windows_explorer_exe() -> Result<PathBuf, String> {
    let win_dir = known_folder_path(&FOLDERID_Windows)
        .ok_or_else(|| "Could not locate the Windows directory for explorer.exe".to_string())?;
    let exe = win_dir.join("explorer.exe");
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(format!("Windows Explorer executable not found at {}", exe.display()))
    }
}

/// Opens Explorer with `path` selected.
pub fn open_in_explorer(path: &Path) -> anyhow::Result<()> {
    let clean = strip_verbatim_for_shell(&std::path::absolute(path)?);
    let explorer = windows_explorer_exe().map_err(|e| anyhow!("{e}"))?;
    let mut args = OsString::from("/select,\"");
    args.push(clean.as_os_str());
    args.push("\"");
    std::process::Command::new(explorer)
        .raw_arg(args)
        .spawn()
        .with_context(|| format!("Could not reveal {} in Explorer", path.display()))?;
    Ok(())
}

/// Opens a Shell portable-device parsing name directly in Windows Explorer.
pub fn open_portable_device(parsing_name: &str) -> Result<(), String> {
    if parsing_name.trim().is_empty() || parsing_name.chars().any(char::is_control) {
        return Err("Invalid portable device parsing name".into());
    }
    let explorer = windows_explorer_exe()?;
    std::process::Command::new(explorer)
        .arg(parsing_name)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open the portable device in Explorer: {error}"))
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
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetAncestor, IsWindow, IsWindowVisible, SendMessageTimeoutW, DBT_DEVTYP_VOLUME,
        DEV_BROADCAST_VOLUME, GA_ROOT, SMTO_ABORTIFHUNG,
    };

    #[test]
    fn portable_device_filter_accepts_wpd_paths_and_excludes_other_shell_folders() {
        let mtp = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_1234&pid_5678#device";
        let software_device = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\SWD#WPDBUSENUM#device";
        let other_bus = r"\\?\root#wpd#0001#{6ac27878-a6fa-4155-ba85-f98f491d4f33}";
        assert!(is_portable_device_path(mtp));
        assert!(is_portable_device_path(software_device));
        assert!(is_portable_device_path(other_bus));

        assert!(!is_portable_device_path(r"C:\"));
        assert!(!is_portable_device_path(r"\\?\C:\"));
        assert!(!is_portable_device_path(r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{21EC2020-3AEA-1069-A2DD-08002B30309D}"));
        assert!(!is_portable_device_path(r"::{21EC2020-3AEA-1069-A2DD-08002B30309D}\\\?\usb#unrelated"));
    }

    #[test]
    fn portable_device_open_rejects_empty_and_control_characters() {
        for invalid in ["", "  ", "device\0name", "device\nname"] {
            assert!(open_portable_device(invalid).is_err());
        }
    }

    #[test]
    fn device_change_watcher_coalesces_broadcasts_and_stops_after_receiver_drop() {
        let title = format!("{DEVICE_WATCHER_TITLE} Test {}", std::process::id());
        let (rx, thread) = spawn_device_change_watcher(&title);
        let thread = thread.unwrap();
        let title = wide_str(&title);
        let deadline = Instant::now() + Duration::from_secs(5);
        let hwnd = loop {
            // SAFETY: class and title strings are NUL-terminated and outlive FindWindowW.
            if let Ok(hwnd) = unsafe { FindWindowW(DEVICE_WATCHER_CLASS, PCWSTR(title.as_ptr())) } {
                break hwnd;
            }
            assert!(!thread.is_finished() && Instant::now() < deadline, "device watcher did not start");
            std::thread::sleep(Duration::from_millis(10));
        };
        // SAFETY: hwnd is the test watcher window.
        unsafe {
            assert_eq!(GetAncestor(hwnd, GA_ROOT), hwnd);
            assert!(!IsWindowVisible(hwnd).as_bool());
        }
        let volume = DEV_BROADCAST_VOLUME {
            dbcv_size: size_of::<DEV_BROADCAST_VOLUME>() as u32,
            dbcv_devicetype: DBT_DEVTYP_VOLUME.0,
            dbcv_unitmask: 1 << (b'Z' - b'A'),
            ..Default::default()
        };
        let volume_payload = LPARAM(&volume as *const DEV_BROADCAST_VOLUME as isize);
        let send_event = |event, payload| {
            let sent_at = Instant::now();
            let mut ack = 0;
            // SAFETY: the volume payload remains live for this synchronous send. Devnode changes
            // use zero lParam, and the watcher reads only the event code.
            let sent = unsafe {
                SendMessageTimeoutW(
                    hwnd, WM_DEVICECHANGE, WPARAM(event as usize), payload,
                    SMTO_ABORTIFHUNG, 2000, Some(&mut ack),
                )
            };
            assert_ne!(sent.0, 0, "could not send device event {event:#x}: {}", std::io::Error::last_os_error());
            assert_eq!(ack, 1);
            sent_at
        };
        send_event(DBT_DEVICEARRIVAL, volume_payload);
        send_event(DBT_DEVICEREMOVECOMPLETE, volume_payload);
        let last_send = send_event(DBT_DEVNODES_CHANGED, LPARAM(0));

        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(()));
        assert!(last_send.elapsed() >= Duration::from_millis(350), "refresh was not debounced");
        assert_eq!(rx.recv_timeout(Duration::from_millis(600)), Err(flume::RecvTimeoutError::Timeout));
        drop(rx);

        let deadline = Instant::now() + Duration::from_secs(5);
        while !thread.is_finished() {
            assert!(Instant::now() < deadline, "device watcher kept running after its receiver dropped");
            std::thread::sleep(Duration::from_millis(10));
        }
        thread.join().unwrap();
        // SAFETY: IsWindow accepts a stale handle and returns false after destruction.
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    }

    #[test]
    fn sidebar_roots_reports_live_portable_devices() {
        let roots = load_sidebar_roots_async().recv_timeout(Duration::from_secs(30)).unwrap();
        let drive_letters: Vec<_> = roots.drives.iter().map(|drive| drive.letter.as_str()).collect();
        let device_names: Vec<_> = roots.portable_devices.iter().map(|device| device.name.as_str()).collect();
        println!("Sidebar roots detected logical drives {drive_letters:?} and portable devices {device_names:?}");

        let parsing_names: HashSet<_> = roots.portable_devices.iter()
            .map(|device| device.parsing_name.to_ascii_lowercase()).collect();
        assert_eq!(parsing_names.len(), roots.portable_devices.len());
        assert!(parsing_names.iter().all(|name| is_portable_device_path(name)));
        assert!(roots.portable_devices.windows(2).all(|pair| pair[0].name.to_lowercase() <= pair[1].name.to_lowercase()));
    }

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
