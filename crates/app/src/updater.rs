//! Cryptographically verified in-app self-updater powered by `nsh-updater`.
//!
//! Security guarantees:
//! - **Zero background network traffic by default:** checks only run when the user explicitly
//!   clicks "Check for Updates" or opts into startup checks in Settings.
//! - **Compile-time air-gap mode:** compiling `ecclesia-vanity-app` with `--no-default-features`
//!   disables the `updater` feature and strips all HTTP, TLS, and updater crates from the binary.
//! - **Mandatory Ed25519 manifest signature pinning:** every manifest (`latest.json`) must pass
//!   strict Ed25519 verification (`latest.json.sig`) against the pinned release public key before
//!   any version, release note, or download URL is trusted.
//! - **HTTPS-only transport without credentials:** every initial request and redirect hop enforces
//!   `https://` (loopback `http://` is permitted only in unit tests), rejects embedded userinfo,
//!   sends no cookies or `Authorization` headers, and caps response sizes.
//! - **Exact size and SHA-256 verification + atomic swap:** downloaded archives are streamed
//!   through `nsh_updater::Download` and verified before `nsh_updater::install::Installation`
//!   stages and swaps files (with rollback on error and preservation of Inno Setup uninstallers).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Canonical public GitHub repository (`owner/repo`) hosting signed Ecclesia Vanity releases.
pub const DEFAULT_RELEASE_REPO: &str = "EccleSoftLabs/EcclesiaVanity";

/// HTTPS URL of the signed rolling manifest for the opt-in Beta prerelease channel.
pub const DEFAULT_BETA_MANIFEST_URL: &str =
    "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/download/beta-channel/latest.json";

/// Pinned Ed25519 release verifying key (`nsh keygen`'s `.pub`, 32-byte base64) used to verify
/// `latest.json.sig` signatures unless overridden at compile time via
/// `ECCLESIA_UPDATER_PUBLIC_KEY`.
pub const DEFAULT_UPDATER_PUBLIC_KEY: &str = "3wcLvcesztB2U0N9KNaA/4ilI6FsG9qAx2ebizKcRRo=";

/// Whether this binary was compiled with the `updater` Cargo feature enabled.
///
/// When `false` (`--no-default-features`), no HTTP, TLS, or self-updater crates are linked into
/// the binary.
pub const UPDATER_COMPILED: bool = cfg!(feature = "updater");

/// Returns the active Ed25519 public key used to verify signed update manifests.
#[must_use]
pub fn active_public_key() -> &'static str {
    option_env!("ECCLESIA_UPDATER_PUBLIC_KEY")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_UPDATER_PUBLIC_KEY)
}

/// Returns the active GitHub `owner/repo` slug used for the Stable release channel.
#[must_use]
pub fn active_release_repo() -> &'static str {
    option_env!("ECCLESIA_UPDATER_REPO")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_RELEASE_REPO)
}

/// Returns the HTTPS manifest URL used for the opt-in Beta release channel.
#[must_use]
pub fn active_beta_manifest_url() -> String {
    if let Some(custom) = option_env!("ECCLESIA_UPDATER_BETA_URL")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return custom.to_owned();
    }
    let repo = active_release_repo();
    if repo == DEFAULT_RELEASE_REPO {
        DEFAULT_BETA_MANIFEST_URL.to_owned()
    } else {
        format!("https://github.com/{repo}/releases/download/beta-channel/latest.json")
    }
}

/// Returns the canonical GitHub Releases web URL for manual downloads and verification.
#[must_use]
pub fn releases_page_url() -> String {
    format!("https://github.com/{}/releases", active_release_repo())
}

/// Release feed channel selected by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    /// Official non-prerelease GitHub Releases (`releases/latest/download/latest.json`).
    Stable,
    /// Opt-in Beta channel including signed prereleases (`beta-channel/latest.json`).
    Beta,
}

impl Default for UpdateChannel {
    fn default() -> Self {
        if ecclesia_vanity_core::APP_VERSION.contains('-') {
            Self::Beta
        } else {
            Self::Stable
        }
    }
}

impl UpdateChannel {
    /// Short display name for Settings UI controls.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Beta => "Beta",
        }
    }

    /// Brief explanation shown in Settings tooltips and status descriptions.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Stable => "Official stable GitHub Releases only (signed Ed25519 manifest).",
            Self::Beta => "Includes signed beta prereleases and stable releases.",
        }
    }
}

/// Verified metadata for a newer release discovered from a signed manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Semantic version offered by the signed manifest (strictly newer than the running app).
    pub version: String,
    /// Optional release notes included in the signed manifest.
    pub notes: Option<String>,
    /// Verified HTTPS URL for the platform archive (or release page when `sha256` is absent).
    pub url: String,
    /// Expected lowercase hex SHA-256 digest of the archive from the signed manifest.
    pub sha256: Option<String>,
    /// Expected byte size of the archive from the signed manifest, if specified.
    pub size: Option<u64>,
    /// Whether this running desktop installation supports atomic in-place self-replacement.
    pub can_install: bool,
    /// Human-readable reason when `can_install` is `false` (dev build, read-only dir, mobile).
    pub cannot_install_reason: Option<String>,
    /// Release channel that offered this update.
    pub channel: UpdateChannel,
}

