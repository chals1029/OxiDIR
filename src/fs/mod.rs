//! Core file-system engine. Pure Rust + Win32, no GPUI dependency.

pub mod archive;
pub mod batch_rename;
pub mod cache;
pub mod default_fm;
pub mod drives;
pub mod duplicates;
pub mod filter;
pub mod folder_size;
pub mod ole_drag;
pub mod ops;
pub mod preview;
pub mod properties;
pub mod recycle_bin;
pub mod scanner;
pub mod search;
pub mod shell_menu;
pub mod thumbs;
pub mod undo;
pub mod updater;
pub mod watcher;

#[cfg(test)]
mod bench;

pub use archive::*;
pub use batch_rename::*;
pub use cache::*;
pub use default_fm::*;
pub use drives::*;
pub use duplicates::*;
pub use search::*;
pub use filter::*;
pub use folder_size::*;
pub use ole_drag::*;
pub use ops::*;
pub use preview::*;
pub use properties::*;
pub use recycle_bin::*;
pub use scanner::*;
pub use shell_menu::*;
pub use thumbs::*;
pub use undo::*;
pub use updater::*;
pub use watcher::*;

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use bitflags::bitflags;
use compact_str::{format_compact, CompactString};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Time::FileTimeToSystemTime;

/// Joins the current thread to a COM STA for the guard's lifetime.
pub(crate) struct ComApartment {
    initialized: bool,
}

