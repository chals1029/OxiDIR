# OxiDIR

Never-freeze Windows 10/11 file explorer built in pure **Rust + Zed GPUI (`0.2.2`)** with native Win32 directory enumeration and background shell operations.

> Repository: https://github.com/chals1029/OxiDIR

## Features
- **100k-File Native Win32 Engine (`116.88 ms`):** Pure Rust + Zed GPUI `0.2.2` using off-thread `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) with generation-based cancellation and virtualized `uniform_list` rendering.
- **Instant Caching, Parallel Sort & Idle GPU Trim:** `0 ms` warm switches via a 16-folder `DirCache`, `std::thread::scope` parallel natural sorting for folders with `>20,000` items, and automatic idle GPU texture cache trimming.
- **Live Folder Watch & Background Sizes:** `ReadDirectoryChangesW` folder auto-refresh (with queued rescans during active scans) and background folder size calculation.
- **Sidebar & Navigation:** 3×2 Quick Access grid, pinned **Favorites**, and **This PC** drive usage bars, paired with multi-tab browsing (`Ctrl+T` / `Ctrl+W`) and clickable breadcrumbs (`Ctrl+L`).
- **Dual-Pane Split View (`F3`) & Cross-App Drag-and-Drop:** Side-by-side browsing with internal move/copy, cross-app drag-in from Explorer/Desktop, and Win32 OLE drag-out to Chrome, Discord, VS Code, or Explorer.
- **32-Step Undo / Redo (`Ctrl+Z` / `Ctrl+Y`):** Multi-step file operation undo/redo (renames, batch renames, moves, copies, new folders) plus text-input undo/redo.
- **Live Themes, Fonts & Icons:** 4 live themes (**Obsidian**, **Midnight**, **Pure Black**, **Frosted Light**), 4 live fonts (**Segoe UI**, **Bahnschrift**, **Cascadia Mono**, **Georgia**), and **Colorful** / **Monochrome** icon styles.
- **Thumbnails, List/Grid & Quick Look (`Space`):** Win32 `IShellItemImageFactory` image/video thumbnails, List and Grid views with `75%–200%` zoom (`Ctrl+` / `Ctrl-` / `Ctrl+0`), and a `Space` Quick Look lightbox for images, text/code, and `.zip` contents.
- **Command Palette (`Ctrl+K`) & Fast Recursive Search:** Instant command runner and multi-threaded recursive search across the current folder tree.
- **Power Tools:**
  - **Batch Multi-Rename:** Two-phase live-preview multi-rename (find/replace, prefix/suffix, numbering, case modes) when `F2` is pressed on 2+ selected items or launched from the palette/menu.
  - **3-Stage SHA-256 Duplicate Finder:** Size-bucket -> partial head/tail hash -> full SHA-256 verification with keep-at-least-1-copy protection and Recycle Bin cleanup.
  - **Pure-Rust `.zip` Archives:** Background compress and extract with Zip-Slip path traversal protection.
- **Native In-App Recycle Bin & Safe File Ops:** Dedicated `IFileOperation` COM STA worker with live progress, cancellation, and an in-app Recycle Bin view with one-click restore. OxiDIR's own Delete actions (toolbar, `Delete` key, right-click `Delete`, Drag-to-Recycle-Bin, Duplicate Finder deletion, and `Ctrl+Z` undo) always route exclusively through the Windows Recycle Bin (`IFileOperation` + `FOF_ALLOWUNDO`, refusing permanent deletion) unless you explicitly confirm **Empty Recycle Bin**; commands invoked from Windows' native **"Show more options"** (`Shift+F10`) shell menu behave as they do in Windows File Explorer.
- **Modern Windows 11 Context Menu & Native Shell Menu (`Shift+F10`):** Right-click menu supporting `Open with...`, `Set as desktop background`, `New Text Document`, `Properties`, compression/extraction, copy as path, pinning to Favorites, and Windows **"Show more options"** (`Shift+F10`) native shell context menu.
- **One-Click Self-Updater (SHA-256 Verified + Auto-Restart):** Offline-first GitHub Releases checker (`api.github.com/repos/chals1029/OxiDIR/releases` via WinHTTP) with SHA-256 verification, staging in `%LOCALAPPDATA%\OxiDIR\updates\`, staged SHA-256-verified `OxiDIR.exe` swap with readiness handshake and automatic rollback, and clean auto-restart — toggleable in **Settings → Updates & About**.

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `F3` | Toggle Dual-Pane Split View |
| `Space` | Open / close Quick Look lightbox |
| `Ctrl+K` / `Ctrl+Shift+P` | Open Command Palette & recursive search |
| `F2` | Inline rename (or Batch Multi-Rename for 2+ selected items) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo file operations and text edits (up to 32 steps) |
| `Shift+F10` | Open native Windows shell context menu ("Show more options") |
| `Ctrl+Shift+C` | Copy selected item(s) or current folder path |
| `Alt+Enter` | Open Windows Properties dialog |
| `Ctrl+P` | Toggle Preview pane |
| `Ctrl+F` | Focus live folder filter |
| `Ctrl+L` | Edit address bar path |
| `Ctrl+B` | Toggle Sidebar |
| `Ctrl+T` / `Ctrl+W` | New tab / Close tab |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom in / Zoom out / Reset zoom (`100%`) |
| `Ctrl+Shift+N` | Create new folder |
| `Alt+Left` / `Alt+Right` / `Alt+Up` | Back / Forward / Up one folder |
| `F5` / `Delete` | Refresh / Move selected items to Recycle Bin |

## Build & Test

### Reproducible Leak-Free Release Build
Strip local user-profile and workspace paths from debug/panic strings in `OxiDIR.exe` distribution binaries:
```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/user --remap-path-prefix=$PWD=/src"
cargo build --release
```

### Configuration
Settings are saved to `%APPDATA%\OxiDIR\config.json` (automatically migrating from `%APPDATA%\ChalzFiles\config.json` if present).

### Run Tests & 100k Benchmark
```powershell
cargo test --workspace
cargo test --release --lib bench_win32_scan_100k_real_fs -- --ignored --nocapture
```

## Privacy & License
- **Privacy:** 100% local and offline-first — zero telemetry, analytics, or accounts; only an optional, toggleable read-only GitHub Releases update check. See [PRIVACY.md](PRIVACY.md).
- **License:** Licensed under [GPL-3.0-only](LICENSE).
