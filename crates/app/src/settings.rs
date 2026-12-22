//! Atomic JSON persistence for Ecclesia Vanity privacy and appearance preferences.

use std::{
    fs,
    path::{Path, PathBuf},
};

use ecclesia_vanity_core::RegexEngine;
use serde::{Deserialize, Serialize};

use crate::{
    APP_ID,
    app_icon::AppIconStyle,
    secret_split::{DEFAULT_SPLIT_PARTS, normalize_split_parts},
    system_fonts::normalize_address_font,
    ui::{
        search_anim::{SearchAnimPalette, SearchAnimStyle},
        theme::{AppTheme, HeaderStyle},
    },
    updater::UpdateChannel,
};

const SETTINGS_FILE: &str = "settings.json";

/// Default clipboard auto-clear delay in seconds.
pub const DEFAULT_CLIPBOARD_CLEAR_SECS: u64 = 30;
/// Minimum supported clipboard auto-clear delay in seconds.
pub const MIN_CLIPBOARD_CLEAR_SECS: u64 = 1;
/// Maximum supported clipboard auto-clear delay in seconds (1 hour).
pub const MAX_CLIPBOARD_CLEAR_SECS: u64 = 3600;

/// Minimum expanded left sidebar width in points.
pub const MIN_SIDEBAR_WIDTH: u16 = 280;
/// Default expanded left sidebar width in points.
pub const DEFAULT_SIDEBAR_WIDTH: u16 = 384;
/// Maximum expanded left sidebar width in points.
pub const MAX_SIDEBAR_WIDTH: u16 = 560;
/// Width increment/decrement step when shrinking or widening the left sidebar.
pub const SIDEBAR_WIDTH_STEP: u16 = 44;
/// Default overall app UI scale percentage (`100%`).
pub const DEFAULT_UI_SCALE_PERCENT: u16 = 100;
/// Minimum overall app UI scale percentage (`70%`).
pub const MIN_UI_SCALE_PERCENT: u16 = 70;
/// Maximum overall app UI scale percentage (`200%`).
pub const MAX_UI_SCALE_PERCENT: u16 = 200;
/// Step size in percentage points when stepping overall app UI scale with `-` / `+`.
pub const UI_SCALE_STEP_PERCENT: u16 = 5;
/// Default overall app font scale percentage (`100%`).
pub const DEFAULT_FONT_SCALE_PERCENT: u16 = 100;
/// Minimum overall app font scale percentage (`70%`).
pub const MIN_FONT_SCALE_PERCENT: u16 = 70;
/// Maximum overall app font scale percentage (`200%`).
pub const MAX_FONT_SCALE_PERCENT: u16 = 200;
/// Step size in percentage points when stepping overall app font scale with `-` / `+`.
pub const FONT_SCALE_STEP_PERCENT: u16 = 5;
/// Base animation phase increment per 33 ms tick at `100%` (`1.00x`) speed.
pub const BASE_ANIM_PHASE_STEP: f32 = 0.018;
/// Default live search animation speed percentage (`150%` = `1.50x`, +0.027 phase / 33 ms tick).
pub const DEFAULT_ANIM_SPEED_PERCENT: u16 = 150;
/// Minimum live search animation speed percentage (`50%` = `0.50x`).
pub const MIN_ANIM_SPEED_PERCENT: u16 = 50;
/// Maximum live search animation speed percentage (`300%` = `3.00x`).
pub const MAX_ANIM_SPEED_PERCENT: u16 = 300;
/// Step size in percentage points when stepping live search animation speed with `-` / `+`.
pub const ANIM_SPEED_STEP_PERCENT: u16 = 25;
/// Maximum number of named saved run presets persisted in settings.
pub const MAX_SAVED_RUNS: usize = 50;
/// Maximum character length for a saved run preset name.
pub const MAX_RUN_PRESET_NAME_LEN: usize = 64;

/// Persisted prefix/suffix rule pair stored inside a saved run configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPairRule {
    /// Comma-separated hexadecimal prefixes for this rule row.
    pub prefix: String,
    /// Comma-separated hexadecimal suffixes for this rule row.
    pub suffix: String,
}

