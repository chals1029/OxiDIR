//! HKCU folder associations and launch forwarding to the running OxiDIR instance.

use std::cell::OnceCell;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND,
    ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    WIN32_ERROR, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowExW, GetMessageW, GetWindowThreadProcessId, RegisterClassW, SendMessageTimeoutW,
    SetTimer, TranslateMessage, UnregisterClassW, HWND_MESSAGE, MSG, SMTO_ABORTIFHUNG,
    SMTO_ERRORONEXIT, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
};

use super::ole_drag::strip_verbatim;

const FOLDER_CLASSES: [&str; 2] = ["Folder", "Directory"];
const COMMAND: PCWSTR = PCWSTR::null();
const DELEGATE: PCWSTR = w!("DelegateExecute");
const BACKUP: PCWSTR = w!("SnapshotV1");
static ASSOCIATION_LOCK: Mutex<()> = Mutex::new(());

const IPC_NAME: &str = "OxiDIR_SingleInstance_IPC_v1";
const IPC_MAGIC: usize = 0x4F58_4431;
const MAX_IPC_BYTES: usize = 512 * 1024;
const IPC_QUEUE_DEPTH: usize = 32;
const IPC_STARTUP_WAIT: Duration = Duration::from_millis(250);

thread_local! {
    static IPC_SENDER: OnceCell<flume::Sender<LaunchTarget>> = const { OnceCell::new() };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultFmStatus {
    pub enabled: bool,
    pub registered_command: Option<String>,
    pub current_exe: String,
    pub matches_current_exe: bool,
}

/// Reports whether both HKCU folder classes point to OxiDIR. Run off the UI thread.
pub fn get_default_file_manager_status() -> DefaultFmStatus {
    let exe = std::env::current_exe().ok();
    let _guard = ASSOCIATION_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    AssociationRegistry::USER
        .status(exe.as_deref())
        .unwrap_or_else(|_| DefaultFmStatus {
            enabled: false,
            registered_command: None,
            current_exe: exe
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            matches_current_exe: false,
        })
}

/// Registers the running executable as the per-user folder opener. Run off the UI thread.
pub fn set_as_default_file_manager() -> Result<DefaultFmStatus, String> {
    change_default_file_manager(|registry, exe| registry.install(exe))
}

/// Restores the per-user state saved before registration. Run off the UI thread.
pub fn restore_windows_explorer_default() -> Result<DefaultFmStatus, String> {
    change_default_file_manager(|registry, exe| registry.restore(exe))
}

fn change_default_file_manager(
    change: impl FnOnce(&AssociationRegistry<'_>, &Path) -> Result<(), String>,
) -> Result<DefaultFmStatus, String> {
    let exe =
        std::env::current_exe().map_err(|error| format!("Could not locate OxiDIR: {error}"))?;
    let _guard = ASSOCIATION_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let registry = AssociationRegistry::USER;
    let result = change(&registry, &exe);
    // SAFETY: SHCNE_ASSOCCHANGED takes no item pointers. Notify even after a partial write.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    result?;
    registry.status(Some(&exe))
}

struct AssociationRegistry<'a> {
    classes: &'a str,
    backups: &'a str,
}

impl AssociationRegistry<'_> {
    const USER: Self = Self {
        classes: r"Software\Classes",
        backups: r"Software\OxiDIR\DefaultFmBackup",
    };

    fn associations(&self) -> [Association; 2] {
        FOLDER_CLASSES.map(|class| Association {
            folder: format!(r"{}\{class}", self.classes),
            backup: format!(r"{}\{class}", self.backups),
        })
    }

    fn status(&self, exe: Option<&Path>) -> Result<DefaultFmStatus, String> {
        let [folder, directory] = self.associations();
        let values = [folder.values()?, directory.values()?];
        let enabled = values
            .iter()
            .all(|value| value.is_oxidir(exe) && value.has_empty_delegate());
        let matches_current_exe = exe.is_some_and(|exe| {
            values
                .iter()
                .all(|value| value.command_exe().is_some_and(|path| same_exe(&path, exe)))
        });
        let registered_command = values
            .iter()
            .find_map(|value| value.command.as_ref()?.text());
        Ok(DefaultFmStatus {
            enabled,
            registered_command,
            current_exe: exe
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            matches_current_exe,
        })
    }

    fn install(&self, exe: &Path) -> Result<(), String> {
        let mut command = OsString::from("\"");
        command.push(exe.as_os_str());
        command.push("\" \"%1\"");
        let desired = VerbValues {
            command: Some(RegistryValue::string(&command)),
            delegate: Some(RegistryValue::string(OsStr::new(""))),
        };
        let changes = self
            .associations()
            .into_iter()
            .map(|association| {
                let before = association.snapshot()?;
                Ok((association, before))
            })
            .collect::<Result<Vec<_>, String>>()?;

        // Preflight existing backup reads before writing either snapshot so a read failure
        // on the second association never leaves a newly saved snapshot behind.
        let existing_backups = changes
            .iter()
            .map(|(association, _)| association.backup())
            .collect::<Result<Vec<_>, String>>()?;

        // Persist both snapshots before changing either association. Repeated registration
        // retains the original values even if the installed executable has moved.
        let mut created_backups = vec![false; changes.len()];
        for (i, ((association, before), existing)) in
            changes.iter().zip(existing_backups.iter()).enumerate()
        {
            if existing.is_none() {
                let mut backup = before.clone();
                if backup.values.is_oxidir(Some(exe)) && backup.values.has_empty_delegate() {
                    backup.values = VerbValues::default();
                    // An older OxiDIR registration may have created these keys itself.
                    backup.keep_depth = 0;
                }
                if let Err(error) = association.save_backup(&backup) {
                    for (j, (prev, _)) in changes.iter().enumerate().take(i) {
                        if created_backups[j] {
                            let _ = prev.remove_backup();
                        }
                    }
                    let _ = delete_empty_key(self.backups);
                    return Err(error);
                }
                created_backups[i] = true;
            }
        }

        for (index, (association, _)) in changes.iter().enumerate() {
            if let Err(error) = association.write_values(&desired, false) {
                let mut rollback_errors = Vec::new();
                let mut rolled_back_ok = vec![true; changes.len()];
                for i in (0..=index).rev() {
                    let (association, before) = &changes[i];
                    if let Err(rb_err) = association
                        .write_values(&before.values, true)
                        .and_then(|_| association.prune(before.keep_depth))
                    {
                        rolled_back_ok[i] = false;
                        rollback_errors.push(rb_err);
                    }
                }
                for (i, (association, _)) in changes.iter().enumerate() {
                    if created_backups[i] && rolled_back_ok[i] {
                        if let Err(clean_err) = association.remove_backup() {
                            rollback_errors.push(clean_err);
                        }
                    }
                }
                if rollback_errors.is_empty() && created_backups.iter().any(|&c| c) {
                    let _ = delete_empty_key(self.backups);
                }
                return if rollback_errors.is_empty() {
                    Err(error)
                } else {
                    Err(format!(
                        "{error}. Rollback incomplete: {}",
                        rollback_errors.join(". ")
                    ))
                };
            }
        }
        Ok(())
    }

    fn restore(&self, exe: &Path) -> Result<(), String> {
        for association in self.associations() {
            let backup = association.backup()?;
            let current = association.values()?;
            let owned =
                current.is_oxidir(Some(exe)) && (backup.is_some() || current.has_empty_delegate());
            if owned {
                let mut previous = backup
                    .as_ref()
                    .map(|backup| backup.values.clone())
                    .unwrap_or_default();
                // A new third-party delegate may have been set since registration.
                if current.delegate.is_some() && !current.has_empty_delegate() {
                    previous.delegate = current.delegate;
                }
                association.write_values(&previous, true)?;
            }
            if let Some(backup) = backup {
                association.prune(backup.keep_depth)?;
                association.remove_backup()?;
            } else if owned {
                association.prune(0)?;
            }
        }
        delete_empty_key(self.backups)
    }
}

