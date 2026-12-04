//! Engine tests and benchmarks. Run benches with:
//! `cargo test --release --lib bench_100k_in_memory_filter_and_sort -- --nocapture`
//! `cargo test --release --lib bench_win32_scan_100k_real_fs -- --ignored --nocapture`

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

use compact_str::{format_compact, CompactString};

use super::*;

/// Unique scratch directory under `%TEMP%`, removed recursively on drop.
pub(super) struct TempDir(PathBuf);

impl TempDir {
    pub(super) fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("oxidir_{tag}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir)
            .map(|p| super::ole_drag::strip_verbatim(&p))
            .unwrap_or(dir);
        TempDir(dir)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create_files_parallel(dir: &Path, count: usize, threads: usize) {
    std::thread::scope(|s| {
        for t in 0..threads {
            s.spawn(move || {
                let mut i = t;
                while i < count {
                    std::fs::File::create(dir.join(format!("file_{i:06}.txt"))).unwrap();
                    i += threads;
                }
            });
        }
    });
}

fn wait_terminal(rx: &flume::Receiver<FileOpEvent>, op_id: u64) -> FileOpEvent {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let ev = rx.recv_timeout(remaining).expect("file op timed out");
        if ev.op_id() == op_id && ev.is_terminal() {
            return ev;
        }
    }
}

fn wait_scan_complete(rx: &flume::Receiver<ScanEvent>) -> (u64, Arc<Vec<FileEntry>>) {
    loop {
        match rx.recv_timeout(Duration::from_secs(30)).expect("scan timed out") {
            ScanEvent::Progress { .. } => continue,
            ScanEvent::Complete { generation, entries, .. } => return (generation, entries),
            ScanEvent::Error { message, .. } => panic!("scan failed: {message}"),
        }
    }
}

// ---------------------------------------------------------------- data model

#[test]
fn test_file_entry_size_and_formatting() {
    assert!(std::mem::size_of::<FileEntry>() <= 48, "FileEntry is {} bytes", std::mem::size_of::<FileEntry>());

    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(1023), "1023 B");
    assert_eq!(format_size(1536), "1.5 KB");
    assert_eq!(format_size(500 * 1024), "500 KB");
    assert_eq!(format_size(12 * 1024 * 1024 + 300 * 1024), "12.3 MB");
    assert_eq!(format_size(256 * 1024 * 1024 * 1024), "256 GB");

    assert_eq!(format_attributes(EntryFlags::empty()), "");
    assert_eq!(format_attributes(EntryFlags::READONLY | EntryFlags::HIDDEN | EntryFlags::SYSTEM), "RHS");
    assert_eq!(format_attributes(EntryFlags::DIR | EntryFlags::SYMLINK), "DL");

    assert_eq!(format_filetime_local(0), "");
    // 2024-01-15 12:00:00 UTC; local rendering depends on the machine's time zone.
    let ft = 133_498_800_000_000_000u64;
    let s = format_filetime_local(ft);
    assert_eq!(s.len(), 16, "unexpected format: {s}");
    assert!(s.starts_with("2024-01-1"), "unexpected date: {s}");

    let rs = FileEntry::from_win32(CompactString::new("main.RS"), 0x20, 42, ft);
    assert_eq!(rs.category, IconCategory::Code);
    assert_eq!(rs.type_label(), "Rust Source File");
    assert_eq!(rs.size_label(), "42 B");
    assert!(!rs.is_dir() && !rs.is_hidden());

    let dir = FileEntry::from_win32(CompactString::new("src"), 0x10 | 0x2, 4096, ft);
    assert!(dir.is_dir() && dir.is_hidden());
    assert_eq!(dir.category, IconCategory::Folder);
    assert_eq!(dir.ext(), ExtId::NONE);
    assert_eq!(dir.size, 0);
    assert_eq!(dir.type_label(), "File folder");
    assert_eq!(dir.size_label(), "");

    let plain = FileEntry::from_win32(CompactString::new("LICENSE"), 0x20, 1, ft);
    assert_eq!(plain.type_label(), "File");
    assert_eq!(plain.category, IconCategory::Default);

    let ids: Vec<ExtId> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8).map(|_| s.spawn(|| intern_extension("ChalzUnique"))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(ids.iter().all(|&id| id == ids[0] && id != ExtId::NONE));
    let info = extension_info(ids[0]);
    assert_eq!(info.ext, "chalzunique");
    assert_eq!(info.label, "CHALZUNIQUE File");
    assert_eq!(intern_extension("PNG"), intern_extension("png"));
    assert_eq!(extension_info(intern_extension("png")).category, IconCategory::Image);
}

#[test]
fn test_natural_name_order() {
    let mut names = vec!["file10.txt", "File2.txt", "file1.txt", "file02.txt", "alpha", "Beta", "_x"];
    names.sort_by(|a, b| compare_names(a.as_bytes(), b.as_bytes()));
    assert_eq!(names, vec!["_x", "alpha", "Beta", "file1.txt", "File2.txt", "file02.txt", "file10.txt"]);
    assert_eq!(compare_names(b"abc", b"ABC"), b"abc".as_slice().cmp(b"ABC".as_slice()));
    assert_eq!(compare_names(b"a", b"a"), Ordering::Equal);

    let tricky = [
        "", "a", "A", "ab", "ab ", "ab5", "ab05", "ab10", "ab9", "ab0", "ab00", "ab000x", "abc",
        "ab_", "Ab5z", "x0", "x", "x00001", "x1", "file 2.txt", "file2.txt", "file10.txt",
        "IMG_0001.JPG", "IMG_1.jpg", "IMG_10.jpg", "img_2.jpg", "zzzzzzzzzzzzzzzzzz1",
        "zzzzzzzzzzzzzzzzzz2", "verylongprefix_123456789012345", "verylongprefix_123456789012346",
        "été", "Été", "ä1", "ä10", "a.b", "a-b", "a b", "1", "01", "001", "2", "10",
    ];
    for a in tricky {
        for b in tricky {
            let (ka, kb) = (filter::name_prefix_key(a.as_bytes()), filter::name_prefix_key(b.as_bytes()));
            if ka != kb {
                assert_eq!(ka.cmp(&kb), compare_names(a.as_bytes(), b.as_bytes()), "key disagrees: {a:?} vs {b:?}");
            }
        }
    }
}