/// Persisted GPU device targeting mode stored inside a saved run configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SavedGpuTarget {
    /// Automatically select the primary OpenCL GPU (device 0).
    #[default]
    Auto,
    /// Run across every detected OpenCL GPU concurrently.
    All,
    /// Run on one specific zero-based GPU device index.
    Single(usize),
}

/// Complete reusable configuration snapshot of a vanity search run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunPresetConfig {
    /// Mode 1 (`true` = BIP-39 mnemonic) vs Mode 2 (`false` = direct private key). Kept for backwards compatibility.
    pub mode_is_mnemonic: bool,
    /// Explicit wallet mode (`0` = BIP-39 Mnemonic, `1` = Direct Private Key, `2` = EIP-1014 CREATE2 Salt).
    pub wallet_mode: Option<u8>,
    /// Deployer/factory address (`0x` + 40 hex chars) used in Mode 3 (`CREATE2`).
    pub create2_deployer: String,
    /// Contract `keccak256(init_code)` (`0x` + 64 hex chars) used in Mode 3 (`CREATE2`).
    pub create2_init_code_hash: String,
    /// 24-word 256-bit (`true`) vs 12-word 128-bit (`false`) seed length.
    pub bits_256: bool,
    /// Selected HD derivation path preset identifier (or `"custom"`).
    pub hd_preset: String,
    /// Concrete BIP-32/BIP-44 derivation path string.
    pub hd_path: String,
    /// Optional BIP-39 passphrases (empty unless the user explicitly opts in to saving them).
    pub passphrases_text: String,
    /// Independent prefix/suffix pair rows.
    pub pairs: Vec<SavedPairRule>,
    /// Comma-separated hexadecimal `contains` substrings.
    pub contains: String,
    /// Require ALL `contains` substrings (`true`) vs ANY (`false`).
    pub strict_contains: bool,
    /// Require exact EIP-55 checksum casing on prefix, suffix, and contains hex rules.
    pub case_sensitive_hex: bool,
    /// Optional regular expression pattern rows.
    pub regex_patterns: Vec<String>,
    /// Require ALL non-empty regex patterns (`true`) vs ANY (`false`).
    pub regex_all: bool,
    /// Selected regular expression engine (`RE2`, `PCRE`, or `Oniguruma`).
    pub regex_engine: RegexEngine,
    /// Match regex case-sensitively against EIP-55 checksummed addresses.
    pub regex_case_sensitive: bool,
    /// Target match limit (`"0"` or empty = unlimited).
    pub limit_text: String,
    /// Benchmark dry-run flag (kept for backwards compatibility with older presets).
    pub dry_run: bool,
    /// Run storage policy (`0` = Save to Vault, `1` = Memory-Only RAM, `2` = Dry-Run Benchmark).
    pub run_storage_mode: Option<u8>,
    /// Use OpenCL GPU (`true`) vs multi-core CPU (`false`).
    pub use_gpu: bool,
    /// Selected GPU target mode.
    pub gpu_target: SavedGpuTarget,
    /// Optional GPU batch size override.
    pub gpu_batch_text: String,
    /// CPU worker thread count (`"0"` = all logical cores).
    pub cpu_threads_text: String,
}

impl Default for RunPresetConfig {
    fn default() -> Self {
        Self {
            mode_is_mnemonic: true,
            wallet_mode: Some(0),
            create2_deployer: String::new(),
            create2_init_code_hash: String::new(),
            bits_256: false,
            hd_preset: "m/44'/60'/0'/0/0".to_owned(),
            hd_path: "m/44'/60'/0'/0/0".to_owned(),
            passphrases_text: String::new(),
            pairs: vec![SavedPairRule {
                prefix: "0x000".to_owned(),
                suffix: String::new(),
            }],
            contains: String::new(),
            strict_contains: false,
            case_sensitive_hex: false,
            regex_patterns: vec![String::new()],
            regex_all: false,
            regex_engine: RegexEngine::RustDfa,
            regex_case_sensitive: false,
            limit_text: "5".to_owned(),
            dry_run: false,
            run_storage_mode: Some(0),
            use_gpu: true,
            gpu_target: SavedGpuTarget::Auto,
            gpu_batch_text: String::new(),
            cpu_threads_text: "0".to_owned(),
        }
    }
}

