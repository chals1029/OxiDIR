<div align="center">

<img src="assets/chalzfiles-logo.png" alt="OxiDIR Logo" width="128" height="128" />

# OxiDIR

**Never-freeze Windows 10 / 11 file explorer — written in pure Rust + Zed GPUI.**

*v0.1.0-beta · Free & Open Source (GPL-3.0-only) · Windows x64 · Single EXE · No Electron, WebView2, or .NET*

</div>

---

## Overview

OxiDIR replaces sluggish shell-stalling Windows file managers with a single **9.22 MiB (`9,672,704` bytes)** native executable built on **Zed GPUI (`0.2.2`)** and direct **Win32 APIs** (`FindFirstFileExW`, `IFileOperation`, `IShellItemImageFactory`, `ReadDirectoryChangesW`, and OLE `DoDragDrop`).

It pairs a **116.88 ms** 100,000-file NTFS directory scanner and **0 ms** warm folder switching with Dual-Pane Split View (`F3`), multi-tab browsing, `Space` Quick Look, `Ctrl+K` Command Palette & recursive search, 32-step Undo/Redo, Batch Multi-Rename, 3-stage SHA-256 Duplicate Finder, pure-Rust `.zip` archives, in-app Recycle Bin restore, native Windows `"Show more options"` (`Shift+F10`) shell menus, 4 live themes & fonts, and an atomic NTFS self-updater — all without Electron, Chromium, WebView2, or .NET.

---

## Measured Performance & Architecture Comparison

Sampled on Windows 11 x64 (`OxiDIR.exe`, release build, `Cargo.toml` `0.1.0-beta`, `Get-Process PrivateMemorySize64` and `bench_win32_scan_100k_real_fs`):

| Area | `OxiDIR.exe` (Local Windows 11 Sample) | WinUI 3 / Managed File Managers (Architectural) | Electron / WebView2 File Managers (Architectural) |
| :--- | :--- | :--- | :--- |
| **Executable Binary** | **9.22 MiB (`9,672,704` B, 1 portable EXE)** | App + Windows App SDK / .NET runtime | App + bundled Chromium / WebView2 + Node.js |
| **Idle Private Memory** | **36.29 MiB** (`PrivateMemorySize64`, 1 process) | Managed CLR + XAML visual tree (~80–150+ MB typical) | Multi-process Chromium (~180–350+ MB typical) |
| **Child Processes** | **0** during normal browsing | App host + shell / runtime helpers | Browser + GPU + renderer helper processes |
| **100k NTFS Folder Scan** | **116.88 ms** (`FindFirstFileExW` benchmark; runs off-thread in UI) | Synchronous or marshaled shell enumeration | IPC bridge + JS object serialization |
| **Warm Folder Switch** | **0 ms** (`DirCache` 16-folder LRU) | Re-queried UI collection bindings | DOM re-render + state reconciliation |
| **List Rendering** | Virtualized GPU `uniform_list` + idle texture trim | Retained XAML virtualization | HTML/CSS layout + DOM recycling |

*Note: OxiDIR figures reflect local Windows 11 x64 samples (`v0.1.0-beta` binary size `9,672,704` B; `WorkingSet64` varies with Windows memory management and thumbnail cache); the other columns describe typical runtime architectures rather than third-party benchmark runs.*

---

## How OxiDIR Stays Fast & Never Freezes