struct Association {
    folder: String,
    backup: String,
}

impl Association {
    fn keys(&self) -> [String; 4] {
        ["", r"\shell", r"\shell\open", r"\shell\open\command"]
            .map(|suffix| format!("{}{suffix}", self.folder))
    }

    fn command_key(&self) -> String {
        format!(r"{}\shell\open\command", self.folder)
    }

    fn values(&self) -> Result<VerbValues, String> {
        let Some(key) = RegistryKey::open(&self.command_key(), KEY_READ)? else {
            return Ok(VerbValues::default());
        };
        Ok(VerbValues {
            command: key.read(COMMAND)?,
            delegate: key.read(DELEGATE)?,
        })
    }

    fn snapshot(&self) -> Result<AssociationBackup, String> {
        let mut keep_depth = 0;
        for (index, path) in self.keys().iter().enumerate().rev() {
            if RegistryKey::open(path, KEY_READ)?.is_some() {
                keep_depth = index + 1;
                break;
            }
        }
        Ok(AssociationBackup {
            values: self.values()?,
            keep_depth,
        })
    }

    fn write_values(&self, values: &VerbValues, delegate_first: bool) -> Result<(), String> {
        let path = self.command_key();
        let key = if values.command.is_some() || values.delegate.is_some() {
            RegistryKey::create(&path)?
        } else if let Some(key) = RegistryKey::open(&path, KEY_WRITE)? {
            key
        } else {
            return Ok(());
        };
        let mut commands = [
            (COMMAND, values.command.as_ref()),
            (DELEGATE, values.delegate.as_ref()),
        ];
        if delegate_first {
            // Leave our command in place if restoring the delegate fails, so a retry can finish.
            commands.reverse();
        }
        for (name, value) in commands {
            key.write(name, value)?;
        }
        Ok(())
    }

