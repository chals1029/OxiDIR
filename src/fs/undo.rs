//! Undo/redo history for file operations.
//!
//! Undoing a creation (folder, file, copy) sends the items to the Recycle Bin, never a permanent
//! delete; redoing it restores them from the bin. Renames and moves never overwrite.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use compact_str::CompactString;
use windows::Win32::Foundation::ERROR_NOT_SAME_DEVICE;

use super::batch_rename::{execute_batch_rename_sync, move_no_replace, BatchRenameRow, BatchRowStatus};
use super::ole_drag::strip_verbatim;
use super::ops::{shell_move_blocking, shell_recycle_blocking, RECYCLE_TIME_SLACK};
use super::recycle_bin::{list_recycle_bin_sync, restore_one, RecycleItem};
use super::ComApartment;

pub const UNDO_HISTORY_MAX: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoEntry {
    Rename { dir: PathBuf, from_name: CompactString, to_name: CompactString },
    BatchRename { dir: PathBuf, pairs: Vec<(CompactString, CompactString)> },
    /// `(src, dst)` per moved item, in the order they were moved.
    Move { items: Vec<(PathBuf, PathBuf)> },
    /// `recycled_after_filetime` is set once an undo has sent the item to the Recycle Bin.
    CreateFolder { path: PathBuf, recycled_after_filetime: Option<u64> },
    CreateFile { path: PathBuf, recycled_after_filetime: Option<u64> },
    Copy { created: Vec<PathBuf>, recycled_after_filetime: Option<u64> },
    DeleteToRecycleBin { original_paths: Vec<PathBuf>, deleted_after_filetime: u64 },
}