// ---------------------------------------------------------------- filter & sort

fn synthetic_entries(n: usize) -> Vec<FileEntry> {
    let exts = ["rs", "txt", "png", "json", "md", "exe", "zip", "mp4", "toml", "weirdext"];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    (0..n)
        .map(|i| {
            let r = next();
            let is_dir = i % 10 == 0;
            let hidden = i % 37 == 0;
            let mut attrs = if is_dir { 0x10 } else { 0x20 };
            if hidden {
                attrs |= 0x2;
            }
            let name = if is_dir {
                format_compact!("Folder_{}", r % 1_000_000)
            } else {
                format_compact!("Report_{}_{}.{}", r % 100_000, i, exts[(r >> 20) as usize % exts.len()])
            };
            FileEntry::from_win32(name, attrs, (r >> 8) % 50_000_000, 130_000_000_000_000_000 + (r % 10_000_000_000))
        })
        .collect()
}

fn assert_folders_first(entries: &[FileEntry], idx: &[u32]) {
    let first_file = idx.iter().position(|&i| !entries[i as usize].is_dir()).unwrap_or(idx.len());
    assert!(idx[first_file..].iter().all(|&i| !entries[i as usize].is_dir()), "folder after file");
}

#[test]
fn bench_100k_in_memory_filter_and_sort() {
    let entries = synthetic_entries(100_000);
    let mut spec = FilterSortSpec::default();

    let t = Instant::now();
    let by_name = filter_and_sort(&entries, &spec, None).unwrap();
    let name_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_folders_first(&entries, &by_name);
    assert!(by_name.iter().all(|&i| !entries[i as usize].is_hidden()));
    let hidden = entries.iter().filter(|e| e.is_hidden()).count();
    assert_eq!(by_name.len(), entries.len() - hidden);
    for w in by_name.windows(2) {
        let (a, b) = (&entries[w[0] as usize], &entries[w[1] as usize]);
        if a.is_dir() == b.is_dir() {
            assert_ne!(compare_names(a.name.as_bytes(), b.name.as_bytes()), Ordering::Greater);
        }
    }

    spec.sort_order = SortOrder::Desc;
    spec.sort_col = SortColumn::Size;
    spec.show_hidden = true;
    let t = Instant::now();
    let by_size = filter_and_sort(&entries, &spec, None).unwrap();
    let size_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(by_size.len(), entries.len());
    assert_folders_first(&entries, &by_size);
    let files: Vec<u64> = by_size.iter().map(|&i| &entries[i as usize]).filter(|e| !e.is_dir()).map(|e| e.size).collect();
    assert!(files.windows(2).all(|w| w[0] >= w[1]));

    spec.sort_col = SortColumn::Modified;
    let t = Instant::now();
    let by_mod = filter_and_sort(&entries, &spec, None).unwrap();
    let mod_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_folders_first(&entries, &by_mod);

    spec.sort_col = SortColumn::Type;
    spec.sort_order = SortOrder::Asc;
    let t = Instant::now();
    let by_type = filter_and_sort(&entries, &spec, None).unwrap();
    let type_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_folders_first(&entries, &by_type);

    spec = FilterSortSpec {
        query: CompactString::new("REPORT_42"),
        ..Default::default()
    };
    let t = Instant::now();
    let filtered = filter_and_sort(&entries, &spec, None).unwrap();
    let filter_ms = t.elapsed().as_secs_f64() * 1000.0;
    let expected = entries
        .iter()
        .filter(|e| !e.is_hidden() && e.name.to_ascii_lowercase().contains("report_42"))
        .count();
    assert_eq!(filtered.len(), expected);
    assert!(expected > 0);

    let generation = AtomicU64::new(7);
    assert!(filter_and_sort(&entries, &FilterSortSpec::default(), Some((&generation, 6))).is_none());
    assert!(filter_and_sort(&entries, &FilterSortSpec::default(), Some((&generation, 7))).is_some());

    println!(
        "[bench_100k_in_memory_filter_and_sort] 100,000 entries: name-sort {name_ms:.2} ms | size-desc {size_ms:.2} ms | modified-desc {mod_ms:.2} ms | type {type_ms:.2} ms | filter \"REPORT_42\" + sort {filter_ms:.2} ms ({} matches)",
        filtered.len()
    );
    if !cfg!(debug_assertions) {
        for (label, ms) in [("name", name_ms), ("size", size_ms), ("modified", mod_ms), ("type", type_ms), ("filter", filter_ms)] {
            assert!(ms < 30.0, "{label} sort took {ms:.2} ms (budget 30 ms)");
        }
    }
}

// ---------------------------------------------------------------- scanner