/// Reactive UI state machine for the Settings Software Updates panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    /// No update check has run yet in this session (zero outbound network calls).
    #[default]
    Idle,
    /// Binary was compiled with `--no-default-features` (strict air-gapped offline build).
    OfflineBuild,
    /// Currently fetching and verifying the signed manifest + Ed25519 signature.
    Checking {
        /// Channel currently being queried.
        channel: UpdateChannel,
    },
    /// Signed manifest verified cleanly and the running app is already current.
    UpToDate {
        /// Channel that was verified.
        channel: UpdateChannel,
        /// UTC timestamp (`HH:MM:SS UTC`) of the completed check.
        checked_at: String,
    },
    /// A cryptographically verified newer release is available.
    Available(UpdateInfo),
    /// Currently streaming and SHA-256 verifying the release archive.
    Downloading {
        /// Release being downloaded.
        info: UpdateInfo,
        /// Verified bytes received so far.
        received: u64,
        /// Expected total bytes from the signed manifest or HTTP response.
        total: Option<u64>,
    },
    /// Archive downloaded and verified against the signed manifest's SHA-256 and byte size.
    ReadyToInstall {
        /// Verified release metadata.
        info: UpdateInfo,
        /// Local path to the verified release archive awaiting staging/installation.
        archive_path: PathBuf,
    },
    /// Archive unpacked, verified, and staged beside the app to swap cleanly on normal exit.
    StagedForQuit {
        /// Verified release metadata staged for next quit/relaunch.
        info: UpdateInfo,
    },
    /// Swapping verified files into place and preparing to relaunch.
    Installing {
        /// Version being installed.
        version: String,
    },
    /// Last check, download, or install failed cleanly without modifying the installed app.
    Error {
        /// Actionable, human-readable error message.
        message: String,
    },
}

impl UpdatePhase {
    /// Returns the verified [`UpdateInfo`] if an update is currently available, downloading, ready,
    /// or staged.
    #[must_use]
    pub fn available_info(&self) -> Option<&UpdateInfo> {
        match self {
            Self::Available(info)
            | Self::Downloading { info, .. }
            | Self::ReadyToInstall { info, .. }
            | Self::StagedForQuit { info } => Some(info),
            Self::Idle
            | Self::OfflineBuild
            | Self::Checking { .. }
            | Self::UpToDate { .. }
            | Self::Installing { .. }
            | Self::Error { .. } => None,
        }
    }

    /// Returns `true` when an async check, download, or install operation is currently running.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking { .. } | Self::Downloading { .. } | Self::Installing { .. }
        )
    }
}

/// Formats a byte count cleanly for download progress labels (e.g. `12.4 MB`).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Runs once at desktop binary startup to record the executable path for restarts and clean up
/// any `.nsh-updater-old-*` leftovers from an earlier self-update.
pub fn startup_housekeeping() {
    nsh_core::restart::remember_program();
    #[cfg(feature = "updater")]
    imp::cleanup_leftovers();
}

/// Finishes any staged "Install on Quit" update after the desktop UI event loop exits cleanly.
pub fn finish_staged_on_quit() {
    #[cfg(feature = "updater")]
    imp::finish_staged_on_quit();
}

/// Returns `true` when `exe` lives inside a Cargo `target/debug` or `target/release` build
/// directory so development runs never overwrite build artifacts in-place.
#[must_use]
pub fn is_cargo_dev_binary(exe: &Path) -> bool {
    let parts: Vec<String> = exe
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    for pair in parts.windows(2) {
        if pair[0] == "target" && matches!(pair[1].as_str(), "debug" | "release") {
            return true;
        }
    }
    for triple in parts.windows(3) {
        if triple[0] == "target" && matches!(triple[2].as_str(), "debug" | "release" | "deps") {
            return true;
        }
    }
    false
}

/// Checks for a signed update on `channel` using `nsh-updater` and returns `Ok(Some(UpdateInfo))`
/// when a strictly newer verified version exists for this platform, or `Ok(None)` when up to date.
#[cfg(feature = "updater")]
pub fn check_for_update_blocking(channel: UpdateChannel) -> Result<Option<UpdateInfo>, String> {
    imp::check_for_update_blocking(channel)
}

/// Offline-build stub when compiled with `--no-default-features`.
#[cfg(not(feature = "updater"))]
pub fn check_for_update_blocking(_channel: UpdateChannel) -> Result<Option<UpdateInfo>, String> {
    Err("This binary was built in strict offline mode (--no-default-features); in-app updates are compiled out.".to_owned())
}

