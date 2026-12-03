//! Batch rename: a pure preview pass plus a two-phase temp-hop executor that supports swaps,
//! shift chains and case-only renames, with full rollback on failure.

use std::collections::{HashMap, HashSet};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use compact_str::CompactString;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};

use super::{to_extended_path, validate_file_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaseMode {
    #[default]
    Keep,
    Lower,
    Upper,
    Title,
}

impl CaseMode {
    pub fn next(self) -> Self {
        match self {
            CaseMode::Keep => CaseMode::Lower,
            CaseMode::Lower => CaseMode::Upper,
            CaseMode::Upper => CaseMode::Title,
            CaseMode::Title => CaseMode::Keep,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CaseMode::Keep => "Keep case",
            CaseMode::Lower => "lowercase",
            CaseMode::Upper => "UPPERCASE",
            CaseMode::Title => "Title Case",
        }
    }

    fn apply(self, s: &str) -> String {
        match self {
            CaseMode::Keep => s.to_string(),
            CaseMode::Lower => s.to_lowercase(),
            CaseMode::Upper => s.to_uppercase(),
            CaseMode::Title => {
                let mut out = String::with_capacity(s.len());
                let mut at_word_start = true;
                for c in s.chars() {
                    if at_word_start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    at_word_start = c.is_whitespace() || matches!(c, '_' | '-' | '.' | '(' | '[');
                }
                out
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameSpec {
    /// Case-sensitive literal search; empty disables find/replace.
    pub find: String,
    pub replace: String,
    pub prefix: String,
    pub suffix: String,
    pub start_number: u32,
    pub pad_digits: u8,
    pub use_numbering: bool,
    pub case_mode: CaseMode,
    /// Transforms apply to the stem only (folders and dotfiles always use the full name).
    pub keep_extension: bool,
}

impl Default for BatchRenameSpec {
    fn default() -> Self {
        BatchRenameSpec {
            find: String::new(),
            replace: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            start_number: 1,
            pad_digits: 2,
            use_numbering: false,
            case_mode: CaseMode::Keep,
            keep_extension: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameTarget {
    pub original_name: CompactString,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchRowStatus {
    Unchanged,
    Ready,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameRow {
    pub original_name: CompactString,
    pub new_name: CompactString,
    pub is_dir: bool,
    pub status: BatchRowStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRenameOutcome {
    pub renamed_count: usize,
    /// Final on-disk name of every input row, in order (originals after a rollback).
    pub final_names: Vec<CompactString>,
    pub error: Option<String>,
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`, with or without an extension.
pub(crate) fn is_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        s if s.len() == 4 && (s.starts_with("COM") || s.starts_with("LPT")) => {
            matches!(s.as_bytes()[3], b'1'..=b'9')
        }
        _ => false,
    }
}

fn wide(path: &Path) -> Vec<u16> {
    to_extended_path(path).as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// Renames/moves `from` to `to` on the same volume, failing (instead of replacing) if `to` exists.
pub(crate) fn move_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from_w, to_w) = (wide(from), wide(to));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    unsafe { MoveFileExW(PCWSTR(from_w.as_ptr()), PCWSTR(to_w.as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map_err(|e| std::io::Error::from_raw_os_error(((e.code().0 as u32) & 0xFFFF) as i32))
}

fn transform_name(item: &BatchRenameTarget, index: usize, spec: &BatchRenameSpec) -> String {
    let name = item.original_name.as_str();
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 && !item.is_dir && spec.keep_extension => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let mut stem = if spec.find.is_empty() {
        stem.to_string()
    } else {
        stem.replace(spec.find.as_str(), &spec.replace)
    };
    stem = spec.case_mode.apply(&stem);
    stem = format!("{}{stem}{}", spec.prefix, spec.suffix);
    if spec.use_numbering {
        let number = spec.start_number.saturating_add(index as u32);
        let width = spec.pad_digits.clamp(1, 6) as usize;
        let joiner = if stem.is_empty() || stem.ends_with(['_', '-', ' ']) { "" } else { "_" };
        stem = format!("{stem}{joiner}{number:0width$}");
    }
    stem + ext
}

/// Computes every row's new name and status without touching the disk except to detect
/// collisions with files that are not part of the batch.
pub fn preview_batch_rename(dir: &Path, items: &[BatchRenameTarget], spec: &BatchRenameSpec) -> Vec<BatchRenameRow> {
    let originals: HashSet<String> = items.iter().map(|i| i.original_name.as_str().to_lowercase()).collect();
    let mut rows: Vec<BatchRenameRow> = items
        .iter()
        .enumerate()
        .map(|(ix, item)| {
            let new_name = transform_name(item, ix, spec);
            let status = if new_name == item.original_name.as_str() {
                BatchRowStatus::Unchanged
            } else if let Err(msg) = validate_file_name(&new_name) {
                BatchRowStatus::Error(msg)
            } else if is_reserved_device_name(&new_name) {
                BatchRowStatus::Error(format!("\"{new_name}\" is a reserved Windows name"))
            } else if !originals.contains(&new_name.to_lowercase()) && std::fs::symlink_metadata(dir.join(&new_name)).is_ok() {
                BatchRowStatus::Error(format!("An item named \"{new_name}\" already exists"))
            } else {
                BatchRowStatus::Ready
            };
            BatchRenameRow {
                original_name: item.original_name.clone(),
                new_name: CompactString::from(new_name),
                is_dir: item.is_dir,
                status,
            }
        })
        .collect();

    // Rows that will not move keep their original name, which can in turn block other rows;
    // iterate until no Ready row collides with any other row's final name.
    loop {
        let final_name = |r: &BatchRenameRow| {
            let name = if r.status == BatchRowStatus::Ready { &r.new_name } else { &r.original_name };
            name.as_str().to_lowercase()
        };
        let mut counts: HashMap<String, usize> = HashMap::new();
        for row in &rows {
            *counts.entry(final_name(row)).or_default() += 1;
        }
        let mut changed = false;
        for row in rows.iter_mut() {
            if row.status == BatchRowStatus::Ready && counts[&final_name(row)] > 1 {
                row.status = BatchRowStatus::Error(format!("Another item would also be named \"{}\"", row.new_name));
                changed = true;
            }
        }
        if !changed {
            return rows;
        }
    }
}

static HOP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Renames every `Ready` row via a unique temp name first, so swaps and chains never collide.
/// Any OS failure rolls every completed step back in reverse order.
pub fn execute_batch_rename_sync(dir: &Path, rows: &[BatchRenameRow]) -> BatchRenameOutcome {
    let originals: Vec<CompactString> = rows.iter().map(|r| r.original_name.clone()).collect();
    let ready: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].status == BatchRowStatus::Ready).collect();
    if ready.is_empty() {
        return BatchRenameOutcome { renamed_count: 0, final_names: originals, error: None };
    }
    let seq = HOP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let temps: Vec<PathBuf> = ready.iter().map(|i| dir.join(format!(".__chalz_ren_{pid}_{seq}_{i}.tmp"))).collect();
    let original_path = |k: usize| dir.join(rows[ready[k]].original_name.as_str());
    let new_path = |k: usize| dir.join(rows[ready[k]].new_name.as_str());

    let mut hopped = 0;
    let mut landed = 0;
    let mut failure: Option<String> = None;
    for k in 0..ready.len() {
        if let Err(e) = move_no_replace(&original_path(k), &temps[k]) {
            failure = Some(format!("Could not rename \"{}\": {e}", rows[ready[k]].original_name));
            break;
        }
        hopped += 1;
    }
    if failure.is_none() {
        for k in 0..ready.len() {
            if let Err(e) = move_no_replace(&temps[k], &new_path(k)) {
                failure = Some(format!(
                    "Could not rename \"{}\" to \"{}\": {e}",
                    rows[ready[k]].original_name, rows[ready[k]].new_name
                ));
                break;
            }
            landed += 1;
        }
    }

    let Some(mut error) = failure else {
        let mut final_names = originals;
        for &i in &ready {
            final_names[i] = rows[i].new_name.clone();
        }
        return BatchRenameOutcome { renamed_count: ready.len(), final_names, error: None };
    };

    let mut stuck = Vec::new();
    for k in (0..landed).rev() {
        if move_no_replace(&new_path(k), &temps[k]).is_err() {
            stuck.push(rows[ready[k]].new_name.to_string());
        }
    }
    for k in (0..hopped).rev() {
        if move_no_replace(&temps[k], &original_path(k)).is_err() {
            stuck.push(temps[k].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        }
    }
    if stuck.is_empty() {
        error.push_str("; all changes were rolled back");
        BatchRenameOutcome { renamed_count: 0, final_names: originals, error: Some(error) }
    } else {
        error.push_str(&format!("; rollback incomplete, check: {}", stuck.join(", ")));
        let final_names = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                if std::fs::symlink_metadata(dir.join(r.original_name.as_str())).is_ok() {
                    r.original_name.clone()
                } else if ready.contains(&i) && std::fs::symlink_metadata(dir.join(r.new_name.as_str())).is_ok() {
                    r.new_name.clone()
                } else {
                    r.original_name.clone()
                }
            })
            .collect();
        BatchRenameOutcome { renamed_count: 0, final_names, error: Some(error) }
    }
}

pub fn execute_batch_rename_async(dir: PathBuf, rows: Vec<BatchRenameRow>) -> flume::Receiver<BatchRenameOutcome> {
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("chalz-batch-rename".into())
        .spawn(move || {
            let _ = tx.send(execute_batch_rename_sync(&dir, &rows));
        })
        .expect("failed to spawn batch rename thread");
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    fn targets(names: &[&str]) -> Vec<BatchRenameTarget> {
        names.iter().map(|n| BatchRenameTarget { original_name: (*n).into(), is_dir: false }).collect()
    }

    fn touch(dir: &Path, name: &str, contents: &str) {
        std::fs::write(dir.join(name), contents).unwrap();
    }

    fn read(dir: &Path, name: &str) -> String {
        std::fs::read_to_string(dir.join(name)).unwrap()
    }

    fn manual_row(from: &str, to: &str) -> BatchRenameRow {
        BatchRenameRow { original_name: from.into(), new_name: to.into(), is_dir: false, status: BatchRowStatus::Ready }
    }

    fn sorted_listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn test_case_mode_cycle_and_title() {
        assert_eq!(CaseMode::default(), CaseMode::Keep);
        assert_eq!(CaseMode::Keep.next().next().next().next(), CaseMode::Keep);
        assert_eq!(CaseMode::Title.apply("my_holiday photo-final"), "My_Holiday Photo-Final");
        assert!(!CaseMode::Upper.label().is_empty());
    }

    #[test]
    fn test_preview_transforms() {
        let dir = TempDir::new("brn_preview");
        let items = vec![
            BatchRenameTarget { original_name: "IMG_holiday.JPG".into(), is_dir: false },
            BatchRenameTarget { original_name: ".gitignore".into(), is_dir: false },
            BatchRenameTarget { original_name: "my.folder".into(), is_dir: true },
        ];
        let spec = BatchRenameSpec {
            find: "IMG_".into(),
            replace: "".into(),
            prefix: "pre-".into(),
            case_mode: CaseMode::Upper,
            use_numbering: true,
            start_number: 7,
            pad_digits: 3,
            ..Default::default()
        };
        let rows = preview_batch_rename(dir.path(), &items, &spec);
        let names: Vec<&str> = rows.iter().map(|r| r.new_name.as_str()).collect();
        assert_eq!(names, ["pre-HOLIDAY_007.JPG", "pre-.GITIGNORE_008", "pre-MY.FOLDER_009"]);
        assert!(rows.iter().all(|r| r.status == BatchRowStatus::Ready));

        // Separator-terminated or empty stems get the number appended directly.
        let spec = BatchRenameSpec { find: "a".into(), replace: "".into(), suffix: "-".into(), use_numbering: true, pad_digits: 0, ..Default::default() };
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt", "b.txt"]), &spec);
        assert_eq!(rows[0].new_name, "-1.txt");
        assert_eq!(rows[1].new_name, "b-2.txt");

        let spec = BatchRenameSpec { keep_extension: false, case_mode: CaseMode::Lower, ..Default::default() };
        let rows = preview_batch_rename(dir.path(), &targets(&["README.MD", "same"]), &spec);
        assert_eq!(rows[0].new_name, "readme.md");
        assert_eq!(rows[1].status, BatchRowStatus::Unchanged);
    }

    #[test]
    fn test_preview_validation_and_collisions() {
        let dir = TempDir::new("brn_validate");
        touch(dir.path(), "taken.txt", "");
        for name in ["a.txt", "b.txt", "c.txt"] {
            touch(dir.path(), name, "");
        }
        let find = |find: &str, replace: &str| BatchRenameSpec { find: find.into(), replace: replace.into(), ..Default::default() };

        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt"]), &find("a", "CON"));
        assert!(matches!(&rows[0].status, BatchRowStatus::Error(m) if m.contains("reserved")));
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt"]), &find("a", "lpt3"));
        assert!(matches!(rows[0].status, BatchRowStatus::Error(_)));
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt"]), &find("a", "x?y"));
        assert!(matches!(&rows[0].status, BatchRowStatus::Error(m) if m.contains('?')));
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt"]), &find("a", "taken"));
        assert!(matches!(&rows[0].status, BatchRowStatus::Error(m) if m.contains("already exists")));

        // Two Ready items collapsing onto one name (case-insensitively) are both rejected.
        let rows = preview_batch_rename(dir.path(), &targets(&["b.txt", "c.txt"]), &BatchRenameSpec { find: "c".into(), replace: "B".into(), ..Default::default() });
        assert_eq!(rows[0].status, BatchRowStatus::Unchanged);
        assert!(matches!(rows[1].status, BatchRowStatus::Error(_)), "c -> B collides with unchanged b: {rows:?}");
        let upper_first = BatchRenameSpec { find: "a".into(), replace: "z".into(), ..Default::default() };
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt", "Z.txt", "b.txt"]), &upper_first);
        assert!(matches!(rows[0].status, BatchRowStatus::Error(_)), "a -> z collides with unchanged Z: {rows:?}");

        // A blocked row keeps its name, which cascades onto rows targeting that name.
        touch(dir.path(), "bba.txt", "");
        let prefix = BatchRenameSpec { prefix: "b".into(), ..Default::default() };
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt", "ba.txt"]), &prefix);
        assert_eq!(rows[0].new_name, "ba.txt");
        assert!(matches!(&rows[1].status, BatchRowStatus::Error(m) if m.contains("already exists")));
        assert!(matches!(&rows[0].status, BatchRowStatus::Error(m) if m.contains("Another item")), "{rows:?}");

        // Case-only rename is Ready (target matches its own original).
        let rows = preview_batch_rename(dir.path(), &targets(&["a.txt"]), &BatchRenameSpec { case_mode: CaseMode::Upper, keep_extension: false, ..Default::default() });
        assert_eq!(rows[0].new_name, "A.TXT");
        assert_eq!(rows[0].status, BatchRowStatus::Ready);

        // Shift chain x -> xx -> xxx -> xxxx is Ready even though targets exist on disk.
        for name in ["x.txt", "xx.txt", "xxx.txt"] {
            touch(dir.path(), name, "");
        }
        let rows = preview_batch_rename(dir.path(), &targets(&["x.txt", "xx.txt", "xxx.txt"]), &BatchRenameSpec { prefix: "x".into(), ..Default::default() });
        assert!(rows.iter().all(|r| r.status == BatchRowStatus::Ready), "{rows:?}");
    }

    #[test]
    fn test_execute_swap_shift_and_case_only() {
        let dir = TempDir::new("brn_exec");
        let d = dir.path();
        touch(d, "a.txt", "A");
        touch(d, "b.txt", "B");

        // Swap a <-> b.
        let rows = vec![manual_row("a.txt", "b.txt"), manual_row("b.txt", "a.txt")];
        let outcome = execute_batch_rename_sync(d, &rows);
        assert_eq!(outcome.error, None);
        assert_eq!(outcome.renamed_count, 2);
        assert_eq!(outcome.final_names, ["b.txt", "a.txt"]);
        assert_eq!(read(d, "a.txt"), "B");
        assert_eq!(read(d, "b.txt"), "A");
        std::fs::remove_file(d.join("a.txt")).unwrap();
        std::fs::remove_file(d.join("b.txt")).unwrap();

        // Shift chain 2 -> 1, 3 -> 2.
        touch(d, "2.txt", "two");
        touch(d, "3.txt", "three");
        let outcome = execute_batch_rename_sync(d, &[manual_row("2.txt", "1.txt"), manual_row("3.txt", "2.txt")]);
        assert_eq!(outcome.error, None);
        assert_eq!(sorted_listing(d), ["1.txt", "2.txt"]);
        assert_eq!(read(d, "1.txt"), "two");
        assert_eq!(read(d, "2.txt"), "three");

        // Prefix-driven shift chain planned by the preview: 1 -> x1 while x1 -> xx1.
        touch(d, "x1.txt", "x-one");
        let items = targets(&["1.txt", "x1.txt"]);
        let rows = preview_batch_rename(d, &items, &BatchRenameSpec { prefix: "x".into(), ..Default::default() });
        assert!(rows.iter().all(|r| r.status == BatchRowStatus::Ready), "{rows:?}");
        let outcome = execute_batch_rename_sync(d, &rows);
        assert_eq!(outcome.error, None);
        assert_eq!(outcome.final_names, ["x1.txt", "xx1.txt"]);
        assert_eq!(read(d, "x1.txt"), "two");
        assert_eq!(read(d, "xx1.txt"), "x-one");

        // Case-only rename via the async path.
        let rows = preview_batch_rename(d, &targets(&["2.txt"]), &BatchRenameSpec { case_mode: CaseMode::Upper, keep_extension: false, ..Default::default() });
        assert_eq!(rows[0].status, BatchRowStatus::Ready);
        let outcome = execute_batch_rename_async(d.to_path_buf(), rows).recv().unwrap();
        assert_eq!(outcome.error, None);
        assert_eq!(sorted_listing(d), ["2.TXT", "x1.txt", "xx1.txt"]);
    }

    #[test]
    fn test_execute_rolls_back_on_failure() {
        let dir = TempDir::new("brn_rollback");
        let d = dir.path();
        touch(d, "a.txt", "A");
        touch(d, "b.txt", "B");
        touch(d, "blocker.txt", "X");
        // Second row targets an existing unrelated file: phase two fails and everything reverts.
        let rows = vec![manual_row("a.txt", "z.txt"), manual_row("b.txt", "blocker.txt")];
        let outcome = execute_batch_rename_sync(d, &rows);
        assert_eq!(outcome.renamed_count, 0);
        assert!(outcome.error.as_deref().unwrap().contains("rolled back"), "{outcome:?}");
        assert_eq!(outcome.final_names, ["a.txt", "b.txt"]);
        assert_eq!(sorted_listing(d), ["a.txt", "b.txt", "blocker.txt"]);
        assert_eq!(read(d, "blocker.txt"), "X");
    }
}