    fn backup(&self) -> Result<Option<AssociationBackup>, String> {
        let Some(key) = RegistryKey::open(&self.backup, KEY_READ)? else {
            return Ok(None);
        };
        let Some(value) = key.read(BACKUP)? else {
            return Ok(None);
        };
        if value.kind != REG_BINARY.0 {
            return Err(format!("Unexpected backup type in HKCU\\{}", self.backup));
        }
        let backup: AssociationBackup = serde_json::from_slice(&value.data)
            .map_err(|error| format!("Invalid backup in HKCU\\{}: {error}", self.backup))?;
        if backup.keep_depth > 4 {
            return Err(format!("Invalid backup key depth in HKCU\\{}", self.backup));
        }
        Ok(Some(backup))
    }

    fn save_backup(&self, backup: &AssociationBackup) -> Result<(), String> {
        // One value stores both raw registry values and whether their keys existed. Windows
        // distinguishes an absent value from an empty one, and backup types may be non-string.
        let data = serde_json::to_vec(backup).map_err(|error| error.to_string())?;
        let value = RegistryValue {
            kind: REG_BINARY.0,
            data,
        };
        RegistryKey::create(&self.backup)?.write(BACKUP, Some(&value))
    }

    fn remove_backup(&self) -> Result<(), String> {
        if let Some(key) = RegistryKey::open(&self.backup, KEY_WRITE)? {
            key.write(BACKUP, None)?;
        }
        delete_empty_key(&self.backup)
    }

    fn prune(&self, keep_depth: usize) -> Result<(), String> {
        for path in self.keys()[keep_depth..].iter().rev() {
            delete_empty_key(path)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AssociationBackup {
    values: VerbValues,
    keep_depth: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct VerbValues {
    command: Option<RegistryValue>,
    delegate: Option<RegistryValue>,
}

impl VerbValues {
    fn command_exe(&self) -> Option<PathBuf> {
        registered_exe(self.command.as_ref()?)
    }

    fn is_oxidir(&self, exe: Option<&Path>) -> bool {
        self.command
            .as_ref()
            .is_some_and(|value| is_oxidir_command(value, exe))
    }

    fn has_empty_delegate(&self) -> bool {
        self.delegate
            .as_ref()
            .and_then(RegistryValue::text)
            .is_some_and(|value| value.is_empty())
    }
}

fn registered_exe(value: &RegistryValue) -> Option<PathBuf> {
    let command = value.text()?;
    let (exe, arguments) = command.trim_start().strip_prefix('"')?.split_once('"')?;
    (!exe.is_empty() && arguments.trim() == "\"%1\"").then(|| PathBuf::from(exe))
}

fn is_oxidir_command(value: &RegistryValue, current: Option<&Path>) -> bool {
    registered_exe(value).is_some_and(|path| {
        current.is_some_and(|current| same_exe(&path, current))
            || path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("OxiDIR.exe"))
    })
}

fn same_exe(a: &Path, b: &Path) -> bool {
    strip_verbatim(a).to_string_lossy().to_lowercase()
        == strip_verbatim(b).to_string_lossy().to_lowercase()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RegistryValue {
    kind: u32,
    data: Vec<u8>,
}

impl RegistryValue {
    fn string(value: &OsStr) -> Self {
        Self {
            kind: REG_SZ.0,
            data: wide(value).into_iter().flat_map(u16::to_le_bytes).collect(),
        }
    }

    fn text(&self) -> Option<String> {
        if (self.kind != REG_SZ.0 && self.kind != REG_EXPAND_SZ.0) || self.data.len() % 2 != 0 {
            return None;
        }
        let text: Vec<_> = self
            .data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|&unit| unit != 0)
            .collect();
        Some(String::from_utf16_lossy(&text))
    }
}

struct RegistryKey {
    handle: HKEY,
    path: String,
}

impl RegistryKey {
    fn open(path: &str, access: REG_SAM_FLAGS) -> Result<Option<Self>, String> {
        let name = wide(path);
        let mut handle = HKEY::default();
        // SAFETY: HKCU is predefined and `name` and `handle` live across the call.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(name.as_ptr()),
                None,
                access,
                &mut handle,
            )
        };
        match status {
            ERROR_SUCCESS => Ok(Some(Self {
                handle,
                path: path.into(),
            })),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            error => Err(registry_error(path, error)),
        }
    }

    fn create(path: &str) -> Result<Self, String> {
        let name = wide(path);
        let mut handle = HKEY::default();
        // SAFETY: the input is NUL-terminated, and the key output is writable.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(name.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &mut handle,
                None,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(Self {
                handle,
                path: path.into(),
            })
        } else {
            Err(registry_error(path, status))
        }
    }

