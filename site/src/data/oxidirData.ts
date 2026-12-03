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

export interface SpeedKpi {
  id: string;
  value: string;
  label: string;
  sublabel: string;
  highlightEmerald?: boolean;
}

export const SPEED_KPIS: readonly SpeedKpi[] = [
  {
    id: 'ntfs-scan',
    value: '116.88 ms',
    label: '100k NTFS scan',
    sublabel: 'FindFirstFileExW sync benchmark',
  },
  {
    id: 'warm-switch',
    value: '0 ms',
    label: 'Warm folder switch',
    sublabel: '16-folder DirCache LRU',
    highlightEmerald: true,
  },
  {
    id: 'idle-ram',
    value: '36.29 MiB',
    label: 'Idle private RAM',
    sublabel: '1 process · 0 child procs',
  },
  {
    id: 'portable-exe',
    value: '8.71 MiB',
    label: 'Single portable EXE',
    sublabel: '9,135,104 B · no Electron/.NET',
  },
] as const;

export interface MemoryAxisRow {
  id: string;
  name: string;
  badge: 'Measured' | 'Architectural';
  valueLabel: string;
  startPct: number;
  widthPct: number;
  barColor: string;
  isMeasured: boolean;
}

export const MEMORY_AXIS_ROWS: readonly MemoryAxisRow[] = [
  {
    id: 'oxidir',
    name: 'OxiDIR',
    badge: 'Measured',
    valueLabel: '36.29 MiB',
    startPct: 0,
    widthPct: 10.4,
    barColor: '#7CE4FF',
    isMeasured: true,
  },
  {
    id: 'winui',
    name: 'WinUI 3 / .NET',
    badge: 'Architectural',
    valueLabel: '~80–150+ MiB',
    startPct: 23,
    widthPct: 20,
    barColor: '#3A4352',
    isMeasured: false,
  },
  {
    id: 'electron',
    name: 'Electron / WebView2',
    badge: 'Architectural',
    valueLabel: '~180–350+ MiB',
    startPct: 51,
    widthPct: 49,
    barColor: '#272D38',
    isMeasured: false,
  },
] as const;

export interface ArchitectureDiffRow {
  area: string;
  oxidir: string;
  winui: string;
  electron: string;
}

export const ARCHITECTURE_DIFF_ROWS: readonly ArchitectureDiffRow[] = [
  {
    area: 'Runtime',
    oxidir: '8.71 MiB pure Rust + native GPU UI; no Electron, WebView2, or .NET',
    winui: 'Windows App SDK / .NET runtime',
    electron: 'Bundled Chromium / WebView2 + Node.js',
  },
  {
    area: 'Processes',
    oxidir: '1 process · 0 child processes',
    winui: 'App host + shell / runtime helpers',
    electron: 'Browser + GPU + renderer subprocesses',
  },
  {
    area: '100k Scan',
    oxidir: '116.88 ms sync benchmark; off-thread in UI',
    winui: 'Synchronous or marshaled shell enumeration',
    electron: 'IPC bridge + JS object serialization',
  },
  {
    area: 'List Render',
    oxidir: 'Virtualized GPU list + idle GPU trim',
    winui: 'Retained XAML virtualization',
    electron: 'HTML/CSS layout + DOM recycling',
  },
] as const;

export type ArchNodeId =
  | 'root'
  | 'updater'
  | 'verify'
  | 'ui-main'
  | 'gpu-list'
  | 'gpu-trim'
  | 'scanner'
  | 'cache-sort'
  | 'shell-ops'
  | 'thumbs';

export interface ThreadMapNode {
  id: ArchNodeId;
  lane: 'root' | 'guard' | 'main' | 'worker';
  laneBadge: string;
  title: string;
  sublabel: string;
  description: string;
  sourceModules: readonly string[];
  primitives: readonly string[];
  guarantee: string;
}