#[test]
fn test_win32_scan_5k_and_cancel() {
    let tmp = TempDir::new("scan5k");
    create_files_parallel(tmp.path(), 5_000, 8);
    for i in 0..25 {
        std::fs::create_dir(tmp.path().join(format!("dir_{i:02}"))).unwrap();
    }
    std::fs::write(tmp.path().join("data.json"), b"{}").unwrap();

    let scanner = ScannerHandle::new();
    let (generation, rx) = scanner.scan(tmp.path().to_path_buf());
    let (got_gen, entries) = wait_scan_complete(&rx);
    assert_eq!(got_gen, generation);
    assert_eq!(entries.len(), 5_026);
    assert_eq!(entries.iter().filter(|e| e.is_dir()).count(), 25);
    assert!(entries.iter().all(|e| e.name != "." && e.name != ".."));
    let json = entries.iter().find(|e| e.name == "data.json").unwrap();
    assert_eq!((json.size, json.category), (2, IconCategory::Config));
    assert!(json.modified_filetime > 0);

    // Deterministic cancel: generation already moved on, so the scan stops at the 1,024 check.
    let gen_counter = AtomicU64::new(2);
    let res = scan_dir_sync(tmp.path(), Some((&gen_counter, 1)), |_| {});
    assert!(matches!(res, Err(ScanError::Cancelled)));

    // Superseding scan: only the newest generation is guaranteed to complete.
    let (g1, rx1) = scanner.scan(tmp.path().to_path_buf());
    let (g2, rx2) = scanner.scan(tmp.path().to_path_buf());
    assert!(g2 > g1);
    let (got2, entries2) = wait_scan_complete(&rx2);
    assert_eq!((got2, entries2.len()), (g2, 5_026));
    while let Ok(ev) = rx1.recv_timeout(Duration::from_secs(10)) {
        if let ScanEvent::Complete { generation, .. } = ev {
            assert_eq!(generation, g1);
        }
    }

    // cancel_current: a cancelled scan never reports Complete for its generation after cancel.
    let (g3, rx3) = scanner.scan(tmp.path().to_path_buf());
    scanner.cancel_current();
    assert!(scanner.current_generation() > g3);
    let _ = rx3.recv_timeout(Duration::from_secs(10));

    let (_, err_rx) = scanner.scan(tmp.path().join("does_not_exist"));
    match err_rx.recv_timeout(Duration::from_secs(10)).unwrap() {
        ScanEvent::Error { kind, .. } => assert_eq!(kind, FsErrorKind::NotFound),
        other => panic!("expected error, got {other:?}"),
    }

    let ext = to_extended_path(Path::new(r"C:\Windows"));
    assert_eq!(ext, PathBuf::from(r"\\?\C:\Windows"));
    assert_eq!(to_extended_path(Path::new(r"\\server\share\x")), PathBuf::from(r"\\?\UNC\server\share\x"));
    assert_eq!(to_extended_path(Path::new(r"\\?\D:\a")), PathBuf::from(r"\\?\D:\a"));

    let dir = tmp.path().to_path_buf();
    drop(tmp);
    assert!(!dir.exists(), "TempDir guard did not clean up");
}

#[test]
#[ignore]
fn bench_win32_scan_100k_real_fs() {
    let tmp = TempDir::new("scan100k");
    let t = Instant::now();
    create_files_parallel(tmp.path(), 100_000, 16);
    for i in 0..100 {
        std::fs::create_dir(tmp.path().join(format!("subdir_{i:03}"))).unwrap();
    }
    let create_ms = t.elapsed().as_millis();

    // Warm-up pass, then measured pass.
    let _ = scan_dir_sync(tmp.path(), None, |_| {}).unwrap();
    let mut progress_events = 0;
    let t = Instant::now();
    let entries = scan_dir_sync(tmp.path(), None, |_| progress_events += 1).unwrap();
    let scan_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(entries.len(), 100_100);

    let handle = ScannerHandle::new();
    let (_, rx) = handle.scan(tmp.path().to_path_buf());
    let threaded_ms = loop {
        match rx.recv_timeout(Duration::from_secs(30)).unwrap() {
            ScanEvent::Complete { elapsed_ms, entries, .. } => {
                assert_eq!(entries.len(), 100_100);
                break elapsed_ms;
            }
            ScanEvent::Progress { .. } => {}
            ScanEvent::Error { message, .. } => panic!("{message}"),
        }
    };

    let t = Instant::now();
    let sorted = filter_and_sort(&entries, &FilterSortSpec::default(), None).unwrap();
    let sort_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_folders_first(&entries, &sorted);

    let spec = FilterSortSpec {
        query: CompactString::new("file_0420"),
        ..Default::default()
    };
    let t = Instant::now();
    let filtered = filter_and_sort(&entries, &spec, None).unwrap();
    let filter_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(filtered.len(), 100);

    let dir = tmp.path().to_path_buf();
    let t = Instant::now();
    drop(tmp);
    let cleanup_ms = t.elapsed().as_millis();
    assert!(!dir.exists());

    println!(
        "[bench_win32_scan_100k_real_fs] 100,100 entries: create {create_ms} ms | FindFirstFileExW scan {scan_ms:.2} ms (ScannerHandle thread {threaded_ms} ms) | name sort {sort_ms:.2} ms | filter \"file_0420\" {filter_ms:.2} ms ({} matches) | cleanup {cleanup_ms} ms",
        filtered.len()
    );
    if !cfg!(debug_assertions) {
        assert!(scan_ms < 1000.0, "scan took {scan_ms:.2} ms");
        assert!(sort_ms < 30.0 && filter_ms < 30.0);
    }
}

// ---------------------------------------------------------------- file ops

