//! Self-updater: GitHub Releases check, verified download and in-place swap with rollback.
//!
//! Network access goes exclusively through WinHTTP over TLS to an allowlist of GitHub hosts.
//! Redirects are followed manually so every hop is re-checked against the allowlist.

use std::ffi::{c_void, OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
    ERROR_NOT_SUPPORTED, HANDLE, WAIT_ABANDONED, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_DISABLE_COOKIES,
    WINHTTP_ENABLE_SSL_REVOCATION, WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_ENABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURE_PROTOCOLS,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Storage::FileSystem::{
    CreateHardLinkW, FileIdInfo, FileRenameInfoEx, GetFileInformationByHandle,
    GetFileInformationByHandleEx, MoveFileExW, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_READ_ATTRIBUTES, FILE_RENAME_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MOVE_FILE_FLAGS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, ReleaseMutex, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject, EVENT_MODIFY_STATE,
};

pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/chals1029/OxiDIR/releases?per_page=10";
pub const RELEASES_PAGE_URL: &str = "https://github.com/chals1029/OxiDIR/releases";
pub const MAX_UPDATE_BYTES: u64 = 32 * 1024 * 1024;

const UPDATE_ASSET: &str = "OxiDIR.exe";
const SUMS_ASSET: &str = "SHA256SUMS.txt";
const API_HOSTS: &[&str] = &["api.github.com", "github.com"];
const ASSET_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SUMS_BYTES: u64 = 64 * 1024;
const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT_MS: i32 = 8_000;
const API_RECEIVE_TIMEOUT_MS: i32 = 15_000;
const BINARY_RECEIVE_TIMEOUT_MS: i32 = 60_000;
const READY_TIMEOUT_MS: u32 = 10_000;
const PROGRESS_STEP_BYTES: u64 = 256 * 1024;
const READY_ARG: &str = "--update-ready-event";
const READY_EVENT_PREFIX: &str = "Local\\OxiDIR_UpdateReady_";
const APPLY_MUTEX: PCWSTR = w!("Local\\OxiDIR_UpdateApply");
const USER_AGENT: &str = concat!("OxiDIR-Updater/", env!("CARGO_PKG_VERSION"));

static READY_EVENT: OnceLock<String> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub release_url: String,
    pub download_url: String,
    pub expected_sha256: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate,
    Available(UpdateInfo),
    OfflineOrSkipped,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateInstallEvent {
    Downloading { bytes_done: u64, total_bytes: u64 },
    Verifying,
    Applying,
    ReadyToExit,
    Error(String),
}

pub fn current_app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (Version::parse(current), Version::parse(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

/// Parses `--update-ready-event <name>`. Returns `Ok(true)` when this process was launched
/// by the updater and must call [`signal_update_ready`] once its window is up. On a normal
/// launch it returns `Ok(false)` and removes stale update sidecars on a background thread.
pub fn handle_startup_update_args() -> Result<bool, String> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse_ready_event_arg(&args)? {
        Some(name) => {
            let _ = READY_EVENT.set(name);
            Ok(true)
        }
        None => {
            let _ = std::thread::Builder::new()
                .name("chalz-update-cleanup".into())
                .spawn(cleanup_stale_update_files);
            Ok(false)
        }
    }
}

/// Tells the previous version (waiting in the updater) that this replacement started cleanly.
pub fn signal_update_ready() {
    if let Some(name) = READY_EVENT.get() {
        let _ = signal_named_event(name);
    }
}

pub fn check_for_updates_async(manual: bool) -> flume::Receiver<UpdateCheckOutcome> {
    let (tx, rx) = flume::bounded(1);
    let fallback = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("chalz-update-check".into())
        .spawn(move || {
            let _ = tx.send(check_for_updates(manual));
        });
    if spawned.is_err() {
        let _ = fallback.send(UpdateCheckOutcome::Error(
            "Could not start the update check".into(),
        ));
    }
    rx
}

pub fn download_and_apply_update_async(info: UpdateInfo) -> flume::Receiver<UpdateInstallEvent> {
    let (tx, rx) = flume::unbounded();
    let fallback = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("chalz-update-apply".into())
        .spawn(move || {
            let mut emit = |event| {
                let _ = tx.send(event);
            };
            let last = match download_and_apply(&info, &mut emit) {
                Ok(()) => UpdateInstallEvent::ReadyToExit,
                Err(err) => UpdateInstallEvent::Error(err),
            };
            emit(last);
        });
    if spawned.is_err() {
        let _ = fallback.send(UpdateInstallEvent::Error(
            "Could not start the update installer".into(),
        ));
    }
    rx
}

// ---------------------------------------------------------------------------------------------
// Update check
// ---------------------------------------------------------------------------------------------

fn check_for_updates(manual: bool) -> UpdateCheckOutcome {
    let payload = match fetch_text(RELEASES_API_URL, API_HOSTS, MAX_API_BYTES, "application/vnd.github+json") {
        Ok(payload) => payload,
        Err(err) => return err.into_check_outcome(manual),
    };
    let releases = match parse_releases(&payload) {
        Ok(releases) => releases,
        Err(err) => return UpdateCheckOutcome::Error(err),
    };
    let fetch_sums = |tag: &str| {
        fetch_text(&asset_url(tag, SUMS_ASSET), ASSET_HOSTS, MAX_SUMS_BYTES, "application/octet-stream").ok()
    };
    match select_update(&releases, current_app_version(), fetch_sums) {
        Ok(Some(info)) => UpdateCheckOutcome::Available(info),
        Ok(None) => UpdateCheckOutcome::UpToDate,
        Err(_) if !manual => UpdateCheckOutcome::OfflineOrSkipped,
        Err(err) => UpdateCheckOutcome::Error(err),
    }
}

#[derive(Deserialize)]
struct ApiRelease {
    #[serde(default)]
    draft: bool,
    tag_name: Option<String>,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseCandidate {
    tag: String,
    has_exe: bool,
    asset_sha256: Option<String>,
    has_sums: bool,
    body_sha256: Option<String>,
    notes: String,
}

fn parse_releases(payload: &str) -> Result<Vec<ReleaseCandidate>, String> {
    let releases: Vec<ApiRelease> = serde_json::from_str(payload)
        .map_err(|err| format!("Invalid GitHub releases data: {err}"))?;
    Ok(releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let tag = release.tag_name.filter(|tag| is_safe_tag(tag))?;
            Version::parse(&tag)?;
            let exe = release.assets.iter().find(|asset| asset.name == UPDATE_ASSET);
            let body = release.body.unwrap_or_default();
            Some(ReleaseCandidate {
                has_exe: exe.is_some(),
                asset_sha256: exe
                    .and_then(|asset| asset.digest.as_deref()?.strip_prefix("sha256:"))
                    .and_then(normalize_sha256),
                has_sums: release.assets.iter().any(|asset| asset.name == SUMS_ASSET),
                body_sha256: body_sha256(&body),
                notes: summarize_notes(&body),
                tag,
            })
        })
        .collect())
}

/// Picks the highest non-draft release newer than `current` that ships `OxiDIR.exe`
/// with a verifiable SHA-256. `fetch_sums` downloads `SHA256SUMS.txt` for a tag.
fn select_update(
    releases: &[ReleaseCandidate],
    current: &str,
    mut fetch_sums: impl FnMut(&str) -> Option<String>,
) -> Result<Option<UpdateInfo>, String> {
    let mut newer: Vec<_> = releases
        .iter()
        .filter(|release| is_newer_version(current, &release.tag))
        .collect();
    newer.sort_by(|a, b| Version::parse(&b.tag).cmp(&Version::parse(&a.tag)));

    for release in &newer {
        if !release.has_exe {
            continue;
        }
        let expected = release
            .asset_sha256
            .clone()
            .or_else(|| {
                release
                    .has_sums
                    .then(|| fetch_sums(&release.tag))
                    .flatten()
                    .and_then(|sums| parse_sha256sums(&sums, UPDATE_ASSET))
            })
            .or_else(|| release.body_sha256.clone());
        if let Some(expected_sha256) = expected {
            return Ok(Some(UpdateInfo {
                version: without_tag_prefix(&release.tag).to_owned(),
                tag: release.tag.clone(),
                release_url: format!("{RELEASES_PAGE_URL}/tag/{}", release.tag),
                download_url: asset_url(&release.tag, UPDATE_ASSET),
                expected_sha256,
                notes: release.notes.clone(),
            }));
        }
    }
    match newer.first() {
        Some(release) => Err(format!(
            "Release {} has no verifiable {UPDATE_ASSET} checksum",
            release.tag
        )),
        None => Ok(None),
    }
}

fn asset_url(tag: &str, asset: &str) -> String {
    format!("{RELEASES_PAGE_URL}/download/{tag}/{asset}")
}

fn normalize_sha256(value: &str) -> Option<String> {
    (value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn parse_sha256sums(text: &str, asset: &str) -> Option<String> {
    text.trim_start_matches('\u{feff}').lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start();
        let name = name.strip_prefix('*').unwrap_or(name);
        (name == asset).then(|| normalize_sha256(hash)).flatten()
    })
}

fn body_sha256(body: &str) -> Option<String> {
    let is_separator = |ch: char| ch.is_whitespace() || matches!(ch, ':' | '*' | '`' | '|');
    ["SHA-256", "SHA256"].iter().find_map(|marker| {
        body.match_indices(marker).find_map(|(offset, marker)| {
            if body[..offset].ends_with(|ch: char| ch.is_alphanumeric() || ch == '-') {
                return None;
            }
            let tail = &body[offset + marker.len()..];
            if !tail.starts_with(is_separator) {
                return None;
            }
            let token = tail
                .trim_start_matches(is_separator)
                .split(|ch: char| is_separator(ch) || matches!(ch, ')' | ',' | '.'))
                .next()?;
            normalize_sha256(token)
        })
    })
}

fn summarize_notes(body: &str) -> String {
    const MAX_CHARS: usize = 400;
    let cleaned: String = body
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= MAX_CHARS {
        return trimmed.to_owned();
    }
    let cut: String = trimmed.chars().take(MAX_CHARS).collect();
    format!("{}…", cut.trim_end())
}

// ---------------------------------------------------------------------------------------------
// Semantic versions
// ---------------------------------------------------------------------------------------------

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Version<'a> {
    // Length first lets decimal components compare numerically without integer overflow.
    core: [(usize, &'a str); 3],
    stage: ReleaseStage<'a>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ReleaseStage<'a> {
    Prerelease(Vec<PrereleaseIdentifier<'a>>),
    Stable,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum PrereleaseIdentifier<'a> {
    Numeric(usize, &'a str),
    Text(&'a str),
}

impl<'a> Version<'a> {
    fn parse(tag: &'a str) -> Option<Self> {
        let tag = without_tag_prefix(tag);
        let (version, build) = tag
            .split_once('+')
            .map_or((tag, None), |(version, build)| (version, Some(build)));
        if build.is_some_and(|build| !build.split('.').all(valid_identifier)) {
            return None;
        }
        let (core, stage) = match version.split_once('-') {
            Some((core, pre)) => {
                let identifiers = pre
                    .split('.')
                    .map(PrereleaseIdentifier::parse)
                    .collect::<Option<Vec<_>>>()?;
                (core, ReleaseStage::Prerelease(identifiers))
            }
            None => (version, ReleaseStage::Stable),
        };
        let mut components = core.split('.');
        let mut core = [(0, ""); 3];
        for component in &mut core {
            let digits = components.next()?;
            if digits.is_empty()
                || has_leading_zero(digits)
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            *component = (digits.len(), digits);
        }
        if components.next().is_some() {
            return None;
        }
        Some(Self { core, stage })
    }
}

impl<'a> PrereleaseIdentifier<'a> {
    fn parse(id: &'a str) -> Option<Self> {
        if !valid_identifier(id) {
            return None;
        }
        if id.bytes().all(|byte| byte.is_ascii_digit()) {
            return (!has_leading_zero(id)).then_some(Self::Numeric(id.len(), id));
        }
        Some(Self::Text(id))
    }
}

fn without_tag_prefix(tag: &str) -> &str {
    tag.strip_prefix(['v', 'V']).unwrap_or(tag)
}

fn has_leading_zero(digits: &str) -> bool {
    digits.len() > 1 && digits.starts_with('0')
}

fn valid_identifier(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn is_safe_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && !tag.contains("..")
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

// ---------------------------------------------------------------------------------------------
// WinHTTP client restricted to allowlisted HTTPS hosts
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
enum HttpError {
    /// DNS, connect, TLS or timeout failures.
    Transport(String),
    Status(u32),
    /// The request or response violated the update policy.
    Rejected(String),
}

impl HttpError {
    fn into_check_outcome(self, manual: bool) -> UpdateCheckOutcome {
        if self.is_offline_like() && (!manual || matches!(self, Self::Transport(_))) {
            return UpdateCheckOutcome::OfflineOrSkipped;
        }

        let message = match self {
            Self::Status(404) => "No OxiDIR releases are published yet.",
            Self::Status(403 | 429) => "GitHub rate limit reached — please try again later.",
            Self::Status(500..=599) => {
                "GitHub Releases is temporarily unavailable — please try again later."
            }
            _ => return UpdateCheckOutcome::Error(self.to_string()),
        };
        UpdateCheckOutcome::Error(message.to_string())
    }

    fn is_offline_like(&self) -> bool {
        match self {
            HttpError::Transport(_) => true,
            HttpError::Status(status) => matches!(status, 403 | 404 | 429 | 500..=599),
            HttpError::Rejected(_) => false,
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::Transport(message) | HttpError::Rejected(message) => f.write_str(message),
            HttpError::Status(404) => f.write_str("GitHub returned HTTP 404 (no releases published yet)"),
            HttpError::Status(status) => write!(f, "GitHub returned HTTP {status}"),
        }
    }
}

/// Splits an HTTPS URL into `(host, path_and_query)`, rejecting anything outside `hosts`.
fn parse_allowed_url(url: &str, hosts: &[&str]) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("Only HTTPS update URLs are allowed")?;
    if !url.is_ascii() || url.bytes().any(|byte| byte <= b' ' || byte == 0x7f || byte == b'\\') {
        return Err("Malformed update URL".into());
    }
    let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(split);
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    if host.is_empty() || host.contains(['@', ':', '[', ']', '%']) {
        return Err("Malformed update URL host".into());
    }
    let host = host.to_ascii_lowercase();
    if !hosts.contains(&host.as_str()) {
        return Err(format!("Untrusted update host: {host}"));
    }
    let tail = tail.split('#').next().unwrap_or_default();
    let path = if tail.starts_with('/') {
        tail.to_owned()
    } else {
        format!("/{tail}")
    };
    Ok((host, path))
}

fn resolve_redirect(location: &str, current_host: &str) -> String {
    if location.starts_with('/') && !location.starts_with("//") {
        format!("https://{current_host}{location}")
    } else {
        location.to_owned()
    }
}

struct InternetHandle(*mut c_void);

impl InternetHandle {
    fn new(raw: *mut c_void, operation: &str) -> Result<Self, HttpError> {
        if raw.is_null() {
            Err(HttpError::Transport(format!(
                "{operation}: {}",
                io::Error::last_os_error()
            )))
        } else {
            Ok(Self(raw))
        }
    }

    fn set_u32_option(&self, option: u32, value: u32) -> windows::core::Result<()> {
        // SAFETY: the handle is live and the buffer outlives the call.
        unsafe { WinHttpSetOption(Some(self.0), option, Some(&value.to_ne_bytes())) }
    }
}

impl Drop for InternetHandle {
    fn drop(&mut self) {
        // SAFETY: closes a handle this wrapper exclusively owns.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

struct HttpResponse {
    // Fields drop in order: the request closes before its parent handles.
    request: InternetHandle,
    _connection: InternetHandle,
    _session: InternetHandle,
    status: u32,
    content_length: Option<u64>,
}

impl HttpResponse {
    fn read(&self, buffer: &mut [u8]) -> Result<usize, HttpError> {
        let mut read = 0u32;
        // SAFETY: `buffer` is valid for `buffer.len()` bytes for the duration of the call.
        unsafe {
            WinHttpReadData(
                self.request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
        }
        .map_err(|err| HttpError::Transport(format!("Read HTTP response: {err}")))?;
        Ok(read as usize)
    }

    fn query_u32(&self, info: u32) -> Option<u32> {
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: `value` is a u32 buffer of exactly `size` bytes.
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                info | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut value as *mut u32).cast()),
                &mut size,
                std::ptr::null_mut(),
            )
        }
        .ok()
        .map(|()| value)
    }

    fn location(&self) -> Option<String> {
        let mut buffer = vec![0u16; 8192];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: `buffer` holds `size` bytes; WinHTTP reports the written byte count back.
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(buffer.as_mut_ptr().cast()),
                &mut size,
                std::ptr::null_mut(),
            )
        }
        .ok()?;
        String::from_utf16(&buffer[..size as usize / 2]).ok()
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

fn transport(operation: &'static str) -> impl Fn(windows::core::Error) -> HttpError {
    move |err| HttpError::Transport(format!("{operation}: {err}"))
}

fn send_get(host: &str, path: &str, accept: &str, receive_timeout_ms: i32) -> Result<HttpResponse, HttpError> {
    let agent = wide(OsStr::new(USER_AGENT));
    let host_w = wide(OsStr::new(host));
    let path_w = wide(OsStr::new(path));

    // SAFETY: every pointer passed below references a NUL-terminated buffer that outlives the call,
    // and each returned handle is owned by an `InternetHandle`.
    unsafe {
        let session = InternetHandle::new(
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "WinHttpOpen",
        )?;
        let tls = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if session.set_u32_option(WINHTTP_OPTION_SECURE_PROTOCOLS, tls).is_err() {
            // Windows versions without TLS 1.3 reject the combined mask.
            session
                .set_u32_option(WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2)
                .map_err(transport("Require TLS 1.2+"))?;
        }
        WinHttpSetTimeouts(
            session.0,
            CONNECT_TIMEOUT_MS,
            CONNECT_TIMEOUT_MS,
            API_RECEIVE_TIMEOUT_MS,
            receive_timeout_ms,
        )
        .map_err(transport("Set HTTP timeouts"))?;

        let connection = InternetHandle::new(
            WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), 443, 0),
            "WinHttpConnect",
        )?;
        let request = InternetHandle::new(
            WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ),
            "WinHttpOpenRequest",
        )?;
        request
            .set_u32_option(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)
            .map_err(transport("Disable automatic redirects"))?;
        request
            .set_u32_option(WINHTTP_OPTION_ENABLE_FEATURE, WINHTTP_ENABLE_SSL_REVOCATION)
            .map_err(transport("Enable certificate revocation checks"))?;
        let _ = request.set_u32_option(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES);

        for (name, value) in [("Accept", accept), ("X-GitHub-Api-Version", "2022-11-28")] {
            let header: Vec<u16> = format!("{name}: {value}\r\n").encode_utf16().collect();
            WinHttpAddRequestHeaders(
                request.0,
                &header,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
            .map_err(transport("Add HTTP request header"))?;
        }

        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(transport("Send HTTP request"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(transport("Receive HTTP response"))?;

        let mut response = HttpResponse {
            request,
            _connection: connection,
            _session: session,
            status: 0,
            content_length: None,
        };
        response.status = response
            .query_u32(WINHTTP_QUERY_STATUS_CODE)
            .ok_or_else(|| HttpError::Transport("Read HTTP status".into()))?;
        response.content_length = response.query_u32(WINHTTP_QUERY_CONTENT_LENGTH).map(u64::from);
        Ok(response)
    }
}

/// GETs `url`, following up to `MAX_REDIRECTS` redirects that stay inside `hosts`.
fn open_get(url: &str, hosts: &[&str], accept: &str, receive_timeout_ms: i32) -> Result<HttpResponse, HttpError> {
    let mut url = url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        let (host, path) = parse_allowed_url(&url, hosts).map_err(HttpError::Rejected)?;
        let response = send_get(&host, &path, accept, receive_timeout_ms)?;
        match response.status {
            200 => return Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .location()
                    .ok_or_else(|| HttpError::Rejected("Redirect without a location".into()))?;
                url = resolve_redirect(&location, &host);
            }
            status => return Err(HttpError::Status(status)),
        }
    }
    Err(HttpError::Rejected("Too many redirects".into()))
}

fn fetch_text(url: &str, hosts: &[&str], max_bytes: u64, accept: &str) -> Result<String, HttpError> {
    let response = open_get(url, hosts, accept, API_RECEIVE_TIMEOUT_MS)?;
    let too_large = || HttpError::Rejected(format!("Response from {url} is too large"));
    if response.content_length.is_some_and(|len| len > max_bytes) {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let read = response.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        if (bytes.len() + read) as u64 > max_bytes {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8(bytes).map_err(|_| HttpError::Rejected("Response is not valid UTF-8".into()))
}

// ---------------------------------------------------------------------------------------------
// Download, verification and installation
// ---------------------------------------------------------------------------------------------

/// Returns the normalized expected digest after checking the info came from `select_update`.
fn validated_download(info: &UpdateInfo) -> Result<String, String> {
    if !is_safe_tag(&info.tag) || without_tag_prefix(&info.tag) != info.version {
        return Err("Unsafe update tag".into());
    }
    if !is_newer_version(current_app_version(), &info.tag) {
        return Err(format!("{} is not newer than the installed version", info.tag));
    }
    if info.download_url != asset_url(&info.tag, UPDATE_ASSET) {
        return Err("Unsafe update download URL".into());
    }
    parse_allowed_url(&info.download_url, ASSET_HOSTS)?;
    normalize_sha256(&info.expected_sha256).ok_or_else(|| "Release has no valid SHA-256 checksum".into())
}

fn download_and_apply(info: &UpdateInfo, emit: &mut dyn FnMut(UpdateInstallEvent)) -> Result<(), String> {
    let expected = validated_download(info)?;
    let _lock = ApplyLock::try_acquire(APPLY_MUTEX)?.ok_or("Another update is already in progress")?;
    let target = std::env::current_exe().map_err(|err| format!("Find installed executable: {err}"))?;
    validate_target(&target).map_err(|err| format!("Validate installed executable: {err}"))?;

    let dir = updates_dir()?;
    prepare_updates_dir(&dir).map_err(|err| format!("Open update folder: {err}"))?;
    let mut staged = StagedFile::create(dir.join(format!("OxiDIR-{}-{}.exe.part", info.tag, nonce())))
        .map_err(|err| format!("Create update file: {err}"))?;

    download_into(&info.download_url, staged.file(), emit)?;
    emit(UpdateInstallEvent::Verifying);
    verify_staged(staged.file(), &expected)?;
    emit(UpdateInstallEvent::Applying);
    install_update(staged.file(), &expected, &target, |exe, pin| {
        launch_and_wait_ready(exe, pin, READY_TIMEOUT_MS)
    })
}

fn download_into(url: &str, file: &mut File, emit: &mut dyn FnMut(UpdateInstallEvent)) -> Result<(), String> {
    let response = open_get(url, ASSET_HOSTS, "application/octet-stream", BINARY_RECEIVE_TIMEOUT_MS)
        .map_err(|err| format!("Download update: {err}"))?;
    let total_bytes = response.content_length.unwrap_or(0);
    if total_bytes > MAX_UPDATE_BYTES {
        return Err(format!("Update download exceeds {MAX_UPDATE_BYTES} bytes"));
    }
    emit(UpdateInstallEvent::Downloading { bytes_done: 0, total_bytes });
    let mut chunk = vec![0u8; 64 * 1024];
    let mut bytes_done = 0u64;
    let mut last_report = 0u64;
    loop {
        let read = response
            .read(&mut chunk)
            .map_err(|err| format!("Download update: {err}"))?;
        if read == 0 {
            break;
        }
        if bytes_done + read as u64 > MAX_UPDATE_BYTES {
            return Err(format!("Update download exceeds {MAX_UPDATE_BYTES} bytes"));
        }
        file.write_all(&chunk[..read])
            .map_err(|err| format!("Write update file: {err}"))?;
        bytes_done += read as u64;
        if bytes_done - last_report >= PROGRESS_STEP_BYTES {
            last_report = bytes_done;
            emit(UpdateInstallEvent::Downloading { bytes_done, total_bytes });
        }
    }
    if total_bytes != 0 && bytes_done != total_bytes {
        return Err("Update download was truncated".into());
    }
    emit(UpdateInstallEvent::Downloading { bytes_done, total_bytes: total_bytes.max(bytes_done) });
    file.sync_all().map_err(|err| format!("Flush update file: {err}"))
}

/// A `create_new` staging file that is deleted when dropped.
struct StagedFile {
    file: Option<File>,
    path: PathBuf,
}

impl StagedFile {
    fn create(path: PathBuf) -> io::Result<Self> {
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&path)?;
        Ok(Self { file: Some(file), path })
    }

    fn file(&mut self) -> &mut File {
        self.file.as_mut().expect("staged file is open until drop")
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
    }
}

fn sha256_file(file: &mut File) -> io::Result<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    io::copy(file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn digests_match(actual: &str, expected: &str) -> bool {
    actual.len() == expected.len()
        && actual
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

fn verify_staged(file: &mut File, expected: &str) -> Result<(), String> {
    let actual = sha256_file(file).map_err(|err| format!("Hash downloaded update: {err}"))?;
    if !digests_match(&actual, expected) {
        return Err("Update SHA-256 does not match the release checksum".into());
    }
    let len = file
        .metadata()
        .map_err(|err| format!("Read update size: {err}"))?
        .len();
    validate_pe(file, len).map_err(|err| format!("Invalid update executable: {err}"))
}

fn validate_pe(file: &mut (impl Read + Seek), len: u64) -> io::Result<()> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid PE header");
    let mut dos = [0u8; 64];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut dos).map_err(|_| invalid())?;
    if &dos[..2] != b"MZ" {
        return Err(invalid());
    }
    let offset = u64::from(u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]));
    if offset < dos.len() as u64 || offset + 4 > len {
        return Err(invalid());
    }
    let mut signature = [0u8; 4];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut signature).map_err(|_| invalid())?;
    if &signature != b"PE\0\0" {
        return Err(invalid());
    }
    Ok(())
}

fn updates_dir() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(path).join("OxiDIR").join("updates"))
        .ok_or_else(|| "LOCALAPPDATA is unavailable".into())
}