export const THREAD_MAP_NODES: readonly ThreadMapNode[] = [
  {
    id: 'root',
    lane: 'root',
    laneBadge: 'Entry · Single Binary',
    title: 'OxiDIR.exe',
    sublabel: '8.71 MiB Single EXE',
    description:
      'Single portable Windows x64 executable combining the native GPU-accelerated UI shell and direct Win32 filesystem engine with 0 child processes during normal browsing.',
    sourceModules: ['src/main.rs', 'src/config.rs'],
    primitives: ['8.71 MiB (9,135,104 B)', 'No Electron, WebView2, or .NET', 'Atomic JSON config'],
    guarantee:
      'Runs the update readiness handshake on launch, migrates config atomically, and starts with 0 background helper subprocesses.',
  },
  {
    id: 'updater',
    lane: 'guard',
    laneBadge: 'Self-Updater Guard',
    title: 'Atomic Updater',
    sublabel: 'CreateHardLinkW + POSIX',
    description:
      'Optional, toggleable GitHub Releases update check and on-demand downloader over WinHTTP TLS 1.2+ with a strict 4-host allowlist and manual per-hop redirect validation.',
    sourceModules: ['src/fs/updater.rs'],
    primitives: ['WinHTTP TLS 1.2+', 'CreateHardLinkW', 'FileRenameInfoEx POSIX'],
    guarantee:
      'Stages the new OxiDIR.exe under %LOCALAPPDATA%\\OxiDIR\\updates\\ first and swaps in a single atomic NTFS syscall without interrupting active work until restart.',
  },
  {
    id: 'verify',
    lane: 'guard',
    laneBadge: 'Self-Updater Guard',
    title: 'SHA-256 & Rollback',
    sublabel: 'Readiness Handshake',
    description:
      'Verifies every staged download against GitHub release asset digests (falling back to SHA256SUMS.txt) and valid Windows PE headers before any swap, then confirms startup health via a readiness handshake.',
    sourceModules: ['src/fs/updater.rs', 'src/main.rs'],
    primitives: ['Asset digest / SHA256SUMS.txt', 'PE header validation', 'Readiness handshake'],
    guarantee:
      'Fail-closed by design: hash or PE mismatches abort before replacing OxiDIR.exe, and failed post-swap launches automatically roll back to the previous hard-linked executable.',
  },
  {
    id: 'ui-main',
    lane: 'main',
    laneBadge: 'Main Thread · UI',
    title: 'UI Main Thread',
    sublabel: 'src/ui/ · 0 ms blocking',
    description:
      'Coordinates tabs, dual-pane split state, Quick Access sidebar, and Command Palette responsiveness while delegating directory scans, file jobs, and thumbnail decoding off-thread.',
    sourceModules: ['src/ui/mod.rs', 'src/ui/titlebar.rs', 'src/ui/toolbar.rs', 'src/ui/sidebar.rs'],
    primitives: ['Non-blocking event loop', '0 ms DirCache read', 'Async channel receiver'],
    guarantee:
      'Heavy directory scans, IFileOperation jobs, and thumbnail decodes stay off the UI main thread—keeping input and scrolling responsive across 100,000+ file folders.',
  },
  {
    id: 'gpu-list',
    lane: 'main',
    laneBadge: 'Main Thread · Render',
    title: 'Virtualized GPU List',
    sublabel: 'Dual-Pane · 4 Themes',
    description:
      'Virtualizes visible file rows and grid tiles across single or Dual-Pane Split View (F3), rendering live Obsidian, Midnight, Pure Black, and Frosted Light themes.',
    sourceModules: ['src/ui/file_list.rs', 'src/ui/theme.rs', 'src/ui/overlays.rs', 'src/ui/status_bar.rs'],
    primitives: ['Virtualized GPU list', 'Dual-Pane Split (F3)', '4 live themes & fonts'],
    guarantee:
      'Only visible viewport items are measured and drawn on the GPU, avoiding full-folder visual tree inflation.',
  },
  {
    id: 'gpu-trim',
    lane: 'main',
    laneBadge: 'Main Thread · Memory',
    title: 'Idle GPU Trim',
    sublabel: '36.29 MiB Private RAM',
    description:
      'Maintains a 36.29 MiB idle private memory footprint in a single process by automatically trimming decoded thumbnail textures and scratch surfaces when idle or leaving folders.',
    sourceModules: ['src/ui/mod.rs', 'src/fs/thumbs.rs'],
    primitives: ['36.29 MiB PrivateMemorySize64', 'Idle GPU texture trim', '0 child processes'],
    guarantee:
      'Idle GPU texture trimming keeps memory bounded across long browsing sessions instead of accumulating decoded bitmaps.',
  },
  {
    id: 'scanner',
    lane: 'worker',
    laneBadge: 'Off-Thread Worker · src/fs/',
    title: 'Win32 Scanner',
    sublabel: 'FindFirstFileExW · 116.88ms',
    description:
      'Measures 116.88 ms in the synchronous 100k NTFS benchmark (bench_win32_scan_100k_real_fs) and runs on background worker threads inside the app so enumeration never blocks the UI.',
    sourceModules: ['src/fs/scanner.rs', 'src/fs/drives.rs', 'src/fs/search.rs'],
    primitives: ['FindFirstFileExW', 'FindExInfoBasic + LARGE_FETCH', 'AtomicU64 generation cancel'],
    guarantee:
      'AtomicU64 scan generation counters (polled every 1,024 entries) cancel superseded folder reads when you navigate away mid-scan.',
  },
  {
    id: 'cache-sort',
    lane: 'worker',
    laneBadge: 'Off-Thread Worker · src/fs/',
    title: 'Cache · Sort · Watch',
    sublabel: 'DirCache 0ms · 250ms',
    description:
      'Serves warm folder switches in 0 ms from a 16-folder DirCache LRU, switches to parallel std::thread::scope natural merge-sort above 20,000 items, and watches live changes.',
    sourceModules: ['src/fs/cache.rs', 'src/fs/filter.rs', 'src/fs/watcher.rs'],
    primitives: ['0 ms 16-folder DirCache', 'std::thread::scope (>20k)', 'ReadDirectoryChangesW 250ms'],
    guarantee:
      'ReadDirectoryChangesW coalesces bursty filesystem writes over a 250 ms debounce window so build outputs never flood the UI.',
  },
  {
    id: 'shell-ops',
    lane: 'worker',
    laneBadge: 'Off-Thread Worker · src/fs/',
    title: 'COM STA File Ops',
    sublabel: 'IFileOperation · $I/$R',
    description:
      'Isolates copy, move, rename, Recycle-Bin-only delete jobs, native $I/$R restore, and Shift+F10 shell context menus onto dedicated COM STA workers (while CF_HDROP OLE drag-out runs deferred on the foreground UI thread).',
    sourceModules: [
      'src/fs/ops.rs',
      'src/fs/recycle_bin.rs',
      'src/fs/shell_menu.rs',
    ],
    primitives: ['IFileOperation (FOF_ALLOWUNDO)', '$I/$R Recycle Bin restore', 'Isolated STA Shift+F10'],
    guarantee:
      'Uses per-job AtomicBool cancellation flags and isolated STA apartments so slow third-party shell hooks or large file jobs never stall UI frames.',
  },
  {
    id: 'thumbs',
    lane: 'worker',
    laneBadge: 'Off-Thread Worker · src/fs/',
    title: 'Thumbs & Preview',
    sublabel: 'IShellItemImageFactory',
    description:
      'Extracts image and video thumbnails asynchronously via Windows Shell IShellItemImageFactory and decodes text, code, and .zip contents for Space Quick Look off-thread.',
    sourceModules: ['src/fs/thumbs.rs', 'src/fs/preview.rs', 'src/ui/preview_pane.rs'],
    primitives: ['IShellItemImageFactory STA', 'Quick Look (Space)', 'Zip-Slip-safe ZIP preview'],
    guarantee:
      'Off-thread decoding prevents large image/video files or archives from blocking directory scrolling or Quick Look opening.',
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