    fn read(&self, name: PCWSTR) -> Result<Option<RegistryValue>, String> {
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0;
        // SAFETY: the key and value name are live, and `size` receives the byte count.
        let status =
            unsafe { RegQueryValueExW(self.handle, name, None, None, None, Some(&mut size)) };
        match status {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            error => return Err(registry_error(&self.path, error)),
        }
        loop {
            let mut data = vec![0; size as usize];
            // SAFETY: even a zero-sized buffer is passed with its exact capacity. Windows
            // reports a new size if another process grows the value during the read.
            let status = unsafe {
                RegQueryValueExW(
                    self.handle,
                    name,
                    None,
                    Some(&mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&mut size),
                )
            };
            match status {
                ERROR_SUCCESS => {
                    data.truncate(size as usize);
                    return Ok(Some(RegistryValue { kind: kind.0, data }));
                }
                ERROR_FILE_NOT_FOUND => return Ok(None),
                ERROR_MORE_DATA => continue,
                error => return Err(registry_error(&self.path, error)),
            }
        }
    }

    fn write(&self, name: PCWSTR, value: Option<&RegistryValue>) -> Result<(), String> {
        // SAFETY: the key and value name are live; the borrowed byte buffer outlives the call.
        let status = unsafe {
            match value {
                Some(value) => RegSetValueExW(
                    self.handle,
                    name,
                    None,
                    REG_VALUE_TYPE(value.kind),
                    Some(&value.data),
                ),
                None => RegDeleteValueW(self.handle, name),
            }
        };
        if status == ERROR_SUCCESS || (value.is_none() && status == ERROR_FILE_NOT_FOUND) {
            Ok(())
        } else {
            Err(registry_error(&self.path, status))
        }
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // SAFETY: this handle was opened or created by the guard and is closed once.
        let _ = unsafe { RegCloseKey(self.handle) };
    }
}

fn delete_empty_key(path: &str) -> Result<(), String> {
    let Some(key) = RegistryKey::open(path, KEY_READ)? else {
        return Ok(());
    };
    let (mut subkeys, mut values) = (0, 0);
    // SAFETY: the key is live and the two counters are writable.
    let status = unsafe {
        RegQueryInfoKeyW(
            key.handle,
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(registry_error(path, status));
    }
    if subkeys == 0 && values == 0 {
        let name = wide(path);
        // SAFETY: `name` is a terminated HKCU subkey path. This API is nonrecursive.
        let status = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(name.as_ptr())) };
        if !matches!(
            status,
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND
        ) {
            return Err(registry_error(path, status));
        }
    }
    Ok(())
}