fn prepare_updates_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    ensure_plain_dir(dir.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    ensure_plain_dir(dir)
}

fn ensure_plain_dir(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    reject_reparse(&metadata)?;
    if !metadata.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotADirectory, "Expected an update directory"));
    }
    Ok(())
}

fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    hasher.write_u32(std::process::id());
    if let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        hasher.write_u128(elapsed.as_nanos());
    }
    format!("{:016x}", hasher.finish())
}

fn reject_reparse(metadata: &fs::Metadata) -> io::Result<()> {
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Unexpected reparse point"));
    }
    Ok(())
}

fn validate_target(target: &Path) -> io::Result<()> {
    if !target.is_absolute()
        || !target
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid target executable"));
    }
    let metadata = fs::symlink_metadata(target)?;
    reject_reparse(&metadata)?;
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Expected an executable file"));
    }
    Ok(())
}

type FileIdentity = (u64, [u8; 16]);

fn file_identity(path: &Path) -> io::Result<FileIdentity> {
    let file = File::options()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    reject_reparse(&file.metadata()?)?;
    let handle = HANDLE(file.as_raw_handle());
    let mut id = FILE_ID_INFO::default();
    // SAFETY: `id` is a FILE_ID_INFO buffer of the size passed.
    match unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    }
    {
        Ok(()) => return Ok((id.VolumeSerialNumber, id.FileId.Identifier)),
        Err(err)
            if atomic_replace_unsupported(err.code())
                || err.code() == ERROR_INVALID_PARAMETER.to_hresult() => {}
        Err(err) => return Err(io::Error::other(err)),
    }

    let mut legacy = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` is live and `legacy` is the Win32 output buffer.
    unsafe { GetFileInformationByHandle(handle, &mut legacy) }.map_err(io::Error::other)?;
    let index = (u64::from(legacy.nFileIndexHigh) << 32) | u64::from(legacy.nFileIndexLow);
    let mut id = [0; 16];
    id[..8].copy_from_slice(&index.to_le_bytes());
    Ok((u64::from(legacy.dwVolumeSerialNumber), id))
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut full = path.as_os_str().to_os_string();
    full.push(suffix);
    full.into()
}

fn move_file(from: &Path, to: &Path, flags: MOVE_FILE_FLAGS) -> windows::core::Result<()> {
    let from = wide(from.as_os_str());
    let to = wide(to.as_os_str());
    // SAFETY: both paths are NUL-terminated wide strings that outlive the call.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), flags) }
}

fn atomic_replace_unsupported(code: windows::core::HRESULT) -> bool {
    code == ERROR_INVALID_FUNCTION.to_hresult() || code == ERROR_NOT_SUPPORTED.to_hresult()
}

fn atomic_replace_error(action: &str, err: windows::core::Error) -> String {
    if atomic_replace_unsupported(err.code()) {
        return "In-place update requires an NTFS volume that supports atomic replacement. Download OxiDIR.exe from GitHub Releases".into();
    }
    format!("{action}: {err}")
}

fn create_backup_link(target: &Path, backup: &Path) -> windows::core::Result<()> {
    let target = wide(target.as_os_str());
    let backup = wide(backup.as_os_str());
    // SAFETY: both paths are NUL-terminated wide strings that outlive the call.
    unsafe { CreateHardLinkW(PCWSTR(backup.as_ptr()), PCWSTR(target.as_ptr()), None) }
}

fn rename_replace(file: &File, target: &Path) -> windows::core::Result<()> {
    use std::mem::{offset_of, size_of, size_of_val};

    // WinBase.h flags. The crate exposes them behind the WindowsProgramming feature.
    const FILE_RENAME_FLAG_REPLACE_IF_EXISTS: u32 = 0x1;
    const FILE_RENAME_FLAG_POSIX_SEMANTICS: u32 = 0x2;

    let name = wide(target.as_os_str());
    let name_offset = offset_of!(FILE_RENAME_INFO, FileName);
    let bytes = name_offset + size_of_val(name.as_slice());
    let mut buffer = vec![0usize; bytes.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    let name_ptr = buffer.as_mut_ptr().cast::<u8>().wrapping_add(name_offset).cast::<u16>();
    // SAFETY: the buffer is pointer-aligned, zeroed (including RootDirectory), and
    // contains the header and full UTF-16 name. FileNameLength excludes the NUL.
    unsafe {
        (*info).Anonymous.Flags =
            FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS;
        (*info).FileNameLength = (size_of_val(name.as_slice()) - size_of::<u16>()) as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), name_ptr, name.len());
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileRenameInfoEx,
            info.cast(),
            bytes as u32,
        )
    }
}

fn open_for_rename(path: &Path) -> io::Result<File> {
    let file = File::options()
        .access_mode(DELETE.0 | FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    reject_reparse(&file.metadata()?)?;
    Ok(file)
}

fn atomic_replace_with_backup(
    target: &Path,
    next: &Path,
    backup: &Path,
    original: FileIdentity,
) -> Result<(), String> {
    create_backup_link(target, backup)
        .map_err(|err| atomic_replace_error("Link installed executable to backup", err))?;
    if file_identity(backup).ok() != Some(original) {
        return Err("The backup no longer matches the original executable".into());
    }
    let file = open_for_rename(next).map_err(|err| format!("Open replacement: {err}"))?;
    rename_replace(&file, target).map_err(|err| atomic_replace_error("Install new executable", err))
}

fn remove_sidecar(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {
            reject_reparse(&metadata)?;
            fs::remove_file(path)
        }
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "Unexpected update sidecar")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// Backs up the running `target`, installs the verified copy, and hands it to `launch`
/// together with a handle that blocks writes until the child has mapped the image.
/// Any failure restores the original executable.
fn install_update(
    source: &mut File,
    expected: &str,
    target: &Path,
    launch: impl FnOnce(&Path, File) -> Result<(), String>,
) -> Result<(), String> {
    let next = append_suffix(target, ".new");
    let backup = append_suffix(target, ".old");
    let original = file_identity(target).map_err(|err| format!("Identify installed executable: {err}"))?;
    remove_sidecar(&next).map_err(|err| format!("Clear stale replacement: {err}"))?;
    remove_sidecar(&backup)
        .map_err(|err| format!("Clear previous backup (restart OxiDIR and retry): {err}"))?;
    copy_replacement(source, &next)?;

    let result = (|| {
        atomic_replace_with_backup(target, &next, &backup, original)?;
        let pin = pin_installed(target, expected)?;
        launch(target, pin)
    })();

    if let Err(failure) = result {
        let restored = restore_original(target, &backup, original);
        let _ = remove_sidecar(&next);
        return Err(match restored {
            Ok(()) => format!("{failure}. The previous version was restored"),
            Err(err) => format!("{failure}. Could not restore the previous version: {err}"),
        });
    }
    Ok(())
}

fn copy_replacement(source: &mut File, next: &Path) -> Result<(), String> {
    source
        .seek(SeekFrom::Start(0))
        .map_err(|err| format!("Rewind staged update: {err}"))?;
    let mut copy = File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(next)
        .map_err(|err| format!("Create replacement: {err}"))?;
    let copied = io::copy(source, &mut copy).and_then(|_| copy.sync_all());
    drop(copy);
    copied.map_err(|err| {
        let _ = fs::remove_file(next);
        format!("Copy replacement executable: {err}")
    })
}

fn pin_installed(target: &Path, expected: &str) -> Result<File, String> {
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(target)
        .map_err(|err| format!("Pin installed executable: {err}"))?;
    let actual = sha256_file(&mut file).map_err(|err| format!("Hash installed executable: {err}"))?;
    if !digests_match(&actual, expected) {
        return Err("Installed executable does not match the verified update".into());
    }
    Ok(file)
}

fn restore_original(target: &Path, backup: &Path, original: FileIdentity) -> Result<(), String> {
    if file_identity(target).ok() == Some(original) {
        return remove_sidecar(backup).map_err(|err| format!("Remove backup link: {err}"));
    }
    match file_identity(backup) {
        Ok(id) if id == original => {}
        Ok(_) => return Err("The backup no longer matches the original executable".into()),
        Err(err) => return Err(format!("Inspect backup: {err}")),
    }
    // A just-terminated child can hold its image briefly, so retry the replace.
    let mut last = None;
    for _ in 0..20 {
        if let Ok(file) = open_for_rename(backup) {
            if rename_replace(&file, target).is_ok() {
                return Ok(());
            }
        }
        match move_file(backup, target, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) {
            Ok(()) => return Ok(()),
            Err(err) => last = Some(err),
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!(
        "Move backup into place: {}",
        last.map(|err| err.to_string()).unwrap_or_default()
    ))
}

// ---------------------------------------------------------------------------------------------
// Readiness handshake
// ---------------------------------------------------------------------------------------------

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: closes a handle this wrapper exclusively owns.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn is_valid_ready_event_name(name: &str) -> bool {
    name.len() <= 128
        && name.strip_prefix(READY_EVENT_PREFIX).is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn parse_ready_event_arg(args: &[OsString]) -> Result<Option<String>, String> {
    let Some(index) = args.iter().position(|arg| arg == READY_ARG) else {
        return Ok(None);
    };
    args.get(index + 1)
        .and_then(|value| value.to_str())
        .filter(|name| is_valid_ready_event_name(name))
        .map(|name| Some(name.to_owned()))
        .ok_or_else(|| format!("Invalid {READY_ARG} argument"))
}

fn create_ready_event(name: &str) -> Result<OwnedHandle, String> {
    let name_w = wide(OsStr::new(name));
    // SAFETY: `name_w` is NUL-terminated and outlives the call.
    let handle = unsafe { CreateEventW(None, true, false, PCWSTR(name_w.as_ptr())) }
        .map(OwnedHandle)
        .map_err(|err| format!("Create update readiness event: {err}"))?;
    // SAFETY: reads the calling thread's last-error value set by CreateEventW.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Err("Update readiness event is already in use".into());
    }
    Ok(handle)
}

fn signal_named_event(name: &str) -> Result<(), String> {
    if !is_valid_ready_event_name(name) {
        return Err("Invalid update readiness event".into());
    }
    let name_w = wide(OsStr::new(name));
    // SAFETY: `name_w` is NUL-terminated; the opened handle is closed by `OwnedHandle`.
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name_w.as_ptr()))
            .map(OwnedHandle)
            .map_err(|err| format!("Open update readiness event: {err}"))?;
        SetEvent(event.0).map_err(|err| format!("Signal update readiness: {err}"))
    }
}

fn launch_and_wait_ready(exe: &Path, pin: File, timeout_ms: u32) -> Result<(), String> {
    let name = format!("{READY_EVENT_PREFIX}{}_{}", std::process::id(), nonce());
    let ready = create_ready_event(&name)?;
    let mut child = Command::new(exe)
        .arg(READY_ARG)
        .arg(&name)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|err| format!("Launch updated OxiDIR: {err}"))?;
    drop(pin);
    wait_for_ready(&mut child, ready.0, timeout_ms)
}

/// Waits for `ready` or child exit; a child that times out is terminated.
fn wait_for_ready(child: &mut Child, ready: HANDLE, timeout_ms: u32) -> Result<(), String> {
    let process = HANDLE(child.as_raw_handle());
    // SAFETY: both handles stay open for the duration of the wait.
    let result = unsafe { WaitForMultipleObjects(&[ready, process], false, timeout_ms) };
    let failure = if result == WAIT_OBJECT_0 {
        return Ok(());
    } else if result == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
        // SAFETY: `ready` is a live event handle.
        if unsafe { WaitForSingleObject(ready, 0) } == WAIT_OBJECT_0 {
            return Ok(());
        }
        let code = child.try_wait().ok().flatten().and_then(|status| status.code());
        return Err(match code {
            Some(code) => format!("Updated OxiDIR exited (code {code}) before signaling readiness"),
            None => "Updated OxiDIR exited before signaling readiness".into(),
        });
    } else if result == WAIT_TIMEOUT {
        format!(
            "Updated OxiDIR did not signal readiness within {} s",
            timeout_ms / 1000
        )
    } else {
        format!("Wait for updated OxiDIR: {}", io::Error::last_os_error())
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(failure)
}

struct ApplyLock(OwnedHandle);

impl ApplyLock {
    fn try_acquire(name: PCWSTR) -> Result<Option<Self>, String> {
        // SAFETY: `name` is a NUL-terminated static string.
        let handle = unsafe { CreateMutexW(None, false, name) }
            .map(OwnedHandle)
            .map_err(|err| format!("Open update mutex: {err}"))?;
        // SAFETY: `handle` is a live mutex handle.
        let result = unsafe { WaitForSingleObject(handle.0, 0) };
        if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
            Ok(Some(Self(handle)))
        } else if result == WAIT_TIMEOUT {
            Ok(None)
        } else {
            Err(format!("Acquire update mutex: {}", io::Error::last_os_error()))
        }
    }
}

impl Drop for ApplyLock {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex acquired in `try_acquire`.
        unsafe {
            let _ = ReleaseMutex(self.0 .0);
        }
    }
}

fn cleanup_stale_update_files() {
    let Ok(Some(_lock)) = ApplyLock::try_acquire(APPLY_MUTEX) else {
        return;
    };
    if let Ok(exe) = std::env::current_exe() {
        if validate_target(&exe).is_ok() {
            // `.old` stays locked while a previous instance is still shutting down; retry next launch.
            let _ = remove_sidecar(&append_suffix(&exe, ".old"));
            let _ = remove_sidecar(&append_suffix(&exe, ".new"));
        }
    }
    if let Ok(dir) = updates_dir() {
        cleanup_staging_dir(&dir);
    }
}

fn cleanup_staging_dir(dir: &Path) {
    if ensure_plain_dir(dir).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_staging = name
            .to_str()
            .is_some_and(|name| name.starts_with("OxiDIR-") && name.ends_with(".exe.part"));
        if is_staging {
            let _ = remove_sidecar(&entry.path());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::bench::TempDir;

    const READY_FIXTURE: &str = "fs::updater::tests::readiness_child_fixture";

    #[test]
    fn test_update_check_http_errors() {
        let rate_limit = "GitHub rate limit reached — please try again later.";
        for (status, message) in [
            (404, "No OxiDIR releases are published yet."),
            (403, rate_limit),
            (429, rate_limit),
            (503, "GitHub Releases is temporarily unavailable — please try again later."),
        ] {
            assert_eq!(
                HttpError::Status(status).into_check_outcome(true),
                UpdateCheckOutcome::Error(message.to_string()),
                "HTTP {status}"
            );
            assert_eq!(
                HttpError::Status(status).into_check_outcome(false),
                UpdateCheckOutcome::OfflineOrSkipped,
                "HTTP {status}"
            );
        }
        for manual in [true, false] {
            assert_eq!(
                HttpError::Transport("timed out".into()).into_check_outcome(manual),
                UpdateCheckOutcome::OfflineOrSkipped
            );
        }
    }

    #[test]
    fn test_update_check_user_agent() {
        assert_eq!(USER_AGENT.strip_prefix("OxiDIR-Updater/"), Some(current_app_version()));
    }

    fn candidate(tag: &str) -> ReleaseCandidate {
        ReleaseCandidate {
            tag: tag.into(),
            has_exe: true,
            asset_sha256: Some("ab".repeat(32)),
            has_sums: false,
            body_sha256: None,
            notes: String::new(),
        }
    }

    fn no_sums(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn test_is_newer_version_semver_and_prerelease() {
        for (current, candidate, expected) in [
            ("0.1.0-beta", "0.1.0", true),
            ("0.1.0", "0.1.1-beta", true),
            ("0.1.0-beta", "v0.1.1-beta", true),
            ("0.1.1-beta", "V0.1.1-beta", false),
            ("0.1.1", "v0.1.1-beta", false),
            ("0.1.1", "v0.1.1", false),
            ("0.9.9", "0.10.0-beta", true),
            ("0.99.99", "1.0.0", true),
            ("2.0.0-beta", "1.99.99", false),
            ("0.1.1-beta.2", "0.1.1-beta.10", true),
            ("0.1.1-beta.10", "0.1.1-beta.2", false),
            ("0.1.1-beta.10", "0.1.1-beta.rc", true),
            ("0.1.1-beta", "0.1.1-beta.1", true),
            ("0.1.1+first", "0.1.1+second", false),
        ] {
            assert_eq!(is_newer_version(current, candidate), expected, "{current} vs {candidate}");
        }
        for invalid in ["", "latest", "0.1", "0.1.1.0", "0.01.1", "1.0.0-", "1.0.0-beta.01", "vV1.0.0"] {
            assert!(!is_newer_version("0.0.0", invalid), "{invalid}");
            assert!(!is_newer_version(invalid, "1.0.0"), "{invalid}");
        }
        assert!(Version::parse(current_app_version()).is_some());
    }

    #[test]
    fn test_parse_releases_selects_highest_valid_and_skips_drafts() {
        let hash = "AB".repeat(32);
        let payload = serde_json::json!([
            {"draft": true, "tag_name": "v9.0.0",
             "assets": [{"name": "OxiDIR.exe", "digest": format!("sha256:{hash}")}]},
            {"draft": false, "tag_name": "v0.3.0", "assets": [{"name": "Other.exe"}]},
            {"draft": false, "tag_name": "v0.2.5-beta",
             "assets": [{"name": "OxiDIR.exe", "digest": "sha256:not-a-hash"}], "body": "no checksum"},
            {"draft": false, "tag_name": "v0.2.0-beta", "body": "Faster search.\r\nSHA-256: deadbeef",
             "assets": [{"name": "OxiDIR.exe", "digest": format!("sha256:{hash}")}]},
            {"draft": false, "tag_name": "v0.1.5",
             "assets": [{"name": "OxiDIR.exe", "digest": format!("sha256:{}", "11".repeat(32))}]},
            {"draft": false, "tag_name": "latest", "assets": [{"name": "OxiDIR.exe"}]},
            {"draft": false, "tag_name": "v10.0.0/../../x", "assets": [{"name": "OxiDIR.exe"}]},
            {"draft": false, "tag_name": null}
        ]);
        let releases = parse_releases(&payload.to_string()).unwrap();
        assert_eq!(
            releases.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(),
            ["v0.3.0", "v0.2.5-beta", "v0.2.0-beta", "v0.1.5"]
        );

        let info = select_update(&releases, "0.1.0-beta", no_sums).unwrap().unwrap();
        assert_eq!(
            info,
            UpdateInfo {
                version: "0.2.0-beta".into(),
                tag: "v0.2.0-beta".into(),
                release_url: "https://github.com/chals1029/OxiDIR/releases/tag/v0.2.0-beta".into(),
                download_url:
                    "https://github.com/chals1029/OxiDIR/releases/download/v0.2.0-beta/OxiDIR.exe"
                        .into(),
                expected_sha256: hash.to_ascii_lowercase(),
                notes: "Faster search.\nSHA-256: deadbeef".into(),
            }
        );

        assert_eq!(select_update(&releases, "0.3.0", no_sums).unwrap(), None);
        assert_eq!(select_update(&[], "0.1.0", no_sums).unwrap(), None);
        let unverifiable = [ReleaseCandidate { asset_sha256: None, ..candidate("v0.4.0") }];
        assert!(select_update(&unverifiable, "0.1.0", no_sums).unwrap_err().contains("v0.4.0"));
        assert!(parse_releases(r#"{"message":"rate limited"}"#).is_err());

        let long = "x".repeat(1000);
        let summarized = summarize_notes(&long);
        assert_eq!(summarized.chars().count(), 401);
        assert!(summarized.ends_with('…'));
    }

    #[test]
    fn test_parse_sha256sums_and_body_checksum() {
        let hash = "84BAD5".to_owned() + &"1".repeat(58);
        let lower = hash.to_ascii_lowercase();
        let sums = format!(
            "\u{feff}{}  Other.exe\r\n{hash}  OxiDIR.exe\r\n",
            "22".repeat(32)
        );
        assert_eq!(parse_sha256sums(&sums, UPDATE_ASSET), Some(lower.clone()));
        assert_eq!(parse_sha256sums(&format!("{hash} *OxiDIR.exe"), UPDATE_ASSET), Some(lower.clone()));
        for bad in [
            format!("{hash}  oxidir.exe"),
            format!("{hash}  OxiDIR.exe.sig"),
            format!("{}  OxiDIR.exe", &hash[..63]),
            "garbage".to_owned(),
        ] {
            assert_eq!(parse_sha256sums(&bad, UPDATE_ASSET), None, "{bad}");
        }

        for body in [
            format!("SHA-256: {hash}"),
            format!("**SHA-256**: `{hash}`"),
            format!("| SHA256 | {hash} |"),
            format!("Notes\nSHA256SUMS.txt attached\nSHA-256 `{hash}`."),
        ] {
            assert_eq!(body_sha256(&body), Some(lower.clone()), "{body}");
        }
        for body in [
            String::new(),
            "SHA-256: garbage".into(),
            format!("SHA-256: `{}`", "a".repeat(63)),
            format!("SHA-256: `{}`", "a".repeat(65)),
            format!("UNRELATED-SHA-256: `{}`", "a".repeat(64)),
        ] {
            assert_eq!(body_sha256(&body), None, "{body}");
        }

        let mut release = ReleaseCandidate {
            asset_sha256: None,
            has_sums: true,
            body_sha256: Some("cc".repeat(32)),
            ..candidate("v0.2.0")
        };
        let fetch = |tag: &str| {
            assert_eq!(tag, "v0.2.0");
            Some(format!("{hash}  OxiDIR.exe"))
        };
        let pick = |release: &ReleaseCandidate, fetch: &dyn Fn(&str) -> Option<String>| {
            select_update(std::slice::from_ref(release), "0.1.0", fetch).unwrap().unwrap().expected_sha256
        };
        assert_eq!(pick(&release, &fetch), lower);
        assert_eq!(pick(&release, &no_sums), "cc".repeat(32));
        release.asset_sha256 = Some("dd".repeat(32));
        assert_eq!(pick(&release, &fetch), "dd".repeat(32));
    }

    #[test]
    fn test_url_allowlist_rejects_http_and_untrusted_hosts() {
        assert_eq!(
            parse_allowed_url(RELEASES_API_URL, API_HOSTS).unwrap(),
            ("api.github.com".into(), "/repos/chals1029/OxiDIR/releases?per_page=10".into())
        );
        let signed = "https://release-assets.githubusercontent.com/github-production/1?sig=a%2Fb&x=1";
        assert_eq!(
            parse_allowed_url(signed, ASSET_HOSTS).unwrap().1,
            "/github-production/1?sig=a%2Fb&x=1"
        );
        assert!(parse_allowed_url("https://GitHub.com:443/x#frag", ASSET_HOSTS).is_ok());

        for url in [
            "http://github.com/chals1029/OxiDIR/releases",
            "ftp://github.com/x",
            "github.com/x",
            "https://example.com/OxiDIR.exe",
            "https://github.com.evil.com/x",
            "https://evil.com/github.com",
            "https://github.com@evil.com/x",
            "https://evil.com?github.com",
            "https://github.com:8443/x",
            "https://[::1]/x",
            "https://github.com/x y",
            "https://github.com\\@evil.com/x",
            "https://gіthub.com/x",
            "https://objects.githubusercontent.com/x",
        ] {
            assert!(parse_allowed_url(url, API_HOSTS).is_err(), "{url}");
        }
        assert!(parse_allowed_url("https://api.github.com/x", ASSET_HOSTS).is_err());

        assert_eq!(resolve_redirect("/a/b", "github.com"), "https://github.com/a/b");
        for location in ["//evil.com/x", "http://objects.githubusercontent.com/x", "evil.exe"] {
            let next = resolve_redirect(location, "github.com");
            assert!(parse_allowed_url(&next, ASSET_HOSTS).is_err(), "{location}");
        }

        let releases = [candidate("v99.0.0")];
        let mut info = select_update(&releases, current_app_version(), no_sums).unwrap().unwrap();
        assert_eq!(validated_download(&info).unwrap(), "ab".repeat(32));
        let valid_url = info.download_url.clone();
        for url in [
            valid_url.replace("https://", "http://"),
            "https://example.com/OxiDIR.exe".into(),
            asset_url("v99.0.1", UPDATE_ASSET),
            format!("{valid_url}?x"),
        ] {
            info.download_url = url;
            assert!(validated_download(&info).unwrap_err().contains("URL"));
        }
        info.download_url = valid_url;
        info.expected_sha256 = "123".into();
        assert!(validated_download(&info).unwrap_err().contains("SHA-256"));
        info.expected_sha256 = "ab".repeat(32);
        info.tag = "../v99.0.0".into();
        assert!(validated_download(&info).is_err());
        info.tag = "v0.0.1".into();
        info.version = "0.0.1".into();
        info.download_url = asset_url("v0.0.1", UPDATE_ASSET);
        assert!(validated_download(&info).unwrap_err().contains("not newer"));
    }

    fn minimal_pe() -> [u8; 68] {
        let mut pe = [0u8; 68];
        pe[..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..].copy_from_slice(b"PE\0\0");
        pe
    }

    #[test]
    fn test_validate_pe_header_accepts_current_exe_and_rejects_garbage() {
        let exe = std::env::current_exe().unwrap();
        let mut file = File::open(&exe).unwrap();
        let len = file.metadata().unwrap().len();
        validate_pe(&mut file, len).unwrap();

        let check = |data: &[u8]| validate_pe(&mut io::Cursor::new(data), data.len() as u64);
        let mut pe = minimal_pe();
        assert!(check(&pe).is_ok());
        assert!(check(b"").is_err());
        assert!(check(b"not an executable at all").is_err());
        for len in [2, 63, 64, 67] {
            assert!(check(&pe[..len]).is_err(), "{len}");
        }
        pe[64] = b'X';
        assert!(check(&pe).is_err());
        pe[64] = b'P';
        pe[0] = b'X';
        assert!(check(&pe).is_err());
        pe[0] = b'M';
        pe[60..64].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(check(&pe).is_err());
        pe[60..64].copy_from_slice(&8u32.to_le_bytes());
        assert!(check(&pe).is_err());

        let dir = TempDir::new("updater_verify");
        let mut staged = StagedFile::create(dir.path().join("OxiDIR-v1.exe.part")).unwrap();
        staged.file().write_all(&minimal_pe()).unwrap();
        let digest = format!("{:x}", Sha256::digest(minimal_pe()));
        verify_staged(staged.file(), &digest).unwrap();
        assert!(verify_staged(staged.file(), &"0".repeat(64)).unwrap_err().contains("SHA-256"));
        assert!(StagedFile::create(dir.path().join("OxiDIR-v1.exe.part")).is_err());
        drop(staged);
        assert!(!dir.path().join("OxiDIR-v1.exe.part").exists());

        let junk = b"MZ but definitely not a PE";
        let mut staged = StagedFile::create(dir.path().join("junk.part")).unwrap();
        staged.file().write_all(junk).unwrap();
        let digest = format!("{:x}", Sha256::digest(junk));
        assert!(verify_staged(staged.file(), &digest).unwrap_err().contains("executable"));
    }

    #[test]
    fn readiness_child_fixture() {
        if let Some(name) = std::env::var_os("OXIDIR_TEST_READY_EVENT") {
            signal_named_event(name.to_str().unwrap()).unwrap();
        }
        if std::env::var_os("OXIDIR_TEST_HANG").is_some() {
            loop {
                std::thread::park();
            }
        }
    }

    struct Install {
        _dir: TempDir,
        target: PathBuf,
        backup: PathBuf,
        source: File,
        digest: String,
    }

    fn prepare_install(tag: &str) -> Install {
        let dir = TempDir::new(tag);
        let target = dir.path().join("OxiDIR.exe");
        let staged = dir.path().join("staged.exe.part");
        fs::write(&target, b"original executable").unwrap();
        fs::write(&staged, b"replacement executable").unwrap();
        Install {
            backup: append_suffix(&target, ".old"),
            source: File::open(&staged).unwrap(),
            digest: format!("{:x}", Sha256::digest(b"replacement executable")),
            target,
            _dir: dir,
        }
    }

    fn assert_rolled_back(install: &Install, error: &str, expected: &str) {
        assert!(error.contains(expected), "{error}");
        assert!(error.contains("previous version was restored"), "{error}");
        assert_eq!(fs::read(&install.target).unwrap(), b"original executable");
        assert!(!install.backup.exists());
        assert!(!append_suffix(&install.target, ".new").exists());
    }

    fn fixture_command(envs: &[(&str, &str)]) -> Command {
        fixture_command_at(&std::env::current_exe().unwrap(), envs)
    }

    fn fixture_command_at(exe: &Path, envs: &[(&str, &str)]) -> Command {
        let mut command = Command::new(exe);
        command
            .args(["--exact", READY_FIXTURE, "--test-threads=1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (key, value) in envs {
            command.env(key, value);
        }
        command
    }

    struct RunningFixture(Child);

    impl Drop for RunningFixture {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn test_replace_and_restore_live_executable() {
        let replacement = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("whoami.exe");
        for fail_launch in [false, true] {
            let mut install = prepare_install("updater_live");
            install.source = File::open(&replacement).unwrap();
            install.digest = sha256_file(&mut install.source).unwrap();
            verify_staged(&mut install.source, &install.digest).unwrap();
            fs::copy(std::env::current_exe().unwrap(), &install.target).unwrap();
            let original = file_identity(&install.target).unwrap();
            let name = format!("{READY_EVENT_PREFIX}test_{}", nonce());
            let ready = create_ready_event(&name).unwrap();
            let mut child = RunningFixture(
                fixture_command_at(
                    &install.target,
                    &[("OXIDIR_TEST_READY_EVENT", &name), ("OXIDIR_TEST_HANG", "1")],
                )
                .spawn()
                .unwrap(),
            );
            wait_for_ready(&mut child.0, ready.0, 10_000).unwrap();

            let digest = &install.digest;
            let backup = &install.backup;
            let result = install_update(&mut install.source, digest, &install.target, |exe, _pin| {
                assert!(child.0.try_wait().unwrap().is_none());
                assert_eq!(sha256_file(&mut File::open(exe).unwrap()).unwrap(), *digest);
                assert_eq!(file_identity(backup).unwrap(), original);
                if fail_launch {
                    return Err("Test launch failure".into());
                }
                Ok(())
            });

            assert!(child.0.try_wait().unwrap().is_none());
            assert!(!append_suffix(&install.target, ".new").exists());
            if fail_launch {
                assert!(result.unwrap_err().contains("The previous version was restored"));
                assert_eq!(file_identity(&install.target).unwrap(), original);
                assert!(!install.backup.exists());
            } else {
                result.unwrap();
                assert_eq!(file_identity(&install.backup).unwrap(), original);
                assert_ne!(file_identity(&install.target).unwrap(), original);
            }
        }
    }

    #[test]
    fn test_restore_removes_backup_link_before_swap() {
        let install = prepare_install("updater_backup_link");
        let original = file_identity(&install.target).unwrap();
        create_backup_link(&install.target, &install.backup).unwrap();
        assert_eq!(file_identity(&install.backup).unwrap(), original);

        restore_original(&install.target, &install.backup, original).unwrap();

        assert_eq!(file_identity(&install.target).unwrap(), original);
        assert_eq!(fs::read(&install.target).unwrap(), b"original executable");
        assert!(!install.backup.exists());
    }

    #[test]
    fn test_atomic_swap_and_rollback_on_unready_child() {
        // Child exits without signaling readiness.
        let mut install = prepare_install("updater_exit_early");
        let error = install_update(&mut install.source, &install.digest.clone(), &install.target.clone(), |exe, pin| {
            assert_eq!(fs::read(exe).unwrap(), b"replacement executable");
            assert_eq!(fs::read(&install.backup).unwrap(), b"original executable");
            assert!(File::options().write(true).open(exe).is_err(), "pin must block writes");
            let ready = create_ready_event(&format!("{READY_EVENT_PREFIX}test_{}", nonce())).unwrap();
            let mut child = Command::new("cmd.exe").args(["/C", "exit 3"]).spawn().unwrap();
            drop(pin);
            wait_for_ready(&mut child, ready.0, 5_000)
        })
        .unwrap_err();
        assert_rolled_back(&install, &error, "exited (code 3) before signaling readiness");

        // Child hangs past the readiness timeout and is terminated.
        let mut install = prepare_install("updater_timeout");
        let error = install_update(&mut install.source, &install.digest.clone(), &install.target.clone(), |_, pin| {
            let ready = create_ready_event(&format!("{READY_EVENT_PREFIX}test_{}", nonce())).unwrap();
            let mut child = fixture_command(&[("OXIDIR_TEST_HANG", "1")]).spawn().unwrap();
            drop(pin);
            let result = wait_for_ready(&mut child, ready.0, 300);
            assert!(child.try_wait().unwrap().is_some(), "timed-out child must be terminated");
            result
        })
        .unwrap_err();
        assert_rolled_back(&install, &error, "did not signal readiness");

        // A replacement whose bytes differ from the verified digest is never launched.
        let mut install = prepare_install("updater_tampered");
        let error = install_update(&mut install.source, &"0".repeat(64), &install.target.clone(), |_, _| {
            panic!("unverified replacement must not launch")
        })
        .unwrap_err();
        assert_rolled_back(&install, &error, "does not match the verified update");

        // Child signals readiness through the named event: swap is kept and `.old` holds the original.
        let mut install = prepare_install("updater_ready");
        install_update(&mut install.source, &install.digest.clone(), &install.target.clone(), |_, pin| {
            let name = format!("{READY_EVENT_PREFIX}test_{}", nonce());
            let ready = create_ready_event(&name).unwrap();
            assert!(create_ready_event(&name).is_err(), "event names must be unique");
            let mut child = fixture_command(&[("OXIDIR_TEST_READY_EVENT", &name)]).spawn().unwrap();
            drop(pin);
            let result = wait_for_ready(&mut child, ready.0, 10_000);
            let _ = child.wait();
            result
        })
        .unwrap();
        assert_eq!(fs::read(&install.target).unwrap(), b"replacement executable");
        assert_eq!(fs::read(&install.backup).unwrap(), b"original executable");
        assert!(!append_suffix(&install.target, ".new").exists());
    }

    #[test]
    fn test_ready_event_args_and_apply_mutex() {
        let args = |values: &[&str]| values.iter().map(OsString::from).collect::<Vec<_>>();
        let name = format!("{READY_EVENT_PREFIX}123_abc");
        assert_eq!(parse_ready_event_arg(&args(&["C:\\Users"])).unwrap(), None);
        assert_eq!(parse_ready_event_arg(&args(&[READY_ARG, &name])).unwrap(), Some(name.clone()));
        for bad in [
            args(&[READY_ARG]),
            args(&[READY_ARG, "Global\\Other"]),
            args(&[READY_ARG, "Local\\OxiDIR_UpdateReady_"]),
            args(&[READY_ARG, "Local\\OxiDIR_UpdateReady_a\\b"]),
        ] {
            assert!(parse_ready_event_arg(&bad).is_err(), "{bad:?}");
        }
        assert!(signal_named_event("Local\\Other").is_err());

        let mutex_name = wide(OsStr::new(&format!("Local\\OxiDIR_UpdateTest_{}", nonce())));
        let acquire = || ApplyLock::try_acquire(PCWSTR(mutex_name.as_ptr())).unwrap();
        let held = acquire().unwrap();
        std::thread::scope(|scope| {
            let busy = scope.spawn(|| acquire().is_none());
            assert!(busy.join().unwrap(), "a second apply must not acquire the mutex");
        });
        drop(held);
        std::thread::scope(|scope| {
            let free = scope.spawn(|| acquire().is_some());
            assert!(free.join().unwrap());
        });
    }
}