impl RunPresetConfig {
    /// Returns a copy with BIP-39 passphrases cleared so sensitive passphrases are never persisted
    /// unless the user explicitly enables them for a named preset.
    #[must_use]
    pub fn without_passphrases(&self) -> Self {
        let mut copy = self.clone();
        copy.passphrases_text.clear();
        copy
    }

    /// Resolves the effective wallet mode (`0` = Mnemonic, `1` = Direct Key, `2` = CREATE2).
    #[must_use]
    pub const fn resolved_wallet_mode(&self) -> u8 {
        match self.wallet_mode {
            Some(m) if m <= 2 => m,
            _ => {
                if self.mode_is_mnemonic {
                    0
                } else {
                    1
                }
            }
        }
    }

    /// Resolves the effective storage mode (`0` = Save to Vault, `1` = Memory-Only, `2` = Dry-Run).
    #[must_use]
    pub const fn resolved_storage_mode(&self) -> u8 {
        match self.run_storage_mode {
            Some(m) if m <= 2 => m,
            _ => {
                if self.dry_run {
                    2
                } else {
                    0
                }
            }
        }
    }

    /// Concise single-line human summary for preset cards (never echoes plaintext passphrases).
    #[must_use]
    pub fn summary(&self) -> String {
        let mode = match self.resolved_wallet_mode() {
            0 => {
                if self.bits_256 {
                    "24w"
                } else {
                    "12w"
                }
            }
            1 => "Direct",
            _ => "CREATE2",
        };

        let mut filter_parts = Vec::new();
        let active_pairs: Vec<String> = self
            .pairs
            .iter()
            .filter_map(|p| {
                let pfx = p.prefix.trim();
                let sfx = p.suffix.trim();
                match (pfx.is_empty(), sfx.is_empty()) {
                    (true, true) => None,
                    (false, true) => Some(pfx.to_owned()),
                    (true, false) => Some(format!("..{sfx}")),
                    (false, false) => Some(format!("{pfx}..{sfx}")),
                }
            })
            .collect();
        if !active_pairs.is_empty() {
            let first = &active_pairs[0];
            if active_pairs.len() == 1 {
                filter_parts.push(first.clone());
            } else {
                filter_parts.push(format!("{first} (+{} OR)", active_pairs.len() - 1));
            }
        }
        if !self.contains.trim().is_empty() {
            filter_parts.push(format!("in:{}", self.contains.trim()));
        }
        let regex_cnt = self
            .regex_patterns
            .iter()
            .filter(|r| !r.trim().is_empty())
            .count();
        if regex_cnt > 0 {
            filter_parts.push(format!("re:{regex_cnt}"));
        }
        let filter = if filter_parts.is_empty() {
            "any".to_owned()
        } else {
            filter_parts.join(" ")
        };

        let lim = self.limit_text.trim();
        let lim_tag = if lim.is_empty() || lim == "0" {
            "inf".to_owned()
        } else {
            format!("lim:{lim}")
        };
        let eng = if self.use_gpu { "GPU" } else { "CPU" };
        let pass_tag = if !self.passphrases_text.trim().is_empty() {
            " | +pass"
        } else {
            ""
        };
        format!("{mode} | {filter} | {lim_tag} | {eng}{pass_tag}")
    }
}

/// A named reusable vanity search run preset saved by the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRunPreset {
    /// Stable monotonic identifier within the user's preset list.
    pub id: u64,
    /// User-chosen display name (e.g. `"0xdead 24w Vault"`).
    pub name: String,
    /// UTC save timestamp (`HH:MM:SS UTC`).
    #[serde(default)]
    pub saved_at: String,
    /// Full search configuration snapshot to restore when loaded.
    pub config: RunPresetConfig,
}

/// Clamps a clipboard clear delay into [`MIN_CLIPBOARD_CLEAR_SECS`]..=[`MAX_CLIPBOARD_CLEAR_SECS`].
#[must_use]
pub const fn clamp_clipboard_clear_secs(secs: u64) -> u64 {
    if secs < MIN_CLIPBOARD_CLEAR_SECS {
        MIN_CLIPBOARD_CLEAR_SECS
    } else if secs > MAX_CLIPBOARD_CLEAR_SECS {
        MAX_CLIPBOARD_CLEAR_SECS
    } else {
        secs
    }
}

