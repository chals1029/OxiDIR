//! Windows Explorer context menus (`IContextMenu`) on dedicated STA threads.

use std::mem::{size_of, ManuallyDrop};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Once, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{w, BOOL, Interface, PCSTR, PCWSTR, PSTR, PWSTR};
use windows::Win32::Foundation::{
    GetLastError, SetLastError, ERROR_CANCELLED, ERROR_SUCCESS, HINSTANCE, HMODULE, HWND, LPARAM,
    LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, ILFindLastID, SHBindToObject, SHBindToParent,
    SHCreateDefaultContextMenu, SHUnicodeToAnsi, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_NORMAL, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, DEFCONTEXTMENU, SEE_MASK_UNICODE,
    GCS_VERBA, GCS_VERBW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetMenuItemCount, GetMenuItemInfoW, GetSubMenu, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowThreadProcessId,
    IsWindow, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, RegisterClassExW,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TrackPopupMenuEx, TranslateMessage,
    GWLP_USERDATA, HMENU, MSG, PM_REMOVE, QS_ALLINPUT, SM_MENUDROPALIGNMENT, SW_SHOWNA,
    SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TPM_TOPALIGN,
    WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    MENUITEMINFOW, MFS_DEFAULT, MFS_DISABLED, MFT_SEPARATOR, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU,
};

use super::ole_drag::{strip_verbatim_for_shell, OleGuard, PidlVec};
use super::thumbs::normalize_shell_alpha;