/// Downloads and verifies the update archive for `info` into the app's updates cache directory,
/// invoking `on_progress(received, total)` as bytes arrive and respecting `cancel`.
#[cfg(feature = "updater")]
pub fn download_update_blocking(
    info: &UpdateInfo,
    cancel: &std::sync::atomic::AtomicBool,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, String> {
    imp::download_update_blocking(info, cancel, on_progress)
}

/// Offline-build stub when compiled with `--no-default-features`.
#[cfg(not(feature = "updater"))]
pub fn download_update_blocking(
    _info: &UpdateInfo,
    _cancel: &std::sync::atomic::AtomicBool,
    _on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, String> {
    Err("This binary was built in strict offline mode (--no-default-features); in-app updates are compiled out.".to_owned())
}

/// Unpacks and verifies the downloaded archive beside the installed app so it swaps cleanly on
/// normal app exit ("Install on Quit").
#[cfg(feature = "updater")]
pub fn stage_for_quit(archive_path: &Path) -> Result<(), String> {
    imp::stage_for_quit(archive_path)
}

/// Offline-build stub when compiled with `--no-default-features`.
#[cfg(not(feature = "updater"))]
pub fn stage_for_quit(_archive_path: &Path) -> Result<(), String> {
    Err("This binary was built in strict offline mode (--no-default-features); in-app updates are compiled out.".to_owned())
}

/// Stages (if not already staged) and swaps the verified update into place immediately, ready for
/// `nsh_core::element::desktop::restart()`.
#[cfg(feature = "updater")]
pub fn install_for_immediate_restart(archive_path: Option<&Path>) -> Result<(), String> {
    imp::install_for_immediate_restart(archive_path)
}

/// Offline-build stub when compiled with `--no-default-features`.
#[cfg(not(feature = "updater"))]
pub fn install_for_immediate_restart(_archive_path: Option<&Path>) -> Result<(), String> {
    Err("This binary was built in strict offline mode (--no-default-features); in-app updates are compiled out.".to_owned())
}

#[cfg(feature = "updater")]
mod imp {
    use std::{
        collections::BTreeMap,
        fs,
        io::{Read as _, Write as _},
        path::{Path, PathBuf},
        sync::{
            Mutex, OnceLock,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use nsh_updater::install::{Installation, Staged};

    use super::{
        UpdateChannel, UpdateInfo, active_beta_manifest_url, active_public_key,
        active_release_repo, is_cargo_dev_binary,
    };
    use crate::APP_ID;

    const MAX_REDIRECTS: usize = 5;
    const MAX_MANIFEST_BYTES: usize = 512 * 1024;
    const MAX_SIG_BYTES: usize = 4 * 1024;
    const MAX_ARCHIVE_BYTES_FALLBACK: u64 = 256 * 1024 * 1024;
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
    const READ_TIMEOUT: Duration = Duration::from_secs(60);

    static STAGED_ON_QUIT: Mutex<Option<Staged>> = Mutex::new(None);

    pub(super) fn cleanup_leftovers() {
        if let Ok(inst) = detect_installation() {
            inst.remove_leftovers();
        }
    }

    pub(super) fn finish_staged_on_quit() {
        let staged = STAGED_ON_QUIT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(staged) = staged
            && let Err(err) = staged.finish()
        {
            eprintln!("updater: failed to apply staged update on exit: {err}");
        }
    }

    fn detect_installation() -> Result<Installation, String> {
        #[cfg(not(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "macos",
            windows
        )))]
        {
            return Err(
                "In-place self-updates are supported on desktop builds; download from GitHub Releases."
                    .to_owned(),
            );
        }

        #[cfg(any(
            all(target_os = "linux", not(target_env = "ohos")),
            target_os = "macos",
            windows
        ))]
        {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Unable to locate current executable: {e}"))?;
            if is_cargo_dev_binary(&exe) {
                return Err(
                    "Running from a Cargo development build directory; use an installed release or download the archive manually."
                        .to_owned(),
                );
            }
            let root = installation_root_for(&exe)
                .ok_or_else(|| "Unable to determine application install directory.".to_owned())?;
            let inst = Installation::directory(&root, &exe)
                .ok_or_else(|| "Executable is outside its installation directory.".to_owned())?;
            if !inst.can_install() {
                return Err(
                    "Installed in a read-only system directory; download the release installer to update."
                        .to_owned(),
                );
            }
            Ok(inst)
        }
    }

    fn installation_root_for(exe: &Path) -> Option<PathBuf> {
        let parent = exe.parent()?;
        #[cfg(target_os = "macos")]
        {
            if parent.file_name().is_some_and(|n| n == "MacOS")
                && let Some(contents) = parent.parent()
                && contents.file_name().is_some_and(|n| n == "Contents")
                && let Some(bundle) = contents.parent()
                && bundle.extension().is_some_and(|e| e == "app")
            {
                return Some(bundle.to_owned());
            }
        }
        Some(parent.to_owned())
    }

    pub(super) fn build_config(
        channel: UpdateChannel,
        current_version: &str,
        repo: &str,
        beta_url: &str,
        public_key: &str,
    ) -> Result<nsh_updater::Config, String> {
        let mut cfg = nsh_updater::Config::default();
        cfg.id = APP_ID.to_owned();
        cfg.version = current_version.to_owned();
        cfg.name = Some("Ecclesia Vanity".to_owned());
        cfg.github = Some(repo.to_owned());
        cfg.public_key = Some(public_key.to_owned());
        cfg.channels = BTreeMap::from([("beta".to_owned(), beta_url.to_owned())]);
        cfg.validate()
            .map_err(|e| format!("Invalid updater configuration: {e}"))?;
        match channel {
            UpdateChannel::Stable => Ok(cfg),
            UpdateChannel::Beta => cfg
                .channel("beta")
                .map_err(|e| format!("Invalid beta update channel: {e}")),
        }
    }

    pub(super) fn check_for_update_blocking(
        channel: UpdateChannel,
    ) -> Result<Option<UpdateInfo>, String> {
        let cfg = build_config(
            channel,
            ecclesia_vanity_core::APP_VERSION,
            active_release_repo(),
            &active_beta_manifest_url(),
            active_public_key(),
        )?;
        check_with_config(&cfg, channel, &nsh_updater::platform(), false)
    }

    pub(super) fn check_with_config(
        cfg: &nsh_updater::Config,
        channel: UpdateChannel,
        platform_key: &str,
        allow_loopback_http: bool,
    ) -> Result<Option<UpdateInfo>, String> {
        let manifest_url = cfg.manifest_url();
        let sig_url = cfg.signature_url().ok_or_else(|| {
            "Updater public key is missing; refusing unsigned manifest.".to_owned()
        })?;

        let manifest_bytes =
            http_get_bytes(&manifest_url, MAX_MANIFEST_BYTES, None, allow_loopback_http)
                .map_err(|e| format!("Could not fetch update manifest: {e}"))?;
        let sig_bytes = http_get_bytes(&sig_url, MAX_SIG_BYTES, None, allow_loopback_http)
            .map_err(|e| {
                format!("Could not fetch Ed25519 manifest signature (unsigned updates are rejected): {e}")
            })?;

        let available = cfg
            .check(&manifest_bytes, Some(&sig_bytes), platform_key)
            .map_err(|e| format!("Update verification failed: {e}"))?;

        let Some(avail) = available else {
            return Ok(None);
        };

        let (can_install, cannot_install_reason) = if avail.sha256.is_none() {
            (
                false,
                Some("This platform updates via the release download page.".to_owned()),
            )
        } else {
            match detect_installation() {
                Ok(_) => (true, None),
                Err(reason) => (false, Some(reason)),
            }
        };

        Ok(Some(UpdateInfo {
            version: avail.version,
            notes: avail.notes,
            url: avail.url,
            sha256: avail.sha256,
            size: avail.size,
            can_install,
            cannot_install_reason,
            channel,
        }))
    }

    fn updates_cache_dir() -> PathBuf {
        nsh_engine::support_dir()
            .map(|base| base.join(APP_ID))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("updates")
    }

    pub(super) fn download_update_blocking(
        info: &UpdateInfo,
        cancel: &AtomicBool,
        on_progress: impl FnMut(u64, Option<u64>),
    ) -> Result<PathBuf, String> {
        download_to_dir(info, &updates_cache_dir(), cancel, on_progress, false)
    }

    pub(super) fn download_to_dir(
        info: &UpdateInfo,
        dest_dir: &Path,
        cancel: &AtomicBool,
        on_progress: impl FnMut(u64, Option<u64>),
        allow_loopback_http: bool,
    ) -> Result<PathBuf, String> {
        let sha = info
            .sha256
            .as_deref()
            .ok_or_else(|| "Manifest entry has no SHA-256 digest; refusing download.".to_owned())?;

        create_private_dir(dest_dir)?;

        let ext = if info.url.ends_with(".tar.gz") {
            "tar.gz"
        } else if info.url.ends_with(".zip") {
            "zip"
        } else {
            "archive"
        };
        let safe_ver: String = info
            .version
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let pid = std::process::id();
        let part_path = dest_dir.join(format!("update-{safe_ver}-{pid}.{ext}.part"));
        let final_path = dest_dir.join(format!("update-{safe_ver}.{ext}"));

        let result = stream_verified_download(
            &info.url,
            sha,
            info.size,
            &part_path,
            cancel,
            on_progress,
            allow_loopback_http,
        );
        if let Err(err) = result {
            let _ = fs::remove_file(&part_path);
            return Err(err);
        }

        let _ = fs::remove_file(&final_path);
        fs::rename(&part_path, &final_path).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("Failed to finalize verified update archive: {e}")
        })?;
        Ok(final_path)
    }

    pub(super) fn stage_for_quit(archive_path: &Path) -> Result<(), String> {
        let inst = detect_installation()?;
        let staged = inst
            .stage(archive_path)
            .map_err(|e| format!("Failed to stage verified update archive: {e}"))?;
        let mut guard = STAGED_ON_QUIT.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(staged);
        let _ = fs::remove_file(archive_path);
        Ok(())
    }

    pub(super) fn install_for_immediate_restart(archive_path: Option<&Path>) -> Result<(), String> {
        let already_staged = STAGED_ON_QUIT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let staged = match already_staged {
            Some(staged) => staged,
            None => {
                let archive = archive_path
                    .ok_or_else(|| "No verified update archive is ready to install.".to_owned())?;
                let inst = detect_installation()?;
                inst.stage(archive)
                    .map_err(|e| format!("Failed to stage verified update archive: {e}"))?
            }
        };
        staged
            .finish()
            .map_err(|e| format!("Failed to swap updated files into place: {e}"))?;
        if let Some(archive) = archive_path {
            let _ = fs::remove_file(archive);
        }
        Ok(())
    }

    fn create_private_dir(dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create updates directory {}: {e}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }

    fn is_loopback_host(host: &str) -> bool {
        let lower = host.to_ascii_lowercase();
        matches!(lower.as_str(), "localhost" | "127.0.0.1" | "[::1]")
    }

    pub(super) fn validate_transport_url(
        url: &str,
        allow_loopback_http: bool,
    ) -> Result<(), String> {
        let trimmed = url.trim();
        let Some((scheme, rest)) = trimmed.split_once("://") else {
            return Err("Update URL must use https://".to_owned());
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        if authority.is_empty() || authority.contains('\\') {
            return Err("Malformed update URL".to_owned());
        }
        if authority.contains('@') {
            return Err("Update URLs must not contain embedded credentials".to_owned());
        }
        let host = if authority.starts_with('[') {
            let close = authority
                .find(']')
                .ok_or_else(|| "Malformed IPv6 host in update URL".to_owned())?;
            &authority[..=close]
        } else {
            authority.split_once(':').map_or(authority, |(h, _)| h)
        };
        if scheme.eq_ignore_ascii_case("https") {
            return Ok(());
        }
        if allow_loopback_http && scheme.eq_ignore_ascii_case("http") && is_loopback_host(host) {
            return Ok(());
        }
        Err(format!("Refusing non-HTTPS update URL: {trimmed}"))
    }

    fn resolve_redirect(base: &str, location: &str) -> Result<String, String> {
        let loc = location.trim();
        if loc.is_empty() {
            return Err("Empty redirect Location header".to_owned());
        }
        if loc.contains("://") {
            return Ok(loc.to_owned());
        }
        let Some((scheme, rest)) = base.split_once("://") else {
            return Err("Invalid base URL for redirect".to_owned());
        };
        if loc.starts_with("//") {
            return Ok(format!("{scheme}:{loc}"));
        }
        let origin_end = rest.find('/').unwrap_or(rest.len());
        let origin = format!("{scheme}://{}", &rest[..origin_end]);
        if loc.starts_with('/') {
            return Ok(format!("{origin}{loc}"));
        }
        let clean_base = base.split(['?', '#']).next().unwrap_or(base);
        match clean_base.rfind('/') {
            Some(idx) => Ok(format!("{}{loc}", &clean_base[..=idx])),
            None => Ok(format!("{origin}/{loc}")),
        }
    }

    fn http_agent(direct_loopback: bool) -> &'static ureq::Agent {
        static PROXIED: OnceLock<ureq::Agent> = OnceLock::new();
        static DIRECT: OnceLock<ureq::Agent> = OnceLock::new();
        let slot = if direct_loopback { &DIRECT } else { &PROXIED };
        slot.get_or_init(|| {
            let builder = ureq::Agent::config_builder()
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .timeout_recv_body(Some(READ_TIMEOUT))
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                        .build(),
                )
                .http_status_as_error(false)
                .max_redirects(0)
                .max_redirects_will_error(false);
            let builder = if direct_loopback {
                builder.proxy(None)
            } else {
                builder
            };
            builder.build().into()
        })
    }

    fn open_get_response(
        initial_url: &str,
        cancel: Option<&AtomicBool>,
        allow_loopback_http: bool,
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let mut current = initial_url.to_owned();
        let user_agent = format!("EcclesiaVanity/{}", ecclesia_vanity_core::APP_VERSION);

        for hop in 0..=MAX_REDIRECTS {
            if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                return Err("Update download cancelled.".to_owned());
            }
            validate_transport_url(&current, allow_loopback_http)?;

            let direct = allow_loopback_http && current.starts_with("http://");
            let response = http_agent(direct)
                .get(&current)
                .header("User-Agent", &user_agent)
                .header("Accept-Encoding", "identity")
                .call()
                .map_err(|e| format!("Network request failed: {e}"))?;

            let status = response.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if hop == MAX_REDIRECTS {
                    return Err("Too many HTTP redirects while fetching update.".to_owned());
                }
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| "Redirect response missing Location header.".to_owned())?;
                current = resolve_redirect(&current, location)?;
                continue;
            }
            if status == 404 {
                return Err(
                    "No signed update manifest is published on this channel yet (HTTP 404)."
                        .to_owned(),
                );
            }
            if status != 200 {
                return Err(format!("Update server returned HTTP {status}."));
            }
            return Ok(response);
        }

        Err("Too many HTTP redirects while fetching update.".to_owned())
    }

    pub(super) fn http_get_bytes(
        url: &str,
        max_bytes: usize,
        cancel: Option<&AtomicBool>,
        allow_loopback_http: bool,
    ) -> Result<Vec<u8>, String> {
        let response = open_get_response(url, cancel, allow_loopback_http)?;
        let mut reader = response.into_body().into_reader();
        let mut out = Vec::new();
        let mut buf = [0u8; 16 * 1024];

        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                return Err("Update request cancelled.".to_owned());
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Failed reading update response: {e}"))?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n) > max_bytes {
                return Err(format!(
                    "Update response exceeded safety limit of {max_bytes} bytes."
                ));
            }
            out.extend_from_slice(&buf[..n]);
        }

        Ok(out)
    }

    fn stream_verified_download(
        url: &str,
        expected_sha256: &str,
        expected_size: Option<u64>,
        part_path: &Path,
        cancel: &AtomicBool,
        mut on_progress: impl FnMut(u64, Option<u64>),
        allow_loopback_http: bool,
    ) -> Result<(), String> {
        let response = open_get_response(url, Some(cancel), allow_loopback_http)?;
        let content_len = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let total = expected_size.or(content_len);
        let hard_cap = expected_size.unwrap_or(MAX_ARCHIVE_BYTES_FALLBACK);

        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(part_path)
            .map_err(|e| format!("Failed to open temporary download file: {e}"))?;

        let mut verifier = nsh_updater::Download::new(expected_sha256, expected_size);
        let mut reader = response.into_body().into_reader();
        let mut buf = [0u8; 32 * 1024];

        on_progress(0, total);
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("Update download cancelled.".to_owned());
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Failed while downloading update archive: {e}"))?;
            if n == 0 {
                break;
            }
            let chunk = &buf[..n];
            let received = verifier
                .update(chunk)
                .map_err(|e| format!("Archive integrity check failed: {e}"))?;
            if received > hard_cap {
                return Err("Update archive exceeded maximum allowed size.".to_owned());
            }
            file.write_all(chunk)
                .map_err(|e| format!("Failed writing temporary update archive: {e}"))?;
            on_progress(received, total);
        }

        file.sync_all()
            .map_err(|e| format!("Failed flushing verified update archive: {e}"))?;
        drop(file);

        verifier
            .finish()
            .map_err(|e| format!("Downloaded archive failed SHA-256 verification: {e}"))?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use std::{
            collections::HashMap,
            net::TcpListener,
            sync::{Arc, atomic::AtomicBool},
            thread,
        };

        use super::*;
        use crate::updater::{
            DEFAULT_BETA_MANIFEST_URL, DEFAULT_RELEASE_REPO, DEFAULT_UPDATER_PUBLIC_KEY,
        };

        // Throwaway unit-test-only Ed25519 vector (never used for real releases).
        const TEST_SECRET_KEY: &str = "vQzUNomgvnSYh730LmUSpK9FgSeTZKmm6gioJaZxgR8=";
        const TEST_PUBLIC_KEY: &str = "FxuwDvP7LJLRzgD53xyTmyu5Gw2Fdu+BIGNq8hYMdSg=";

        type MockRoute = (u16, Vec<(String, String)>, Vec<u8>);
        type MockRoutes = HashMap<String, MockRoute>;

        fn spawn_mock_http_server(routes: MockRoutes) -> (String, thread::JoinHandle<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            let addr = listener.local_addr().expect("local addr");
            let routes = Arc::new(routes);
            let handle = thread::spawn(move || {
                // Handle a bounded number of requests so test threads always exit cleanly.
                let _ = listener.set_nonblocking(false);
                for stream in listener.incoming().take(12) {
                    let Ok(mut stream) = stream else {
                        break;
                    };
                    let mut req_buf = [0u8; 4096];
                    let n = stream.read(&mut req_buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&req_buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");
                    if path == "/__shutdown" {
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                        break;
                    }
                    if let Some((status, headers, body)) = routes.get(path) {
                        let reason = match *status {
                            200 => "OK",
                            302 => "Found",
                            404 => "Not Found",
                            _ => "Status",
                        };
                        let mut head = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                            body.len()
                        );
                        for (k, v) in headers {
                            head.push_str(&format!("{k}: {v}\r\n"));
                        }
                        head.push_str("\r\n");
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(body);
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    let _ = stream.flush();
                }
            });
            (format!("http://{addr}"), handle)
        }

        fn shutdown_mock_server(base: &str, handle: thread::JoinHandle<()>) {
            let _ = http_get_bytes(&format!("{base}/__shutdown"), 64, None, true);
            let _ = handle.join();
        }

        fn append_tar_entry(out: &mut Vec<u8>, name: &str, is_dir: bool, data: &[u8]) {
            let mut hdr = [0u8; 512];
            let name_bytes = name.as_bytes();
            hdr[..name_bytes.len()].copy_from_slice(name_bytes);
            hdr[100..108].copy_from_slice(b"0000755\0");
            hdr[108..116].copy_from_slice(b"0000000\0");
            hdr[116..124].copy_from_slice(b"0000000\0");
            let size_octal = format!("{:011o}\0", if is_dir { 0 } else { data.len() });
            hdr[124..136].copy_from_slice(size_octal.as_bytes());
            hdr[136..148].copy_from_slice(b"00000000000\0");
            hdr[148..156].copy_from_slice(b"        ");
            hdr[156] = if is_dir { b'5' } else { b'0' };
            hdr[257..263].copy_from_slice(b"ustar\0");
            hdr[263..265].copy_from_slice(b"00");
            let sum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
            let cksum = format!("{sum:06o}\0 ");
            hdr[148..156].copy_from_slice(cksum.as_bytes());
            out.extend_from_slice(&hdr);
            if !is_dir && !data.is_empty() {
                out.extend_from_slice(data);
                let rem = data.len() % 512;
                if rem != 0 {
                    out.resize(out.len() + (512 - rem), 0);
                }
            }
        }

        fn make_valid_update_tar(exe_name: &str, payload: &[u8]) -> Vec<u8> {
            let mut out = Vec::new();
            append_tar_entry(&mut out, "EcclesiaVanity/", true, &[]);
            append_tar_entry(
                &mut out,
                &format!("EcclesiaVanity/{exe_name}"),
                false,
                payload,
            );
            append_tar_entry(&mut out, "EcclesiaVanity/bin/", true, &[]);
            append_tar_entry(
                &mut out,
                &format!("EcclesiaVanity/bin/cli-{exe_name}"),
                false,
                b"new-cli-binary",
            );
            out.resize(out.len() + 1024, 0);
            out
        }

        #[test]
        fn pinned_default_public_key_and_channel_configs_validate() {
            let stable = build_config(
                UpdateChannel::Stable,
                "0.1.0-beta.1",
                DEFAULT_RELEASE_REPO,
                DEFAULT_BETA_MANIFEST_URL,
                DEFAULT_UPDATER_PUBLIC_KEY,
            )
            .expect("stable config validates");
            assert_eq!(
                stable.manifest_url(),
                "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/latest/download/latest.json"
            );
            assert_eq!(
                stable.signature_url().as_deref(),
                Some(
                    "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/latest/download/latest.json.sig"
                )
            );

            let beta = build_config(
                UpdateChannel::Beta,
                "0.1.0-beta.1",
                DEFAULT_RELEASE_REPO,
                DEFAULT_BETA_MANIFEST_URL,
                DEFAULT_UPDATER_PUBLIC_KEY,
            )
            .expect("beta config validates");
            assert_eq!(beta.manifest_url(), DEFAULT_BETA_MANIFEST_URL);
            assert_eq!(
                beta.signature_url().as_deref(),
                Some(
                    "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/download/beta-channel/latest.json.sig"
                )
            );
        }

        #[test]
        fn transport_url_validator_rejects_plain_http_and_embedded_credentials() {
            assert!(validate_transport_url("https://github.com/a/b/latest.json", false).is_ok());
            assert!(validate_transport_url("http://evil.example/latest.json", false).is_err());
            assert!(validate_transport_url("http://evil.example/latest.json", true).is_err());
            assert!(validate_transport_url("https://user:pass@github.com/x", false).is_err());
            assert!(validate_transport_url("http://127.0.0.1:8080/latest.json", false).is_err());
            assert!(validate_transport_url("http://127.0.0.1:8080/latest.json", true).is_ok());
        }

        #[test]
        fn dev_cargo_target_paths_are_blocked_from_in_place_overwrite() {
            assert!(is_cargo_dev_binary(Path::new(
                "target/debug/ecclesia-vanity.exe"
            )));
            assert!(is_cargo_dev_binary(Path::new(
                "target/release/ecclesia-vanity"
            )));
            assert!(is_cargo_dev_binary(Path::new(
                "target/x86_64-pc-windows-msvc/release/ecclesia-vanity.exe"
            )));
            assert!(!is_cargo_dev_binary(Path::new(
                "AppData/Local/Programs/Ecclesia Vanity/ecclesia-vanity.exe"
            )));
        }

        #[test]
        fn signed_manifest_end_to_end_check_download_verify_and_install_preserves_uninstaller() {
            let exe_name = if cfg!(windows) {
                "ecclesia-vanity.exe"
            } else {
                "ecclesia-vanity"
            };
            let archive_bytes = make_valid_update_tar(exe_name, b"v0.2.0-updated-binary");
            let archive_sha = nsh_updater::sha256(&archive_bytes);
            let plat = nsh_updater::platform();

            let mut routes: MockRoutes = HashMap::new();
            routes.insert(
                "/EcclesiaVanity-0.2.0.tar".to_owned(),
                (200, Vec::new(), archive_bytes.clone()),
            );

            // Construct manifest with relative archive URL so it resolves cleanly against server.
            let manifest_json = serde_json::to_vec(&serde_json::json!({
                "id": APP_ID,
                "version": "0.2.0",
                "notes": "Faster GPU kernel and signed self-updater.",
                "platforms": {
                    plat.clone(): {
                        "url": "EcclesiaVanity-0.2.0.tar",
                        "sha256": archive_sha,
                        "size": archive_bytes.len() as u64,
                    }
                }
            }))
            .expect("serialize manifest");
            let sig = nsh_updater::sign(TEST_SECRET_KEY, &manifest_json).expect("sign manifest");
            routes.insert("/latest.json".to_owned(), (200, Vec::new(), manifest_json));
            routes.insert(
                "/latest.json.sig".to_owned(),
                (200, Vec::new(), sig.into_bytes()),
            );

            let (base, server) = spawn_mock_http_server(routes);

            let mut cfg = nsh_updater::Config::default();
            cfg.id = APP_ID.to_owned();
            cfg.version = "0.1.0-beta.1".to_owned();
            cfg.url = Some(format!("{base}/latest.json"));
            cfg.public_key = Some(TEST_PUBLIC_KEY.to_owned());
            cfg.validate().expect("loopback config validates");

            let found = check_with_config(&cfg, UpdateChannel::Beta, &plat, true)
                .expect("verified update check succeeds")
                .expect("newer version 0.2.0 detected");
            assert_eq!(found.version, "0.2.0");
            assert_eq!(
                found.notes.as_deref(),
                Some("Faster GPU kernel and signed self-updater.")
            );
            assert_eq!(found.sha256.as_deref(), Some(archive_sha.as_str()));

            let cache_dir = tempfile::tempdir().expect("cache dir");
            let cancel = AtomicBool::new(false);
            let mut last_received = 0u64;
            let archive_path = download_to_dir(
                &found,
                cache_dir.path(),
                &cancel,
                |rec, _| {
                    last_received = rec;
                },
                true,
            )
            .expect("verified download succeeds");
            assert_eq!(last_received, archive_bytes.len() as u64);
            assert!(archive_path.is_file());

            // Simulate an installed app directory (with Inno Setup uninstaller files on Windows).
            let install_parent = tempfile::tempdir().expect("install parent");
            let app_dir = install_parent.path().join("Ecclesia Vanity");
            fs::create_dir_all(&app_dir).expect("app dir");
            let old_exe = app_dir.join(exe_name);
            fs::write(&old_exe, b"v0.1.0-old-binary").expect("write old exe");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&old_exe, fs::Permissions::from_mode(0o755))
                    .expect("chmod old exe");
            }
            let unins = app_dir.join("unins000.exe");
            fs::write(&unins, b"inno-uninstaller").expect("write unins000.exe");

            let inst = Installation::directory(&app_dir, &old_exe).expect("installation");
            assert!(inst.can_install());
            let new_exe = inst.install(&archive_path).expect("install succeeds");
            assert_eq!(
                fs::read(&new_exe).expect("read new exe"),
                b"v0.2.0-updated-binary"
            );
            assert_eq!(
                fs::read(app_dir.join("bin").join(format!("cli-{exe_name}"))).expect("read cli"),
                b"new-cli-binary"
            );
            #[cfg(windows)]
            assert!(
                unins.is_file(),
                "Inno Setup unins000.exe must be preserved across in-place updates"
            );

            shutdown_mock_server(&base, server);
        }

        #[test]
        fn tampered_signature_downgrade_and_tampered_archive_are_rejected() {
            let plat = nsh_updater::platform();
            let real_payload = b"legit-payload";
            let real_sha = nsh_updater::sha256(real_payload);

            // 1. Tampered manifest signature must be rejected.
            let manifest_v2 = serde_json::to_vec(&serde_json::json!({
                "id": APP_ID,
                "version": "0.2.0",
                "platforms": {
                    plat.clone(): {
                        "url": "bad.zip",
                        "sha256": real_sha,
                        "size": real_payload.len() as u64,
                    }
                }
            }))
            .expect("manifest");

            // 2. Downgrade manifest (0.0.9 < 0.1.0-beta.1) validly signed must yield None.
            let manifest_old = serde_json::to_vec(&serde_json::json!({
                "id": APP_ID,
                "version": "0.0.9",
                "platforms": {
                    plat.clone(): {
                        "url": "bad.zip",
                        "sha256": real_sha,
                        "size": real_payload.len() as u64,
                    }
                }
            }))
            .expect("old manifest");
            let sig_old = nsh_updater::sign(TEST_SECRET_KEY, &manifest_old).expect("sign old");

            // 3. Validly signed manifest pointing to tampered archive bytes (SHA-256 mismatch).
            let sig_v2 = nsh_updater::sign(TEST_SECRET_KEY, &manifest_v2).expect("sign v2");

            let mut routes = HashMap::new();
            routes.insert(
                "/tampered/latest.json".to_owned(),
                (200, Vec::new(), manifest_v2.clone()),
            );
            routes.insert(
                "/tampered/latest.json.sig".to_owned(),
                (200, Vec::new(), b"not-a-valid-ed25519-signature".to_vec()),
            );
            routes.insert(
                "/old/latest.json".to_owned(),
                (200, Vec::new(), manifest_old),
            );
            routes.insert(
                "/old/latest.json.sig".to_owned(),
                (200, Vec::new(), sig_old.into_bytes()),
            );
            routes.insert(
                "/badhash/latest.json".to_owned(),
                (200, Vec::new(), manifest_v2),
            );
            routes.insert(
                "/badhash/latest.json.sig".to_owned(),
                (200, Vec::new(), sig_v2.into_bytes()),
            );
            routes.insert(
                "/badhash/bad.zip".to_owned(),
                (200, Vec::new(), b"TAMPERED-BODY".to_vec()),
            );
            routes.insert(
                "/evil-redir".to_owned(),
                (
                    302,
                    vec![(
                        "Location".to_owned(),
                        "http://evil.example/payload.zip".to_owned(),
                    )],
                    Vec::new(),
                ),
            );

            let (base, server) = spawn_mock_http_server(routes);

            let make_cfg = |path: &str| {
                let mut cfg = nsh_updater::Config::default();
                cfg.id = APP_ID.to_owned();
                cfg.version = "0.1.0-beta.1".to_owned();
                cfg.url = Some(format!("{base}{path}"));
                cfg.public_key = Some(TEST_PUBLIC_KEY.to_owned());
                cfg
            };

            let err = check_with_config(
                &make_cfg("/tampered/latest.json"),
                UpdateChannel::Beta,
                &plat,
                true,
            )
            .expect_err("tampered Ed25519 signature must fail");
            assert!(err.contains("verification failed") || err.contains("signature"));

            let downgrade = check_with_config(
                &make_cfg("/old/latest.json"),
                UpdateChannel::Beta,
                &plat,
                true,
            )
            .expect("downgrade check returns Ok(None)");
            assert!(downgrade.is_none(), "older version must never be offered");

            let info = check_with_config(
                &make_cfg("/badhash/latest.json"),
                UpdateChannel::Beta,
                &plat,
                true,
            )
            .expect("manifest valid")
            .expect("update found");
            let tmp = tempfile::tempdir().expect("tmp");
            let cancel = AtomicBool::new(false);
            let dl_err = download_to_dir(&info, tmp.path(), &cancel, |_, _| {}, true)
                .expect_err("SHA-256 mismatch must reject download");
            assert!(dl_err.contains("SHA-256"));
            assert_eq!(
                fs::read_dir(tmp.path()).expect("read dir").count(),
                0,
                "failed download must leave no partial files behind"
            );

            let redir_err = http_get_bytes(&format!("{base}/evil-redir"), 1024, None, true)
                .expect_err("redirect to non-HTTPS external host must fail");
            assert!(redir_err.contains("non-HTTPS"));

            shutdown_mock_server(&base, server);
        }
    }
}