#[test]
fn test_create_folder_dedup_and_rename() {
    let tmp = TempDir::new("ops");
    let worker = OpsWorker::spawn();
    let events = worker.events();

    let mut created = Vec::new();
    for _ in 0..3 {
        let id = worker.submit(FileOpRequest::CreateFolder {
            parent_dir: tmp.path().to_path_buf(),
            name: None,
        });
        match wait_terminal(&events, id) {
            FileOpEvent::Complete { affected_dir, created_path, .. } => {
                assert_eq!(affected_dir, tmp.path());
                let p = created_path.expect("created_path missing");
                assert!(p.is_dir(), "{} not created", p.display());
                created.push(p.file_name().unwrap().to_string_lossy().into_owned());
            }
            other => panic!("create folder failed: {other:?}"),
        }
    }
    assert_eq!(created, vec!["New folder", "New folder (2)", "New folder (3)"]);
    assert_eq!(unique_child_name(tmp.path(), "New folder"), "New folder (4)");

    let id = worker.submit(FileOpRequest::Rename {
        path: tmp.path().join("New folder (2)"),
        new_name: "Renamed".into(),
    });
    match wait_terminal(&events, id) {
        FileOpEvent::Complete { created_path, .. } => {
            assert_eq!(created_path, Some(tmp.path().join("Renamed")));
        }
        other => panic!("rename failed: {other:?}"),
    }
    assert!(tmp.path().join("Renamed").is_dir());
    assert!(!tmp.path().join("New folder (2)").exists());

    let id = worker.submit(FileOpRequest::Rename {
        path: tmp.path().join("Renamed"),
        new_name: "New folder".into(),
    });
    assert!(matches!(wait_terminal(&events, id), FileOpEvent::Error { .. }), "collision must not overwrite");

    let id = worker.submit(FileOpRequest::Rename {
        path: tmp.path().join("Renamed"),
        new_name: "bad:name".into(),
    });
    assert!(matches!(wait_terminal(&events, id), FileOpEvent::Error { .. }));

    std::fs::write(tmp.path().join("a.txt"), b"hello").unwrap();
    let id = worker.submit(FileOpRequest::Copy {
        sources: vec![tmp.path().join("a.txt")],
        dest_dir: tmp.path().join("Renamed"),
    });
    assert!(matches!(wait_terminal(&events, id), FileOpEvent::Complete { .. }));
    assert_eq!(std::fs::read(tmp.path().join("Renamed").join("a.txt")).unwrap(), b"hello");

    let id = worker.submit(FileOpRequest::Move {
        sources: vec![tmp.path().join("a.txt")],
        dest_dir: tmp.path().join("New folder"),
    });
    assert!(matches!(wait_terminal(&events, id), FileOpEvent::Complete { .. }));
    assert!(tmp.path().join("New folder").join("a.txt").exists());
    assert!(!tmp.path().join("a.txt").exists());
}

/// Sends a real temp file to the Recycle Bin; ignored so normal runs don't fill the bin.
#[test]
#[ignore]
fn test_delete_goes_to_recycle_bin() {
    let tmp = TempDir::new("recycle");
    let target = tmp.path().join("oxidir_recycle_probe.txt");
    std::fs::write(&target, b"probe").unwrap();
    let worker = OpsWorker::spawn();
    let events = worker.events();
    let id = worker.submit(FileOpRequest::DeleteToRecycleBin { targets: vec![target.clone()] });
    let ev = wait_terminal(&events, id);
    assert!(matches!(ev, FileOpEvent::Complete { .. }), "{ev:?}");
    assert!(!target.exists());
}

// ---------------------------------------------------------------- preview & drives

#[test]
fn test_preview_text_binary_image() {
    let tmp = TempDir::new("preview");
    let always = || true;

    let txt = tmp.path().join("notes.md");
    std::fs::write(&txt, "é".repeat(5000)).unwrap();
    match load_preview(&txt, 10_000, IconCategory::Document, &always).unwrap() {
        PreviewData::Text { snippet, truncated } => {
            assert!(truncated);
            assert!(snippet.len() <= TEXT_PREVIEW_MAX_BYTES);
            assert!(!snippet.contains('\u{FFFD}'));
        }
        other => panic!("{other:?}"),
    }

    let bin = tmp.path().join("blob.dat");
    std::fs::write(&bin, [1u8, 2, 0, 4]).unwrap();
    assert_eq!(load_preview(&bin, 4, IconCategory::Default, &always), Some(PreviewData::Binary));

    let png = tmp.path().join("red.png");
    image::RgbaImage::from_pixel(1000, 500, image::Rgba([255, 0, 0, 255])).save(&png).unwrap();
    let handle = PreviewHandle::new();
    let (generation, rx) = handle.request(png.clone(), 4000, IconCategory::Image);
    let result = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(result.generation, generation);
    match result.data {
        PreviewData::Image(t) => {
            assert_eq!((t.width, t.height, t.orig_w, t.orig_h), (480, 240, 1000, 500));
            assert_eq!(t.bgra_pixels.len(), 480 * 240 * 4);
            assert_eq!(&t.bgra_pixels[..4], &[0, 0, 255, 255]);
        }
        other => panic!("{other:?}"),
    }

    assert_eq!(
        load_preview(&png, IMAGE_PREVIEW_MAX_BYTES + 1, IconCategory::Image, &always),
        Some(PreviewData::TooLarge { size_bytes: IMAGE_PREVIEW_MAX_BYTES + 1 })
    );
    assert_eq!(load_preview(tmp.path(), 0, IconCategory::Folder, &always), Some(PreviewData::Folder));
    assert_eq!(load_preview(&png, 4000, IconCategory::Image, &|| false), None);
}

// ---------------------------------------------------------------- recycle bin

fn meta_header(version: u64, size: i64, filetime: u64) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&version.to_le_bytes());
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&filetime.to_le_bytes());
    b
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect()
}

