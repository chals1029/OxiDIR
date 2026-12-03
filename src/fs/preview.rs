//! Bounded, cancellable preview loading (text snippets and downscaled image thumbnails), plus
//! the higher-resolution Quick Look loader.
//!
//! `PreviewThumb::bgra_pixels` matches what GPUI 0.2.2 stores in `RenderImage` frames: an
//! `image::RgbaImage`-shaped buffer whose bytes are already swapped to BGRA (straight alpha).
//! Build it with `RgbaImage::from_raw(w, h, Arc::unwrap_or_clone(thumb.bgra_pixels))` and
//! `RenderImage::new(smallvec![Frame::new(buffer)])`; no per-pixel conversion is needed.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use super::archive::{inspect_zip_sync, ZipSummary};
use super::scanner::{scan_dir_sync, ScanError};
use super::{extension_of, IconCategory};

pub const TEXT_PREVIEW_MAX_BYTES: usize = 8 * 1024;
pub const BINARY_SNIFF_BYTES: usize = 512;
pub const IMAGE_PREVIEW_MAX_BYTES: u64 = 10 * 1024 * 1024;
pub const IMAGE_DECODE_MAX_ALLOC_BYTES: u64 = 64 * 1024 * 1024;
pub const THUMB_MAX_W: u32 = 480;
pub const THUMB_MAX_H: u32 = 320;

pub const QUICK_LOOK_TEXT_MAX_BYTES: usize = 64 * 1024;
pub const QUICK_LOOK_IMAGE_MAX_BYTES: u64 = 64 * 1024 * 1024;
pub const QUICK_LOOK_DECODE_MAX_ALLOC_BYTES: u64 = 256 * 1024 * 1024;
pub const QUICK_LOOK_MAX_W: u32 = 1920;
pub const QUICK_LOOK_MAX_H: u32 = 1200;
pub const QUICK_LOOK_ZIP_LIMIT: usize = 300;

const PREVIEW_MAX_IMAGE_DIM: u32 = 8_192;
const QUICK_LOOK_MAX_IMAGE_DIM: u32 = 16_384;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewThumb {
    pub width: u32,
    pub height: u32,
    pub orig_w: u32,
    pub orig_h: u32,
    /// `width * height * 4` bytes, B-G-R-A order, straight alpha.
    pub bgra_pixels: Arc<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewData {
    Empty,
    Folder,
    Text { snippet: Arc<str>, truncated: bool },
    Image(PreviewThumb),
    TooLarge { size_bytes: u64 },
    Binary,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewResult {
    pub generation: u64,
    pub path: PathBuf,
    pub data: PreviewData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickLookData {
    Empty,
    /// Immediate children only; `immediate_bytes` sums direct child files.
    Folder { item_count: usize, dir_count: usize, file_count: usize, immediate_bytes: u64 },
    Text { snippet: Arc<str>, truncated: bool, line_count: usize },
    Image(PreviewThumb),
    Zip(ZipSummary),
    TooLarge { size_bytes: u64 },
    Binary,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickLookResult {
    pub generation: u64,
    pub path: PathBuf,
    pub data: QuickLookData,
}

struct PendingLoad<R> {
    generation: u64,
    path: PathBuf,
    size: u64,
    category: IconCategory,
    tx: flume::Sender<R>,
}

struct LoadSlot<R> {
    pending: Mutex<Option<PendingLoad<R>>>,
    notify: Condvar,
}

type LoadFn<R> = fn(&Path, u64, IconCategory, u64, &dyn Fn() -> bool) -> Option<R>;

/// Single reusable worker thread serving only the most recent request.
struct LatestWinsLoader<R> {
    active_gen: Arc<AtomicU64>,
    slot: Arc<LoadSlot<R>>,
}

impl<R> Clone for LatestWinsLoader<R> {
    fn clone(&self) -> Self {
        Self { active_gen: self.active_gen.clone(), slot: self.slot.clone() }
    }
}

impl<R: Send + 'static> LatestWinsLoader<R> {
    fn spawn(thread_name: &str, load: LoadFn<R>) -> Self {
        let active_gen = Arc::new(AtomicU64::new(0));
        let slot = Arc::new(LoadSlot { pending: Mutex::new(None), notify: Condvar::new() });
        let worker_gen = Arc::clone(&active_gen);
        let worker_slot = Arc::clone(&slot);
        std::thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || loop {
                let req = {
                    let mut guard = match worker_slot.pending.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while guard.is_none() {
                        guard = match worker_slot.notify.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    guard.take()
                };
                let Some(req) = req else { continue };
                let generation = req.generation;
                let is_current = || worker_gen.load(Ordering::Relaxed) == generation;
                if !is_current() {
                    continue;
                }
                let result = load(&req.path, req.size, req.category, generation, &is_current);
                if let Some(result) = result.filter(|_| is_current()) {
                    let _ = req.tx.send(result);
                }
            })
            .unwrap_or_else(|_| panic!("failed to spawn {thread_name} worker thread"));
        Self { active_gen, slot }
    }

    fn cancel_current(&self) {
        self.active_gen.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut guard) = self.slot.pending.lock() {
            *guard = None;
        }
    }

    fn request(&self, path: PathBuf, size: u64, category: IconCategory) -> (u64, flume::Receiver<R>) {
        let generation = self.active_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = flume::bounded(1);
        if let Ok(mut guard) = self.slot.pending.lock() {
            *guard = Some(PendingLoad { generation, path, size, category, tx });
            self.slot.notify.notify_one();
        }
        (generation, rx)
    }
}

/// Latest-wins preview loader backed by a single reusable worker thread so rapid selection
/// scrubbing never stacks up concurrent image decodes or OS threads.
#[derive(Clone)]
pub struct PreviewHandle {
    loader: LatestWinsLoader<PreviewResult>,
}

impl std::fmt::Debug for PreviewHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewHandle")
            .field("active_gen", &self.loader.active_gen.load(Ordering::Relaxed))
            .finish()
    }
}

