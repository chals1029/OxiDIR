export type WorkloadProfileId =
  | '100k-scan'
  | 'warm-switch'
  | 'idle-memory'
  | 'binary-footprint';

export type OxiThemeId = 'obsidian' | 'midnight' | 'pure-black' | 'frosted-light';

export const OXIDIR_META = {
  name: 'OxiDIR',
  version: 'v0.1.0-beta',
  exeBytes: 9_135_104,
  exeSizeLabel: '8.71 MiB',
  exeBytesFormatted: '9,135,104 B',
  idlePrivateMemory: '36.29 MiB',
  ntfs100kScanMs: '116.88 ms',
  warmSwitchMs: '0 ms',
  license: 'GPL-3.0-only',
  downloadHref: '/OxiDIR.exe',
  downloadFilename: 'OxiDIR.exe',
  repoHref: 'https://github.com/chals1029/OxiDIR',
  releasesHref: 'https://github.com/chals1029/OxiDIR/releases',
  privacyHref: 'https://github.com/chals1029/OxiDIR/blob/main/PRIVACY.md',
  licenseHref: 'https://github.com/chals1029/OxiDIR/blob/main/LICENSE',
} as const;

export interface VerifiedMetricLane {
  id: WorkloadProfileId;
  label: string;
  tag: string;
  valueLabel: string;
  detailNote: string;
  barPct: number;
  tone: 'emerald' | 'ice' | 'cyan';
}

export const VERIFIED_METRIC_LANES: readonly VerifiedMetricLane[] = [
  {
    id: 'warm-switch',
    label: 'Warm Folder Switch',
    tag: 'DirCache 16-folder LRU',
    valueLabel: '0 ms',
    detailNote: 'Instant navigation from cached directory snapshots without re-enumerating',
    barPct: 2,
    tone: 'emerald',
  },
  {
    id: 'binary-footprint',
    label: 'Executable Binary',
    tag: 'Measured v0.1.0-beta',
    valueLabel: '8.71 MiB (9,135,104 B)',
    detailNote: '1 portable Windows x64 executable — no Electron, WebView2, or .NET',
    barPct: 14,
    tone: 'ice',
  },
  {
    id: 'idle-memory',
    label: 'Idle Private Memory',
    tag: 'PrivateMemorySize64 · 1 process',
    valueLabel: '36.29 MiB · 0 child procs',
    detailNote: 'Single native GPUI window process vs ~80–150+ MB WinUI 3 or ~180–350+ MB Electron',
    barPct: 24,
    tone: 'cyan',
  },
  {
    id: '100k-scan',
    label: '100k NTFS Folder Scan',
    tag: 'bench_win32_scan_100k_real_fs',
    valueLabel: '116.88 ms',
    detailNote: 'FindFirstFileExW (FindExInfoBasic + LARGE_FETCH); runs off-thread in the UI',
    barPct: 38,
    tone: 'ice',
  },
] as const;

export interface WorkloadProfile {
  id: WorkloadProfileId;
  shortLabel: string;
  headlineMetricLabel: string;
  headlineMetric: string;
  mechanismLabel: string;
  mechanism: string;
  threadModelLabel: string;
  threadModel: string;
  referenceNoteLabel: string;
  referenceNote: string;
  summary: string;
}