#[test]
fn test_parse_recycle_metadata_v1_v2_corrupt() {
    let path = r"C:\Users\me\Documents\Report é.docx";

    let mut v1 = meta_header(1, 12_345, 133_498_800_000_000_000);
    let mut fixed = utf16le(path);
    fixed.resize(520, 0);
    v1.extend_from_slice(&fixed);
    assert_eq!(
        parse_recycle_metadata(&v1),
        Some((12_345, 133_498_800_000_000_000, PathBuf::from(path)))
    );

    let mut v2 = meta_header(2, 99, 7);
    let chars = path.encode_utf16().count() as u32 + 1;
    v2.extend_from_slice(&chars.to_le_bytes());
    v2.extend_from_slice(&utf16le(path));
    v2.extend_from_slice(&[0, 0]);
    assert_eq!(parse_recycle_metadata(&v2), Some((99, 7, PathBuf::from(path))));

    // Negative size clamps to 0.
    let mut neg = meta_header(2, -5, 1);
    neg.extend_from_slice(&2u32.to_le_bytes());
    neg.extend_from_slice(&utf16le("C:"));
    assert_eq!(parse_recycle_metadata(&neg).map(|m| m.0), Some(0));

    assert_eq!(parse_recycle_metadata(&[]), None);
    assert_eq!(parse_recycle_metadata(&v1[..23]), None, "truncated header");
    assert_eq!(parse_recycle_metadata(&v1[..24 + 519]), None, "v1 path cut short");
    assert_eq!(parse_recycle_metadata(&v2[..v2.len() - 4]), None, "v2 char_len past end");
    let mut huge = meta_header(2, 1, 1);
    huge.extend_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(parse_recycle_metadata(&huge), None, "absurd char_len");
    let mut zero = meta_header(2, 1, 1);
    zero.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(parse_recycle_metadata(&zero), None);
    let mut empty_v1 = meta_header(1, 1, 1);
    empty_v1.extend_from_slice(&[0u8; 520]);
    assert_eq!(parse_recycle_metadata(&empty_v1), None, "empty path");
    let mut v3 = v2.clone();
    v3[0] = 3;
    assert_eq!(parse_recycle_metadata(&v3), None, "unknown version");
}

#[test]
fn test_restore_never_overwrites_and_drops_meta_last() {
    let tmp = TempDir::new("restore");
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let original_dir = tmp.path().join("orig").join("nested");
    let original_path = original_dir.join("a.txt");

    // Fake bin pair, plus an existing file at the original location.
    let data_path = bin.join("$RABC123.txt");
    let meta_path = bin.join("$IABC123.txt");
    std::fs::write(&data_path, b"recycled").unwrap();
    let mut meta = meta_header(2, 8, 133_498_800_000_000_000);
    let wide = original_path.to_string_lossy().encode_utf16().count() as u32;
    meta.extend_from_slice(&wide.to_le_bytes());
    meta.extend_from_slice(&utf16le(&original_path.to_string_lossy()));
    std::fs::write(&meta_path, &meta).unwrap();
    std::fs::create_dir_all(&original_dir).unwrap();
    std::fs::write(&original_path, b"keep me").unwrap();

    let (size, ft, parsed) = parse_recycle_metadata(&std::fs::read(&meta_path).unwrap()).unwrap();
    let item = RecycleItem {
        id: 1,
        original_name: CompactString::new("a.txt"),
        original_path: parsed,
        original_dir: CompactString::from(original_dir.to_string_lossy()),
        data_path: data_path.clone(),
        meta_path: meta_path.clone(),
        size,
        deleted_filetime: ft,
        is_dir: false,
        category: IconCategory::Document,
    };
    assert_eq!(item.type_label(), "Text Document");
    assert_eq!(item.size_label(), "8 B");
    assert!(!item.deleted_label().is_empty());

    let result = restore_recycle_items_async(vec![item.clone()]).recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(result, Ok(1));
    assert_eq!(std::fs::read(&original_path).unwrap(), b"keep me");
    assert_eq!(std::fs::read(original_dir.join("a (2).txt")).unwrap(), b"recycled");
    assert!(!data_path.exists() && !meta_path.exists());

    // Missing data: error reported and the metadata is left alone.
    std::fs::write(&meta_path, &meta).unwrap();
    let result = restore_recycle_items_async(vec![item]).recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(result.is_err());
    assert!(meta_path.exists());

    // Real listing must not panic; items (if any) are sorted newest first.
    let items = list_recycle_bin_async().recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(items.windows(2).all(|w| w[0].deleted_filetime >= w[1].deleted_filetime));
}

// ---------------------------------------------------------------- thumbnails

const LOGO: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\assets\chalzfiles-logo.png");

#[test]
fn test_supports_thumbnail() {
    assert!(supports_thumbnail(IconCategory::Image, "photo.JPG"));
    assert!(supports_thumbnail(IconCategory::Image, "icon.ico"));
    assert!(!supports_thumbnail(IconCategory::Image, "logo.svg"));
    assert!(!supports_thumbnail(IconCategory::Image, "LOGO.SVG"));
    assert!(supports_thumbnail(IconCategory::Video, "clip.mkv"));
    assert!(!supports_thumbnail(IconCategory::Document, "a.pdf"));
    assert!(!supports_thumbnail(IconCategory::Folder, "photos"));
}

#[test]
fn test_normalize_shell_alpha() {
    let mut opaque = vec![10, 20, 30, 0, 40, 50, 60, 0];
    thumbs::normalize_shell_alpha(&mut opaque);
    assert_eq!(opaque, vec![10, 20, 30, 255, 40, 50, 60, 255]);

    let mut premul = vec![64, 0, 128, 128, 0, 0, 0, 0, 255, 255, 255, 255];
    thumbs::normalize_shell_alpha(&mut premul);
    assert_eq!(premul, vec![128, 0, 255, 128, 0, 0, 0, 0, 255, 255, 255, 255]);

    let mut straight = vec![200, 10, 10, 100];
    thumbs::normalize_shell_alpha(&mut straight);
    assert_eq!(straight, vec![200, 10, 10, 100], "straight alpha must be left alone");
}