impl Default for PreviewHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewHandle {
    pub fn new() -> Self {
        let loader = LatestWinsLoader::spawn("chalz-preview", |path, size, category, generation, is_current| {
            load_preview(path, size, category, is_current).map(|data| PreviewResult {
                generation,
                path: path.to_path_buf(),
                data,
            })
        });
        Self { loader }
    }

    pub fn cancel_current(&self) {
        self.loader.cancel_current();
    }

    pub fn request(
        &self,
        path: PathBuf,
        size: u64,
        category: IconCategory,
    ) -> (u64, flume::Receiver<PreviewResult>) {
        self.loader.request(path, size, category)
    }
}

/// Latest-wins Quick Look loader on its own `chalz-quicklook` thread, independent of the
/// preview pane so both can load at once.
#[derive(Clone)]
pub struct QuickLookHandle {
    loader: LatestWinsLoader<QuickLookResult>,
}

impl std::fmt::Debug for QuickLookHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuickLookHandle")
            .field("active_gen", &self.loader.active_gen.load(Ordering::Relaxed))
            .finish()
    }
}

impl Default for QuickLookHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl QuickLookHandle {
    pub fn new() -> Self {
        let loader = LatestWinsLoader::spawn("chalz-quicklook", |path, size, category, generation, is_current| {
            load_quick_look(path, size, category, is_current).map(|data| QuickLookResult {
                generation,
                path: path.to_path_buf(),
                data,
            })
        });
        Self { loader }
    }

    pub fn cancel_current(&self) {
        self.loader.cancel_current();
    }

    pub fn request(&self, path: PathBuf, size: u64, category: IconCategory) -> (u64, flume::Receiver<QuickLookResult>) {
        self.loader.request(path, size, category)
    }
}

const DECODABLE_IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const BINARY_DOCUMENTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "epub", "rtf",
];

