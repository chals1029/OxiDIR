# Privacy Policy

OxiDIR is **100% local and offline-first** desktop software. All file browsing, search, previews, compression, duplicate detection, and file operations work with zero internet access.

## Data Collection & Network Activity
- **Zero telemetry, analytics, crash reporting, ads, or user accounts.**
- **Single optional update check:** When **Check for Updates on Startup** is enabled (or when you explicitly click **Check for Updates** / run `Check for Updates` from the Command Palette), OxiDIR sends read-only HTTPS GET requests via Windows WinHTTP strictly to GitHub's public Releases endpoints (`api.github.com/repos/chals1029/OxiDIR/releases`, `SHA256SUMS.txt`, and redirects when downloading `OxiDIR.exe`):
  - `api.github.com/repos/chals1029/OxiDIR/releases`
  - `github.com`
  - `objects.githubusercontent.com`
  - `release-assets.githubusercontent.com`
- GitHub receives standard HTTP request metadata (your IP address and the `OxiDIR-Updater/<version>` User-Agent). No device identifiers, file paths, filenames, usage metrics, or personal data are ever transmitted.
- **Strict air-gapped offline mode:** You can turn off **Check for Updates on Startup** in **Settings → Updates & About** at any time to stop all automatic background update checks; clicking **Check for Updates** manually (or clicking **Update & Restart**) still contacts GitHub Releases strictly on demand.
- **Third-party dependency note:** `gpui` (`0.2.2`) links `gpui_http_client` transitively at compile time, which is never instantiated or invoked by OxiDIR.

## Local Storage
- User settings are stored exclusively on your device at:
  `%APPDATA%\OxiDIR\config.json`
  (If no OxiDIR config exists yet, OxiDIR reads legacy `%APPDATA%\ChalzFiles\config.json` on startup so existing preferences carry over.)
- Staged self-update downloads (`OxiDIR.exe`) are stored temporarily on your device at:
  `%LOCALAPPDATA%\OxiDIR\updates\`
- Stored fields are limited to UI preferences (`theme`, `font`, `icon_style`, `view_mode`, `zoom_percent`, `show_hidden`, `show_list_thumbnails`, `sidebar_open`, `preview_open`, `split_open`, `sort_col`, `sort_order`, `pinned_items` Favorites, `last_path`, and `check_updates_on_startup`).

## Local OS Integration
- **Thumbnails:** Generated locally through the Windows Shell thumbnail cache (`IShellItemImageFactory`) without uploading or transmitting file data.
- **Deletions:** OxiDIR's own Delete actions (toolbar, `Delete` key, right-click `Delete`, Drag-to-Recycle-Bin, Duplicate Finder deletion, and `Ctrl+Z` undo) always route exclusively through the Windows Recycle Bin (`IFileOperation` with `FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE`, refusing permanent deletion), unless you explicitly confirm **Empty Recycle Bin** inside the in-app Recycle Bin view. Commands invoked from Windows' native **"Show more options"** (`Shift+F10`) shell menu (such as Explorer's Delete or third-party shell extensions) behave as they do in Windows File Explorer.
- **OneDrive / Cloud Placeholders:** Opening or previewing OneDrive "online-only" placeholder files triggers Windows OS hydration (not an app network request).

## License
OxiDIR is free software licensed under the [GNU General Public License v3.0 only](LICENSE) (`GPL-3.0-only`).