#[test]
fn test_extract_shell_thumbnail_logo() {
    let _com = ComApartment::sta();
    let (w, h, px) = extract_shell_thumbnail(Path::new(LOGO), 96).expect("no thumbnail for logo");
    assert!(w > 0 && h > 0 && w <= 96 && h <= 96, "{w}x{h}");
    assert_eq!(px.len(), (w * h * 4) as usize);
    assert!(px.chunks_exact(4).any(|p| p[3] > 0), "all pixels transparent");

    let (sw, sh, spx) = thumbs::shell_thumbnail(Path::new(LOGO), 96).expect("native shell thumbnail failed for logo");
    assert!(spx.chunks_exact(4).any(|p| p[3] > 0));

    // Opaque JPEG: the shell hands back alpha 0, which must be normalized to 255.
    let tmp = TempDir::new("thumbjpg");
    let jpg = tmp.path().join("opaque.jpg");
    image::RgbImage::from_pixel(300, 200, image::Rgb([200, 30, 30])).save(&jpg).unwrap();
    let (jw, jh, jpx) = extract_shell_thumbnail(&jpg, 96).expect("no thumbnail for jpeg");
    assert!(jw <= 96 && jh <= 96);
    assert!(jpx.chunks_exact(4).all(|p| p[3] == 255), "jpeg thumbnail not opaque");
    let center = ((jh / 2 * jw + jw / 2) * 4) as usize;
    assert!(jpx[center + 2] > 150 && jpx[center] < 80, "expected red in BGRA order: {:?}", &jpx[center..center + 4]);
    let native_jpg = thumbs::shell_thumbnail(&jpg, 96).map(|t| (t.0, t.1));
    println!("[thumbs] logo {w}x{h} (native shell {sw}x{sh}) | fresh jpeg {jw}x{jh} (native shell: {native_jpg:?})");
}

#[test]
fn test_thumb_worker_generations() {
    let worker = ThumbWorker::spawn();
    let results = worker.results();
    worker.set_generation(5);
    worker.request(PathBuf::from(LOGO), 64, 4); // stale: ignored
    worker.request(PathBuf::from(LOGO), 64, 5);
    let r = results.recv_timeout(Duration::from_secs(20)).expect("no thumbnail result");
    assert_eq!((r.generation, r.path.as_path()), (5, Path::new(LOGO)));
    assert_eq!(r.bgra_pixels.len(), (r.width * r.height * 4) as usize);
    assert!(results.recv_timeout(Duration::from_millis(500)).is_err(), "stale request produced a result");
}

#[test]
fn test_sidebar_roots() {
    let roots = load_sidebar_roots_async().recv_timeout(Duration::from_secs(30)).unwrap();
    let c = roots.drives.iter().find(|d| d.letter == "C:").expect("C: drive");
    assert!(c.total_bytes > 0 && c.free_bytes <= c.total_bytes);
    assert!(c.display_name.ends_with("(C:)"));
    assert!(roots.pinned.iter().any(|k| k.id == "desktop"));
}

#[test]
fn test_sidebar_roots_profile_and_pinned_order() {
    let roots = load_sidebar_roots_sync();
    let home = roots.home_dir.as_ref().expect("home_dir");
    assert!(home.is_dir(), "{}", home.display());
    let profile = roots.user_profile.as_ref().expect("user_profile");
    assert_eq!(profile.id, "profile");
    assert_eq!(&profile.path, home);
    assert!(!profile.name.is_empty());
    assert_eq!(profile.name.as_str(), home.file_name().unwrap().to_string_lossy());
    let ids: Vec<&str> = roots.pinned.iter().map(|k| k.id).collect();
    assert_eq!(ids, ["desktop", "downloads", "documents", "pictures", "music", "videos"]);
    if let Some(od) = &roots.onedrive {
        assert_eq!((od.id, od.name.as_str()), ("onedrive", "OneDrive"));
        assert!(od.path.is_dir());
    }
    println!("[sidebar] home={} profile={:?} onedrive={:?}", home.display(), profile.name, roots.onedrive.map(|o| o.path));
}