fn registry_error(path: &str, status: WIN32_ERROR) -> String {
    format!(
        "HKCU\\{path}: {}",
        std::io::Error::from_raw_os_error(status.0 as i32)
    )
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value
        .as_ref()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchTarget {
    pub dir: PathBuf,
    pub select_item: Option<PathBuf>,
}

/// Parses arguments after `argv[0]`. Relative paths resolve against the process's current directory.
pub fn parse_launch_target_from_args(args: &[OsString]) -> Option<LaunchTarget> {
    const UPDATER_ARGS: [&str; 5] = [
        "--apply-update",
        "--updated-from",
        "--ready-event",
        "--self-update",
        "--update-ready-event",
    ];
    if args.iter().any(|arg| {
        UPDATER_ARGS
            .iter()
            .any(|prefix| arg.to_string_lossy().starts_with(prefix))
    }) {
        return None;
    }
    let first = args.first()?;
    let mut units: Vec<u16> = first.encode_wide().collect();
    let select = b"/select";
    let is_select = units.get(..select.len()).is_some_and(|prefix| {
        prefix
            .iter()
            .zip(select)
            .all(|(&unit, ascii)| u8::try_from(unit).is_ok_and(|ch| ch.eq_ignore_ascii_case(ascii)))
    });
    let select_item = is_select
        && units
            .get(select.len())
            .is_none_or(|&unit| unit == u16::from(b','));
    if select_item {
        units = if units.len() > select.len() + 1 {
            units.split_off(select.len() + 1)
        } else {
            args.get(1)?.encode_wide().collect()
        };
    }
    let path = launch_path(&units)?;
    if select_item {
        return selection_target(path);
    }
    let metadata = std::fs::metadata(&path).ok()?;
    if metadata.is_dir() {
        Some(LaunchTarget {
            dir: path,
            select_item: None,
        })
    } else if metadata.is_file() {
        selection_target(path)
    } else {
        None
    }
}

/// Parses this process's command line, skipping its executable name.
pub fn parse_current_process_launch_target() -> Option<LaunchTarget> {
    parse_launch_target_from_args(&std::env::args_os().skip(1).collect::<Vec<_>>())
}

fn launch_path(units: &[u16]) -> Option<PathBuf> {
    const QUOTE: u16 = b'"' as u16;
    let units = units.strip_prefix(&[QUOTE]).unwrap_or(units);
    let tail_quoted = units.ends_with(&[QUOTE]);
    let units = units.strip_suffix(&[QUOTE]).unwrap_or(units);
    if units.is_empty() || units.iter().any(|&unit| unit == 0 || unit == QUOTE) {
        return None;
    }
    let mut path = PathBuf::from(OsString::from_wide(units));
    if tail_quoted
        && matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        && path.components().count() == 1
    {
        // A drive root ending in a backslash can arrive as `C:"`: the argument parser
        // consumed the final backslash as the escape for the closing quote.
        path.push(r"\");
    }
    std::path::absolute(path).ok()
}

fn selection_target(path: PathBuf) -> Option<LaunchTarget> {
    path.file_name()?;
    Some(LaunchTarget {
        dir: path.parent()?.to_owned(),
        select_item: Some(path),
    })
}

/// Forwards a launch to the running instance and waits up to two seconds for its acknowledgement.
pub fn try_forward_to_running_instance(target: &LaunchTarget) -> bool {
    try_forward(IPC_NAME, target)
}

/// Starts the session's message-only listener. Keep the receiver alive as long as the app runs.
/// The receiver disconnects if the listener cannot start or another listener already owns the name.
pub fn start_single_instance_listener() -> flume::Receiver<LaunchTarget> {
    start_listener(IPC_NAME)
}

/// Immediately claims the session's message-only listener, returning `None` if another instance
/// currently owns it.
pub fn try_start_single_instance_listener() -> Option<flume::Receiver<LaunchTarget>> {
    try_start_listener(IPC_NAME)
}

/// Starts a background listener that waits until any previous instance releases the session mutex
/// (for example during an in-place self-update restart) and then claims the IPC slot.
pub fn start_single_instance_listener_await_takeover() -> flume::Receiver<LaunchTarget> {
    start_listener_with_takeover(IPC_NAME)
}

fn try_forward(name: &str, target: &LaunchTarget) -> bool {
    if !valid_launch_target(target) {
        return false;
    }
    let Ok(payload) = serde_json::to_vec(target) else {
        return false;
    };
    if payload.len() > MAX_IPC_BYTES {
        return false;
    }
    let window_name = wide(name);
    let Some(hwnd) =
        find_listener(&window_name).or_else(|| wait_for_starting_listener(name, &window_name))
    else {
        return false;
    };
    send_launch(hwnd, IPC_MAGIC, &payload)
}

fn valid_launch_target(target: &LaunchTarget) -> bool {
    let valid_path =
        |path: &Path| path.is_absolute() && !path.as_os_str().encode_wide().any(|unit| unit == 0);
    valid_path(&target.dir)
        && target.select_item.as_ref().is_none_or(|item| {
            valid_path(item)
                && item.file_name().is_some()
                && item.parent() == Some(target.dir.as_path())
        })
}

fn find_listener(window_name: &[u16]) -> Option<HWND> {
    // SAFETY: the names are NUL-terminated. HWND_MESSAGE restricts discovery to message-only windows.
    let name = PCWSTR(window_name.as_ptr());
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, name, name) }.ok()
}

fn wait_for_starting_listener(name: &str, window_name: &[u16]) -> Option<HWND> {
    let mutex_name = wide(format!(r"Local\{name}"));
    // SAFETY: opening the named mutex only checks that another process is starting a listener.
    let handle = unsafe {
        OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            PCWSTR(mutex_name.as_ptr()),
        )
    }
    .ok()?;
    // SAFETY: handle was just opened by this call and no other code owns it.
    let _ = unsafe { CloseHandle(handle) };
    let deadline = Instant::now() + IPC_STARTUP_WAIT;
    loop {
        if let Some(hwnd) = find_listener(window_name) {
            return Some(hwnd);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

// COPYDATASTRUCT is in Win32_System_DataExchange, which this crate does not otherwise need.
#[repr(C)]
struct CopyData {
    magic: usize,
    byte_count: u32,
    data: *const std::ffi::c_void,
}

fn send_launch(hwnd: HWND, magic: usize, payload: &[u8]) -> bool {
    let mut pid = 0;
    let mut ack = 0;
    let message = CopyData {
        magic,
        byte_count: payload.len() as u32,
        data: payload.as_ptr().cast(),
    };
    // SAFETY: WM_COPYDATA is marshalled by Windows. The structure and its referenced bytes
    // remain valid throughout the synchronous send, and the PID and acknowledgement are writable.
    unsafe {
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == 0 {
            return false;
        }
        let _ = AllowSetForegroundWindow(pid);
        let sent = SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&message as *const CopyData as isize),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            2000,
            Some(&mut ack),
        );
        sent.0 != 0 && ack == 1
    }
}