export const WORKLOAD_PROFILES: readonly WorkloadProfile[] = [
  {
    id: '100k-scan',
    shortLabel: '100k NTFS Scan',
    headlineMetricLabel: '100k NTFS Scan',
    headlineMetric: '116.88 ms',
    mechanismLabel: 'Win32 Primitive',
    mechanism: 'FindFirstFileExW + LARGE_FETCH',
    threadModelLabel: 'UI Thread Blocking',
    threadModel: '0 ms (off-thread worker)',
    referenceNoteLabel: 'Parallel Sort (>20k)',
    referenceNote: 'std::thread::scope merge-sort',
    summary:
      'Synchronous FindFirstFileExW benchmark (FindExInfoBasic + FIND_FIRST_EX_LARGE_FETCH) scans 100,000 real NTFS entries in 116.88 ms; in the app, scans run on background workers with generation cancellation and parallel-sort >20,000 items via std::thread::scope.',
  },
  {
    id: 'warm-switch',
    shortLabel: 'Warm Folder Switch',
    headlineMetricLabel: 'Warm Switch Latency',
    headlineMetric: '0 ms',
    mechanismLabel: 'Cache Strategy',
    mechanism: 'DirCache 16-folder LRU',
    threadModelLabel: 'Live Drift Sync',
    threadModel: 'ReadDirectoryChangesW (250 ms)',
    referenceNoteLabel: 'List Virtualization',
    referenceNote: 'GPUI uniform_list',
    summary:
      'Recently visited directories serve instantaneously at 0 ms from a 16-folder DirCache LRU while ReadDirectoryChangesW watches active folders with 250 ms debouncing.',
  },
  {
    id: 'idle-memory',
    shortLabel: 'Idle Memory',
    headlineMetricLabel: 'Idle Private Memory',
    headlineMetric: '36.29 MiB',
    mechanismLabel: 'Child Processes',
    mechanism: '0 child processes',
    threadModelLabel: 'WinUI 3 / Managed Ref',
    threadModel: '~80–150+ MB typical',
    referenceNoteLabel: 'Electron / WebView2 Ref',
    referenceNote: '~180–350+ MB typical',
    summary:
      'Measured via Get-Process PrivateMemorySize64 on Windows 11 x64: 1 process at 36.29 MiB with 0 helper subprocesses and automatic idle GPU texture trimming.',
  },
  {
    id: 'binary-footprint',
    shortLabel: 'Binary Footprint',
    headlineMetricLabel: 'Portable EXE Size',
    headlineMetric: '8.71 MiB',
    mechanismLabel: 'Exact Byte Count',
    mechanism: '9,135,104 bytes',
    threadModelLabel: 'Bundled Runtimes',
    threadModel: 'No Electron, WebView2, or .NET',
    referenceNoteLabel: 'Distribution',
    referenceNote: '1 portable OxiDIR.exe',
    summary:
      'Compiled with pure Rust, Zed GPUI 0.2.2, and direct Win32 bindings (windows 0.61) into a single standalone 8.71 MiB executable with reproducible path-stripped release builds.',
  },
] as const;

export interface ArchitectureMatrixRow {
  area: string;
  oxidir: string;
  winui: string;
  electron: string;
}

export const ARCHITECTURE_MATRIX_ROWS: readonly ArchitectureMatrixRow[] = [
  {
    area: 'Executable Binary',
    oxidir: '8.71 MiB (9,135,104 B, 1 portable EXE)',
    winui: 'App + Windows App SDK / .NET runtime',
    electron: 'App + bundled Chromium / WebView2 + Node.js',
  },
  {
    area: 'Idle Private Memory',
    oxidir: '36.29 MiB (PrivateMemorySize64, 1 process)',
    winui: 'Managed CLR + XAML visual tree (~80–150+ MB typical)',
    electron: 'Multi-process Chromium (~180–350+ MB typical)',
  },
  {
    area: 'Child Processes',
    oxidir: '0 during normal browsing',
    winui: 'App host + shell / runtime helpers',
    electron: 'Browser + GPU + renderer helper processes',
  },
  {
    area: '100k NTFS Folder Scan',
    oxidir: '116.88 ms (FindFirstFileExW; off-thread in UI)',
    winui: 'Synchronous or marshaled shell enumeration',
    electron: 'IPC bridge + JS object serialization',
  },
  {
    area: 'Warm Folder Switch',
    oxidir: '0 ms (DirCache 16-folder LRU)',
    winui: 'Re-queried UI collection bindings',
    electron: 'DOM re-render + state reconciliation',
  },
  {
    area: 'List Rendering',
    oxidir: 'Virtualized GPU uniform_list + idle texture trim',
    winui: 'Retained XAML virtualization',
    electron: 'HTML/CSS layout + DOM recycling',
  },
] as const;