/// Clamps an expanded sidebar width into [`MIN_SIDEBAR_WIDTH`]..=[`MAX_SIDEBAR_WIDTH`].
#[must_use]
pub const fn clamp_sidebar_width(width: u16) -> u16 {
    if width < MIN_SIDEBAR_WIDTH {
        MIN_SIDEBAR_WIDTH
    } else if width > MAX_SIDEBAR_WIDTH {
        MAX_SIDEBAR_WIDTH
    } else {
        width
    }
}

/// Clamps an overall app UI scale percentage into [`MIN_UI_SCALE_PERCENT`]..=[`MAX_UI_SCALE_PERCENT`].
#[must_use]
pub const fn clamp_ui_scale_percent(percent: u16) -> u16 {
    if percent < MIN_UI_SCALE_PERCENT {
        MIN_UI_SCALE_PERCENT
    } else if percent > MAX_UI_SCALE_PERCENT {
        MAX_UI_SCALE_PERCENT
    } else {
        percent
    }
}

/// Clamps an overall app font scale percentage into [`MIN_FONT_SCALE_PERCENT`]..=[`MAX_FONT_SCALE_PERCENT`].
#[must_use]
pub const fn clamp_font_scale_percent(percent: u16) -> u16 {
    if percent < MIN_FONT_SCALE_PERCENT {
        MIN_FONT_SCALE_PERCENT
    } else if percent > MAX_FONT_SCALE_PERCENT {
        MAX_FONT_SCALE_PERCENT
    } else {
        percent
    }
}

/// Clamps a live search animation speed percentage into
/// [`MIN_ANIM_SPEED_PERCENT`]..=[`MAX_ANIM_SPEED_PERCENT`].
#[must_use]
pub const fn clamp_anim_speed_percent(percent: u16) -> u16 {
    if percent < MIN_ANIM_SPEED_PERCENT {
        MIN_ANIM_SPEED_PERCENT
    } else if percent > MAX_ANIM_SPEED_PERCENT {
        MAX_ANIM_SPEED_PERCENT
    } else {
        percent
    }
}

/// Computes the per-33 ms tick phase delta for a given live search animation speed percentage.
#[must_use]
pub fn anim_phase_step_for_percent(percent: u16) -> f32 {
    BASE_ANIM_PHASE_STEP * (f32::from(clamp_anim_speed_percent(percent)) / 100.0)
}