struct ListenerSlot(HANDLE);

// SAFETY: this guard carries an unowned kernel mutex handle. Closing it has no thread affinity.
unsafe impl Send for ListenerSlot {}

impl ListenerSlot {
    fn claim(name: &str) -> Option<Self> {
        let name = wide(format!(r"Local\{name}"));
        // SAFETY: the name is NUL-terminated. Only handle lifetime is used to reserve the name.
        let (handle, already_exists) = unsafe {
            SetLastError(ERROR_SUCCESS);
            let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
            (Self(handle), GetLastError() == ERROR_ALREADY_EXISTS)
        };
        (!already_exists).then_some(handle)
    }
}

impl Drop for ListenerSlot {
    fn drop(&mut self) {
        // SAFETY: the named mutex handle belongs to this guard.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn start_listener(name: &str) -> flume::Receiver<LaunchTarget> {
    try_start_listener(name).unwrap_or_else(|| {
        let (_tx, rx) = flume::bounded(IPC_QUEUE_DEPTH);
        rx
    })
}

fn try_start_listener(name: &str) -> Option<flume::Receiver<LaunchTarget>> {
    let slot = ListenerSlot::claim(name)?;
    let (tx, rx) = flume::bounded(IPC_QUEUE_DEPTH);
    let window_name = wide(name);
    // A failed spawn drops the moved sender and releases the listener reservation.
    let _ = std::thread::Builder::new()
        .name("oxidir-ipc".into())
        .spawn(move || {
            let _slot = slot;
            IPC_SENDER.with(|sender| {
                let _ = sender.set(tx.clone());
            });
            run_listener(&window_name, &tx);
        });
    Some(rx)
}

fn start_listener_with_takeover(name: &str) -> flume::Receiver<LaunchTarget> {
    let (tx, rx) = flume::bounded(IPC_QUEUE_DEPTH);
    let name_owned = name.to_owned();
    let _ = std::thread::Builder::new()
        .name("oxidir-ipc".into())
        .spawn(move || {
            let slot = loop {
                if tx.is_disconnected() {
                    return;
                }
                if let Some(slot) = ListenerSlot::claim(&name_owned) {
                    break slot;
                }
                std::thread::sleep(Duration::from_millis(150));
            };
            let _slot = slot;
            let window_name = wide(&name_owned);
            IPC_SENDER.with(|sender| {
                let _ = sender.set(tx.clone());
            });
            run_listener(&window_name, &tx);
        });
    rx
}

fn run_listener(window_name: &[u16], tx: &flume::Sender<LaunchTarget>) {
    // SAFETY: the class name outlives the window. The window and timer are created,
    // used and destroyed on this thread, and the class is unregistered after the window closes.
    unsafe {
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else {
            return;
        };
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(listener_wndproc),
            hInstance: instance,
            lpszClassName: PCWSTR(window_name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            class.lpszClassName,
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        );
        if let Ok(hwnd) = hwnd {
            // The timer wakes the pump so dropping the last receiver also stops an idle listener.
            if SetTimer(Some(hwnd), 1, 250, None) != 0 {
                let mut message = MSG::default();
                while !tx.is_disconnected() && GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            let _ = DestroyWindow(hwnd);
        }
        let _ = UnregisterClassW(class.lpszClassName, Some(instance));
    }
}

extern "system" fn listener_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: WM_COPYDATA supplies the read-only marshalled buffer for this invocation only.
    unsafe {
        if msg != WM_COPYDATA {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let Some(message) = (lparam.0 as *const CopyData).as_ref() else {
            return LRESULT(0);
        };
        let bytes = message.byte_count as usize;
        if message.magic != IPC_MAGIC
            || !(1..=MAX_IPC_BYTES).contains(&bytes)
            || message.data.is_null()
        {
            return LRESULT(0);
        }
        let payload = std::slice::from_raw_parts(message.data.cast::<u8>(), bytes);
        let Ok(target) = serde_json::from_slice::<LaunchTarget>(payload) else {
            return LRESULT(0);
        };
        let queued = valid_launch_target(&target)
            && IPC_SENDER.with(|sender| sender.get().is_some_and(|tx| tx.try_send(target).is_ok()));
        LRESULT(isize::from(queued))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::Win32::System::Registry::RegDeleteTreeW;

    fn suffix() -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{}_{nanos}", std::process::id())
    }

    #[test]
    fn parses_folders_files_and_explorer_selection_arguments() {
        let root = TempDir::new("launch arguments");
        let dir = root.path().to_owned();
        let file = dir.join("credit, notes.txt");
        std::fs::write(&file, "probe").unwrap();
        let folder = LaunchTarget {
            dir: dir.clone(),
            select_item: None,
        };
        let selected = LaunchTarget {
            dir: dir.clone(),
            select_item: Some(file.clone()),
        };
        let mut select = OsString::from("/select,\"");
        select.push(&file);
        select.push("\"");

        assert_eq!(
            parse_launch_target_from_args(&[dir.into_os_string()]),
            Some(folder)
        );
        assert_eq!(
            parse_launch_target_from_args(&[file.clone().into_os_string()]),
            Some(selected.clone())
        );
        assert_eq!(
            parse_launch_target_from_args(&[select]),
            Some(selected.clone())
        );
        assert_eq!(
            parse_launch_target_from_args(&["/SELECT".into(), file.into_os_string()]),
            Some(selected)
        );
        assert!(parse_launch_target_from_args(&["/select,".into()]).is_none());
        assert!(
            parse_launch_target_from_args(&[root.path().join("missing").into_os_string()])
                .is_none()
        );
    }

    #[test]
    fn repairs_quoted_drive_roots_and_ignores_updater_launches() {
        let expected = LaunchTarget {
            dir: PathBuf::from(r"C:\"),
            select_item: None,
        };
        // Covers the literal trailing quote and the native argv form with the backslash consumed.
        for arg in [r#"C:\""#, r#""C:\""#, "C:\""] {
            assert_eq!(
                parse_launch_target_from_args(&[arg.into()]),
                Some(expected.clone()),
                "{arg:?}"
            );
        }
        for updater in [
            "--apply-update",
            "--updated-from=old",
            "--ready-event",
            "--self-update",
            "--update-ready-event",
        ] {
            assert!(
                parse_launch_target_from_args(&[r"C:\".into(), updater.into()]).is_none(),
                "{updater}"
            );
        }
    }

    struct ScratchRegistry(String);

    impl ScratchRegistry {
        fn new() -> Self {
            let path = format!(r"Software\OxiDIR\TestDefaultFm_{}", suffix());
            assert!(RegistryKey::open(&path, KEY_READ).unwrap().is_none());
            RegistryKey::create(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for ScratchRegistry {
        fn drop(&mut self) {
            let path = wide(&self.0);
            // SAFETY: this is the unique test-owned HKCU subtree created by ScratchRegistry::new.
            let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr())) };
            assert!(matches!(status, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND));
        }
    }

    #[test]
    fn registers_both_classes_and_restores_original_value_types_and_absence() {
        let scratch = ScratchRegistry::new();
        let classes = format!(r"{}\Classes", scratch.0);
        let backups = format!(r"{}\Backup", scratch.0);
        let registry = AssociationRegistry {
            classes: &classes,
            backups: &backups,
        };
        let [folder, directory] = registry.associations();
        let exe = Path::new(r"C:\Program Files\OxiDIR\OxiDIR.exe");
        let moved = Path::new(r"D:\OxiDIR Portable\OxiDIR.exe");
        let mut old_command =
            RegistryValue::string(OsStr::new(r#""%LOCALAPPDATA%\OtherFM.exe" "%1""#));
        old_command.kind = REG_EXPAND_SZ.0;
        let previous = VerbValues {
            command: Some(old_command),
            delegate: Some(RegistryValue {
                kind: REG_BINARY.0,
                data: vec![1, 2, 3],
            }),
        };
        folder.write_values(&previous, false).unwrap();

        registry.install(exe).unwrap();
        let installed = registry.status(Some(exe)).unwrap();
        assert!(installed.enabled && installed.matches_current_exe);
        assert_eq!(
            installed.registered_command.as_deref(),
            Some(r#""C:\Program Files\OxiDIR\OxiDIR.exe" "%1""#)
        );
        assert_eq!(directory.values().unwrap(), folder.values().unwrap());
        let stale = registry.status(Some(moved)).unwrap();
        assert!(stale.enabled && !stale.matches_current_exe);

        registry.install(moved).unwrap();
        registry.install(moved).unwrap();
        assert_eq!(folder.backup().unwrap().unwrap().values, previous);
        registry.restore(moved).unwrap();
        registry.restore(moved).unwrap();

        assert_eq!(folder.values().unwrap(), previous);
        assert!(RegistryKey::open(&directory.folder, KEY_READ)
            .unwrap()
            .is_none());
        assert!(RegistryKey::open(&folder.backup, KEY_READ)
            .unwrap()
            .is_none());
        assert!(RegistryKey::open(&directory.backup, KEY_READ)
            .unwrap()
            .is_none());
        assert!(RegistryKey::open(&backups, KEY_READ).unwrap().is_none());
        assert!(!registry.status(Some(moved)).unwrap().enabled);
    }

    #[test]
    fn backs_up_an_existing_oxidir_command_with_a_custom_delegate() {
        let scratch = ScratchRegistry::new();
        let classes = format!(r"{}\Classes", scratch.0);
        let backups = format!(r"{}\Backup", scratch.0);
        let registry = AssociationRegistry {
            classes: &classes,
            backups: &backups,
        };
        let [folder, _] = registry.associations();
        let exe = Path::new(r"C:\OxiDIR.exe");
        let previous = VerbValues {
            command: Some(RegistryValue::string(OsStr::new(r#""C:\OxiDIR.exe" "%1""#))),
            delegate: Some(RegistryValue::string(OsStr::new(
                "{82251844-DF60-4D91-90A2-ABAD5A472D84}",
            ))),
        };
        folder.write_values(&previous, false).unwrap();

        registry.install(exe).unwrap();
        registry.restore(exe).unwrap();
        registry.restore(exe).unwrap();

        assert_eq!(folder.values().unwrap(), previous);
    }

    #[test]
    fn restore_preserves_unrelated_values_and_later_handler_changes() {
        let scratch = ScratchRegistry::new();
        let classes = format!(r"{}\Classes", scratch.0);
        let backups = format!(r"{}\Backup", scratch.0);
        let registry = AssociationRegistry {
            classes: &classes,
            backups: &backups,
        };
        let [folder, directory] = registry.associations();
        let exe = Path::new(r"C:\OxiDIR.exe");
        let sibling = format!(r"{}\shell\other", folder.folder);
        RegistryKey::create(&sibling).unwrap();
        let keep = RegistryValue::string(OsStr::new("preserve this"));
        RegistryKey::create(&folder.command_key())
            .unwrap()
            .write(w!("OtherValue"), Some(&keep))
            .unwrap();
        registry.install(exe).unwrap();
        let other = VerbValues {
            command: Some(RegistryValue::string(OsStr::new(
                r#""C:\Other Explorer.exe" "%1""#,
            ))),
            delegate: None,
        };
        directory.write_values(&other, false).unwrap();

        registry.restore(exe).unwrap();

        assert_eq!(folder.values().unwrap(), VerbValues::default());
        let key = RegistryKey::open(&folder.command_key(), KEY_READ)
            .unwrap()
            .unwrap();
        assert_eq!(key.read(w!("OtherValue")).unwrap(), Some(keep));
        assert!(RegistryKey::open(&sibling, KEY_READ).unwrap().is_some());
        assert_eq!(directory.values().unwrap(), other);
    }

    const CHILD_IPC_ENV: &str = "OXIDIR_TEST_DEFAULT_FM_IPC_V1";

    fn test_target() -> LaunchTarget {
        let dir = PathBuf::from(r"C:\Test folder OxiDIR");
        LaunchTarget {
            select_item: Some(dir.join("sample.txt")),
            dir,
        }
    }

    #[test]
    fn ipc_child_fixture() {
        if let Ok(name) = std::env::var(CHILD_IPC_ENV) {
            assert!(try_forward(&name, &test_target()));
        }
    }

    #[test]
    fn message_only_window_accepts_copydata_from_another_process() {
        let name = format!("{IPC_NAME}_Test_{}", suffix());
        let rx = start_listener(&name);
        let window_name = wide(&name);
        let deadline = Instant::now() + Duration::from_secs(5);
        let hwnd = loop {
            if let Some(hwnd) = find_listener(&window_name) {
                break hwnd;
            }
            assert!(
                Instant::now() < deadline && !rx.is_disconnected(),
                "IPC window did not start"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(start_listener(&name).is_disconnected());
        assert!(!send_launch(hwnd, IPC_MAGIC + 1, br"{}"));
        assert!(!send_launch(hwnd, IPC_MAGIC, b"invalid JSON"));

        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "fs::default_fm::tests::ipc_child_fixture",
                "--nocapture",
            ])
            .env(CHILD_IPC_ENV, &name)
            .output()
            .unwrap();

        assert!(
            child.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            test_target()
        );
        drop(rx);

        let deadline = Instant::now() + Duration::from_secs(5);
        while find_listener(&window_name).is_some() {
            assert!(Instant::now() < deadline, "IPC listener did not shut down");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