#[test]
fn test_same_volume() {
    let tmp = TempDir::new("samevol");
    let temp_root = std::env::temp_dir();
    assert!(same_volume(tmp.path(), &temp_root));
    assert!(same_volume(&tmp.path().join("not_created_yet.txt"), tmp.path()));
    assert!(same_volume(Path::new(r"C:\Windows"), Path::new(r"c:\users")));
    assert!(same_volume(Path::new(r"C:\"), Path::new(r"\\?\C:\Windows\System32")));

    let roots = load_sidebar_roots_sync();
    let mounted: Vec<char> = roots.drives.iter().filter_map(|d| d.letter.chars().next()).collect();
    if let Some(other) = roots.drives.iter().find(|d| d.letter != "C:" && !d.fs_name.is_empty()) {
        assert!(!same_volume(Path::new(r"C:\Windows"), &other.root), "{}", other.root.display());
    }
    let unmounted = ('D'..='Z').rev().find(|l| !mounted.contains(l)).expect("free drive letter");
    let fake = PathBuf::from(format!(r"{unmounted}:\nothing\here"));
    assert!(!same_volume(Path::new(r"C:\Windows"), &fake), "{}", fake.display());
    assert!(same_volume(&fake, &PathBuf::from(format!(r"{}:\other", unmounted.to_ascii_lowercase()))));
}

#[test]
fn test_create_new_text_file_dedup_never_overwrites() {
    let tmp = TempDir::new("newtxt");
    let first = create_new_text_file(tmp.path()).unwrap();
    assert_eq!(first, tmp.path().join("New Text Document.txt"));
    assert_eq!(std::fs::metadata(&first).unwrap().len(), 0);
    std::fs::write(&first, b"keep me").unwrap();

    let second = create_new_text_file(tmp.path()).unwrap();
    assert_eq!(second, tmp.path().join("New Text Document (2).txt"));
    std::fs::write(&second, b"me too").unwrap();

    let third = create_new_text_file(tmp.path()).unwrap();
    assert_eq!(third, tmp.path().join("New Text Document (3).txt"));
    assert_eq!(std::fs::metadata(&third).unwrap().len(), 0);
    assert_eq!(std::fs::read(&first).unwrap(), b"keep me");
    assert_eq!(std::fs::read(&second).unwrap(), b"me too");

    assert!(create_new_text_file(&tmp.path().join("missing_dir")).is_err());
}

#[test]
fn test_set_desktop_wallpaper_rejects_missing_file() {
    let tmp = TempDir::new("wallpaper");
    let missing = tmp.path().join("nope.png");
    let err = set_desktop_wallpaper(&missing).unwrap_err();
    assert!(err.contains("not found"), "{err}");
    let verbatim = PathBuf::from(format!(r"\\?\{}", missing.display()));
    assert!(set_desktop_wallpaper(&verbatim).unwrap_err().contains("not found"));
    assert!(set_desktop_wallpaper(tmp.path()).is_err(), "a directory is not a wallpaper");
}

// ---------------------------------------------------------------- watcher

/// True when nothing else holds an open handle to `dir` (exclusive open succeeds).
fn can_open_exclusively(dir: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_MODE, OPEN_EXISTING,
    };
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated path; the handle is closed immediately.
    unsafe {
        match CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        ) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

fn collect_watch_events(rx: &flume::Receiver<WatchEvent>, window: Duration) -> Vec<WatchEvent> {
    let deadline = Instant::now() + window;
    let mut out = Vec::new();
    while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        out.push(ev);
    }
    out
}

#[test]
fn test_watcher_coalesces_burst_and_suppresses() {
    let tmp = TempDir::new("watch");
    let watcher = FolderWatcher::new();
    let rx = watcher.events();
    let upper = PathBuf::from(tmp.path().to_string_lossy().to_uppercase());
    let file = tmp.path().join("plain.txt");
    std::fs::write(&file, b"x").unwrap();
    let call = Instant::now();
    watcher.set_watched_paths(vec![tmp.path().to_path_buf(), upper, file.clone(), tmp.path().join("missing")]);
    let call_time = call.elapsed();
    assert!(call_time < Duration::from_millis(500), "set_watched_paths blocked the caller for {call_time:?}");
    watcher.flush_sync();
    assert_eq!(watcher.watched_count(), 1, "dedupe / non-dir filtering failed");
    assert!(!can_open_exclusively(tmp.path()), "watcher should hold a shared dir handle");
    assert!(collect_watch_events(&rx, Duration::from_millis(400)).is_empty(), "spurious event");

    let start = Instant::now();
    for i in 0..40 {
        std::fs::write(tmp.path().join(format!("burst_{i:02}.txt")), vec![b'a'; 100 + i]).unwrap();
    }
    std::fs::write(tmp.path().join("Thumbs.db"), b"noise").unwrap();
    let first = rx.recv_timeout(Duration::from_secs(3)).expect("no change event for burst");
    let latency = start.elapsed();
    assert_eq!(first, WatchEvent::Changed { path: tmp.path().to_path_buf() });
    assert!(latency >= Duration::from_millis(200), "not debounced: {latency:?}");
    let extra = collect_watch_events(&rx, Duration::from_millis(800));
    assert!(extra.is_empty(), "burst not coalesced: {} extra events", extra.len());

    std::fs::write(tmp.path().join("thumbs.db"), b"more noise").unwrap();
    assert!(collect_watch_events(&rx, Duration::from_millis(600)).is_empty(), "thumbs.db not filtered");

    watcher.suppress_for(Duration::from_millis(1000));
    std::fs::write(tmp.path().join("self_write.txt"), b"ops worker").unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(collect_watch_events(&rx, Duration::from_millis(1400)).is_empty(), "suppressed event leaked");

    std::fs::write(tmp.path().join("after_suppress.txt"), b"x").unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "watcher dead after suppression");
    println!("[watcher] burst of 41 writes -> 1 event after {latency:?}");

    let stop = Instant::now();
    watcher.unwatch_all();
    let stop_time = stop.elapsed();
    assert!(stop_time < Duration::from_millis(500), "unwatch_all took {stop_time:?}");
    assert_eq!(watcher.watched_count(), 0);
    assert!(can_open_exclusively(tmp.path()), "dir handle leaked after unwatch_all");
    std::fs::remove_dir_all(tmp.path()).expect("remove_dir_all after unwatch_all");
    assert!(!tmp.path().exists());
    println!("[watcher] unwatch_all in {stop_time:?}");
}

#[test]
fn test_watcher_diff_update_and_drop() {
    let a = TempDir::new("watch_a");
    let b = TempDir::new("watch_b");
    let watcher = FolderWatcher::default();
    let rx = watcher.events();
    watcher.set_watched_paths(vec![a.path().to_path_buf(), b.path().to_path_buf()]);
    watcher.flush_sync();
    assert_eq!(watcher.watched_count(), 2);

    // Queued sets may coalesce; only the final one determines what stays watched.
    watcher.set_watched_paths(vec![]);
    watcher.set_watched_paths(vec![a.path().to_path_buf()]);
    let stop = Instant::now();
    watcher.set_watched_paths(vec![b.path().to_path_buf()]);
    watcher.flush_sync();
    let stop_time = stop.elapsed();
    assert!(stop_time < Duration::from_millis(500), "removing a watch took {stop_time:?}");
    assert_eq!(watcher.watched_count(), 1);
    assert!(can_open_exclusively(a.path()), "removed watch leaked its handle");
    assert!(!can_open_exclusively(b.path()));

    std::fs::write(a.path().join("ignored.txt"), b"x").unwrap();
    std::fs::write(b.path().join("seen.txt"), b"x").unwrap();
    let events = collect_watch_events(&rx, Duration::from_millis(1200));
    assert_eq!(events, vec![WatchEvent::Changed { path: b.path().to_path_buf() }]);

    drop(watcher);
    assert!(can_open_exclusively(b.path()), "Drop leaked the dir handle");
    std::fs::remove_dir_all(b.path()).expect("remove_dir_all after Drop");
    assert!(!b.path().exists());
}

// ---------------------------------------------------------------- folder size

fn make_junction(link: &Path, target: &Path) {
    let out = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .expect("failed to run mklink");
    assert!(out.status.success(), "mklink /J failed: {}", String::from_utf8_lossy(&out.stderr));
}

/// root/a.bin (1000) + sub/b.bin (2345) + sub/deep/c.bin (7) + empty/ + sub/loop -> root.
fn make_size_tree(tag: &str) -> TempDir {
    let tmp = TempDir::new(tag);
    let root = tmp.path();
    std::fs::create_dir_all(root.join("sub").join("deep")).unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::write(root.join("a.bin"), vec![1u8; 1000]).unwrap();
    std::fs::write(root.join("sub").join("b.bin"), vec![2u8; 2345]).unwrap();
    std::fs::write(root.join("sub").join("deep").join("c.bin"), vec![3u8; 7]).unwrap();
    make_junction(&root.join("sub").join("loop"), root);
    tmp
}

const SIZE_TREE_SUMMARY: FolderSizeSummary = FolderSizeSummary {
    total_bytes: 1000 + 2345 + 7,
    file_count: 3,
    dir_count: 3,
    skipped_reparse_points: 1,
    skipped_errors: 0,
};

#[test]
fn test_compute_folder_size_sync_skips_junction_loop() {
    let tmp = make_size_tree("dirsize");
    assert!(tmp.path().join("sub").join("loop").join("a.bin").exists(), "junction not resolving");
    let start = Instant::now();
    let summary = compute_folder_size_sync(tmp.path(), None, |_, _, _| {}).expect("size failed");
    assert_eq!(summary, SIZE_TREE_SUMMARY);
    assert!(summary.skipped_reparse_points >= 1);
    assert!(start.elapsed() < Duration::from_secs(5));

    let missing = compute_folder_size_sync(&tmp.path().join("missing"), None, |_, _, _| {});
    assert_eq!(missing.unwrap_err().0, FsErrorKind::NotFound);
    let not_dir = compute_folder_size_sync(&tmp.path().join("a.bin"), None, |_, _, _| {});
    assert!(not_dir.is_err());

    for i in 0..1500 {
        std::fs::File::create(tmp.path().join("empty").join(format!("f{i:04}"))).unwrap();
    }
    let cancel = std::sync::atomic::AtomicBool::new(true);
    let cancelled = compute_folder_size_sync(tmp.path(), Some(&cancel), |_, _, _| {});
    assert!(cancelled.is_err(), "pre-cancelled walk should stop");
    println!("[dirsize] {summary:?} in {:?}", start.elapsed());
}

/// Terminal events for other jobs are kept in `stash` so they are not lost.
fn wait_size_terminal(
    rx: &flume::Receiver<FolderSizeEvent>,
    stash: &mut Vec<FolderSizeEvent>,
    job: u64,
) -> FolderSizeEvent {
    let terminal_id = |ev: &FolderSizeEvent| match ev {
        FolderSizeEvent::Progress { .. } => None,
        FolderSizeEvent::Complete { job_id, .. }
        | FolderSizeEvent::Cancelled { job_id, .. }
        | FolderSizeEvent::Error { job_id, .. } => Some(*job_id),
    };
    if let Some(i) = stash.iter().position(|ev| terminal_id(ev) == Some(job)) {
        return stash.remove(i);
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let ev = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| panic!("folder size job {job} timed out"));
        match terminal_id(&ev) {
            Some(id) if id == job => return ev,
            Some(_) => stash.push(ev),
            None => {}
        }
    }
}