/// Persisted user preferences for privacy protections, theme, and application icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Prevent screenshots, screen recording, and screen sharing at the OS window level.
    pub prevent_screen_capture: bool,
    /// Automatically wipe sensitive clipboard contents after `clipboard_clear_secs` seconds.
    pub auto_clear_clipboard: bool,
    /// Delay in seconds before auto-clearing a copied seed phrase or private key.
    pub clipboard_clear_secs: u64,
    /// Automatically re-mask revealed seeds/private keys when the app loses focus.
    pub auto_mask_on_blur: bool,
    /// Active desktop color theme (4 Dark themes + 4 Light themes).
    pub theme: AppTheme,
    /// Selected merged titlebar / header chrome layout style (Design A, B, C, or D).
    pub header_style: HeaderStyle,
    /// Whether Settings pops open in its own standalone OS window (`true`, default) or docks as an
    /// in-window side panel (`false`). On non-desktop platforms Settings always renders docked.
    pub settings_undocked: bool,
    /// Legacy dark appearance flag kept synchronized with `theme.is_dark()`.
    pub dark_mode: bool,
    /// Selected desktop application icon family.
    pub app_icon: AppIconStyle,
    /// When `true`, automatically switches the app icon between Dark and Light artwork whenever
    /// the app theme switches between Dark and Light mode. Disabled (`false`) by default.
    pub app_icon_follow_theme: bool,
    /// Preferred Dark (`true`) or Light (`false`) app icon artwork used when
    /// `app_icon_follow_theme` is `false`.
    pub app_icon_dark_variant: bool,
    /// Overall application UI scale percentage (`70..=200`, default `100`), scaling chrome,
    /// spacing, controls, icons, and fonts together.
    pub ui_scale_percent: u16,
    /// Overall application font scale percentage (`70..=200`, default `100`), scaling all text
    /// sizes independently on top of `ui_scale_percent`.
    pub font_scale_percent: u16,
    /// Optional installed system font family used to display Ethereum addresses (`""` = System
    /// Default Monospace).
    pub address_font: String,
    /// Global default section count for anti-clipboard-monitor split secret copying (`1`, `3`, `4`, `5`, or `6`).
    pub split_copy_parts: u8,
    /// Selected live search animation displayed while grinding is active.
    pub search_anim: SearchAnimStyle,
    /// Live search animation playback speed percentage (`50..=300`, default `150` = `1.50x`).
    pub search_anim_speed_percent: u16,
    /// User-configurable Before / Current / After scan-zone animation colors.
    pub search_anim_colors: SearchAnimPalette,
    /// Automatically rotate to the next search animation on each new search run.
    pub auto_cycle_search_anim: bool,
    /// Whether the left configuration sidebar is collapsed to a slim icon rail.
    pub sidebar_collapsed: bool,
    /// Expanded width of the left configuration sidebar in points (`280..=560`).
    pub sidebar_width: u16,
    /// GPU thermal duty cycle percentage (`100` = Full, `75` = Cool, `50` = Quiet).
    pub gpu_duty_percent: u8,
    /// Opt-in automatic update check on startup (`false` by default for strict zero-network operation).
    pub auto_check_updates: bool,
    /// Release channel used when checking for signed updates (`Stable` or `Beta`).
    pub update_channel: UpdateChannel,
    /// Optional release version skipped by the user during opt-in startup update checks.
    pub skipped_update_version: Option<String>,
    /// Most recently started run configuration (saved without passphrases) for quick saving/reuse.
    pub last_run: Option<RunPresetConfig>,
    /// User-named saved run presets for one-click reuse across sessions.
    pub saved_runs: Vec<SavedRunPreset>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            prevent_screen_capture: true,
            auto_clear_clipboard: true,
            clipboard_clear_secs: DEFAULT_CLIPBOARD_CLEAR_SECS,
            auto_mask_on_blur: true,
            theme: AppTheme::default(),
            header_style: HeaderStyle::default(),
            settings_undocked: true,
            dark_mode: true,
            app_icon: AppIconStyle::default(),
            app_icon_follow_theme: false,
            app_icon_dark_variant: true,
            ui_scale_percent: DEFAULT_UI_SCALE_PERCENT,
            font_scale_percent: DEFAULT_FONT_SCALE_PERCENT,
            address_font: String::new(),
            split_copy_parts: DEFAULT_SPLIT_PARTS,
            search_anim: SearchAnimStyle::default(),
            search_anim_speed_percent: DEFAULT_ANIM_SPEED_PERCENT,
            search_anim_colors: SearchAnimPalette::default(),
            auto_cycle_search_anim: false,
            sidebar_collapsed: false,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            gpu_duty_percent: 100,
            auto_check_updates: false,
            update_channel: UpdateChannel::default(),
            skipped_update_version: None,
            last_run: None,
            saved_runs: Vec::new(),
        }
    }
}

impl AppSettings {
    /// Returns the default platform settings path under NSH's application support folder.
    #[must_use]
    pub fn default_path() -> PathBuf {
        nsh_engine::support_dir()
            .map(|base| base.join(APP_ID))
            .unwrap_or_else(|| PathBuf::from("."))
            .join(SETTINGS_FILE)
    }