fn ext_lower(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(extension_of)
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_text_like(category: IconCategory, ext: &str) -> bool {
    match category {
        IconCategory::Image => ext == "svg",
        IconCategory::Code | IconCategory::Config | IconCategory::Default => true,
        IconCategory::Document => !BINARY_DOCUMENTS.contains(&ext),
        _ => false,
    }
}

struct ImageLimits {
    max_file_bytes: u64,
    max_dim: u32,
    max_alloc: u64,
    max_w: u32,
    max_h: u32,
}

const PREVIEW_IMAGE_LIMITS: ImageLimits = ImageLimits {
    max_file_bytes: IMAGE_PREVIEW_MAX_BYTES,
    max_dim: PREVIEW_MAX_IMAGE_DIM,
    max_alloc: IMAGE_DECODE_MAX_ALLOC_BYTES,
    max_w: THUMB_MAX_W,
    max_h: THUMB_MAX_H,
};

const QUICK_LOOK_IMAGE_LIMITS: ImageLimits = ImageLimits {
    max_file_bytes: QUICK_LOOK_IMAGE_MAX_BYTES,
    max_dim: QUICK_LOOK_MAX_IMAGE_DIM,
    max_alloc: QUICK_LOOK_DECODE_MAX_ALLOC_BYTES,
    max_w: QUICK_LOOK_MAX_W,
    max_h: QUICK_LOOK_MAX_H,
};

/// Blocking preview load. Returns `None` if `is_current` turned false mid-way.
pub fn load_preview(
    path: &Path,
    size: u64,
    category: IconCategory,
    is_current: &dyn Fn() -> bool,
) -> Option<PreviewData> {
    if category == IconCategory::Folder {
        return Some(PreviewData::Folder);
    }
    let ext = ext_lower(path);
    let data = match category {
        IconCategory::Image if DECODABLE_IMAGES.contains(&ext.as_str()) => {
            if size > PREVIEW_IMAGE_LIMITS.max_file_bytes {
                PreviewData::TooLarge { size_bytes: size }
            } else {
                match load_thumb(path, &PREVIEW_IMAGE_LIMITS, is_current) {
                    Ok(Some(thumb)) => PreviewData::Image(thumb),
                    Ok(None) => return None,
                    Err(e) => PreviewData::Error(e),
                }
            }
        }
        _ if is_text_like(category, &ext) => match load_text(path, TEXT_PREVIEW_MAX_BYTES) {
            TextLoad::Empty => PreviewData::Empty,
            TextLoad::Binary => PreviewData::Binary,
            TextLoad::Text { snippet, truncated } => PreviewData::Text { snippet, truncated },
            TextLoad::Error(e) => PreviewData::Error(e),
        },
        _ => PreviewData::Binary,
    };
    is_current().then_some(data)
}

/// Blocking Quick Look load: up to 1920x1200 images, 64 KB of text, `.zip` listings and folder
/// counts. Returns `None` if `is_current` turned false mid-way.
pub fn load_quick_look(
    path: &Path,
    size: u64,
    category: IconCategory,
    is_current: &dyn Fn() -> bool,
) -> Option<QuickLookData> {
    let ext = ext_lower(path);
    let data = if category == IconCategory::Folder {
        match scan_dir_sync(path, None, |_| {}) {
            Ok(entries) => {
                let dir_count = entries.iter().filter(|e| e.is_dir()).count();
                QuickLookData::Folder {
                    item_count: entries.len(),
                    dir_count,
                    file_count: entries.len() - dir_count,
                    immediate_bytes: entries.iter().filter(|e| !e.is_dir()).map(|e| e.size).sum(),
                }
            }
            Err(ScanError::Failed { message, .. }) => QuickLookData::Error(message),
            Err(ScanError::Cancelled) => return None,
        }
    } else if ext == "zip" {
        match inspect_zip_sync(path, QUICK_LOOK_ZIP_LIMIT) {
            Ok(summary) => QuickLookData::Zip(summary),
            Err(e) => QuickLookData::Error(e),
        }
    } else if category == IconCategory::Image && DECODABLE_IMAGES.contains(&ext.as_str()) {
        if size > QUICK_LOOK_IMAGE_LIMITS.max_file_bytes {
            QuickLookData::TooLarge { size_bytes: size }
        } else {
            match load_thumb(path, &QUICK_LOOK_IMAGE_LIMITS, is_current) {
                Ok(Some(thumb)) => QuickLookData::Image(thumb),
                Ok(None) => return None,
                Err(e) => QuickLookData::Error(e),
            }
        }
    } else if is_text_like(category, &ext) {
        match load_text(path, QUICK_LOOK_TEXT_MAX_BYTES) {
            TextLoad::Empty => QuickLookData::Empty,
            TextLoad::Binary => QuickLookData::Binary,
            TextLoad::Text { snippet, truncated } => {
                let line_count = snippet.lines().count();
                QuickLookData::Text { snippet, truncated, line_count }
            }
            TextLoad::Error(e) => QuickLookData::Error(e),
        }
    } else {
        QuickLookData::Binary
    };
    is_current().then_some(data)
}

enum TextLoad {
    Empty,
    Binary,
    Text { snippet: Arc<str>, truncated: bool },
    Error(String),
}

fn load_text(path: &Path, max_bytes: usize) -> TextLoad {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) => return TextLoad::Error(e.to_string()),
    };
    let mut buf = vec![0u8; max_bytes + 1];
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return TextLoad::Error(e.to_string()),
        }
    }
    if filled == 0 {
        return TextLoad::Empty;
    }
    let truncated = filled > max_bytes;
    let bytes = &buf[..filled.min(max_bytes)];
    if bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0) {
        return TextLoad::Binary;
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    // Drop a multi-byte sequence cut off by the byte cap instead of showing U+FFFD.
    let valid = match std::str::from_utf8(bytes) {
        Ok(_) => bytes,
        Err(e) if e.error_len().is_none() => &bytes[..e.valid_up_to()],
        Err(_) => bytes,
    };
    TextLoad::Text {
        snippet: Arc::from(String::from_utf8_lossy(valid).as_ref()),
        truncated,
    }
}