impl ComApartment {
    pub(crate) fn sta() -> Self {
        // SAFETY: balanced by CoUninitialize in Drop when initialization succeeded.
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        ComApartment { initialized }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: matches the successful CoInitializeEx on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct EntryFlags: u8 {
        const DIR      = 1 << 0;
        const HIDDEN   = 1 << 1;
        const SYSTEM   = 1 << 2;
        const SYMLINK  = 1 << 3;
        const READONLY = 1 << 4;
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IconCategory {
    Folder,
    Code,
    Config,
    Document,
    Image,
    Video,
    Audio,
    Archive,
    Executable,
    #[default]
    Default,
}

/// Interned lowercase extension. `ExtId::NONE` (0) means folder / no extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct ExtId(pub u16);

impl ExtId {
    pub const NONE: ExtId = ExtId(0);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtInfo {
    /// Lowercase extension without the dot (empty for `ExtId::NONE`).
    pub ext: CompactString,
    /// Human-readable type label, e.g. `"Rust Source File"`.
    pub label: CompactString,
    pub category: IconCategory,
}

struct Interner {
    map: HashMap<CompactString, u16>,
    infos: Vec<ExtInfo>,
}

impl Interner {
    fn insert(&mut self, ext: &str, label: CompactString, category: IconCategory) -> ExtId {
        if let Some(&id) = self.map.get(ext) {
            return ExtId(id);
        }
        if self.infos.len() >= u16::MAX as usize {
            return ExtId::NONE;
        }
        let id = self.infos.len() as u16;
        self.infos.push(ExtInfo {
            ext: CompactString::new(ext),
            label,
            category,
        });
        self.map.insert(CompactString::new(ext), id);
        ExtId(id)
    }
}

const SEED_EXTENSIONS: &[(&str, &str, IconCategory)] = {
    use IconCategory::*;
    &[
        // Code
        ("rs", "Rust Source File", Code),
        ("ts", "TypeScript File", Code),
        ("tsx", "TypeScript JSX File", Code),
        ("js", "JavaScript File", Code),
        ("jsx", "JavaScript JSX File", Code),
        ("mjs", "JavaScript Module", Code),
        ("cjs", "JavaScript Module", Code),
        ("py", "Python File", Code),
        ("go", "Go Source File", Code),
        ("c", "C Source File", Code),
        ("cpp", "C++ Source File", Code),
        ("cc", "C++ Source File", Code),
        ("h", "C Header File", Code),
        ("hpp", "C++ Header File", Code),
        ("cs", "C# Source File", Code),
        ("java", "Java Source File", Code),
        ("kt", "Kotlin Source File", Code),
        ("swift", "Swift Source File", Code),
        ("rb", "Ruby File", Code),
        ("php", "PHP File", Code),
        ("lua", "Lua File", Code),
        ("zig", "Zig Source File", Code),
        ("sh", "Shell Script", Code),
        ("sql", "SQL File", Code),
        ("html", "HTML Document", Code),
        ("htm", "HTML Document", Code),
        ("css", "CSS File", Code),
        ("scss", "SCSS File", Code),
        ("vue", "Vue Component", Code),
        ("svelte", "Svelte Component", Code),
        ("wgsl", "WGSL Shader", Code),
        ("hlsl", "HLSL Shader", Code),
        // Config
        ("json", "JSON File", Config),
        ("toml", "TOML File", Config),
        ("yaml", "YAML File", Config),
        ("yml", "YAML File", Config),
        ("ini", "Configuration Settings", Config),
        ("cfg", "Configuration File", Config),
        ("conf", "Configuration File", Config),
        ("env", "Environment File", Config),
        ("xml", "XML Document", Config),
        ("lock", "Lock File", Config),
        ("gitignore", "Git Ignore File", Config),
        ("manifest", "Manifest File", Config),
        ("reg", "Registration Entries", Config),
        // Documents
        ("md", "Markdown Document", Document),
        ("txt", "Text Document", Document),
        ("log", "Log File", Document),
        ("csv", "CSV File", Document),
        ("rtf", "Rich Text Document", Document),
        ("pdf", "PDF Document", Document),
        ("doc", "Word 97-2003 Document", Document),
        ("docx", "Word Document", Document),
        ("xls", "Excel 97-2003 Worksheet", Document),
        ("xlsx", "Excel Worksheet", Document),
        ("ppt", "PowerPoint 97-2003 Presentation", Document),
        ("pptx", "PowerPoint Presentation", Document),
        ("odt", "OpenDocument Text", Document),
        ("epub", "EPUB Book", Document),
        // Images
        ("png", "PNG Image", Image),
        ("jpg", "JPEG Image", Image),
        ("jpeg", "JPEG Image", Image),
        ("webp", "WebP Image", Image),
        ("gif", "GIF Image", Image),
        ("svg", "SVG Image", Image),
        ("bmp", "Bitmap Image", Image),
        ("ico", "Icon", Image),
        ("tif", "TIFF Image", Image),
        ("tiff", "TIFF Image", Image),
        ("heic", "HEIC Image", Image),
        ("avif", "AVIF Image", Image),
        ("psd", "Photoshop Document", Image),
        // Video
        ("mp4", "MP4 Video", Video),
        ("mkv", "MKV Video", Video),
        ("mov", "QuickTime Movie", Video),
        ("webm", "WebM Video", Video),
        ("avi", "AVI Video", Video),
        ("wmv", "Windows Media Video", Video),
        ("m4v", "MP4 Video", Video),
        // Audio
        ("mp3", "MP3 Audio", Audio),
        ("wav", "WAV Audio", Audio),
        ("flac", "FLAC Audio", Audio),
        ("ogg", "OGG Audio", Audio),
        ("m4a", "MPEG-4 Audio", Audio),
        ("aac", "AAC Audio", Audio),
        ("opus", "Opus Audio", Audio),
        // Archives
        ("zip", "ZIP Archive", Archive),
        ("7z", "7-Zip Archive", Archive),
        ("rar", "RAR Archive", Archive),
        ("tar", "TAR Archive", Archive),
        ("gz", "GZip Archive", Archive),
        ("tgz", "TAR GZip Archive", Archive),
        ("xz", "XZ Archive", Archive),
        ("bz2", "BZip2 Archive", Archive),
        ("zst", "Zstandard Archive", Archive),
        ("iso", "Disc Image File", Archive),
        ("cab", "Cabinet File", Archive),
        // Executables
        ("exe", "Application", Executable),
        ("msi", "Windows Installer Package", Executable),
        ("bat", "Windows Batch File", Executable),
        ("cmd", "Windows Command Script", Executable),
        ("ps1", "PowerShell Script", Executable),
        ("dll", "Application Extension", Executable),
        ("sys", "System File", Executable),
        ("com", "MS-DOS Application", Executable),
        ("lnk", "Shortcut", Executable),
        ("appx", "App Package", Executable),
        ("msix", "App Package", Executable),
    ]
};

static INTERNER: LazyLock<RwLock<Interner>> = LazyLock::new(|| {
    let mut interner = Interner {
        map: HashMap::with_capacity(SEED_EXTENSIONS.len() * 2),
        infos: Vec::with_capacity(SEED_EXTENSIONS.len() * 2),
    };
    interner.infos.push(ExtInfo {
        ext: CompactString::default(),
        label: CompactString::const_new("File"),
        category: IconCategory::Default,
    });
    for &(ext, label, category) in SEED_EXTENSIONS {
        interner.insert(ext, CompactString::new(label), category);
    }
    RwLock::new(interner)
});

/// Interns an extension (without the dot, any case). Thread-safe.
pub fn intern_extension(ext: &str) -> ExtId {
    intern_with_category(ext).0
}

fn intern_with_category(ext: &str) -> (ExtId, IconCategory) {
    if ext.is_empty() {
        return (ExtId::NONE, IconCategory::Default);
    }
    let mut buf = [0u8; 32];
    let lowered: CompactString;
    let key: &str = if ext.is_ascii() && ext.len() <= buf.len() {
        let dst = &mut buf[..ext.len()];
        dst.copy_from_slice(ext.as_bytes());
        dst.make_ascii_lowercase();
        // ASCII in, ASCII out.
        std::str::from_utf8(dst).unwrap_or(ext)
    } else {
        lowered = CompactString::from(ext.to_lowercase());
        &lowered
    };

    {
        let guard = INTERNER.read().unwrap_or_else(|e| e.into_inner());
        if let Some(&id) = guard.map.get(key) {
            return (ExtId(id), guard.infos[id as usize].category);
        }
    }
    let label = format_compact!("{} File", key.to_uppercase());
    let mut guard = INTERNER.write().unwrap_or_else(|e| e.into_inner());
    let id = guard.insert(key, label, IconCategory::Default);
    (id, guard.infos[id.0 as usize].category)
}

/// Returns the extension, label and category for an interned id.
pub fn extension_info(id: ExtId) -> ExtInfo {
    let guard = INTERNER.read().unwrap_or_else(|e| e.into_inner());
    guard
        .infos
        .get(id.0 as usize)
        .cloned()
        .unwrap_or_else(|| guard.infos[0].clone())
}

/// Snapshot of all interned labels indexed by `ExtId.0` (used for type sorting).
pub(crate) fn extension_labels_snapshot() -> Vec<CompactString> {
    let guard = INTERNER.read().unwrap_or_else(|e| e.into_inner());
    guard.infos.iter().map(|i| i.label.clone()).collect()
}

/// Extension of a file name (text after the last dot), if any.
pub fn extension_of(name: &str) -> Option<&str> {
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    (!ext.is_empty()).then_some(ext)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FsErrorKind {
    NotFound,
    AccessDenied,
    NotADirectory,
    InvalidPath,
    NotReady,
    Network,
    Other,
}

impl FsErrorKind {
    pub fn from_win32(code: u32) -> Self {
        match code {
            2 | 3 => FsErrorKind::NotFound,       // FILE_NOT_FOUND, PATH_NOT_FOUND
            5 | 32 => FsErrorKind::AccessDenied,  // ACCESS_DENIED, SHARING_VIOLATION
            267 => FsErrorKind::NotADirectory,    // DIRECTORY
            123 | 161 | 206 => FsErrorKind::InvalidPath, // INVALID_NAME, BAD_PATHNAME, FILENAME_EXCED_RANGE
            21 => FsErrorKind::NotReady,          // NOT_READY
            53 | 64 | 67 | 1231 => FsErrorKind::Network,
            _ => FsErrorKind::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FsErrorKind::NotFound => "Folder not found",
            FsErrorKind::AccessDenied => "Access denied",
            FsErrorKind::NotADirectory => "Not a folder",
            FsErrorKind::InvalidPath => "Invalid path",
            FsErrorKind::NotReady => "Device not ready",
            FsErrorKind::Network => "Network location unavailable",
            FsErrorKind::Other => "Could not read folder",
        }
    }
}

/// One directory entry. 48 bytes; names up to 24 bytes are stored inline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: CompactString,
    pub size: u64,
    /// Raw Win32 FILETIME (100 ns ticks since 1601-01-01 UTC).
    pub modified_filetime: u64,
    pub ext_id: u16,
    pub flags: EntryFlags,
    pub category: IconCategory,
}

pub const FILE_ATTRIBUTE_READONLY_BIT: u32 = 0x1;
pub const FILE_ATTRIBUTE_HIDDEN_BIT: u32 = 0x2;
pub const FILE_ATTRIBUTE_SYSTEM_BIT: u32 = 0x4;
pub const FILE_ATTRIBUTE_DIRECTORY_BIT: u32 = 0x10;
pub const FILE_ATTRIBUTE_REPARSE_POINT_BIT: u32 = 0x400;

impl FileEntry {
    /// Builds an entry from raw Win32 attributes, resolving flags, extension and category.
    pub fn from_win32(name: CompactString, attributes: u32, size: u64, modified_filetime: u64) -> Self {
        let mut flags = EntryFlags::empty();
        if attributes & FILE_ATTRIBUTE_DIRECTORY_BIT != 0 {
            flags |= EntryFlags::DIR;
        }
        if attributes & FILE_ATTRIBUTE_HIDDEN_BIT != 0 {
            flags |= EntryFlags::HIDDEN;
        }
        if attributes & FILE_ATTRIBUTE_SYSTEM_BIT != 0 {
            flags |= EntryFlags::SYSTEM;
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT_BIT != 0 {
            flags |= EntryFlags::SYMLINK;
        }
        if attributes & FILE_ATTRIBUTE_READONLY_BIT != 0 {
            flags |= EntryFlags::READONLY;
        }
        let (ext_id, category, size) = if flags.contains(EntryFlags::DIR) {
            (ExtId::NONE, IconCategory::Folder, 0)
        } else {
            match extension_of(&name) {
                Some(ext) => {
                    let (id, category) = intern_with_category(ext);
                    (id, category, size)
                }
                None => (ExtId::NONE, IconCategory::Default, size),
            }
        };
        FileEntry {
            name,
            size,
            modified_filetime,
            ext_id: ext_id.0,
            flags,
            category,
        }
    }

    #[inline]
    pub fn is_dir(&self) -> bool {
        self.flags.contains(EntryFlags::DIR)
    }

    #[inline]
    pub fn is_hidden(&self) -> bool {
        self.flags.contains(EntryFlags::HIDDEN)
    }

    #[inline]
    pub fn ext(&self) -> ExtId {
        ExtId(self.ext_id)
    }

    /// Explorer-style "Type" column text.
    pub fn type_label(&self) -> CompactString {
        if self.is_dir() {
            CompactString::const_new("File folder")
        } else {
            extension_info(self.ext()).label
        }
    }

    /// Size column text; empty for folders.
    pub fn size_label(&self) -> CompactString {
        if self.is_dir() {
            CompactString::default()
        } else {
            format_size(self.size)
        }
    }

    pub fn modified_label(&self) -> CompactString {
        format_filetime_local(self.modified_filetime)
    }
}

/// Formats a UTC FILETIME as local `YYYY-MM-DD HH:MM`. Returns empty for 0 / invalid.
pub fn format_filetime_local(filetime: u64) -> CompactString {
    if filetime == 0 {
        return CompactString::default();
    }
    let utc = FILETIME {
        dwLowDateTime: filetime as u32,
        dwHighDateTime: (filetime >> 32) as u32,
    };
    let mut local = FILETIME::default();
    let mut st = SYSTEMTIME::default();
    // SAFETY: both pointers reference valid stack locals.
    let ok = unsafe {
        FileTimeToLocalFileTime(&utc, &mut local).is_ok() && FileTimeToSystemTime(&local, &mut st).is_ok()
    };
    if !ok {
        return CompactString::default();
    }
    format_compact!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        st.wYear,
        st.wMonth,
        st.wDay,
        st.wHour,
        st.wMinute
    )
}

/// Binary-unit size: `0 B`, `999 B`, `1.5 KB`, `12.3 MB`, `256 GB`.
pub fn format_size(bytes: u64) -> CompactString {
    const UNITS: [&str; 6] = ["KB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1024 {
        return format_compact!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 100.0 {
        format_compact!("{:.1} {}", value, UNITS[unit])
    } else {
        format_compact!("{:.0} {}", value, UNITS[unit])
    }
}

/// Explorer-style attribute letters, e.g. `"RHS"`; `D` = directory, `L` = reparse point.
pub fn format_attributes(flags: EntryFlags) -> CompactString {
    let mut out = CompactString::default();
    for (flag, ch) in [
        (EntryFlags::READONLY, 'R'),
        (EntryFlags::HIDDEN, 'H'),
        (EntryFlags::SYSTEM, 'S'),
        (EntryFlags::DIR, 'D'),
        (EntryFlags::SYMLINK, 'L'),
    ] {
        if flags.contains(flag) {
            out.push(ch);
        }
    }
    out
}