    /// Loads saved preferences from `path`, falling back to secure defaults when missing or invalid.
    #[must_use]
    pub fn load_from(path: &Path) -> Self {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(_) => return Self::default(),
        };
        let has_explicit_theme = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| v.get("theme").cloned())
            .is_some();
        let mut settings: Self = serde_json::from_str(&raw).unwrap_or_default();
        if !has_explicit_theme {
            // Migrate legacy settings files that only stored `dark_mode`.
            settings.theme = if settings.dark_mode {
                AppTheme::Graphite
            } else {
                AppTheme::Paper
            };
        }
        settings.dark_mode = settings.theme.is_dark();
        settings.split_copy_parts = normalize_split_parts(settings.split_copy_parts);
        settings.clipboard_clear_secs = clamp_clipboard_clear_secs(settings.clipboard_clear_secs);
        settings.sidebar_width = clamp_sidebar_width(settings.sidebar_width);
        settings.ui_scale_percent = clamp_ui_scale_percent(settings.ui_scale_percent);
        settings.font_scale_percent = clamp_font_scale_percent(settings.font_scale_percent);
        settings.address_font = normalize_address_font(&settings.address_font);
        settings.gpu_duty_percent = settings.gpu_duty_percent.clamp(25, 100);
        settings.skipped_update_version = settings
            .skipped_update_version
            .map(|v| v.trim().chars().take(64).collect::<String>())
            .filter(|v| !v.is_empty());
        settings.search_anim_speed_percent =
            clamp_anim_speed_percent(settings.search_anim_speed_percent);
        settings.search_anim_colors = settings.search_anim_colors.normalized();
        settings
    }

    /// Atomically writes preferences to `path` with restrictive owner-only permissions (`0o600` on
    /// Unix, `FILE_ATTRIBUTE_NOT_CONTENT_INDEXED` on Windows).
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let body = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        ecclesia_vanity_store::write_sensitive_file_atomic(path, body.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_enable_privacy_protections_and_roundtrip_atomically() {
        let defaults = AppSettings::default();
        assert!(defaults.prevent_screen_capture);
        assert!(defaults.auto_clear_clipboard);
        assert!(defaults.auto_mask_on_blur);
        assert_eq!(defaults.clipboard_clear_secs, DEFAULT_CLIPBOARD_CLEAR_SECS);
        assert_eq!(defaults.theme, AppTheme::Graphite);
        assert_eq!(defaults.header_style, HeaderStyle::SlimCaptionBrand);
        assert!(defaults.settings_undocked);
        assert!(defaults.dark_mode);
        assert_eq!(defaults.app_icon, AppIconStyle::Monolith);
        assert!(!defaults.app_icon_follow_theme);
        assert!(defaults.app_icon_dark_variant);
        assert_eq!(defaults.ui_scale_percent, DEFAULT_UI_SCALE_PERCENT);
        assert_eq!(defaults.font_scale_percent, DEFAULT_FONT_SCALE_PERCENT);
        assert!(defaults.address_font.is_empty());
        assert_eq!(defaults.split_copy_parts, DEFAULT_SPLIT_PARTS);
        assert_eq!(defaults.search_anim, SearchAnimStyle::PageScanner);
        assert_eq!(
            defaults.search_anim_speed_percent,
            DEFAULT_ANIM_SPEED_PERCENT
        );
        assert!((anim_phase_step_for_percent(100) - 0.018).abs() < 1e-6);
        assert!((anim_phase_step_for_percent(DEFAULT_ANIM_SPEED_PERCENT) - 0.027).abs() < 1e-6);
        assert!((anim_phase_step_for_percent(225) - 0.0405).abs() < 1e-6);
        assert_eq!(defaults.search_anim_colors, SearchAnimPalette::default());
        assert!(!defaults.auto_cycle_search_anim);
        assert!(!defaults.sidebar_collapsed);
        assert_eq!(defaults.sidebar_width, DEFAULT_SIDEBAR_WIDTH);
        assert!(!defaults.auto_check_updates);
        assert_eq!(defaults.update_channel, UpdateChannel::default());
        assert!(defaults.skipped_update_version.is_none());

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");

        let sample_cfg = RunPresetConfig {
            mode_is_mnemonic: true,
            wallet_mode: Some(0),
            create2_deployer: String::new(),
            create2_init_code_hash: String::new(),
            bits_256: true,
            hd_preset: "m/44'/60'/0'/0/0".to_owned(),
            hd_path: "m/44'/60'/0'/0/0".to_owned(),
            passphrases_text: "secret-pass".to_owned(),
            pairs: vec![SavedPairRule {
                prefix: "0xdead, 0x0000".to_owned(),
                suffix: "cafe, beef".to_owned(),
            }],
            contains: "c0de".to_owned(),
            strict_contains: true,
            case_sensitive_hex: true,
            regex_patterns: vec!["^0xdead.*cafe$".to_owned()],
            regex_all: true,
            regex_engine: RegexEngine::PcreBackref,
            regex_case_sensitive: true,
            limit_text: "10".to_owned(),
            dry_run: true,
            run_storage_mode: Some(2),
            use_gpu: false,
            gpu_target: SavedGpuTarget::Single(1),
            gpu_batch_text: "65536".to_owned(),
            cpu_threads_text: "8".to_owned(),
        };
        assert!(sample_cfg.without_passphrases().passphrases_text.is_empty());
        assert!(!sample_cfg.summary().contains("secret-pass"));
        assert!(sample_cfg.summary().contains("+pass"));

        let custom = AppSettings {
            prevent_screen_capture: false,
            auto_clear_clipboard: true,
            clipboard_clear_secs: 45,
            auto_mask_on_blur: false,
            theme: AppTheme::Glacier,
            header_style: HeaderStyle::FullHeightSplit,
            settings_undocked: false,
            dark_mode: false,
            app_icon: AppIconStyle::RubyShield,
            app_icon_follow_theme: true,
            app_icon_dark_variant: false,
            ui_scale_percent: 125,
            font_scale_percent: 115,
            address_font: "Cascadia Mono".to_owned(),
            split_copy_parts: 6,
            search_anim: SearchAnimStyle::OrbitalPrism,
            search_anim_speed_percent: 225,
            search_anim_colors: SearchAnimPalette {
                before: "violet".to_owned(),
                current: "#00ffcc".to_owned(),
                after: "crimson".to_owned(),
            },
            auto_cycle_search_anim: true,
            sidebar_collapsed: true,
            sidebar_width: 340,
            gpu_duty_percent: 75,
            auto_check_updates: true,
            update_channel: UpdateChannel::Stable,
            skipped_update_version: Some("0.2.0".to_owned()),
            last_run: Some(sample_cfg.without_passphrases()),
            saved_runs: vec![SavedRunPreset {
                id: 1,
                name: "Dead Cafe 24w".to_owned(),
                saved_at: "12:34:56 UTC".to_owned(),
                config: sample_cfg,
            }],
        };
        custom.save_to(&path).expect("save settings");
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded, custom);
    }

    #[test]
    fn missing_or_corrupt_settings_fall_back_to_secure_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("nonexistent.json");
        assert_eq!(AppSettings::load_from(&missing), AppSettings::default());

        let corrupt = dir.path().join("corrupt.json");
        fs::write(&corrupt, "{not valid json").expect("write corrupt");
        assert_eq!(AppSettings::load_from(&corrupt), AppSettings::default());

        // Legacy settings file without `theme` key migrates `dark_mode: false` -> `Paper`.
        let legacy = dir.path().join("legacy.json");
        fs::write(&legacy, r#"{"dark_mode": false}"#).expect("write legacy");
        let migrated = AppSettings::load_from(&legacy);
        assert_eq!(migrated.theme, AppTheme::Paper);
        assert!(!migrated.dark_mode);
        assert!(!migrated.app_icon_follow_theme);
        assert!(migrated.app_icon_dark_variant);
        assert_eq!(migrated.ui_scale_percent, DEFAULT_UI_SCALE_PERCENT);
        assert_eq!(migrated.font_scale_percent, DEFAULT_FONT_SCALE_PERCENT);
        assert_eq!(
            migrated.search_anim_speed_percent,
            DEFAULT_ANIM_SPEED_PERCENT
        );
        assert!(migrated.address_font.is_empty());

        // Out-of-range UI scale, font scale, and animation speed percentages clamp into safe bounds.
        let extreme = dir.path().join("extreme.json");
        fs::write(
            &extreme,
            r#"{"ui_scale_percent": 15, "font_scale_percent": 450, "search_anim_speed_percent": 10}"#,
        )
        .expect("write extreme");
        let clamped = AppSettings::load_from(&extreme);
        assert_eq!(clamped.ui_scale_percent, MIN_UI_SCALE_PERCENT);
        assert_eq!(clamped.font_scale_percent, MAX_FONT_SCALE_PERCENT);
        assert_eq!(clamped.search_anim_speed_percent, MIN_ANIM_SPEED_PERCENT);

        let extreme_fast = dir.path().join("extreme_fast.json");
        fs::write(&extreme_fast, r#"{"search_anim_speed_percent": 900}"#)
            .expect("write extreme_fast");
        let clamped_fast = AppSettings::load_from(&extreme_fast);
        assert_eq!(
            clamped_fast.search_anim_speed_percent,
            MAX_ANIM_SPEED_PERCENT
        );
    }
}
