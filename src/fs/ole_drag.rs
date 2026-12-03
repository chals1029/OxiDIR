//! OLE drag-out of files to other applications (Explorer, editors, mail clients, ...).

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};

use windows::core::{BOOL, HRESULT, PCWSTR};
use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK};
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, DROPEFFECT, DROPEFFECT_COPY,
    DROPEFFECT_LINK, DROPEFFECT_MOVE,
};
use windows::Win32::System::SystemServices::{MODIFIERKEYS_FLAGS, MK_LBUTTON, MK_RBUTTON};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, VK_CONTROL, VK_LBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILFree, SHCreateShellItemArrayFromIDLists, SHParseDisplayName, BHID_DataObject};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OleDragOutcome {
    Copied,
    Moved,
    Cancelled,
}

/// Joins the current thread to an OLE STA for the guard's lifetime.
pub(crate) struct OleGuard {
    initialized: bool,
}

impl OleGuard {
    pub(crate) fn init() -> Self {
        // SAFETY: balanced by OleUninitialize in Drop when initialization succeeded (S_OK or S_FALSE).
        let initialized = unsafe { OleInitialize(None) }.is_ok();
        OleGuard { initialized }
    }

    pub(crate) fn is_initialized(&self) -> bool {
        self.initialized
    }
}

impl Drop for OleGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: matches the successful OleInitialize on this same thread.
            unsafe { OleUninitialize() };
        }
    }
}

/// Absolute PIDLs freed with `ILFree` on drop.
pub(crate) struct PidlVec(pub(crate) Vec<*mut ITEMIDLIST>);

impl PidlVec {
    pub(crate) fn parse(paths: &[PathBuf]) -> Result<Self, String> {
        let mut pidls = PidlVec(Vec::with_capacity(paths.len()));
        for path in paths {
            let clean = strip_verbatim_for_shell(path);
            let wide: Vec<u16> = clean.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: NUL-terminated path that outlives the call; the PIDL is owned by `pidls`.
            unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>, &mut pidl, 0, None) }
                .map_err(|e| format!("{}: {}", clean.display(), e.message()))?;
            pidls.0.push(pidl);
        }
        Ok(pidls)
    }

    pub(crate) fn as_const(&self) -> Vec<*const ITEMIDLIST> {
        self.0.iter().map(|&p| p as *const ITEMIDLIST).collect()
    }
}

impl Drop for PidlVec {
    fn drop(&mut self) {
        for &pidl in &self.0 {
            // SAFETY: each PIDL came from SHParseDisplayName and is freed exactly once.
            unsafe { ILFree(Some(pidl)) };
        }
    }
}

/// Unconditionally removes a `\\?\` / `\\?\UNC\` prefix for case-folded path comparison.
pub(crate) fn strip_verbatim(path: &Path) -> PathBuf {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return path.to_path_buf();
    };
    let (skip, mut wide) = match prefix.kind() {
        Prefix::VerbatimDisk(_) => (4, Vec::new()),
        Prefix::VerbatimUNC(_, _) => (8, vec![b'\\' as u16; 2]),
        // Volume GUID and device paths have no equivalent DOS/UNC spelling.
        _ => return path.to_path_buf(),
    };
    wide.extend(path.as_os_str().encode_wide().skip(skip));
    PathBuf::from(OsString::from_wide(&wide))
}

/// Removes a `\\?\` / `\\?\UNC\` prefix only when safe for Win32 DOS normalization.
/// Preserves verbatim prefixes for paths >= 248 UTF-16 units or with trailing-dot/space segments
/// so DOS normalization can never silently redirect an action to a different file or folder.
pub(crate) fn strip_verbatim_for_shell(path: &Path) -> PathBuf {
    let stripped = strip_verbatim(path);
    if stripped.as_os_str().encode_wide().count() >= 248 {
        return path.to_path_buf();
    }
    for comp in stripped.components() {
        if let Component::Normal(seg) = comp {
            if matches!(
                seg.encode_wide().last(),
                Some(b) if b == u16::from(b'.') || b == u16::from(b' ')
            ) {
                return path.to_path_buf();
            }
        }
    }
    stripped
}