export interface PipelineStage {
  id: string;
  step: string;
  title: string;
  shortTag: string;
  modulePath: string;
  shortDesc: string;
  detail: string;
  chips: readonly [string, string, string];
}

export const PIPELINE_STAGES: readonly PipelineStage[] = [
  {
    id: 'scan',
    step: '01',
    title: 'Win32 Off-Thread Scan',
    shortTag: 'FindFirstFileExW',
    modulePath: 'src/fs/scanner.rs',
    shortDesc: 'Large-fetch directory enumeration on worker threads with cancellation.',
    detail:
      'Enumerates directories using FindFirstFileExW (FindExInfoBasic + FIND_FIRST_EX_LARGE_FETCH) off the GPUI thread. Generation counters (AtomicU64 / AtomicBool) cancel stale directory reads immediately when you navigate away.',
    chips: ['FindFirstFileExW', 'FIND_FIRST_EX_LARGE_FETCH', 'Generation cancellation'],
  },
  {
    id: 'cache',
    step: '02',
    title: 'Cache & Parallel Sort',
    shortTag: 'DirCache + thread::scope',
    modulePath: 'src/fs/cache.rs · src/fs/filter.rs · src/fs/watcher.rs',
    shortDesc: '0 ms 16-folder LRU cache, parallel natural sort >20k, and 250 ms watch.',
    detail:
      'Warm folder switches hit the 16-folder DirCache in 0 ms. Folders above 20,000 items automatically switch to zero-dependency std::thread::scope parallel natural merge-sort while ReadDirectoryChangesW debounces live changes at 250 ms.',
    chips: ['0 ms 16-folder DirCache', 'std::thread::scope (>20k)', 'ReadDirectoryChangesW 250ms'],
  },
  {
    id: 'sta-ops',
    step: '03',
    title: 'Isolated COM STA Ops',
    shortTag: 'IFileOperation + $I/$R',
    modulePath: 'src/fs/ops.rs · recycle_bin.rs · ole_drag.rs · shell_menu.rs',
    shortDesc: 'Dedicated COM STA worker for file ops, Recycle Bin, drag-out, and shell menus.',
    detail:
      'Isolates IFileOperation copy/move/rename/delete jobs, native $I/$R Recycle Bin restore, deferred CF_HDROP DoDragDrop drag-out to Explorer/Chrome/VS Code, and Shift+F10 IContextMenu shell menus onto dedicated COM STA workers.',
    chips: ['IFileOperation (FOF_ALLOWUNDO)', '$I/$R Recycle Bin restore', 'CF_HDROP + Shift+F10'],
  },
  {
    id: 'gpui-render',
    step: '04',
    title: 'Zed GPUI 0.2.2 Render',
    shortTag: 'uniform_list + thumbs',
    modulePath: 'src/ui/ · src/fs/thumbs.rs',
    shortDesc: 'Virtualized GPU list/grid with async thumbnails and idle texture trimming.',
    detail:
      'Renders only visible rows through Zed GPUI 0.2.2 virtualized uniform_list and grid views. Off-thread IShellItemImageFactory extracts image/video thumbnails asynchronously and trims idle GPU textures automatically.',
    chips: ['GPUI uniform_list', 'IShellItemImageFactory STA', 'Idle GPU texture trim'],
  },
] as const;

export interface OxiThemePreset {
  id: OxiThemeId;
  name: string;
  windowMode: 'Blurred' | 'Opaque';
  rootBg: string;
  panelBg: string;
  listBg: string;
  elevatedBg: string;
  border: string;
  textPrimary: string;
  textMuted: string;
  accent: string;
  selectedBg: string;
  ctaBg: string;
  ctaText: string;
  tokensLabel: string;
}