fn load_thumb(path: &Path, limits: &ImageLimits, is_current: &dyn Fn() -> bool) -> Result<Option<PreviewThumb>, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decode_limits = image::Limits::default();
    decode_limits.max_image_width = Some(limits.max_dim);
    decode_limits.max_image_height = Some(limits.max_dim);
    decode_limits.max_alloc = Some(limits.max_alloc);
    reader.limits(decode_limits);
    let img = reader.decode().map_err(|e| e.to_string())?;
    if !is_current() {
        return Ok(None);
    }
    let (orig_w, orig_h) = (img.width(), img.height());
    let img = if orig_w > limits.max_w || orig_h > limits.max_h {
        img.thumbnail(limits.max_w, limits.max_h)
    } else {
        img
    };
    if !is_current() {
        return Ok(None);
    }
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut pixels = rgba.into_raw();
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok(Some(PreviewThumb {
        width,
        height,
        orig_w,
        orig_h,
        bgra_pixels: Arc::new(pixels),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use std::time::Duration;

    #[test]
    fn test_quick_look_kinds() {
        let tmp = TempDir::new("quicklook");
        let dir = tmp.path();
        let always = || true;

        let text = "line one\nline two\n".repeat(5_000);
        std::fs::write(dir.join("big.txt"), &text).unwrap();
        match load_quick_look(&dir.join("big.txt"), text.len() as u64, IconCategory::Document, &always) {
            Some(QuickLookData::Text { snippet, truncated, line_count }) => {
                assert!(truncated);
                assert_eq!(snippet.len(), QUICK_LOOK_TEXT_MAX_BYTES);
                assert_eq!(line_count, snippet.lines().count());
                assert!(line_count > 3_000);
            }
            other => panic!("unexpected {other:?}"),
        }

        let img = image::RgbaImage::from_pixel(3000, 1500, image::Rgba([10, 20, 30, 255]));
        img.save(dir.join("wide.png")).unwrap();
        match load_quick_look(&dir.join("wide.png"), 1, IconCategory::Image, &always) {
            Some(QuickLookData::Image(thumb)) => {
                assert_eq!((thumb.orig_w, thumb.orig_h), (3000, 1500));
                assert!(thumb.width <= QUICK_LOOK_MAX_W && thumb.height <= QUICK_LOOK_MAX_H);
                assert_eq!(thumb.width, QUICK_LOOK_MAX_W);
                assert_eq!(&thumb.bgra_pixels[..4], &[30, 20, 10, 255]);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            load_quick_look(&dir.join("wide.png"), QUICK_LOOK_IMAGE_MAX_BYTES + 1, IconCategory::Image, &always),
            Some(QuickLookData::TooLarge { size_bytes: QUICK_LOOK_IMAGE_MAX_BYTES + 1 })
        );

        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("a.bin"), [0u8; 10]).unwrap();
        std::fs::create_dir(dir.join("sub").join("inner")).unwrap();
        assert_eq!(
            load_quick_look(&dir.join("sub"), 0, IconCategory::Folder, &always),
            Some(QuickLookData::Folder { item_count: 2, dir_count: 1, file_count: 1, immediate_bytes: 10 })
        );

        let zip_src = dir.join("sub");
        let zip_path = dir.join("Bundle.ZIP");
        crate::fs::compress_to_zip_sync(&[zip_src], &zip_path, &std::sync::atomic::AtomicBool::new(false), |_, _, _, _, _| {}).unwrap();
        match load_quick_look(&zip_path, 0, IconCategory::Archive, &always) {
            Some(QuickLookData::Zip(summary)) => assert_eq!(summary.total_entries, 3),
            other => panic!("unexpected {other:?}"),
        }

        assert!(load_quick_look(&dir.join("big.txt"), 1, IconCategory::Document, &|| false).is_none());
    }

    #[test]
    fn test_quick_look_handle_latest_wins() {
        let tmp = TempDir::new("quicklook_handle");
        std::fs::write(tmp.path().join("a.txt"), "first").unwrap();
        std::fs::write(tmp.path().join("b.txt"), "second").unwrap();
        let handle = QuickLookHandle::default();
        let (_, stale) = handle.request(tmp.path().join("a.txt"), 5, IconCategory::Document);
        let (generation, rx) = handle.request(tmp.path().join("b.txt"), 6, IconCategory::Document);
        let result = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(result.generation, generation);
        assert!(matches!(result.data, QuickLookData::Text { ref snippet, line_count: 1, .. } if &**snippet == "second"));
        assert!(stale.recv_timeout(Duration::from_millis(50)).is_err());
    }
}
