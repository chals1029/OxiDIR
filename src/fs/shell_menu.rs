//! Native Windows Explorer context menu (`IContextMenu`) on a dedicated STA thread.

use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_SUCCESS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, ILFindLastID, SHBindToObject, SHBindToParent,
    SHCreateDefaultContextMenu, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_NORMAL, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, DEFCONTEXTMENU, SEE_MASK_UNICODE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetWindowLongPtrW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, RegisterClassExW,
    SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenuEx, TranslateMessage, GWLP_USERDATA, HMENU, MSG, PM_REMOVE,
    QS_ALLINPUT, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::ole_drag::{strip_verbatim, OleGuard, PidlVec};

#[derive(Debug, Clone)]
pub enum ShellMenuRequest {
    /// Menu for one or more items that share a parent folder.
    Items { paths: Vec<PathBuf>, screen_pos: Option<(i32, i32)>, extended_verbs: bool },
    /// Menu for the empty area of a folder (View, Sort, New, Paste, ...).
    FolderBackground { dir: PathBuf, screen_pos: Option<(i32, i32)>, extended_verbs: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellMenuOutcome {
    Invoked,
    Cancelled,
    /// Another shell menu is already open.
    Busy,
}

const FIRST_CMD_ID: u32 = 1;
const LAST_CMD_ID: u32 = 0x7FFF;
const OWNER_CLASS: PCWSTR = w!("ChalzShellMenuOwner");

static SHELL_MENU_OPEN: AtomicBool = AtomicBool::new(false);
static REGISTER_OWNER_CLASS: Once = Once::new();

struct OpenFlagReset;

impl Drop for OpenFlagReset {
    fn drop(&mut self) {
        SHELL_MENU_OPEN.store(false, Ordering::Release);
    }
}

/// Shows the native context menu at `screen_pos` (or the cursor) and runs the chosen verb.
/// Only one menu can be open at a time; extra requests resolve to `Busy`.
pub fn show_shell_context_menu_async(req: ShellMenuRequest) -> flume::Receiver<Result<ShellMenuOutcome, String>> {
    let (tx, rx) = flume::bounded(1);
    if SHELL_MENU_OPEN.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        let _ = tx.send(Ok(ShellMenuOutcome::Busy));
        return rx;
    }
    let thread_tx = tx.clone();
    let spawned = std::thread::Builder::new().name("chalz-shell-menu".into()).spawn(move || {
        let _reset = OpenFlagReset;
        let _ = thread_tx.send(run_shell_menu(&req));
    });
    if let Err(e) = spawned {
        SHELL_MENU_OPEN.store(false, Ordering::Release);
        let _ = tx.send(Err(format!("Could not start the context menu thread: {e}")));
    }
    rx
}

fn run_shell_menu(req: &ShellMenuRequest) -> Result<ShellMenuOutcome, String> {
    let ole = OleGuard::init();
    if !ole.is_initialized() {
        return Err("OLE initialization failed on the context menu thread".into());
    }
    // SAFETY: plain Win32 queries; the point is a valid stack local.
    let prev_fg = unsafe { GetForegroundWindow() };
    let (x, y) = match req.screen_pos() {
        Some(pos) => pos,
        None => {
            let mut pt = POINT::default();
            // SAFETY: valid out-pointer.
            unsafe { GetCursorPos(&mut pt) }.map_err(|e| e.message())?;
            (pt.x, pt.y)
        }
    };

    let owner = OwnerWindow::create(x, y)?;
    let bound = bind_context_menu(req, owner.hwnd)?;
    let popup = PopupMenu::create()?;
    populate_menu(&bound.menu, popup.0, req.extended_verbs())?;

    let handlers = MenuHandlers {
        cm3: bound.menu.cast::<IContextMenu3>().ok(),
        cm2: bound.menu.cast::<IContextMenu2>().ok(),
    };
    // SAFETY: `handlers` outlives the modal TrackPopupMenuEx loop and is unhooked right after it.
    let cmd = unsafe {
        SetWindowLongPtrW(owner.hwnd, GWLP_USERDATA, &handlers as *const MenuHandlers as isize);
        let _ = SetForegroundWindow(owner.hwnd);
        let cmd = TrackPopupMenuEx(popup.0, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, owner.hwnd, None).0;
        SetWindowLongPtrW(owner.hwnd, GWLP_USERDATA, 0);
        let _ = PostMessageW(Some(owner.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if !prev_fg.is_invalid() {
            let _ = SetForegroundWindow(prev_fg);
        }
        cmd
    };
    if cmd < FIRST_CMD_ID as i32 {
        return Ok(ShellMenuOutcome::Cancelled);
    }
    invoke_command(&bound, cmd as u32 - FIRST_CMD_ID, prev_fg, x, y)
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

/// Hidden zero-size top-level owner for the popup menu; destroyed (and the thread's queue
/// drained) on drop.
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
                WS_EX_TOOLWINDOW,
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
            let clean: Vec<PathBuf> = paths.iter().map(|p| strip_verbatim(p)).collect();
            let first = clean.first().ok_or("No items selected")?;
            let directory = first.parent().map(Path::to_path_buf).unwrap_or_default();
            if clean.iter().any(|p| !p.parent().is_some_and(|parent| same_dir(parent, &directory))) {
                return Err("The selected items must be in the same folder".into());
            }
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
            let directory = strip_verbatim(dir);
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
    Ok(())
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
    let dir_ansi: Option<Vec<u8>> = bound
        .directory
        .to_str()
        .filter(|s| s.is_ascii())
        .map(|s| s.bytes().chain(std::iter::once(0)).collect());
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd: owner,
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        lpDirectory: dir_ansi.as_ref().map_or(PCSTR::null(), |a| PCSTR(a.as_ptr())),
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
    use windows::Win32::UI::WindowsAndMessaging::GetMenuItemCount;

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

        let counts = std::thread::Builder::new()
            .name("chalz-shell-menu-test".into())
            .spawn(move || {
                let ole = OleGuard::init();
                assert!(ole.is_initialized());
                let owner = OwnerWindow::create(0, 0).unwrap();
                let items = ShellMenuRequest::Items {
                    paths: vec![PathBuf::from(format!(r"\\?\{}", a.display())), b],
                    screen_pos: Some((0, 0)),
                    extended_verbs: true,
                };
                let background = ShellMenuRequest::FolderBackground { dir, screen_pos: None, extended_verbs: false };
                let mixed = ShellMenuRequest::Items {
                    paths: vec![a.clone(), std::env::temp_dir()],
                    screen_pos: None,
                    extended_verbs: false,
                };
                assert!(bind_context_menu(&mixed, owner.hwnd).is_err(), "items from different folders are rejected");
                (menu_item_count(&items, owner.hwnd), menu_item_count(&background, owner.hwnd))
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(counts.0 > 0, "item menu is empty");
        assert!(counts.1 > 0, "background menu is empty");
    }
}