1. **Off-Thread Native Win32 Scanner (`src/fs/scanner.rs`):** Enumerates directories using `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) on background workers with generation-based cancellation, keeping the UI thread responsive even across 100,000+ file folders.
2. **Instant LRU Cache & Parallel Natural Sort (`src/fs/cache.rs`, `src/fs/filter.rs`):** Serves recently visited directories in **0 ms** from a 16-folder `DirCache` and automatically switches to zero-dependency `std::thread::scope` parallel merge-sort above 20,000 items.
3. **Non-Blocking Folder Watch & Async Thumbnails (`src/fs/watcher.rs`, `src/fs/thumbs.rs`):** Watches active directories via `ReadDirectoryChangesW` with 250 ms debouncing and queued rescans, while extracting image/video thumbnails off-thread via `IShellItemImageFactory` with automatic idle GPU texture trimming.
4. **Safe Dedicated COM STA File Ops & Native Recycle Bin (`src/fs/ops.rs`, `src/fs/recycle_bin.rs`, `src/fs/undo.rs`):** Runs `IFileOperation` copy, move, rename, and delete jobs on an isolated COM STA worker with live progress, cancellation, native `$I`/`$R` Recycle Bin browsing/restore, and 32-step `Ctrl+Z` / `Ctrl+Y` undo/redo.
5. **Cross-App OLE Drag-and-Drop & Native Shell Menus (`src/fs/ole_drag.rs`, `src/fs/shell_menu.rs`):** Supports drag-in from Explorer/Desktop, deferred `CF_HDROP` `DoDragDrop` drag-out to Chrome, Discord, VS Code, or Explorer, and an isolated STA `IContextMenu` host for Windows' native `"Show more options"` (`Shift+F10`) menu.
6. **Fail-Closed Atomic NTFS Self-Updater (`src/fs/updater.rs`):** Checks GitHub Releases over WinHTTP (TLS 1.2+, strict host allowlist, manual per-hop redirect validation), verifies downloads against `SHA256SUMS.txt` and PE headers, and swaps `OxiDIR.exe` in a single atomic NTFS syscall (`CreateHardLinkW` + `FileRenameInfoEx` POSIX replace) with readiness handshake and automatic rollback.

---

## Power Tools & Keyboard Shortcuts

- **Dual-Pane Split View (`F3`) & Live Customization:** Side-by-side panes with drag-and-drop move/copy, 3×2 Quick Access + Favorites + This PC sidebar, 4 live themes (**Obsidian**, **Midnight**, **Pure Black**, **Frosted Light**), 4 live fonts (**Segoe UI**, **Bahnschrift**, **Cascadia Mono**, **Georgia**), and **Colorful** / **Monochrome** icon styles.
- **Built-In Utilities:** Two-phase live-preview **Batch Multi-Rename** (`F2` on 2+ items), **3-Stage SHA-256 Duplicate Finder** (size -> head/tail hash -> full SHA-256 with keep-at-least-1 protection), **Pure-Rust `.zip` Compress/Extract** (Zip-Slip guarded), and **Quick Look (`Space`)** for images, text/code, and `.zip` contents.

| Shortcut | Action |
| :--- | :--- |
| `F3` | Toggle Dual-Pane Split View |
| `Space` | Open / close Quick Look lightbox |
| `Ctrl+K` / `Ctrl+Shift+P` | Open Command Palette & multi-threaded recursive search |
| `F2` | Inline rename (or Batch Multi-Rename when 2+ items selected) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo file operations and text edits (up to 32 steps) |
| `Shift+F10` | Open native Windows shell context menu ("Show more options") |
| `Ctrl+Shift+C` / `Alt+Enter` | Copy path(s) / Open Windows Properties dialog |
| `Ctrl+P` / `Ctrl+B` | Toggle Preview pane / Toggle Sidebar |
| `Ctrl+F` / `Ctrl+L` | Focus live folder filter / Edit address bar path |
| `Ctrl+T` / `Ctrl+W` | New tab / Close tab |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom in / Zoom out / Reset zoom (`75%–200%`) |
| `Ctrl+Shift+N` / `F5` / `Delete` | New folder / Refresh / Move selected items to Recycle Bin |
| `Alt+Left` / `Alt+Right` / `Alt+Up` | Back / Forward / Up one folder |

---

## Architecture

```text
OxiDIR.exe (single binary)
 ├── Main Entry (src/main.rs, src/config.rs) → Update readiness handshake · GPUI app launch · Atomic JSON config
 ├── Zed GPUI 0.2.2 UI (src/ui/)             → Virtualized list/grid · Dual-pane · Quick Look · Palette · 4 live themes/fonts
 └── Win32 Native Engine (src/fs/, GPUI-free)
      ├── scanner.rs / cache.rs / filter.rs  → FindFirstFileExW large-fetch · 16-folder LRU · Parallel natural merge-sort
      ├── watcher.rs / folder_size.rs        → ReadDirectoryChangesW 250ms debounce · Loop-safe background folder sizing
      ├── thumbs.rs / preview.rs             → IShellItemImageFactory STA thumbnails · Image/text/ZIP Quick Look
      ├── ops.rs / recycle_bin.rs / undo.rs  → Isolated COM STA IFileOperation · Native $I/$R restore · 32-step undo/redo
      ├── ole_drag.rs / shell_menu.rs        → CF_HDROP DoDragDrop · Isolated STA IContextMenu ("Show more options")
      ├── search.rs / batch_rename.rs        → Multi-threaded recursive search · Two-phase temp-hop batch rename
      ├── duplicates.rs / archive.rs         → 3-stage SHA-256 duplicate finder · Pure-Rust Zip-Slip-safe ZIP
      └── updater.rs                         → WinHTTP TLS 1.2+ · SHA-256 + PE check · Atomic NTFS swap + rollback
```

---

## Build from Source

```powershell
# Requires Rust (stable MSVC toolchain on Windows 10 / 11)
cargo build --release --locked
```

For a reproducible release binary with local user/workspace paths stripped from panic strings:

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/user --remap-path-prefix=$PWD=/src"
cargo build --release --locked
```

The standalone release binary is written to `target\release\OxiDIR.exe`. Settings are stored in `%APPDATA%\OxiDIR\config.json` (automatically migrating from `%APPDATA%\ChalzFiles\config.json` if present).

```powershell
# Run full test suite & 100k-file real NTFS benchmark
cargo test --workspace --locked
cargo test --release --lib bench_win32_scan_100k_real_fs -- --ignored --nocapture
```

---

## Privacy & Verification

- **Local-first & zero telemetry:** See [PRIVACY.md](PRIVACY.md). OxiDIR collects no analytics, accounts, or crash dumps; network traffic is limited to an optional, toggleable GitHub Releases update check and on-demand manual check/download when you trigger an update.
- **Recycle-Bin-only delete safety:** OxiDIR's own Delete actions (toolbar, `Delete` key, right-click `Delete`, Drag-to-Recycle-Bin, Duplicate Finder deletion, and `Ctrl+Z` undo) always route exclusively through the Windows Recycle Bin (`IFileOperation` + `FOF_ALLOWUNDO`, refusing permanent deletion) unless you explicitly confirm **Empty Recycle Bin**. Commands invoked inside Windows' native **"Show more options"** (`Shift+F10`) shell menu behave as in Windows File Explorer.
- **One-click updates & reproducible CI builds:** Use **Check for Updates** or **Update & Restart** in **Settings → Updates & About**. Tagged releases (`v*`) are built on GitHub-hosted `windows-latest` runners via [`.github/workflows/release.yml`](.github/workflows/release.yml) with SHA-256 checksums published on [GitHub Releases](https://github.com/chals1029/OxiDIR/releases).

---

## License

OxiDIR is free and open-source software licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**.

See [LICENSE](LICENSE) for the full text. You are free to use, study, modify, and redistribute OxiDIR, provided any distributed modifications are also released under GPL-3.0-only.
