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
    oxidir: '8.71 MiB Rust + GPUI 0.2.2; no Electron, WebView2, or .NET',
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
    oxidir: 'Virtualized GPUI uniform_list + idle GPU trim',
    winui: 'Retained XAML virtualization',
    electron: 'HTML/CSS layout + DOM recycling',
  },
] as const;

export interface ThreadMapNode {
  id: string;
  lane: 'main' | 'worker';
  laneBadge: string;
  title: string;
  shortModules: string;
  summary: string;
  description: string;
  sourceModules: readonly string[];
  primitives: readonly string[];
  guarantee: string;
}

export const THREAD_MAP_NODES: readonly ThreadMapNode[] = [
  {
    id: 'gpui-ui',
    lane: 'main',
    laneBadge: 'Main Thread · UI',
    title: 'Zed GPUI 0.2.2 UI',
    shortModules: 'src/ui/',
    summary:
      'Virtualized uniform_list, dual-pane state, 4 live themes, instant 0 ms DirCache reads.',
    description:
      'Drives dual-pane split view, multi-tab navigation, Quick Look, Command Palette, and live themes at 60+ fps. Never performs blocking Win32 filesystem I/O, COM calls, or image decoding on the render loop.',
    sourceModules: [
      'src/main.rs',
      'src/ui/mod.rs',
      'src/ui/file_list.rs',
      'src/ui/theme.rs',
    ],
    primitives: ['GPUI uniform_list', '0 ms DirCache read', '4 live themes & fonts'],
    guarantee:
      'Every frame stays responsive under 100,000+ file directories because zero disk enumeration or COM work executes on the GPUI main thread.',
  },
  {
    id: 'win32-scanner',
    lane: 'worker',
    laneBadge: 'Background Worker · GPUI-free',
    title: 'Win32 Scanner',
    shortModules: 'scanner.rs',
    summary: 'FindFirstFileExW large-fetch + generation cancel',
    description:
      'Enumerates NTFS directories on background threads using FindFirstFileExW with FindExInfoBasic and FIND_FIRST_EX_LARGE_FETCH, skipping unused short 8.3 names and metadata overhead.',
    sourceModules: ['src/fs/scanner.rs', 'src/fs/drives.rs', 'src/fs/search.rs'],
    primitives: ['FindFirstFileExW', 'FindExInfoBasic', 'FIND_FIRST_EX_LARGE_FETCH'],
    guarantee:
      'AtomicU64 / AtomicBool generation counters abort stale folder reads immediately when you switch tabs or folders mid-scan.',
  },
  {
    id: 'cache-sort-watch',
    lane: 'worker',
    laneBadge: 'Background Worker · GPUI-free',
    title: 'Cache · Sort · Watch',
    shortModules: 'cache.rs, filter.rs, watcher.rs',
    summary: '16-folder LRU, parallel sort >20k, 250 ms watch',
    description:
      'Serves recently visited folders at 0 ms from a 16-folder DirCache LRU, switches to zero-dependency std::thread::scope parallel natural merge-sort above 20,000 items, and coalesces live changes.',
    sourceModules: ['src/fs/cache.rs', 'src/fs/filter.rs', 'src/fs/watcher.rs'],
    primitives: ['16-folder DirCache LRU', 'std::thread::scope (>20k)', 'ReadDirectoryChangesW'],
    guarantee:
      'ReadDirectoryChangesW debounces bursty filesystem writes over a 250 ms window so live build outputs never flood the UI with redundant refreshes.',
  },
  {
    id: 'com-sta-ops',
    lane: 'worker',
    laneBadge: 'Background Worker · GPUI-free',
    title: 'COM STA Shell Ops',
    shortModules: 'ops.rs, recycle_bin.rs, ole_drag.rs, shell_menu.rs',
    summary: 'IFileOperation, $I/$R Bin, drag-out, Shift+F10',
    description:
      'Executes Windows shell operations on isolated COM STA threads—covering progress-tracked IFileOperation jobs, native $I/$R Recycle Bin restore, deferred CF_HDROP drag-out, and Shift+F10 context menus.',
    sourceModules: [
      'src/fs/ops.rs',
      'src/fs/recycle_bin.rs',
      'src/fs/ole_drag.rs',
      'src/fs/shell_menu.rs',
    ],
    primitives: ['IFileOperation (FOF_ALLOWUNDO)', '$I/$R Recycle Bin', 'CF_HDROP + IContextMenu'],
    guarantee:
      'Isolates third-party shell extensions and blocking Windows file dialogs inside dedicated STA workers so Explorer hooks can never hang OxiDIR.',
  },
  {
    id: 'async-thumbs-preview',
    lane: 'worker',
    laneBadge: 'Background Worker · GPUI-free',
    title: 'Async Thumbs & Preview',
    shortModules: 'thumbs.rs, preview.rs',
    summary: 'IShellItemImageFactory, Quick Look, idle GPU trim',
    description:
      'Decodes image, video, and document previews off-thread via Windows Shell IShellItemImageFactory and pure-Rust parsers for Quick Look (Space), feeding textures back asynchronously.',
    sourceModules: ['src/fs/thumbs.rs', 'src/fs/preview.rs', 'src/ui/preview_pane.rs'],
    primitives: ['IShellItemImageFactory STA', 'Quick Look (Space)', 'Idle GPU texture trim'],
    guarantee:
      'Pending thumbnail decodes cancel automatically on scroll or folder exit, and idle GPU textures are trimmed cleanly to keep memory flat.',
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
