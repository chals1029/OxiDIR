//! Windows Shell thumbnails (images + videos) on two COM STA threads with a bounded,
//! newest-first queue.
//!
//! Pixels use GPUI's `RenderImage` layout: top-down rows, B-G-R-A bytes, straight alpha.

use std::collections::VecDeque;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY,
};

use super::{extension_of, ComApartment, IconCategory};

pub const THUMB_QUEUE_CAP: usize = 64;
const THUMB_THREADS: usize = 2;
const FALLBACK_MAX_ALLOC: u64 = 64 * 1024 * 1024;
const FALLBACK_MAX_DIM: u32 = 8192;
const FALLBACK_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

/// True for raster images (not SVG) and videos.
pub fn supports_thumbnail(category: IconCategory, name: &str) -> bool {
    match category {
        IconCategory::Image => !extension_of(name).is_some_and(|e| e.eq_ignore_ascii_case("svg")),
        IconCategory::Video => true,
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct ThumbResult {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, top-down, B-G-R-A, straight alpha.
    pub bgra_pixels: Arc<Vec<u8>>,
    pub generation: u64,
}

struct Job {
    path: PathBuf,
    target_px: u32,
    generation: u64,
}

struct Shared {
    queue: Mutex<VecDeque<Job>>,
    wake: Condvar,
    generation: AtomicU64,
    shutdown: AtomicBool,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Job>> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Owns two STA worker threads; they exit when the worker is dropped.
pub struct ThumbWorker {
    shared: Arc<Shared>,
    results: flume::Receiver<ThumbResult>,
}

impl ThumbWorker {
    pub fn spawn() -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::with_capacity(THUMB_QUEUE_CAP + 1)),
            wake: Condvar::new(),
            generation: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
        });
        let (tx, rx) = flume::unbounded();
        for i in 0..THUMB_THREADS {
            let shared = shared.clone();
            let tx = tx.clone();
            std::thread::Builder::new()
                .name(format!("chalz-thumbs-{i}"))
                .spawn(move || worker_loop(&shared, &tx))
                .expect("failed to spawn thumbnail thread");
        }
        ThumbWorker { shared, results: rx }
    }

    /// Makes `generation` current and drops every queued job from other generations.
    pub fn set_generation(&self, generation: u64) {
        self.shared.generation.store(generation, Ordering::Relaxed);
        self.shared.lock().retain(|j| j.generation == generation);
    }

    /// Queues a thumbnail if `generation` is current. Newest requests are served first; beyond
    /// 64 pending, the oldest request is dropped. Re-requesting a path moves it to the front.
    pub fn request(&self, path: PathBuf, target_px: u32, generation: u64) {
        if generation != self.shared.generation.load(Ordering::Relaxed) {
            return;
        }
        let mut queue = self.shared.lock();
        queue.retain(|j| j.path != path);
        queue.push_back(Job { path, target_px, generation });
        while queue.len() > THUMB_QUEUE_CAP {
            queue.pop_front();
        }
        drop(queue);
        self.shared.wake.notify_one();
    }

    pub fn results(&self) -> flume::Receiver<ThumbResult> {
        self.results.clone()
    }
}

impl Drop for ThumbWorker {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Relaxed);
        self.shared.lock().clear();
        self.shared.wake.notify_all();
    }
}

fn worker_loop(shared: &Shared, tx: &flume::Sender<ThumbResult>) {
    let _com = ComApartment::sta();
    loop {
        let job = {
            let mut queue = shared.lock();
            loop {
                if shared.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(job) = queue.pop_back() {
                    break job;
                }
                queue = shared.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        let is_current = || job.generation == shared.generation.load(Ordering::Relaxed);
        if !is_current() {
            continue;
        }
        let Some((width, height, pixels)) = extract_shell_thumbnail(&job.path, job.target_px) else {
            continue;
        };
        if is_current() {
            let _ = tx.send(ThumbResult {
                path: job.path,
                width,
                height,
                bgra_pixels: Arc::new(pixels),
                generation: job.generation,
            });
        }
    }
}

struct BitmapGuard(HBITMAP);

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        // SAFETY: we own the HBITMAP returned by GetImage and delete it exactly once.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

struct DcGuard(HDC);

impl Drop for DcGuard {
    fn drop(&mut self) {
        // SAFETY: DC created by CreateCompatibleDC and deleted exactly once.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

/// Returns `(width, height, bgra_pixels)` no larger than `target_px` on either side.
/// Requires the calling thread to be in a COM apartment. Falls back to decoding
/// PNG/JPEG/WebP/GIF directly when the shell has no thumbnail yet.
pub fn extract_shell_thumbnail(path: &Path, target_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let target_px = target_px.max(1);
    let (w, h, pixels) = shell_thumbnail(path, target_px).or_else(|| {
        let ext = path.file_name()?.to_str().and_then(extension_of)?.to_ascii_lowercase();
        FALLBACK_EXTS.contains(&ext.as_str()).then(|| decode_fallback(path, target_px)).flatten()
    })?;
    Some(fit_within(w, h, pixels, target_px))
}

pub(crate) fn shell_thumbnail(path: &Path, target_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: COM is initialized by the caller; every handle is released by an RAII guard and
    // the pixel buffer is sized for `w * h` 32-bit pixels before GetDIBits writes into it.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>).ok()?;
        let size = SIZE {
            cx: target_px as i32,
            cy: target_px as i32,
        };
        let bitmap = BitmapGuard(factory.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?);

        let mut bm = BITMAP::default();
        let got = GetObjectW(
            bitmap.0.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut _),
        );
        if got == 0 || bm.bmWidth <= 0 || bm.bmHeight == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        let dc = DcGuard(CreateCompatibleDC(None));
        let lines = GetDIBits(
            dc.0,
            bitmap.0,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut info,
            DIB_RGB_COLORS,
        );
        if lines != h {
            return None;
        }
        normalize_shell_alpha(&mut pixels);
        Some((w as u32, h as u32, pixels))
    }
}

/// Shell bitmaps are either alpha-less (every alpha byte 0, e.g. JPEG/MP4) or premultiplied.
/// Converts both to straight alpha.
pub(crate) fn normalize_shell_alpha(pixels: &mut [u8]) {
    if pixels.chunks_exact(4).all(|p| p[3] == 0) {
        for p in pixels.chunks_exact_mut(4) {
            p[3] = 255;
        }
        return;
    }
    let premultiplied = pixels.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    if !premultiplied {
        return;
    }
    for p in pixels.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

fn decode_fallback(path: &Path, target_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(FALLBACK_MAX_ALLOC);
    limits.max_image_width = Some(FALLBACK_MAX_DIM);
    limits.max_image_height = Some(FALLBACK_MAX_DIM);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let img = if img.width() > target_px || img.height() > target_px {
        img.thumbnail(target_px, target_px)
    } else {
        img
    };
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let mut pixels = rgba.into_raw();
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Some((w, h, pixels))
}

/// Downscales (aspect-preserving) when `SIIGBF_BIGGERSIZEOK` returned more than requested.
fn fit_within(w: u32, h: u32, pixels: Vec<u8>, target_px: u32) -> (u32, u32, Vec<u8>) {
    if (w <= target_px && h <= target_px) || pixels.len() != w as usize * h as usize * 4 {
        return (w, h, pixels);
    }
    let Some(buf) = image::RgbaImage::from_raw(w, h, pixels) else {
        return (0, 0, Vec::new());
    };
    let scale = target_px as f64 / w.max(h) as f64;
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    let small = image::imageops::thumbnail(&buf, nw, nh);
    (nw, nh, small.into_raw())
}