impl UndoEntry {
    pub fn action_name(&self) -> &'static str {
        match self {
            UndoEntry::Rename { .. } => "Rename",
            UndoEntry::BatchRename { .. } => "Batch Rename",
            UndoEntry::Move { .. } => "Move",
            UndoEntry::CreateFolder { .. } => "New Folder",
            UndoEntry::CreateFile { .. } => "New File",
            UndoEntry::Copy { .. } => "Copy",
            UndoEntry::DeleteToRecycleBin { .. } => "Delete",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UndoStepOutcome {
    /// The entry to commit (`commit_undone` / `commit_redone`); paths reflect where items are now.
    pub entry: UndoEntry,
    pub action_name: &'static str,
    /// Folders to rescan.
    pub affected_dirs: Vec<PathBuf>,
    /// Folder plus item names to select afterwards.
    pub select_in_dir: Option<(PathBuf, Vec<String>)>,
    pub touched_recycle_bin: bool,
}

#[derive(Debug, Default)]
pub struct UndoStack {
    undo: VecDeque<UndoEntry>,
    redo: Vec<UndoEntry>,
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a fresh operation: clears redo and evicts the oldest entry when full.
    pub fn push(&mut self, entry: UndoEntry) {
        self.redo.clear();
        self.push_undo(entry);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn pop_for_undo(&mut self) -> Option<UndoEntry> {
        self.undo.pop_back()
    }

    pub fn pop_for_redo(&mut self) -> Option<UndoEntry> {
        self.redo.pop()
    }

    pub fn commit_undone(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
    }

    pub fn commit_redone(&mut self, entry: UndoEntry) {
        self.push_undo(entry);
    }

    pub fn restore_failed_undo(&mut self, entry: UndoEntry) {
        self.push_undo(entry);
    }

    pub fn restore_failed_redo(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
    }

    fn push_undo(&mut self, entry: UndoEntry) {
        if self.undo.len() >= UNDO_HISTORY_MAX {
            self.undo.pop_front();
        }
        self.undo.push_back(entry);
    }
}

/// Current UTC time as a Win32 FILETIME (100 ns ticks since 1601-01-01).
pub fn current_filetime_u64() -> u64 {
    const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH_AS_FILETIME + (since_epoch.as_nanos() / 100) as u64
}

pub fn run_undo_step_sync(entry: UndoEntry) -> Result<UndoStepOutcome, (UndoEntry, String)> {
    run_step(entry, Direction::Undo)
}

pub fn run_redo_step_sync(entry: UndoEntry) -> Result<UndoStepOutcome, (UndoEntry, String)> {
    run_step(entry, Direction::Redo)
}

pub fn run_undo_step_async(entry: UndoEntry) -> flume::Receiver<Result<UndoStepOutcome, (UndoEntry, String)>> {
    spawn_step(entry, Direction::Undo)
}

pub fn run_redo_step_async(entry: UndoEntry) -> flume::Receiver<Result<UndoStepOutcome, (UndoEntry, String)>> {
    spawn_step(entry, Direction::Redo)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Undo,
    Redo,
}

type StepResult = Result<UndoStepOutcome, (UndoEntry, String)>;

fn spawn_step(entry: UndoEntry, direction: Direction) -> flume::Receiver<StepResult> {
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("chalz-undo".into())
        .spawn(move || {
            let _ = tx.send(run_step(entry, direction));
        })
        .expect("failed to spawn undo thread");
    rx
}

struct Applied {
    entry: UndoEntry,
    affected_dirs: Vec<PathBuf>,
    select_in_dir: Option<(PathBuf, Vec<String>)>,
    touched_recycle_bin: bool,
}

fn run_step(entry: UndoEntry, direction: Direction) -> StepResult {
    let action_name = entry.action_name();
    let applied = match &entry {
        UndoEntry::Rename { dir, from_name, to_name } => step_rename(&entry, dir, from_name, to_name, direction),
        UndoEntry::BatchRename { dir, pairs } => step_batch_rename(&entry, dir, pairs, direction),
        UndoEntry::Move { items } => step_move(&entry, items, direction),
        UndoEntry::CreateFolder { path, recycled_after_filetime } => {
            step_created(&entry, std::slice::from_ref(path), *recycled_after_filetime, Recreate::Folder, direction)
        }
        UndoEntry::CreateFile { path, recycled_after_filetime } => {
            step_created(&entry, std::slice::from_ref(path), *recycled_after_filetime, Recreate::File, direction)
        }
        UndoEntry::Copy { created, recycled_after_filetime } => {
            step_created(&entry, created, *recycled_after_filetime, Recreate::Never, direction)
        }
        UndoEntry::DeleteToRecycleBin { original_paths, deleted_after_filetime } => match direction {
            Direction::Undo => undo_delete(original_paths, *deleted_after_filetime, &list_recycle_bin_sync()),
            Direction::Redo => redo_delete(original_paths),
        },
    };
    match applied {
        Ok(a) => Ok(UndoStepOutcome {
            entry: a.entry,
            action_name,
            affected_dirs: a.affected_dirs,
            select_in_dir: a.select_in_dir,
            touched_recycle_bin: a.touched_recycle_bin,
        }),
        Err(message) => Err((entry, message)),
    }
}

fn rename_in_dir(dir: &Path, from: &str, to: &str) -> Result<(), String> {
    if from.eq_ignore_ascii_case(to) {
        let row = BatchRenameRow {
            original_name: from.into(),
            new_name: to.into(),
            is_dir: false,
            status: BatchRowStatus::Ready,
        };
        return execute_batch_rename_sync(dir, &[row]).error.map_or(Ok(()), Err);
    }
    move_no_replace(&dir.join(from), &dir.join(to)).map_err(|e| format!("Could not rename \"{from}\" to \"{to}\": {e}"))
}

fn step_rename(entry: &UndoEntry, dir: &Path, from_name: &str, to_name: &str, direction: Direction) -> Result<Applied, String> {
    let (current, target) = match direction {
        Direction::Undo => (to_name, from_name),
        Direction::Redo => (from_name, to_name),
    };
    rename_in_dir(dir, current, target)?;
    Ok(Applied {
        entry: entry.clone(),
        affected_dirs: vec![dir.to_path_buf()],
        select_in_dir: Some((dir.to_path_buf(), vec![target.to_string()])),
        touched_recycle_bin: false,
    })
}

fn step_batch_rename(
    entry: &UndoEntry,
    dir: &Path,
    pairs: &[(CompactString, CompactString)],
    direction: Direction,
) -> Result<Applied, String> {
    let rows: Vec<BatchRenameRow> = pairs
        .iter()
        .map(|(from, to)| {
            let (current, target) = match direction {
                Direction::Undo => (to, from),
                Direction::Redo => (from, to),
            };
            BatchRenameRow {
                original_name: current.clone(),
                new_name: target.clone(),
                is_dir: false,
                status: BatchRowStatus::Ready,
            }
        })
        .collect();
    let outcome = execute_batch_rename_sync(dir, &rows);
    if let Some(error) = outcome.error {
        return Err(error);
    }
    Ok(Applied {
        entry: entry.clone(),
        affected_dirs: vec![dir.to_path_buf()],
        select_in_dir: Some((dir.to_path_buf(), outcome.final_names.iter().map(|n| n.to_string()).collect())),
        touched_recycle_bin: false,
    })
}

fn move_one(from: &Path, to: &Path, com: &mut Option<ComApartment>) -> Result<(), String> {
    match move_no_replace(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE.0 as i32) => {
            // The shell move auto-renames on collision, so refuse an occupied target up front.
            if std::fs::symlink_metadata(to).is_ok() {
                return Err(format!("An item named \"{}\" already exists", to.display()));
            }
            let parent = to.parent().ok_or_else(|| format!("{}: no parent folder", to.display()))?;
            let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            com.get_or_insert_with(ComApartment::sta);
            shell_move_blocking(from, parent, &name)
        }
        Err(e) => Err(format!("Could not move \"{}\" to \"{}\": {e}", from.display(), to.display())),
    }
}

/// Moves each `(from, to)` in order; on failure, moves completed ones back in reverse.
fn move_all(pairs: &[(&Path, &Path)]) -> Result<(), String> {
    let mut com = None;
    for (done, (from, to)) in pairs.iter().enumerate() {
        if let Err(mut error) = move_one(from, to, &mut com) {
            let stuck: Vec<String> = pairs[..done]
                .iter()
                .rev()
                .filter(|(f, t)| move_one(t, f, &mut com).is_err())
                .map(|(_, t)| t.display().to_string())
                .collect();
            if stuck.is_empty() {
                error.push_str("; all changes were rolled back");
            } else {
                error.push_str(&format!("; rollback incomplete, check: {}", stuck.join(", ")));
            }
            return Err(error);
        }
    }
    Ok(())
}

fn step_move(entry: &UndoEntry, items: &[(PathBuf, PathBuf)], direction: Direction) -> Result<Applied, String> {
    let pairs: Vec<(&Path, &Path)> = match direction {
        Direction::Undo => items.iter().rev().map(|(src, dst)| (dst.as_path(), src.as_path())).collect(),
        Direction::Redo => items.iter().map(|(src, dst)| (src.as_path(), dst.as_path())).collect(),
    };
    move_all(&pairs)?;
    let landed: Vec<PathBuf> = match direction {
        Direction::Undo => items.iter().map(|(src, _)| src.clone()).collect(),
        Direction::Redo => items.iter().map(|(_, dst)| dst.clone()).collect(),
    };
    Ok(Applied {
        entry: entry.clone(),
        affected_dirs: parent_dirs(items.iter().flat_map(|(s, d)| [s.as_path(), d.as_path()])),
        select_in_dir: selection(&landed),
        touched_recycle_bin: false,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recreate {
    Folder,
    File,
    Never,
}

fn with_created_paths(entry: &UndoEntry, paths: Vec<PathBuf>, recycled_after_filetime: Option<u64>) -> UndoEntry {
    match entry {
        UndoEntry::CreateFolder { .. } => UndoEntry::CreateFolder {
            path: paths.into_iter().next().unwrap_or_default(),
            recycled_after_filetime,
        },
        UndoEntry::CreateFile { .. } => UndoEntry::CreateFile {
            path: paths.into_iter().next().unwrap_or_default(),
            recycled_after_filetime,
        },
        _ => UndoEntry::Copy { created: paths, recycled_after_filetime },
    }
}

fn step_created(
    entry: &UndoEntry,
    paths: &[PathBuf],
    recycled_after_filetime: Option<u64>,
    recreate: Recreate,
    direction: Direction,
) -> Result<Applied, String> {
    match direction {
        Direction::Undo => {
            let existing: Vec<PathBuf> = paths.iter().filter(|p| std::fs::symlink_metadata(p).is_ok()).cloned().collect();
            if existing.is_empty() {
                return Err(format!("{} no longer exists", describe(paths)));
            }
            let after = recycle_now(&existing)?;
            Ok(Applied {
                entry: with_created_paths(entry, existing.clone(), Some(after)),
                affected_dirs: parent_dirs(existing.iter().map(PathBuf::as_path)),
                select_in_dir: None,
                touched_recycle_bin: true,
            })
        }
        Direction::Redo => {
            let bin = match recycled_after_filetime {
                Some(_) => list_recycle_bin_sync(),
                None => Vec::new(),
            };
            let matches = match_recycled(&bin, paths, recycled_after_filetime.unwrap_or(u64::MAX));
            if recreate == Recreate::Never {
                if let Some(missing) = paths.iter().zip(&matches).find(|(_, m)| m.is_none()) {
                    return Err(format!("\"{}\" is no longer in the Recycle Bin", missing.0.display()));
                }
            }
            let mut com = None;
            let mut restored = Vec::with_capacity(paths.len());
            for (path, matched) in paths.iter().zip(&matches) {
                let landed = match matched {
                    Some(ix) => restore_one(&bin[*ix], &mut com)?,
                    None => {
                        recreate_empty(path, recreate)?;
                        path.clone()
                    }
                };
                restored.push(landed);
            }
            Ok(Applied {
                entry: with_created_paths(entry, restored.clone(), None),
                affected_dirs: parent_dirs(restored.iter().map(PathBuf::as_path)),
                select_in_dir: selection(&restored),
                touched_recycle_bin: matches.iter().any(Option::is_some),
            })
        }
    }
}

fn recreate_empty(path: &Path, recreate: Recreate) -> Result<(), String> {
    let result = match recreate {
        Recreate::Folder => std::fs::create_dir(path),
        Recreate::File => std::fs::File::create_new(path).map(drop),
        Recreate::Never => return Err(format!("\"{}\" is no longer in the Recycle Bin", path.display())),
    };
    result.map_err(|e| format!("{}: {e}", path.display()))
}

/// Recycles `paths` and returns the FILETIME their bin entries will be stamped at or after.
fn recycle_now(paths: &[PathBuf]) -> Result<u64, String> {
    let after = current_filetime_u64().saturating_sub(RECYCLE_TIME_SLACK);
    let _com = ComApartment::sta();
    shell_recycle_blocking(paths)?;
    Ok(after)
}

fn undo_delete(original_paths: &[PathBuf], deleted_after_filetime: u64, bin: &[RecycleItem]) -> Result<Applied, String> {
    let matches = match_recycled(bin, original_paths, deleted_after_filetime);
    if let Some((missing, _)) = original_paths.iter().zip(&matches).find(|(_, m)| m.is_none()) {
        return Err(format!("\"{}\" is no longer in the Recycle Bin", missing.display()));
    }
    let mut com = None;
    let mut restored = Vec::with_capacity(original_paths.len());
    for ix in matches.into_iter().flatten() {
        restored.push(restore_one(&bin[ix], &mut com)?);
    }
    Ok(Applied {
        entry: UndoEntry::DeleteToRecycleBin {
            original_paths: restored.clone(),
            deleted_after_filetime,
        },
        affected_dirs: parent_dirs(restored.iter().map(PathBuf::as_path)),
        select_in_dir: selection(&restored),
        touched_recycle_bin: true,
    })
}

fn redo_delete(original_paths: &[PathBuf]) -> Result<Applied, String> {
    let existing: Vec<PathBuf> = original_paths.iter().filter(|p| std::fs::symlink_metadata(p).is_ok()).cloned().collect();
    if existing.is_empty() {
        return Err(format!("{} no longer exists", describe(original_paths)));
    }
    let after = recycle_now(&existing)?;
    Ok(Applied {
        affected_dirs: parent_dirs(existing.iter().map(PathBuf::as_path)),
        entry: UndoEntry::DeleteToRecycleBin {
            original_paths: existing,
            deleted_after_filetime: after,
        },
        select_in_dir: None,
        touched_recycle_bin: true,
    })
}

fn fold_path(path: &Path) -> String {
    let lowered = strip_verbatim(path).to_string_lossy().to_lowercase();
    lowered.trim_end_matches('\\').to_string()
}

/// For each path, the index of the newest bin item originally at that path (case-insensitive)
/// deleted at or after `after_filetime`. Each bin item is matched at most once.
fn match_recycled(bin: &[RecycleItem], paths: &[PathBuf], after_filetime: u64) -> Vec<Option<usize>> {
    let mut newest_first: Vec<usize> = (0..bin.len()).collect();
    newest_first.sort_by(|&a, &b| bin[b].deleted_filetime.cmp(&bin[a].deleted_filetime));
    let mut used: HashSet<&Path> = HashSet::new();
    paths
        .iter()
        .map(|path| {
            let wanted = fold_path(path);
            let ix = newest_first.iter().copied().find(|&ix| {
                let item = &bin[ix];
                item.deleted_filetime >= after_filetime
                    && !used.contains(item.meta_path.as_path())
                    && fold_path(&item.original_path) == wanted
            })?;
            used.insert(bin[ix].meta_path.as_path());
            Some(ix)
        })
        .collect()
}

fn describe(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!("\"{}\"", one.display()),
        _ => format!("None of the {} items", paths.len()),
    }
}

fn parent_dirs<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter_map(Path::parent)
        .filter(|p| seen.insert(fold_path(p)))
        .map(Path::to_path_buf)
        .collect()
}

fn selection(paths: &[PathBuf]) -> Option<(PathBuf, Vec<String>)> {
    let dir = paths.first()?.parent()?.to_path_buf();
    let names = paths
        .iter()
        .filter(|p| p.parent() == Some(dir.as_path()))
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    Some((dir, names))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;
    use crate::fs::IconCategory;

    fn rename(n: usize) -> UndoEntry {
        UndoEntry::Rename {
            dir: PathBuf::from(r"C:\x"),
            from_name: format!("{n}.txt").into(),
            to_name: format!("{n}b.txt").into(),
        }
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn test_undo_stack_cap_32_and_redo_clear_on_push() {
        let mut stack = UndoStack::new();
        assert!(!stack.can_undo() && !stack.can_redo());
        for n in 0..40 {
            stack.push(rename(n));
        }
        assert_eq!(stack.undo.len(), UNDO_HISTORY_MAX);
        assert_eq!(stack.undo.front(), Some(&rename(8)), "oldest entries are evicted first");

        let top = stack.pop_for_undo().unwrap();
        assert_eq!(top, rename(39));
        stack.commit_undone(top);
        assert!(stack.can_redo());
        let redo = stack.pop_for_redo().unwrap();
        stack.commit_redone(redo);
        assert_eq!(stack.undo.len(), UNDO_HISTORY_MAX);
        assert!(!stack.can_redo());

        let top = stack.pop_for_undo().unwrap();
        stack.commit_undone(top);
        stack.push(rename(100));
        assert!(!stack.can_redo(), "a fresh operation clears redo");
        assert_eq!(stack.undo.len(), UNDO_HISTORY_MAX);
        assert_eq!(stack.undo.back(), Some(&rename(100)));

        let failed = stack.pop_for_undo().unwrap();
        stack.restore_failed_undo(failed.clone());
        assert_eq!(stack.undo.back(), Some(&failed));
        stack.restore_failed_redo(rename(7));
        assert_eq!(stack.pop_for_redo(), Some(rename(7)));

        assert_eq!(UndoEntry::Copy { created: vec![], recycled_after_filetime: None }.action_name(), "Copy");
        assert_eq!(rename(0).action_name(), "Rename");
    }

    #[test]
    fn test_undo_redo_rename_and_case_only() {
        let tmp = TempDir::new("undo_rename");
        let d = tmp.path();
        std::fs::write(d.join("b.txt"), "A").unwrap();
        let entry = UndoEntry::Rename { dir: d.to_path_buf(), from_name: "a.txt".into(), to_name: "b.txt".into() };

        let outcome = run_undo_step_sync(entry.clone()).unwrap();
        assert_eq!(listing(d), ["a.txt"]);
        assert_eq!(outcome.select_in_dir, Some((d.to_path_buf(), vec!["a.txt".to_string()])));
        assert_eq!(outcome.affected_dirs, [d.to_path_buf()]);
        assert!(!outcome.touched_recycle_bin);
        run_redo_step_sync(outcome.entry).unwrap();
        assert_eq!(listing(d), ["b.txt"]);

        // An occupied target is never overwritten.
        std::fs::write(d.join("a.txt"), "blocker").unwrap();
        let (returned, message) = run_undo_step_sync(entry.clone()).unwrap_err();
        assert_eq!(returned, entry);
        assert!(!message.is_empty());
        assert_eq!(read(&d.join("a.txt")), "blocker");
        assert_eq!(read(&d.join("b.txt")), "A");
        std::fs::remove_file(d.join("a.txt")).unwrap();
        std::fs::remove_file(d.join("b.txt")).unwrap();

        std::fs::write(d.join("Note.txt"), "N").unwrap();
        let case_only = UndoEntry::Rename { dir: d.to_path_buf(), from_name: "note.txt".into(), to_name: "Note.txt".into() };
        let outcome = run_undo_step_async(case_only).recv().unwrap().unwrap();
        assert_eq!(listing(d), ["note.txt"]);
        run_redo_step_async(outcome.entry).recv().unwrap().unwrap();
        assert_eq!(listing(d), ["Note.txt"]);
        assert_eq!(read(&d.join("Note.txt")), "N");
    }

    #[test]
    fn test_undo_redo_batch_rename_swap_and_chain() {
        let tmp = TempDir::new("undo_batch");
        let d = tmp.path();
        // State after a batch swap a <-> b.
        std::fs::write(d.join("a.txt"), "B").unwrap();
        std::fs::write(d.join("b.txt"), "A").unwrap();
        let swap = UndoEntry::BatchRename {
            dir: d.to_path_buf(),
            pairs: vec![("a.txt".into(), "b.txt".into()), ("b.txt".into(), "a.txt".into())],
        };
        let outcome = run_undo_step_sync(swap).unwrap();
        assert_eq!(read(&d.join("a.txt")), "A");
        assert_eq!(read(&d.join("b.txt")), "B");
        assert_eq!(outcome.action_name, "Batch Rename");
        run_redo_step_sync(outcome.entry).unwrap();
        assert_eq!(read(&d.join("a.txt")), "B");
        std::fs::remove_file(d.join("a.txt")).unwrap();
        std::fs::remove_file(d.join("b.txt")).unwrap();

        // State after the shift chain 2 -> 1, 3 -> 2.
        std::fs::write(d.join("1.txt"), "two").unwrap();
        std::fs::write(d.join("2.txt"), "three").unwrap();
        let chain = UndoEntry::BatchRename {
            dir: d.to_path_buf(),
            pairs: vec![("2.txt".into(), "1.txt".into()), ("3.txt".into(), "2.txt".into())],
        };
        let outcome = run_undo_step_sync(chain).unwrap();
        assert_eq!(listing(d), ["2.txt", "3.txt"]);
        assert_eq!(read(&d.join("2.txt")), "two");
        assert_eq!(read(&d.join("3.txt")), "three");
        assert_eq!(outcome.select_in_dir.unwrap().1, ["2.txt", "3.txt"]);
        run_redo_step_sync(outcome.entry).unwrap();
        assert_eq!(listing(d), ["1.txt", "2.txt"]);
        assert_eq!(read(&d.join("1.txt")), "two");
    }

    #[test]
    fn test_undo_redo_move_multi_items() {
        let tmp = TempDir::new("undo_move");
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(dst.join("sub")).unwrap();
        std::fs::write(dst.join("a.txt"), "a").unwrap();
        std::fs::write(dst.join("b.txt"), "b").unwrap();
        std::fs::write(dst.join("sub").join("inner.txt"), "inner").unwrap();
        let entry = UndoEntry::Move {
            items: ["a.txt", "b.txt", "sub"].iter().map(|n| (src.join(n), dst.join(n))).collect(),
        };

        let outcome = run_undo_step_sync(entry.clone()).unwrap();
        assert_eq!(listing(&src), ["a.txt", "b.txt", "sub"]);
        assert!(listing(&dst).is_empty());
        assert_eq!(read(&src.join("sub").join("inner.txt")), "inner");
        assert_eq!(outcome.affected_dirs, [src.clone(), dst.clone()]);
        assert_eq!(outcome.select_in_dir, Some((src.clone(), vec!["a.txt".into(), "b.txt".into(), "sub".into()])));

        let outcome = run_redo_step_sync(outcome.entry).unwrap();
        assert_eq!(listing(&dst), ["a.txt", "b.txt", "sub"]);
        assert!(listing(&src).is_empty());
        assert_eq!(outcome.select_in_dir.unwrap().0, dst);

        // A blocker at one source fails the undo and rolls back the items already moved.
        std::fs::write(src.join("a.txt"), "blocker").unwrap();
        let (returned, message) = run_undo_step_sync(entry.clone()).unwrap_err();
        assert_eq!(returned, entry);
        assert!(message.contains("rolled back"), "{message}");
        assert_eq!(listing(&dst), ["a.txt", "b.txt", "sub"]);
        assert_eq!(listing(&src), ["a.txt"]);
        assert_eq!(read(&src.join("a.txt")), "blocker");
    }

    fn binned(bin: &Path, suffix: &str, original_path: PathBuf, deleted_filetime: u64) -> RecycleItem {
        let data_path = bin.join(format!("$R{suffix}"));
        let meta_path = bin.join(format!("$I{suffix}"));
        std::fs::write(&data_path, suffix).unwrap();
        std::fs::write(&meta_path, b"meta").unwrap();
        RecycleItem {
            id: 0,
            original_name: CompactString::from(original_path.file_name().unwrap().to_string_lossy()),
            original_dir: CompactString::from(original_path.parent().unwrap().to_string_lossy()),
            original_path,
            data_path,
            meta_path,
            size: 0,
            deleted_filetime,
            is_dir: false,
            category: IconCategory::default(),
        }
    }

    #[test]
    fn test_undo_delete_matches_newest_unused_bin_items() {
        let tmp = TempDir::new("undo_delete");
        let bin = tmp.path().join("bin");
        let home = tmp.path().join("home");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let report = home.join("Report.txt");
        let items = vec![
            binned(&bin, "OLD.txt", report.clone(), 100),
            binned(&bin, "NEW.txt", home.join("REPORT.TXT"), 300),
            binned(&bin, "MID.txt", report.clone(), 200),
            binned(&bin, "OTHER.txt", home.join("other.txt"), 300),
        ];

        assert_eq!(match_recycled(&items, &[report.clone()], 150), [Some(1)]);
        assert_eq!(match_recycled(&items, &[report.clone(), report.clone(), report.clone()], 150), [Some(1), Some(2), None]);
        let verbatim = PathBuf::from(format!(r"\\?\{}", report.display()));
        assert_eq!(match_recycled(&items, &[verbatim], 0), [Some(1)]);
        assert_eq!(match_recycled(&items, &[home.join("missing.txt")], 0), [None]);

        let err = undo_delete(&[report.clone(), home.join("other.txt"), home.join("missing.txt")], 150, &items)
            .err()
            .unwrap();
        assert!(err.contains("missing.txt"), "{err}");
        assert!(items.iter().all(|i| i.data_path.exists()), "nothing is restored when any item is missing");

        let applied = undo_delete(&[report.clone(), home.join("other.txt")], 150, &items).ok().unwrap();
        assert_eq!(listing(&home), ["REPORT.TXT", "other.txt"]);
        assert_eq!(read(&report), "NEW.txt");
        assert!(applied.touched_recycle_bin);
        assert_eq!(
            applied.entry,
            UndoEntry::DeleteToRecycleBin { original_paths: vec![home.join("REPORT.TXT"), home.join("other.txt")], deleted_after_filetime: 150 }
        );
        assert!(items[0].data_path.exists() && items[2].data_path.exists(), "older entries stay in the bin");
    }

    /// Round-trips through the real Recycle Bin; restores and removes its temp file.
    #[test]
    #[ignore]
    fn test_create_file_undo_redo_through_real_recycle_bin() {
        let tmp = TempDir::new("undo_real_bin");
        let path = tmp.path().join("chalz-undo-probe.txt");
        std::fs::write(&path, "probe").unwrap();
        let entry = UndoEntry::CreateFile { path: path.clone(), recycled_after_filetime: None };

        let outcome = run_undo_step_sync(entry).unwrap();
        assert!(!path.exists());
        assert!(matches!(outcome.entry, UndoEntry::CreateFile { recycled_after_filetime: Some(_), .. }));
        let outcome = run_redo_step_sync(outcome.entry).unwrap();
        assert!(outcome.touched_recycle_bin);
        assert_eq!(read(&path), "probe");
        assert_eq!(outcome.entry, UndoEntry::CreateFile { path, recycled_after_filetime: None });
    }
}