fn key_down(vkey: u16) -> bool {
    // SAFETY: no pointers involved.
    (unsafe { GetAsyncKeyState(vkey as i32) } as u16 & 0x8000) != 0
}

/// Live physical Ctrl state (independent of the window's message queue).
pub fn is_ctrl_down() -> bool {
    key_down(VK_CONTROL.0)
}

/// Shell data object (CF_HDROP, shell ID list, ...) for `paths`. The calling thread must be in
/// a COM/OLE STA.
pub fn build_shell_data_object(paths: &[PathBuf]) -> Result<IDataObject, String> {
    if paths.is_empty() {
        return Err("Nothing to drag".into());
    }
    let pidls = PidlVec::parse(paths)?;
    // SAFETY: the PIDLs stay alive for both calls; the array and data object copy what they need.
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&pidls.as_const()).map_err(|e| e.message())?;
        array.BindToHandler(None::<&IBindCtx>, &BHID_DataObject).map_err(|e| e.message())
    }
}

#[windows_core::implement(IDropSource)]
struct FileDropSource;

impl IDropSource_Impl for FileDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescapepressed.as_bool() || grfkeystate.0 & MK_RBUTTON.0 != 0 {
            DRAGDROP_S_CANCEL
        } else if grfkeystate.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Runs a modal OLE drag of `paths` from the current (UI) thread until the user drops or cancels.
/// Returns `Cancelled` immediately if the left button was already released. Targets that move
/// files themselves may report `Cancelled`, so callers should rescan the source folder regardless.
pub fn start_ole_drag_out(paths: &[PathBuf]) -> Result<OleDragOutcome, String> {
    let ole = OleGuard::init();
    if !ole.is_initialized() {
        return Err("OLE initialization failed on the drag thread".into());
    }
    let data_obj = build_shell_data_object(paths)?;
    if !key_down(VK_LBUTTON.0) {
        return Ok(OleDragOutcome::Cancelled);
    }
    let drop_source: IDropSource = FileDropSource.into();
    let mut effect = DROPEFFECT(0);
    // SAFETY: modal drag on this OLE STA; both COM objects outlive the call.
    let hr = unsafe {
        let _ = ReleaseCapture();
        DoDragDrop(&data_obj, &drop_source, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect)
    };
    if hr == DRAGDROP_S_DROP {
        if effect.0 & DROPEFFECT_MOVE.0 != 0 {
            return Ok(OleDragOutcome::Moved);
        }
        if effect.0 & (DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0) != 0 {
            return Ok(OleDragOutcome::Copied);
        }
        return Ok(OleDragOutcome::Cancelled);
    }
    if hr.is_err() {
        return Err(windows_core::Error::from(hr).message());
    }
    Ok(OleDragOutcome::Cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;

    #[test]
    fn test_build_shell_data_object_exposes_cf_hdrop() {
        assert_eq!(strip_verbatim(Path::new(r"\\?\C:\a\b.txt")), PathBuf::from(r"C:\a\b.txt"));
        assert_eq!(strip_verbatim(Path::new(r"\\?\UNC\srv\share\x")), PathBuf::from(r"\\srv\share\x"));
        assert_eq!(strip_verbatim(Path::new(r"D:\plain")), PathBuf::from(r"D:\plain"));

        let _ole = OleGuard::init();
        let tmp = TempDir::new("ole_drag");
        let a = tmp.path().join("a.txt");
        let b = tmp.path().join("b.txt");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let verbatim_a = PathBuf::from(format!(r"\\?\{}", a.display()));

        assert!(build_shell_data_object(&[]).is_err());
        let data_obj = build_shell_data_object(&[verbatim_a, b]).expect("data object for verbatim + plain paths");
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: valid FORMATETC on the stack; data object lives on this STA.
        assert_eq!(unsafe { data_obj.QueryGetData(&format) }, S_OK);
    }
}
