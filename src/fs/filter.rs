//! Zero-clone filtering and sorting over `&[FileEntry]`, producing index lists.

use std::cmp::Ordering;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use compact_str::CompactString;

use super::{extension_labels_snapshot, FileEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SortColumn {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SortOrder {
    #[default]
    Asc,
    Desc,
}

impl SortOrder {
    pub fn toggled(self) -> Self {
        match self {
            SortOrder::Asc => SortOrder::Desc,
            SortOrder::Desc => SortOrder::Asc,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilterSortSpec {
    /// Case-insensitive substring filter on the name; empty = no filter.
    pub query: CompactString,
    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub show_hidden: bool,
}

const CANCEL_CHECK_INTERVAL: usize = 4096;

/// Above this many keys per group, sorting fans out over a bounded scoped-thread merge sort.
pub const PARALLEL_SORT_THRESHOLD: usize = 20_000;
const PARALLEL_SORT_LEAF: usize = 8_192;

/// Returns indices into `entries` (folders first, always), or `None` if cancelled via
/// `cancel_check = Some((generation_counter, expected_generation))`.
pub fn filter_and_sort(
    entries: &[FileEntry],
    spec: &FilterSortSpec,
    cancel_check: Option<(&AtomicU64, u64)>,
) -> Option<Vec<u32>> {
    filter_and_sort_with_threshold(entries, spec, cancel_check, PARALLEL_SORT_THRESHOLD)
}

fn filter_and_sort_with_threshold(
    entries: &[FileEntry],
    spec: &FilterSortSpec,
    cancel_check: Option<(&AtomicU64, u64)>,
    parallel_threshold: usize,
) -> Option<Vec<u32>> {
    let is_cancelled =
        || cancel_check.is_some_and(|(g, want)| g.load(AtomicOrdering::Relaxed) != want);

    let matcher = Matcher::new(spec.query.trim());
    let type_ranks = if spec.sort_col == SortColumn::Type {
        build_type_ranks()
    } else {
        Vec::new()
    };
    // Direction is folded into the keys (bitwise NOT reverses unsigned order), so the sort
    // itself is a plain derived-`Ord` comparison.
    let desc = spec.sort_order == SortOrder::Desc;
    let name_desc = desc && spec.sort_col == SortColumn::Name;

    let mut dirs: Vec<SortKey> = Vec::new();
    let mut files: Vec<SortKey> = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        if i % CANCEL_CHECK_INTERVAL == 0 && i != 0 && is_cancelled() {
            return None;
        }
        if (!spec.show_hidden && e.is_hidden()) || !matcher.matches(&e.name) {
            continue;
        }
        let primary = match spec.sort_col {
            SortColumn::Name => 0,
            SortColumn::Modified => e.modified_filetime,
            SortColumn::Size => e.size,
            SortColumn::Type => type_ranks.get(e.ext_id as usize).copied().unwrap_or(u32::MAX) as u64,
        };
        let name = name_prefix_key(e.name.as_bytes());
        let key = SortKey {
            primary: if desc { !primary } else { primary },
            name: if name_desc { !name } else { name },
            idx: i as u32,
        };
        if e.is_dir() {
            dirs.push(key);
        } else {
            files.push(key);
        }
    }

    let mut out: Vec<u32> = Vec::with_capacity(dirs.len() + files.len());
    for mut keys in [dirs, files] {
        if is_cancelled() {
            return None;
        }
        if keys.len() <= parallel_threshold {
            keys.sort_unstable();
        } else {
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            let max_depth = if threads >= 8 { 3 } else { 2 };
            parallel_merge_sort(&mut keys, max_depth, &is_cancelled)?;
        }
        resolve_prefix_ties(entries, &mut keys, name_desc);
        out.extend(keys.iter().map(|k| k.idx));
    }
    if is_cancelled() {
        return None;
    }
    Some(out)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SortKey {
    primary: u64,
    name: u128,
    idx: u32,
}

/// Splits into at most `2^depth` scoped-thread leaves. Keys are unique (`idx`), so the result is
/// identical to `sort_unstable`. Returns `None` if cancelled.
fn parallel_merge_sort(keys: &mut [SortKey], depth: u32, is_cancelled: &(dyn Fn() -> bool + Sync)) -> Option<()> {
    if depth == 0 || keys.len() < PARALLEL_SORT_LEAF {
        keys.sort_unstable();
        return Some(());
    }
    let mid = keys.len() / 2;
    let (left, right) = keys.split_at_mut(mid);
    let (l, r) = std::thread::scope(|s| {
        let handle = s.spawn(|| parallel_merge_sort(left, depth - 1, is_cancelled));
        let r = parallel_merge_sort(right, depth - 1, is_cancelled);
        (handle.join().ok().flatten(), r)
    });
    l?;
    r?;
    if is_cancelled() {
        return None;
    }
    let mut merged = Vec::with_capacity(keys.len());
    let (left, right) = keys.split_at(mid);
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if left[i] <= right[j] {
            merged.push(left[i]);
            i += 1;
        } else {
            merged.push(right[j]);
            j += 1;
        }
    }
    merged.extend_from_slice(&left[i..]);
    merged.extend_from_slice(&right[j..]);
    keys.copy_from_slice(&merged);
    if is_cancelled() {
        return None;
    }
    Some(())
}

/// Re-sorts runs whose `(primary, name-prefix)` are identical using the full name comparison.
fn resolve_prefix_ties(entries: &[FileEntry], keys: &mut [SortKey], name_desc: bool) {
    let mut start = 0;
    while start < keys.len() {
        let mut end = start + 1;
        while end < keys.len() && keys[end].primary == keys[start].primary && keys[end].name == keys[start].name {
            end += 1;
        }
        if end - start > 1 {
            keys[start..end].sort_unstable_by(|a, b| {
                let ord = compare_names(entries[a.idx as usize].name.as_bytes(), entries[b.idx as usize].name.as_bytes());
                if name_desc {
                    ord.reverse()
                } else {
                    ord
                }
            });
        }
        start = end;
    }
}

/// 16-byte big-endian prefix encoding whose byte order agrees with `compare_names` wherever two
/// keys differ (equal keys fall back to the full comparison). Non-digits are ASCII-lowercased;
/// each digit run becomes `'0'` marker, significant-digit count, significant digits, zero count.
pub(crate) fn name_prefix_key(name: &[u8]) -> u128 {
    let mut key = [0u8; 16];
    let mut k = 0;
    let mut i = 0;
    let mut push = |b: u8, k: &mut usize| {
        if *k < key.len() {
            key[*k] = b;
            *k += 1;
        }
    };
    while i < name.len() && k < 16 {
        let c = name[i];
        if c.is_ascii_digit() {
            let start = i;
            while i < name.len() && name[i] == b'0' {
                i += 1;
            }
            let sig_start = i;
            while i < name.len() && name[i].is_ascii_digit() {
                i += 1;
            }
            push(b'0', &mut k);
            push((i - sig_start).min(255) as u8, &mut k);
            for &d in &name[sig_start..i] {
                push(d, &mut k);
            }
            push((sig_start - start).min(255) as u8, &mut k);
        } else {
            push(c.to_ascii_lowercase(), &mut k);
            i += 1;
        }
    }
    u128::from_be_bytes(key)
}

/// Explorer-like natural order: ASCII case-insensitive, digit runs compared numerically,
/// raw bytes as the final tie-break so the order is total and deterministic.
pub fn compare_names(a: &[u8], b: &[u8]) -> Ordering {
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        let ca = a[i];
        let cb = b[j];
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let zi = i;
            while i < a.len() && a[i] == b'0' {
                i += 1;
            }
            let zj = j;
            while j < b.len() && b[j] == b'0' {
                j += 1;
            }
            let ni = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let nj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let ord = (i - ni)
                .cmp(&(j - nj))
                .then_with(|| a[ni..i].cmp(&b[nj..j]))
                .then_with(|| (ni - zi).cmp(&(nj - zj)));
            if ord != Ordering::Equal {
                return ord;
            }
            continue;
        }
        if ca != cb {
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            if la != lb {
                return la.cmp(&lb);
            }
        }
        i += 1;
        j += 1;
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| a.cmp(b))
}

fn build_type_ranks() -> Vec<u32> {
    let labels = extension_labels_snapshot();
    let mut order: Vec<u32> = (0..labels.len() as u32).collect();
    order.sort_unstable_by(|&a, &b| {
        compare_names(labels[a as usize].as_bytes(), labels[b as usize].as_bytes()).then(a.cmp(&b))
    });
    let mut ranks = vec![0u32; labels.len()];
    for (rank, id) in order.into_iter().enumerate() {
        ranks[id as usize] = rank as u32;
    }
    ranks
}

enum Matcher {
    All,
    Ascii(Vec<u8>),
    Unicode(String),
}

impl Matcher {
    fn new(query: &str) -> Self {
        if query.is_empty() {
            Matcher::All
        } else if query.is_ascii() {
            Matcher::Ascii(query.bytes().map(|b| b.to_ascii_lowercase()).collect())
        } else {
            Matcher::Unicode(query.to_lowercase())
        }
    }

    #[inline]
    fn matches(&self, name: &str) -> bool {
        match self {
            Matcher::All => true,
            Matcher::Ascii(needle) => contains_ascii_ci(name.as_bytes(), needle),
            Matcher::Unicode(needle) => name.to_lowercase().contains(needle.as_str()),
        }
    }
}

/// `needle` must already be ASCII-lowercase.
#[inline]
fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.len() > haystack.len() {
        return false;
    }
    let first = needle[0];
    let last_start = haystack.len() - needle.len();
    let mut i = 0;
    while i <= last_start {
        if haystack[i].to_ascii_lowercase() == first
            && haystack[i + 1..i + needle.len()]
                .iter()
                .zip(&needle[1..])
                .all(|(h, n)| h.to_ascii_lowercase() == *n)
        {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const EXTS: [&str; 6] = ["txt", "rs", "png", "md", "zip", "json"];

    fn synthetic_entries(count: usize) -> Vec<FileEntry> {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        (0..count)
            .map(|i| {
                let r = next();
                let ext = EXTS[(r % EXTS.len() as u64) as usize];
                let attrs = if i % 25 == 0 { 0x10 } else { 0 };
                // Long shared prefixes force the full-name tie-break path.
                let name = format!("shared_long_prefix_name_{}_{i}.{ext}", r % 97);
                FileEntry::from_win32(name.into(), attrs, (r >> 8) % 5_000, (r >> 16) % 1_000)
            })
            .collect()
    }

    #[test]
    fn test_parallel_sort_matches_sequential_50k() {
        let entries = synthetic_entries(50_000);
        for sort_col in [SortColumn::Name, SortColumn::Modified, SortColumn::Size, SortColumn::Type] {
            for sort_order in [SortOrder::Asc, SortOrder::Desc] {
                let spec = FilterSortSpec { sort_col, sort_order, show_hidden: true, ..Default::default() };
                let parallel = filter_and_sort(&entries, &spec, None).unwrap();
                let sequential = filter_and_sort_with_threshold(&entries, &spec, None, usize::MAX).unwrap();
                assert_eq!(parallel.len(), entries.len());
                assert_eq!(parallel, sequential, "{sort_col:?} {sort_order:?}");
            }
        }
    }

    #[test]
    fn test_parallel_sort_cancel_returns_none() {
        let entries = synthetic_entries(50_000);
        let mut keys: Vec<SortKey> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| SortKey { primary: e.size, name: name_prefix_key(e.name.as_bytes()), idx: i as u32 })
            .collect();
        let calls = AtomicUsize::new(0);
        let cancel_after_first_merge = || calls.fetch_add(1, AtomicOrdering::Relaxed) >= 1;
        assert!(parallel_merge_sort(&mut keys, 2, &cancel_after_first_merge).is_none());

        let generation = AtomicU64::new(7);
        let spec = FilterSortSpec { show_hidden: true, ..Default::default() };
        assert!(filter_and_sort(&entries, &spec, Some((&generation, 6))).is_none());
        assert!(filter_and_sort(&entries, &spec, Some((&generation, 7))).is_some());
    }
}
