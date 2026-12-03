//! Bounded, thread-safe LRU cache of directory listings for instant back/forward navigation.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use super::FileEntry;

pub const DIR_CACHE_CAPACITY: usize = 16;

/// Case-insensitive cache key: strips `\\?\` / `\\?\UNC\`, uses `\` separators, drops trailing
/// separators (except on drive roots like `c:\`) and lowercases.
pub fn normalize_cache_key(path: &Path) -> String {
    let raw = path.as_os_str().to_string_lossy();
    let raw = raw.replace('/', "\\");
    let mut key = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw
    };
    while key.ends_with('\\') && key.len() > 2 && !is_drive_root(&key) {
        key.pop();
    }
    key.to_lowercase()
}

fn is_drive_root(key: &str) -> bool {
    let b = key.as_bytes();
    b.len() == 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

#[derive(Debug)]
struct LruState {
    capacity: usize,
    /// Least recently used at the front.
    entries: VecDeque<(String, Arc<Vec<FileEntry>>)>,
}

#[derive(Debug, Clone)]
pub struct DirCache {
    state: Arc<Mutex<LruState>>,
}

impl Default for DirCache {
    fn default() -> Self {
        Self::new(DIR_CACHE_CAPACITY)
    }
}

impl DirCache {
    pub fn new(capacity: usize) -> Self {
        DirCache {
            state: Arc::new(Mutex::new(LruState {
                capacity,
                entries: VecDeque::with_capacity(capacity + 1),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, LruState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns the cached listing and marks it most recently used.
    pub fn get(&self, path: &Path) -> Option<Arc<Vec<FileEntry>>> {
        let key = normalize_cache_key(path);
        let mut state = self.lock();
        let pos = state.entries.iter().position(|(k, _)| *k == key)?;
        let entry = state.entries.remove(pos)?;
        let listing = entry.1.clone();
        state.entries.push_back(entry);
        Some(listing)
    }

    /// Inserts (or replaces) a listing as most recently used, evicting the oldest beyond capacity.
    pub fn insert(&self, path: &Path, entries: Arc<Vec<FileEntry>>) {
        let key = normalize_cache_key(path);
        let mut state = self.lock();
        state.entries.retain(|(k, _)| *k != key);
        state.entries.push_back((key, entries));
        while state.entries.len() > state.capacity {
            state.entries.pop_front();
        }
    }

    pub fn invalidate(&self, path: &Path) -> bool {
        let key = normalize_cache_key(path);
        let mut state = self.lock();
        let before = state.entries.len();
        state.entries.retain(|(k, _)| *k != key);
        state.entries.len() != before
    }

    /// Removes `root` and every cached descendant; returns how many listings were dropped.
    pub fn invalidate_tree(&self, root: &Path) -> usize {
        let key = normalize_cache_key(root);
        let prefix = if key.ends_with('\\') { key.clone() } else { format!("{key}\\") };
        let mut state = self.lock();
        let before = state.entries.len();
        state.entries.retain(|(k, _)| *k != key && !k.starts_with(&prefix));
        before - state.entries.len()
    }

    pub fn clear(&self) {
        self.lock().entries.clear();
    }

    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn listing(n: usize) -> Arc<Vec<FileEntry>> {
        Arc::new(
            (0..n)
                .map(|i| FileEntry::from_win32(format!("f{i}.txt").into(), 0, i as u64, 0))
                .collect(),
        )
    }

    #[test]
    fn test_cache_key_normalization() {
        assert_eq!(normalize_cache_key(Path::new(r"C:\Users\Me\")), r"c:\users\me");
        assert_eq!(normalize_cache_key(Path::new("C:/Users/Me")), r"c:\users\me");
        assert_eq!(normalize_cache_key(Path::new(r"\\?\C:\Data\\")), r"c:\data");
        assert_eq!(normalize_cache_key(Path::new(r"\\?\UNC\Server\Share\Dir")), r"\\server\share\dir");
        assert_eq!(normalize_cache_key(Path::new(r"\\Server\Share\")), r"\\server\share");
        assert_eq!(normalize_cache_key(Path::new(r"C:\")), r"c:\");
        assert_eq!(normalize_cache_key(Path::new(r"\\?\D:\")), r"d:\");
    }

    #[test]
    fn test_cache_lru_eviction_and_promotion() {
        let cache = DirCache::default();
        assert!(cache.is_empty());
        let path = |i: usize| PathBuf::from(format!(r"C:\dir{i}"));
        for i in 0..DIR_CACHE_CAPACITY {
            cache.insert(&path(i), listing(i));
        }
        assert_eq!(cache.len(), DIR_CACHE_CAPACITY);

        // Promote dir0 to MRU, so dir1 becomes the eviction victim.
        let hit = cache.get(Path::new(r"c:/DIR0/")).expect("case/separator-insensitive hit");
        assert_eq!(hit.len(), 0);
        cache.insert(&path(100), listing(3));
        assert_eq!(cache.len(), DIR_CACHE_CAPACITY);
        assert!(cache.get(&path(1)).is_none(), "LRU entry must be evicted");
        assert!(cache.get(&path(0)).is_some());
        assert_eq!(cache.get(&path(100)).unwrap().len(), 3);

        // Re-inserting an existing key replaces it without growing.
        cache.insert(&path(100), listing(5));
        assert_eq!(cache.len(), DIR_CACHE_CAPACITY);
        assert_eq!(cache.get(&path(100)).unwrap().len(), 5);

        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn test_cache_invalidate_and_tree() {
        let cache = DirCache::new(8);
        for p in [r"C:\proj", r"C:\proj\src", r"C:\proj\src\fs", r"C:\project2", r"D:\proj"] {
            cache.insert(Path::new(p), listing(1));
        }
        assert!(cache.invalidate(Path::new(r"d:\PROJ\")));
        assert!(!cache.invalidate(Path::new(r"d:\proj")));
        assert_eq!(cache.invalidate_tree(Path::new(r"C:\Proj")), 3);
        assert_eq!(cache.len(), 1, "sibling with shared prefix must survive");
        assert!(cache.get(Path::new(r"C:\project2")).is_some());

        cache.insert(Path::new(r"C:\a"), listing(1));
        assert_eq!(cache.invalidate_tree(Path::new(r"C:\")), 2);
        assert!(cache.is_empty());
    }
}