export const OXIDIR_THEMES: readonly OxiThemePreset[] = [
  {
    id: 'obsidian',
    name: 'Obsidian',
    windowMode: 'Blurred',
    rootBg: '#0D0D11',
    panelBg: '#0B0B0D',
    listBg: '#070709',
    elevatedBg: '#141418',
    border: 'rgba(255, 255, 255, 0.12)',
    textPrimary: '#FAFAFA',
    textMuted: '#A4A4AE',
    accent: '#FFFFFF',
    selectedBg: 'rgba(255, 255, 255, 0.12)',
    ctaBg: '#F4F4F5',
    ctaText: '#0A0A0B',
    tokensLabel: '#070709 · #FAFAFA · Blurred',
  },
  {
    id: 'midnight',
    name: 'Midnight',
    windowMode: 'Blurred',
    rootBg: '#0F1722',
    panelBg: '#111926',
    listBg: '#0B111B',
    elevatedBg: '#172233',
    border: 'rgba(148, 163, 184, 0.2)',
    textPrimary: '#F1F5F9',
    textMuted: '#8B9BB2',
    accent: '#7CE4FF',
    selectedBg: 'rgba(88, 184, 255, 0.18)',
    ctaBg: '#7CE4FF',
    ctaText: '#071019',
    tokensLabel: '#0B111B · #7CE4FF · Blurred',
  },
  {
    id: 'pure-black',
    name: 'Pure Black',
    windowMode: 'Opaque',
    rootBg: '#000000',
    panelBg: '#050506',
    listBg: '#000000',
    elevatedBg: '#0C0C0E',
    border: 'rgba(255, 255, 255, 0.16)',
    textPrimary: '#FFFFFF',
    textMuted: '#8E8E98',
    accent: '#FFFFFF',
    selectedBg: 'rgba(255, 255, 255, 0.14)',
    ctaBg: '#FFFFFF',
    ctaText: '#000000',
    tokensLabel: '#000000 · #FFFFFF · Opaque',
  },
  {
    id: 'frosted-light',
    name: 'Frosted Light',
    windowMode: 'Blurred',
    rootBg: '#ECEFF4',
    panelBg: '#F7F8FA',
    listBg: '#FBFBFC',
    elevatedBg: '#FFFFFF',
    border: 'rgba(17, 19, 24, 0.12)',
    textPrimary: '#111318',
    textMuted: '#6B7280',
    accent: '#0284C7',
    selectedBg: 'rgba(2, 132, 199, 0.14)',
    ctaBg: '#111318',
    ctaText: '#FFFFFF',
    tokensLabel: '#FBFBFC · #0284C7 · Blurred',
  },
] as const;

export interface PowerToolShortcut {
  keys: readonly string[];
  name: string;
  detail: string;
}

export const POWER_TOOLS: readonly PowerToolShortcut[] = [
  {
    keys: ['Space'],
    name: 'Quick Look',
    detail: 'Instant lightbox for images, text/code, and .zip archive listings',
  },
  {
    keys: ['Ctrl', 'K'],
    name: 'Command Palette & Recursive Search',
    detail: 'Multi-threaded search and instant command execution',
  },
  {
    keys: ['Ctrl', 'Z'],
    name: '32-Step Undo / Redo',
    detail: 'Reversible file operations and inline text edits (Ctrl+Y redo)',
  },
  {
    keys: ['F2'],
    name: 'Batch Multi-Rename',
    detail: 'Two-phase temp-hop rename with live preview on 2+ selected items',
  },
  {
    keys: ['SHA-256'],
    name: '3-Stage Duplicate Finder',
    detail: 'Size -> head/tail hash -> full SHA-256 with keep-at-least-1 protection',
  },
  {
    keys: ['.zip'],
    name: 'Pure-Rust Archives',
    detail: 'Zip-Slip-guarded compress and extract with zero external tools',
  },
] as const;

export const UPDATER_ALLOWLIST = [
  'api.github.com/repos/chals1029/OxiDIR/releases',
  'github.com',
  'objects.githubusercontent.com',
  'release-assets.githubusercontent.com',
] as const;