#[test]
fn test_folder_size_worker_complete_and_cancel() {
    let tmp = make_size_tree("dirsize_worker");
    let worker = FolderSizeWorker::spawn();
    let rx = worker.events();
    let mut stash = Vec::new();

    let job = worker.request(tmp.path().to_path_buf(), 3);
    match wait_size_terminal(&rx, &mut stash, job) {
        FolderSizeEvent::Complete { job_id, generation, path, summary, .. } => {
            assert_eq!((job_id, generation, path.as_path()), (job, 3, tmp.path()));
            assert_eq!(summary, SIZE_TREE_SUMMARY);
        }
        other => panic!("unexpected {other:?}"),
    }

    let missing = worker.request(tmp.path().join("missing"), 3);
    assert!(matches!(
        wait_size_terminal(&rx, &mut stash, missing),
        FolderSizeEvent::Error { kind: FsErrorKind::NotFound, generation: 3, .. }
    ));

    // C:\Windows is large enough that both workers are busy and the third job stays queued.
    let windows = PathBuf::from(r"C:\Windows");
    let busy_a = worker.request(windows.clone(), 7);
    let busy_b = worker.request(windows.clone(), 7);
    let queued = worker.request(windows.clone(), 8);
    std::thread::sleep(Duration::from_millis(100));
    worker.cancel_job(queued);
    assert!(matches!(
        wait_size_terminal(&rx, &mut stash, queued),
        FolderSizeEvent::Cancelled { generation: 8, .. }
    ));
    let cancel_start = Instant::now();
    worker.cancel_generation(7);
    for job in [busy_a, busy_b] {
        assert!(matches!(wait_size_terminal(&rx, &mut stash, job), FolderSizeEvent::Cancelled { generation: 7, .. }));
    }
    let cancel_time = cancel_start.elapsed();
    assert!(cancel_time < Duration::from_secs(1), "cancel took {cancel_time:?}");

    let late = worker.request(windows, 9);
    std::thread::sleep(Duration::from_millis(50));
    worker.cancel_all();
    assert!(matches!(wait_size_terminal(&rx, &mut stash, late), FolderSizeEvent::Cancelled { .. }));

    let busy = worker.request(PathBuf::from(r"C:\Windows"), 10);
    std::thread::sleep(Duration::from_millis(50));
    let drop_start = Instant::now();
    drop(worker);
    let drop_time = drop_start.elapsed();
    assert!(drop_time < Duration::from_secs(1), "Drop took {drop_time:?}");
    println!("[dirsize] cancel_generation in {cancel_time:?}, Drop (job {busy} running) in {drop_time:?}");
}