#[derive(Debug, Clone)]
pub enum ShellMenuRequest {
    /// Menu for one or more items that share a parent folder.
    Items { paths: Vec<PathBuf>, screen_pos: Option<(i32, i32)>, extended_verbs: bool, dark_mode: bool },
    /// Menu for the empty area of a folder (View, Sort, New, Paste, ...).
    FolderBackground { dir: PathBuf, screen_pos: Option<(i32, i32)>, extended_verbs: bool, dark_mode: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellMenuOutcome {
    Invoked,
    /// Canonical Windows Delete verb chosen in the custom shell menu; caller routes this through
    /// OxiDIR's Recycle-Bin-only `OpsWorker` so Undo (`Ctrl+Z`) and progress UI stay intact.
    RecycleItems(Vec<PathBuf>),
    /// Canonical Windows Properties verb chosen in the custom shell menu.
    ShowProperties(Vec<PathBuf>),
    Cancelled,
    /// Another shell menu is already open.
    Busy,
}

#[derive(Debug, Clone)]
pub struct ShellMenuIcon {
    pub width: u32,
    pub height: u32,
    /// Top-down BGRA8 pixels, matching the thumbnail image format.
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ShellMenuItem {
    /// Zero for separators and submenu parents.
    pub cmd_id: u32,
    pub label: String,
    pub shortcut: Option<String>,
    pub disabled: bool,
    pub is_separator: bool,
    pub is_default: bool,
    pub has_submenu: bool,
    /// Position in the original Windows menu, before any rows were filtered out.
    pub menu_pos: u32,
    pub icon: Option<ShellMenuIcon>,
}

/// Owns access to the shell menu on its STA thread. Closing or dropping it ends the session.
pub struct ShellMenuSession {
    commands: flume::Sender<SessionCmd>,
}

enum SessionCmd {
    ExpandSubmenu {
        path: Vec<u32>,
        reply: flume::Sender<Result<Vec<ShellMenuItem>, String>>,
    },
    Invoke {
        cmd_id: u32,
        reply: flume::Sender<Result<ShellMenuOutcome, String>>,
    },
    Close,
}

impl ShellMenuSession {
    /// Expands a path of `ShellMenuItem::menu_pos` values starting at the root menu.
    pub fn expand_submenu_async(
        &self,
        submenu_path: Vec<u32>,
    ) -> flume::Receiver<Result<Vec<ShellMenuItem>, String>> {
        let (reply, rx) = flume::bounded(1);
        let command = SessionCmd::ExpandSubmenu { path: submenu_path, reply: reply.clone() };
        if self.commands.send(command).is_err() {
            let _ = reply.send(Err("The shell menu session is closed".into()));
        }
        rx
    }

    /// Runs a command and ends the session.
    pub fn invoke_async(&self, cmd_id: u32) -> flume::Receiver<Result<ShellMenuOutcome, String>> {
        let (reply, rx) = flume::bounded(1);
        if self.commands.send(SessionCmd::Invoke { cmd_id, reply: reply.clone() }).is_err() {
            let _ = reply.send(Err("The shell menu session is closed".into()));
        }
        rx
    }

    pub fn close(&self) {
        let _ = self.commands.send(SessionCmd::Close);
    }
}

impl Drop for ShellMenuSession {
    fn drop(&mut self) {
        self.close();
    }
}

const FIRST_CMD_ID: u32 = 1;
const LAST_CMD_ID: u32 = 0x7FFF;
const OWNER_CLASS: PCWSTR = w!("ChalzShellMenuOwner");
const SESSION_POLL_INTERVAL: Duration = Duration::from_millis(16);
const SESSION_OPEN_WAIT: Duration = Duration::from_millis(200);

static SHELL_MENU_OPEN: AtomicBool = AtomicBool::new(false);
static REGISTER_OWNER_CLASS: Once = Once::new();
static UXTHEME_MODULE: OnceLock<usize> = OnceLock::new();
static WINDOWS_BUILD: OnceLock<u32> = OnceLock::new();

fn windows_build_number() -> u32 {
    *WINDOWS_BUILD.get_or_init(|| {
        // SAFETY: ntdll.dll is always loaded in every Win32 process; RtlGetNtVersionNumbers writes 3 u32s.
        unsafe {
            let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else {
                return 0;
            };
            let Some(proc) = GetProcAddress(ntdll, PCSTR(c"RtlGetNtVersionNumbers".as_ptr().cast())) else {
                return 0;
            };
            let get_ver: unsafe extern "system" fn(*mut u32, *mut u32, *mut u32) =
                std::mem::transmute(proc);
            let (mut major, mut minor, mut build) = (0u32, 0u32, 0u32);
            get_ver(&mut major, &mut minor, &mut build);
            if major >= 10 { build & 0xFFFF } else { 0 }
        }
    })
}

fn uxtheme_module() -> Option<HMODULE> {
    let raw = *UXTHEME_MODULE.get_or_init(|| {
        // SAFETY: System32-only load avoids DLL hijacking; the loaded handle stays valid for process lifetime.
        unsafe {
            LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                .map(|m| m.0 as usize)
                .unwrap_or(0)
        }
    });
    (raw != 0).then_some(HMODULE(raw as *mut _))
}

/// Syncs Win32 native popup menu theming (`TrackPopupMenuEx` / `IContextMenu`) with OxiDIR's
/// active light or dark theme on Windows 10 (1809+) and Windows 11. Safe no-op on older builds.
pub fn sync_win32_menu_theme(dark_mode: bool) {
    let build = windows_build_number();
    if build < 17763 {
        return;
    }
    let Some(uxtheme) = uxtheme_module() else {
        return;
    };
    // SAFETY: uxtheme ordinals #135 and #136 are gated by Windows build number (1903+ vs 1809).
    unsafe {
        if let Some(proc) = GetProcAddress(uxtheme, PCSTR(135usize as *const u8)) {
            if build >= 18362 {
                // SetPreferredAppMode: 2 = ForceDark, 3 = ForceLight
                let set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32 =
                    std::mem::transmute(proc);
                let _ = set_preferred_app_mode(if dark_mode { 2 } else { 3 });
            } else {
                // Windows 10 1809: AllowDarkModeForApp(bool) -> bool (native 1-byte C++ bool)
                let allow_dark_app: unsafe extern "system" fn(bool) -> bool =
                    std::mem::transmute(proc);
                let _ = allow_dark_app(dark_mode);
            }
        }
        if let Some(proc) = GetProcAddress(uxtheme, PCSTR(136usize as *const u8)) {
            let flush_menu_themes: unsafe extern "system" fn() = std::mem::transmute(proc);
            flush_menu_themes();
        }
    }
}

fn apply_owner_window_theme(hwnd: HWND, dark_mode: bool) {
    let build = windows_build_number();
    if build < 17763 {
        return;
    }
    // SAFETY: `hwnd` is a live window owned by this thread; `dark` is a valid stack BOOL.
    unsafe {
        if let Some(uxtheme) = uxtheme_module() {
            if let Some(proc) = GetProcAddress(uxtheme, PCSTR(133usize as *const u8)) {
                // AllowDarkModeForWindow(HWND, bool) -> bool (native 1-byte C++ bool)
                let allow_dark_win: unsafe extern "system" fn(HWND, bool) -> bool =
                    std::mem::transmute(proc);
                let _ = allow_dark_win(hwnd, dark_mode);
            }
        }
        let dark = BOOL::from(dark_mode);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

struct OpenFlagReset;

impl Drop for OpenFlagReset {
    fn drop(&mut self) {
        SHELL_MENU_OPEN.store(false, Ordering::Release);
    }
}

/// Opens an Explorer menu for custom rendering without activating the native popup.
/// Allows a previous menu up to 200 ms to finish closing on its STA thread.
pub fn open_shell_menu_session_async(
    req: ShellMenuRequest,
) -> flume::Receiver<Result<(ShellMenuSession, Vec<ShellMenuItem>), String>> {
    let (reply, rx) = flume::bounded(1);
    // HWND is an opaque identifier. Acquire and use the COM interfaces on the STA thread.
    let invoking_window = unsafe { GetForegroundWindow() }.0 as usize;
    let thread_reply = reply.clone();
    let spawned = std::thread::Builder::new()
        .name("chalz-shell-menu-ui".into())
        .spawn(move || {
            if let Err(error) =
                run_shell_menu_session(&req, HWND(invoking_window as *mut _), &thread_reply)
            {
                let _ = thread_reply.send(Err(error));
            }
        });
    if let Err(error) = spawned {
        let _ = reply.send(Err(format!("Could not start the shell menu session: {error}")));
    }
    rx
}

fn wait_for_shell_menu_slot() -> Result<OpenFlagReset, String> {
    let deadline = Instant::now() + SESSION_OPEN_WAIT;
    loop {
        if SHELL_MENU_OPEN.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return Ok(OpenFlagReset);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Another shell menu is already open".into());
        }
        std::thread::sleep(remaining.min(SESSION_POLL_INTERVAL));
    }
}

fn run_shell_menu_session(
    req: &ShellMenuRequest,
    invoking_window: HWND,
    reply: &flume::Sender<Result<(ShellMenuSession, Vec<ShellMenuItem>), String>>,
) -> Result<(), String> {
    let invocation = {
        let _reset = wait_for_shell_menu_slot()?;
        if reply.is_disconnected() {
            return Ok(());
        }
        let ole = OleGuard::init();
        if !ole.is_initialized() {
            return Err("OLE initialization failed on the shell menu session thread".into());
        }
        let (x, y) = match req.screen_pos() {
            Some(pos) => pos,
            None => {
                let mut pt = POINT::default();
                // SAFETY: valid out-pointer. Custom rendering anchors to GPUI coordinates, so
                // fall back cleanly to (0, 0) if the active desktop denies cursor queries.
                if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                    (pt.x, pt.y)
                } else {
                    (0, 0)
                }
            }
        };

        sync_win32_menu_theme(req.dark_mode());
        let owner = OwnerWindow::create(x, y)?;
        apply_owner_window_theme(owner.hwnd, req.dark_mode());
        let bound = bind_context_menu(req, owner.hwnd)?;
        let popup = PopupMenu::create()?;
        populate_menu(&bound.menu, popup.0, req.extended_verbs())?;
        let handlers = MenuHandlers {
            cm3: bound.menu.cast::<IContextMenu3>().ok(),
            cm2: bound.menu.cast::<IContextMenu2>().ok(),
        };

        let items = read_hmenu_items(popup.0)?;
        if items.is_empty() {
            return Err("Windows returned no readable shell menu items".into());
        }
        let (commands, cmd_rx) = flume::unbounded();
        if reply.send(Ok((ShellMenuSession { commands }, items))).is_err() {
            return Ok(());
        }

        loop {
            pump_messages_for(Duration::ZERO);
            match cmd_rx.recv_timeout(SESSION_POLL_INTERVAL) {
                Ok(SessionCmd::ExpandSubmenu { path, reply }) => {
                    if !reply.is_disconnected() {
                        let _ = reply.send(expand_submenu(popup.0, &path, &handlers));
                    }
                }
                Ok(SessionCmd::Invoke { cmd_id, reply }) => {
                    let command_owner = if is_app_window(invoking_window) { invoking_window } else { owner.hwnd };
                    let result = invoke_session_command(req, &bound, cmd_id, command_owner, x, y);
                    break (reply, result);
                }
                Ok(SessionCmd::Close) | Err(flume::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(flume::RecvTimeoutError::Timeout) => {}
            }
        }
    };
    // Release the menu slot and STA resources before the caller sees the outcome.
    let (reply, result) = invocation;
    let _ = reply.send(result);
    Ok(())
}

/// Shows the native context menu at `screen_pos` (or the cursor) and runs the chosen verb.
/// Only one menu can be open at a time; extra requests resolve to `Busy`.
pub fn show_shell_context_menu_async(req: ShellMenuRequest) -> flume::Receiver<Result<ShellMenuOutcome, String>> {
    let (tx, rx) = flume::bounded(1);
    if SHELL_MENU_OPEN.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        let _ = tx.send(Ok(ShellMenuOutcome::Busy));
        return rx;
    }
    // HWND is an opaque identifier, not a pointer to data owned by this thread.
    let invoking_window = unsafe { GetForegroundWindow() }.0 as usize;
    let thread_tx = tx.clone();
    let spawned = std::thread::Builder::new().name("chalz-shell-menu".into()).spawn(move || {
        let _reset = OpenFlagReset;
        let invoking_window = HWND(invoking_window as *mut _);
        let _ = thread_tx.send(run_shell_menu(&req, invoking_window));
    });
    if let Err(e) = spawned {
        SHELL_MENU_OPEN.store(false, Ordering::Release);
        let _ = tx.send(Err(format!("Could not start the context menu thread: {e}")));
    }
    rx
}

fn run_shell_menu(req: &ShellMenuRequest, invoking_window: HWND) -> Result<ShellMenuOutcome, String> {
    let ole = OleGuard::init();
    if !ole.is_initialized() {
        return Err("OLE initialization failed on the context menu thread".into());
    }
    let (x, y) = match req.screen_pos() {
        Some(pos) => pos,
        None => {
            let mut pt = POINT::default();
            // SAFETY: valid out-pointer.
            unsafe { GetCursorPos(&mut pt) }.map_err(|e| e.message())?;
            (pt.x, pt.y)
        }
    };

    sync_win32_menu_theme(req.dark_mode());
    let owner = OwnerWindow::create(x, y)?;
    apply_owner_window_theme(owner.hwnd, req.dark_mode());
    let bound = bind_context_menu(req, owner.hwnd)?;
    let popup = PopupMenu::create()?;
    populate_menu(&bound.menu, popup.0, req.extended_verbs())?;

    let handlers = MenuHandlers {
        cm3: bound.menu.cast::<IContextMenu3>().ok(),
        cm2: bound.menu.cast::<IContextMenu2>().ok(),
    };
    owner.activate(invoking_window)?;
    // SAFETY: `handlers` outlives the modal TrackPopupMenuEx loop and is unhooked right after it.
    let (cmd, menu_error, command_owner) = unsafe {
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) == 0 {
            TPM_LEFTALIGN
        } else {
            TPM_RIGHTALIGN
        };
        let flags = align | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON;
        SetWindowLongPtrW(owner.hwnd, GWLP_USERDATA, &handlers as *const MenuHandlers as isize);
        SetLastError(ERROR_SUCCESS);
        let cmd = TrackPopupMenuEx(popup.0, flags.0, x, y, owner.hwnd, None).0;
        let menu_error = GetLastError();
        SetWindowLongPtrW(owner.hwnd, GWLP_USERDATA, 0);
        let _ = PostMessageW(Some(owner.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let command_owner = if is_app_window(invoking_window) {
            if GetForegroundWindow() == owner.hwnd {
                let _ = SetForegroundWindow(invoking_window);
            }
            invoking_window
        } else {
            owner.hwnd
        };
        (cmd, menu_error, command_owner)
    };
    if cmd == 0 {
        if menu_error != ERROR_SUCCESS && menu_error != ERROR_CANCELLED {
            return Err(format!(
                "Could not display the context menu: {}",
                windows_core::Error::from(windows_core::HRESULT::from_win32(menu_error.0)).message()
            ));
        }
        return Ok(ShellMenuOutcome::Cancelled);
    }
    let cmd = cmd as u32;
    if !(FIRST_CMD_ID..=LAST_CMD_ID).contains(&cmd) {
        return Err(format!("The context menu returned an invalid command ID ({cmd})"));
    }
    invoke_command(&bound, cmd - FIRST_CMD_ID, command_owner, x, y)
}

fn is_app_window(hwnd: HWND) -> bool {
    let mut process_id = 0;
    // SAFETY: process_id is a valid output pointer, and the Win32 queries accept stale handles.
    unsafe {
        IsWindow(Some(hwnd)).as_bool()
            && GetWindowThreadProcessId(hwnd, Some(&mut process_id)) != 0
            && process_id == GetCurrentProcessId()
    }
}

struct ThreadInputAttach {
    current: u32,
    target: u32,
}

impl ThreadInputAttach {
    fn try_attach(hwnd: HWND) -> Option<Self> {
        // SAFETY: the caller created a window on this thread, so its input queue exists.
        unsafe {
            let current = GetCurrentThreadId();
            let target = GetWindowThreadProcessId(hwnd, None);
            (target != 0 && target != current && AttachThreadInput(current, target, true).as_bool())
                .then(|| Self { current, target })
        }
    }
}

impl Drop for ThreadInputAttach {
    fn drop(&mut self) {
        // SAFETY: this guard is only constructed for a successfully attached pair.
        let _ = unsafe { AttachThreadInput(self.current, self.target, false) };
    }
}

impl ShellMenuRequest {
    fn screen_pos(&self) -> Option<(i32, i32)> {
        match self {
            ShellMenuRequest::Items { screen_pos, .. } | ShellMenuRequest::FolderBackground { screen_pos, .. } => *screen_pos,
        }
    }

    fn extended_verbs(&self) -> bool {
        match self {
            ShellMenuRequest::Items { extended_verbs, .. }
            | ShellMenuRequest::FolderBackground { extended_verbs, .. } => *extended_verbs,
        }
    }

    fn dark_mode(&self) -> bool {
        match self {
            ShellMenuRequest::Items { dark_mode, .. }
            | ShellMenuRequest::FolderBackground { dark_mode, .. } => *dark_mode,
        }
    }
}

struct MenuHandlers {
    cm3: Option<IContextMenu3>,
    cm2: Option<IContextMenu2>,
}

extern "system" fn owner_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: GWLP_USERDATA is either 0 or points at the live `MenuHandlers` of the open menu.
    unsafe {
        if matches!(msg, WM_MENUCHAR | WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM) {
            let handlers = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const MenuHandlers;
            if let Some(handlers) = handlers.as_ref() {
                if let Some(cm3) = &handlers.cm3 {
                    let mut result = LRESULT(0);
                    if cm3.HandleMenuMsg2(msg, wparam, lparam, Some(&mut result)).is_ok() {
                        return result;
                    }
                } else if let Some(cm2) = &handlers.cm2 {
                    if msg != WM_MENUCHAR && cm2.HandleMenuMsg(msg, wparam, lparam).is_ok() {
                        return LRESULT(if msg == WM_INITMENUPOPUP { 0 } else { 1 });
                    }
                }
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// Zero-size top-level owner that can be activated without obscuring the app.
struct OwnerWindow {
    hwnd: HWND,
}

impl OwnerWindow {
    fn create(x: i32, y: i32) -> Result<Self, String> {
        // SAFETY: registering a class with a static name and a valid window procedure, then
        // creating a hidden window of it on this thread.
        unsafe {
            let module = GetModuleHandleW(PCWSTR::null()).map_err(|e| e.message())?;
            let instance = HINSTANCE(module.0);
            REGISTER_OWNER_CLASS.call_once(|| {
                let class = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(owner_wndproc),
                    hInstance: instance,
                    lpszClassName: OWNER_CLASS,
                    ..Default::default()
                };
                RegisterClassExW(&class);
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                OWNER_CLASS,
                w!(""),
                WS_POPUP,
                x,
                y,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(|e| format!("Could not create the context menu window: {}", e.message()))?;
            Ok(OwnerWindow { hwnd })
        }
    }

    fn activate(&self, invoking_window: HWND) -> Result<(), String> {
        // SAFETY: this HWND belongs to the current thread.
        unsafe {
            let foreground = GetForegroundWindow();
            if !foreground.is_invalid() && !is_app_window(foreground) {
                return Err("OxiDIR lost focus before the context menu could open".into());
            }
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            let _ = SetForegroundWindow(self.hwnd);
            if GetForegroundWindow() != self.hwnd
                && GetForegroundWindow() == invoking_window
                && is_app_window(invoking_window)
            {
                if let Some(_attach) = ThreadInputAttach::try_attach(invoking_window) {
                    let _ = SetForegroundWindow(self.hwnd);
                }
            }
            if GetForegroundWindow() == self.hwnd {
                Ok(())
            } else {
                Err("Windows did not activate the context menu window".into())
            }
        }
    }
}

impl Drop for OwnerWindow {
    fn drop(&mut self) {
        // SAFETY: the window was created on this thread; the message buffer is a stack local.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {}
        }
    }
}

struct PopupMenu(HMENU);

impl PopupMenu {
    fn create() -> Result<Self, String> {
        // SAFETY: no arguments; destroyed in Drop.
        unsafe { CreatePopupMenu() }.map(PopupMenu).map_err(|e| e.message())
    }
}

impl Drop for PopupMenu {
    fn drop(&mut self) {
        // SAFETY: menu created by CreatePopupMenu on this thread.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

struct RegKey(HKEY);

impl RegKey {
    fn open_classes_root(subkey: PCWSTR) -> Option<Self> {
        let mut key = HKEY::default();
        // SAFETY: static NUL-terminated subkey and a valid out-pointer; closed in Drop.
        let status = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, subkey, None, KEY_READ, &mut key) };
        (status == ERROR_SUCCESS).then_some(RegKey(key))
    }
}

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: key opened by RegOpenKeyExW and closed exactly once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

struct BoundMenu {
    menu: IContextMenu,
    /// Working directory handed to the invoked verb.
    directory: PathBuf,
    _pidls: PidlVec,
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

/// Binds the `IContextMenu` for `req`. The calling thread must be in an OLE STA.
fn bind_context_menu(req: &ShellMenuRequest, owner: HWND) -> Result<BoundMenu, String> {
    match req {
        ShellMenuRequest::Items { paths, .. } => {
            let clean: Vec<PathBuf> = paths
                .iter()
                .map(|path| std::path::absolute(path).map(|p| strip_verbatim_for_shell(&p)))
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?;
            let first = clean.first().ok_or("No items selected")?;
            let parent = first.parent();
            for path in &clean[1..] {
                match (parent, path.parent()) {
                    (Some(a), Some(b)) if same_dir(a, b) => {}
                    (None, None) => {} // Drive roots are peers in the shell namespace.
                    _ => return Err("The selected items must be in the same folder".into()),
                }
            }
            let directory = parent.unwrap_or(first).to_path_buf();
            let pidls = PidlVec::parse(&clean)?;
            // SAFETY: every PIDL is alive for the calls; child IDs point into those PIDLs and
            // GetUIObjectOf copies them.
            let menu = unsafe {
                let parent: IShellFolder = SHBindToParent(pidls.0[0], None).map_err(|e| e.message())?;
                let children: Vec<*const ITEMIDLIST> = pidls.0.iter().map(|&p| ILFindLastID(p) as *const ITEMIDLIST).collect();
                parent.GetUIObjectOf::<IContextMenu>(owner, &children, None).map_err(|e| e.message())?
            };
            Ok(BoundMenu { menu, directory, _pidls: pidls })
        }
        ShellMenuRequest::FolderBackground { dir, .. } => {
            let directory = strip_verbatim_for_shell(&std::path::absolute(dir).map_err(|e| e.to_string())?);
            let pidls = PidlVec::parse(std::slice::from_ref(&directory))?;
            // Without class keys the default menu has no verb sources for an empty selection.
            let background_key = RegKey::open_classes_root(w!("Directory\\Background"));
            let keys: Vec<HKEY> = background_key.iter().map(|k| k.0).collect();
            // SAFETY: the folder PIDL and registry keys outlive the call; `psf` is released right after it.
            let menu = unsafe {
                let dir_isf: IShellFolder =
                    SHBindToObject(None::<&IShellFolder>, pidls.0[0], None::<&IBindCtx>).map_err(|e| e.message())?;
                let mut dcm = DEFCONTEXTMENU {
                    hwnd: owner,
                    pidlFolder: pidls.0[0],
                    psf: ManuallyDrop::new(Some(dir_isf)),
                    cidl: 0,
                    cKeys: keys.len() as u32,
                    aKeys: keys.as_ptr(),
                    ..Default::default()
                };
                let menu = SHCreateDefaultContextMenu::<IContextMenu>(&dcm);
                ManuallyDrop::drop(&mut dcm.psf);
                menu.map_err(|e| e.message())?
            };
            Ok(BoundMenu { menu, directory, _pidls: pidls })
        }
    }
}

fn populate_menu(menu: &IContextMenu, hmenu: HMENU, extended_verbs: bool) -> Result<(), String> {
    let flags = CMF_NORMAL | CMF_EXPLORE | if extended_verbs { CMF_EXTENDEDVERBS } else { 0 };
    // SAFETY: `hmenu` is a live popup menu owned by the caller.
    let hr = unsafe { menu.QueryContextMenu(hmenu, 0, FIRST_CMD_ID, LAST_CMD_ID, flags) };
    if hr.is_err() {
        return Err(windows_core::Error::from(hr).message());
    }
    // SAFETY: the popup handle is still owned by the caller.
    if unsafe { GetMenuItemCount(Some(hmenu)) } <= 0 {
        return Err("Windows returned an empty context menu".into());
    }
    Ok(())
}

fn expand_submenu(root: HMENU, path: &[u32], handlers: &MenuHandlers) -> Result<Vec<ShellMenuItem>, String> {
    let Some(&position) = path.last() else {
        return Err("A shell submenu path must contain at least one position".into());
    };
    let mut submenu = root;
    for &pos in path {
        let index = i32::try_from(pos).map_err(|_| format!("Invalid shell menu position {pos}"))?;
        // SAFETY: the root is live and each descendant belongs to the same menu on this STA.
        submenu = unsafe { GetSubMenu(submenu, index) };
        if submenu.is_invalid() {
            return Err(format!("No shell submenu at position {pos}"));
        }
    }

    // Extensions such as Send to populate their contents on first display. The low word of
    // lParam is the position in the parent menu and the high word is zero for a non-system menu.
    let wparam = WPARAM(submenu.0 as usize);
    let lparam = LPARAM((position & 0xFFFF) as isize);
    // SAFETY: the borrowed menu and both handlers are live on their originating STA.
    unsafe {
        let handled = handlers.cm3.as_ref().is_some_and(|cm3| {
            let mut result = LRESULT(0);
            cm3.HandleMenuMsg2(WM_INITMENUPOPUP, wparam, lparam, Some(&mut result)).is_ok()
        });
        if !handled {
            if let Some(cm2) = &handlers.cm2 {
                let _ = cm2.HandleMenuMsg(WM_INITMENUPOPUP, wparam, lparam);
            }
        }
    }
    read_hmenu_items(submenu)
}

fn read_hmenu_items(menu: HMENU) -> Result<Vec<ShellMenuItem>, String> {
    // SAFETY: the caller owns the live menu on this thread.
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count < 0 {
        return Err(format!("Could not count shell menu items: {}", windows::core::Error::from_win32().message()));
    }
    let mut items: Vec<ShellMenuItem> = Vec::with_capacity(count as usize);
    for menu_pos in 0..count as u32 {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_BITMAP | MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
            ..Default::default()
        };
        // SAFETY: info is sized and initialized, and is queried by position on this STA.
        unsafe { GetMenuItemInfoW(menu, menu_pos, true, &mut info) }.map_err(|e| e.message())?;
        let is_separator = info.fType.contains(MFT_SEPARATOR);
        let has_submenu = !info.hSubMenu.is_invalid();
        if is_separator && items.last().is_none_or(|item| item.is_separator) {
            continue;
        }
        let (label, shortcut) = if !is_separator && info.cch > 0 {
            let mut text = vec![0u16; info.cch as usize + 1];
            info.dwTypeData = PWSTR(text.as_mut_ptr());
            info.cch = text.len() as u32;
            // SAFETY: the string buffer has space for the previously queried length and terminator.
            unsafe { GetMenuItemInfoW(menu, menu_pos, true, &mut info) }.map_err(|e| e.message())?;
            let length = (info.cch as usize).min(text.len() - 1);
            parse_menu_label(&String::from_utf16_lossy(&text[..length]))
        } else {
            (String::new(), None)
        };
        if label.is_empty() && !is_separator && !has_submenu {
            continue;
        }
        let cmd_id = if is_separator || has_submenu { 0 } else { info.wID };
        items.push(ShellMenuItem {
            cmd_id,
            label,
            shortcut,
            disabled: info.fState.contains(MFS_DISABLED)
                || (!is_separator && !has_submenu && !(FIRST_CMD_ID..=LAST_CMD_ID).contains(&cmd_id)),
            is_separator,
            is_default: info.fState.contains(MFS_DEFAULT),
            has_submenu,
            menu_pos,
            icon: (!is_separator).then(|| extract_menu_bitmap_bgra(info.hbmpItem)).flatten(),
        });
    }
    if items.last().is_some_and(|item| item.is_separator) {
        items.pop();
    }
    Ok(items)
}

fn parse_menu_label(text: &str) -> (String, Option<String>) {
    let (label, shortcut) = text.split_once('\t').unwrap_or((text, ""));
    let label = strip_menu_mnemonic(label.trim());
    let shortcut = shortcut.trim();
    (label, (!shortcut.is_empty()).then(|| shortcut.to_owned()))
}

fn strip_menu_mnemonic(text: &str) -> String {
    let mut label = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '&' || chars.next_if_eq(&'&').is_some() {
            label.push(ch);
        }
    }
    label
}

fn extract_menu_bitmap_bgra(hbmp: HBITMAP) -> Option<ShellMenuIcon> {
    // Win32 reserves small handles and -1 for system and callback-drawn bitmaps. Real GDI
    // handles can have the high bit set and be sign-extended on 64-bit Windows.
    if (-1..=16).contains(&(hbmp.0 as isize)) {
        return None;
    }
    let mut bitmap = BITMAP::default();
    // SAFETY: the shell owns the bitmap; GetObjectW writes into a correctly sized stack buffer.
    let got = unsafe { GetObjectW(hbmp.into(), size_of::<BITMAP>() as i32, Some((&mut bitmap as *mut BITMAP).cast())) };
    let (w, h) = (bitmap.bmWidth, bitmap.bmHeight);
    if got == 0 || !(1..=128).contains(&w) || !(1..=128).contains(&h) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; w as usize * h as usize * 4];
    // SAFETY: the bitmap stays alive; the DC is local and deleted after the read, and the buffer
    // is sized for a top-down 32-bit DIB of these dimensions.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let lines = GetDIBits(dc, hbmp, 0, h as u32, Some(bgra.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        lines
    };
    if lines != h {
        return None;
    }
    if bitmap.bmBitsPixel < 32 {
        for pixel in bgra.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    } else if bgra.iter().any(|&byte| byte != 0) {
        normalize_shell_alpha(&mut bgra);
    }
    Some(ShellMenuIcon { width: w as u32, height: h as u32, bgra })
}

fn is_shell_verb(menu: &IContextMenu, offset: u32, verb: &str) -> bool {
    let mut wide = [0u16; 256];
    let mut ansi = [0u8; 256];
    // SAFETY: both buffers have the advertised number of characters for the corresponding flag.
    unsafe {
        if menu.GetCommandString(offset as usize, GCS_VERBW, None, PSTR(wide.as_mut_ptr().cast()), wide.len() as u32).is_ok() {
            let end = wide.iter().position(|&ch| ch == 0).unwrap_or(wide.len());
            if String::from_utf16_lossy(&wide[..end]).eq_ignore_ascii_case(verb) {
                return true;
            }
        }
        if menu.GetCommandString(offset as usize, GCS_VERBA, None, PSTR(ansi.as_mut_ptr()), ansi.len() as u32).is_ok() {
            let end = ansi.iter().position(|&ch| ch == 0).unwrap_or(ansi.len());
            return ansi[..end].eq_ignore_ascii_case(verb.as_bytes());
        }
    }
    false
}

fn invoke_session_command(
    req: &ShellMenuRequest,
    bound: &BoundMenu,
    cmd_id: u32,
    owner: HWND,
    x: i32,
    y: i32,
) -> Result<ShellMenuOutcome, String> {
    if !(FIRST_CMD_ID..=LAST_CMD_ID).contains(&cmd_id) {
        return Err(format!("Invalid shell menu command ID ({cmd_id})"));
    }
    let offset = cmd_id - FIRST_CMD_ID;
    if is_shell_verb(&bound.menu, offset, "properties") {
        let paths = match req {
            ShellMenuRequest::Items { paths, .. } => paths.clone(),
            ShellMenuRequest::FolderBackground { dir, .. } => vec![dir.clone()],
        };
        return Ok(ShellMenuOutcome::ShowProperties(paths));
    }
    if let ShellMenuRequest::Items { paths, .. } = req {
        if is_shell_verb(&bound.menu, offset, "delete") {
            return Ok(ShellMenuOutcome::RecycleItems(paths.clone()));
        }
    }
    invoke_command(bound, offset, owner, x, y)
}

/// Async and DDE-based verbs keep talking to this thread after `InvokeCommand` returns; they
/// need its queue serviced for a moment before the owner window is destroyed.
const POST_INVOKE_PUMP: Duration = Duration::from_millis(100);

/// Dispatches this thread's queued messages until `duration` has elapsed.
fn pump_messages_for(duration: Duration) {
    let deadline = Instant::now() + duration;
    let mut msg = MSG::default();
    loop {
        // SAFETY: the message buffer is a stack local; messages belong to this thread.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = (deadline - now).as_millis().min(10) as u32;
        // SAFETY: no handles; waits for input on this thread's queue or the timeout.
        unsafe { MsgWaitForMultipleObjects(None, false, remaining, QS_ALLINPUT) };
    }
}

fn invoke_command(bound: &BoundMenu, offset: u32, owner: HWND, x: i32, y: i32) -> Result<ShellMenuOutcome, String> {
    let dir_wide: Vec<u16> = bound.directory.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut dir_ansi = vec![0; dir_wide.len() * 4];
    // SAFETY: the source is NUL-terminated and the destination has room for the system code page.
    let ansi_ok = unsafe { SHUnicodeToAnsi(PCWSTR(dir_wide.as_ptr()), &mut dir_ansi) } > 0;
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd: owner,
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        lpDirectory: if ansi_ok { PCSTR(dir_ansi.as_ptr()) } else { PCSTR::null() },
        lpDirectoryW: PCWSTR(dir_wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: POINT { x, y },
        ..Default::default()
    };
    // SAFETY: CMINVOKECOMMANDINFOEX starts with the CMINVOKECOMMANDINFO layout; the verb is a
    // MAKEINTRESOURCE offset and the directory buffers outlive the call.
    let result = unsafe { bound.menu.InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO) };
    match result {
        Ok(()) => {
            pump_messages_for(POST_INVOKE_PUMP);
            Ok(ShellMenuOutcome::Invoked)
        }
        Err(e) if e.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(ShellMenuOutcome::Cancelled),
        Err(e) => Err(e.message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    #[test]
    fn custom_shell_properties_verb_returns_the_selected_paths() {
        let tmp = TempDir::new("shell_menu_properties");
        let file = tmp.path().join("example.txt");
        std::fs::write(&file, "properties").unwrap();
        let req = ShellMenuRequest::Items {
            paths: vec![file.clone()],
            screen_pos: Some((0, 0)),
            extended_verbs: false,
            dark_mode: false,
        };
        let ole = OleGuard::init();
        assert!(ole.is_initialized());
        let owner = OwnerWindow::create(0, 0).unwrap();
        let bound = bind_context_menu(&req, owner.hwnd).unwrap();
        let popup = PopupMenu::create().unwrap();
        populate_menu(&bound.menu, popup.0, req.extended_verbs()).unwrap();

        let command = read_hmenu_items(popup.0).unwrap().into_iter().find(|item| {
            item.cmd_id >= FIRST_CMD_ID && is_shell_verb(&bound.menu, item.cmd_id - FIRST_CMD_ID, "properties")
        }).expect("the Windows file menu should have a canonical Properties command");
        let outcome = invoke_session_command(&req, &bound, command.cmd_id, owner.hwnd, 0, 0).unwrap();

        assert_eq!(outcome, ShellMenuOutcome::ShowProperties(vec![file]));
    }
    use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject};

    #[test]
    fn menu_labels_strip_mnemonics_and_split_shortcuts() {
        assert_eq!(strip_menu_mnemonic("&Open"), "Open");
        assert_eq!(strip_menu_mnemonic("Save && &Exit"), "Save & Exit");
        assert_eq!(parse_menu_label("&Copy\tCtrl+C"), ("Copy".into(), Some("Ctrl+C".into())));
        assert_eq!(parse_menu_label(" &Über && More\t  "), ("Über & More".into(), None));
    }

    #[test]
    fn menu_bitmap_reads_top_down_bgra_and_normalizes_missing_alpha() {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1,
                biHeight: -2,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixel_data = std::ptr::null_mut();
        let input = [1u8, 2, 3, 0, 4, 5, 6, 0];
        // SAFETY: the DIB owns eight writable bytes returned in pixel_data. The bitmap is not
        // selected into a DC and remains valid until it is deleted below.
        let (icon, released) = unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixel_data, None, 0).unwrap();
            std::ptr::copy_nonoverlapping(input.as_ptr(), pixel_data.cast::<u8>(), input.len());
            let icon = extract_menu_bitmap_bgra(bitmap);
            (icon, DeleteObject(bitmap.into()).as_bool())
        };

        assert!(released);
        let icon = icon.unwrap();
        assert_eq!((icon.width, icon.height), (1, 2));
        assert_eq!(icon.bgra, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    fn assert_normalized_menu(items: &[ShellMenuItem]) {
        assert!(!items.is_empty());
        assert!(!items.first().unwrap().is_separator);
        assert!(!items.last().unwrap().is_separator);
        assert!(items.windows(2).all(|pair| !(pair[0].is_separator && pair[1].is_separator)));
        for item in items {
            if item.is_separator || item.has_submenu {
                assert_eq!(item.cmd_id, 0);
            }
            if let Some(icon) = &item.icon {
                assert_eq!(icon.bgra.len(), (icon.width * icon.height * 4) as usize);
            }
        }
    }

    #[test]
    fn shell_menu_session_expands_real_submenus_and_reopens_after_close() {
        let tmp = TempDir::new("shell_menu_session");
        let file = tmp.path().join("sample.txt");
        std::fs::write(&file, "shell menu probe").unwrap();

        let requests = [
            ShellMenuRequest::Items {
                paths: vec![file],
                screen_pos: Some((0, 0)),
                extended_verbs: false,
                dark_mode: true,
            },
            ShellMenuRequest::Items {
                paths: vec![tmp.path().to_path_buf()],
                screen_pos: Some((0, 0)),
                extended_verbs: false,
                dark_mode: true,
            },
            ShellMenuRequest::FolderBackground {
                dir: tmp.path().to_path_buf(),
                screen_pos: Some((0, 0)),
                extended_verbs: false,
                dark_mode: true,
            },
        ];
        let timeout = Duration::from_secs(10);
        let mut closed_session = None;
        for (index, request) in requests.into_iter().enumerate() {
            let (session, items) = open_shell_menu_session_async(request.clone())
                .recv_timeout(timeout).unwrap()
                .unwrap_or_else(|error| panic!("{request:?}: {error}"));
            assert_normalized_menu(&items);
            let invalid = session.expand_submenu_async(vec![u32::MAX]).recv_timeout(timeout).unwrap();
            assert!(invalid.is_err());

            // Shell extensions and display language differ by machine. Require an actual usable
            // submenu for each request without relying on a particular translated label.
            let mut expanded = false;
            for item in items.iter().filter(|item| item.has_submenu && !item.disabled) {
                let children = session.expand_submenu_async(vec![item.menu_pos]).recv_timeout(timeout).unwrap().unwrap();
                if !children.is_empty() {
                    assert_normalized_menu(&children);
                    expanded = true;
                }
            }
            assert!(expanded, "no shell submenu expanded for {request:?}: {items:?}");

            match index {
                0 => {
                    session.close();
                    closed_session = Some(session);
                }
                1 => drop(session),
                _ => {
                    let invalid = session.invoke_async(0).recv_timeout(timeout).unwrap();
                    assert!(invalid.is_err());
                }
            }
        }
        drop(closed_session);
    }

    fn menu_item_count(req: &ShellMenuRequest, owner: HWND) -> i32 {
        let bound = bind_context_menu(req, owner).unwrap_or_else(|e| panic!("bind {req:?}: {e}"));
        let popup = PopupMenu::create().unwrap();
        populate_menu(&bound.menu, popup.0, req.extended_verbs()).unwrap();
        // SAFETY: live menu handle.
        unsafe { GetMenuItemCount(Some(popup.0)) }
    }

    #[test]
    fn test_bind_shell_context_menu_queries_items_and_background() {
        let tmp = TempDir::new("shell_menu");
        let a = tmp.path().join("a.txt");
        let b = tmp.path().join("b.txt");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let dir = tmp.path().to_path_buf();

        std::thread::Builder::new()
            .name("chalz-shell-menu-test".into())
            .spawn(move || {
                let ole = OleGuard::init();
                assert!(ole.is_initialized());
                let owner = OwnerWindow::create(0, 0).unwrap();
                let mixed = ShellMenuRequest::Items {
                    paths: vec![a.clone(), std::env::temp_dir()],
                    screen_pos: None,
                    extended_verbs: false,
                    dark_mode: true,
                };
                assert!(bind_context_menu(&mixed, owner.hwnd).is_err(), "items from different folders are rejected");

                for paths in [vec![a.clone()], vec![dir.clone()], vec![a.canonicalize().unwrap(), b]] {
                    let req = ShellMenuRequest::Items {
                        paths,
                        screen_pos: None,
                        extended_verbs: true,
                        dark_mode: true,
                    };
                    assert!(menu_item_count(&req, owner.hwnd) > 0, "{req:?}");
                }
                let req = ShellMenuRequest::FolderBackground {
                    dir,
                    screen_pos: None,
                    extended_verbs: false,
                    dark_mode: true,
                };
                assert!(menu_item_count(&req, owner.hwnd) > 0, "{req:?}");
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn test_drive_root_item_and_background_menus() {
        let ole = OleGuard::init();
        assert!(ole.is_initialized());
        let owner = OwnerWindow::create(0, 0).unwrap();
        let current_dir = std::env::current_dir().unwrap();
        let current_root = current_dir.ancestors().last().unwrap();
        for root in [current_root, Path::new(r"C:\")]
            .into_iter()
            .filter(|p| p.is_dir())
        {
            let dir = super::super::to_extended_path(root);
            let item = ShellMenuRequest::Items {
                paths: vec![dir.clone()],
                screen_pos: None,
                extended_verbs: false,
                dark_mode: true,
            };
            let background = ShellMenuRequest::FolderBackground {
                dir,
                screen_pos: None,
                extended_verbs: false,
                dark_mode: true,
            };
            assert!(menu_item_count(&item, owner.hwnd) > 0, "{item:?}");
            assert!(menu_item_count(&background, owner.hwnd) > 0, "{background:?}");
        }
    }

    #[test]
    fn test_sync_win32_menu_theme_toggles_cleanly() {
        sync_win32_menu_theme(true);
        let owner = OwnerWindow::create(0, 0).unwrap();
        apply_owner_window_theme(owner.hwnd, true);
        apply_owner_window_theme(owner.hwnd, false);
        sync_win32_menu_theme(false);
        sync_win32_menu_theme(true);
    }
}
