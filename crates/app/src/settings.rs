//! Atomic JSON persistence for Ecclesia Vanity privacy and appearance preferences.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    APP_ID,
    app_icon::AppIconStyle,
    secret_split::{DEFAULT_SPLIT_PARTS, normalize_split_parts},
    ui::search_anim::SearchAnimStyle,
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
pub const MAX_SIDEBAR_WIDTH: u16 = 520;
/// Width increment/decrement step when shrinking or widening the left sidebar.
pub const SIDEBAR_WIDTH_STEP: u16 = 44;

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
    /// Dark studio appearance (`true` = dark graphite, `false` = crisp paper light).
    pub dark_mode: bool,
    /// Selected desktop application icon family (follows Day/Night mode automatically).
    pub app_icon: AppIconStyle,
    /// Global default section count for anti-clipboard-monitor split secret copying (`1`, `3`, `4`, `5`, or `6`).
    pub split_copy_parts: u8,
    /// Selected live search animation displayed while grinding is active.
    pub search_anim: SearchAnimStyle,
    /// Automatically rotate to the next search animation on each new search run.
    pub auto_cycle_search_anim: bool,
    /// Whether the left configuration sidebar is collapsed to a slim icon rail.
    pub sidebar_collapsed: bool,
    /// Expanded width of the left configuration sidebar in points (`280..=520`).
    pub sidebar_width: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            prevent_screen_capture: true,
            auto_clear_clipboard: true,
            clipboard_clear_secs: DEFAULT_CLIPBOARD_CLEAR_SECS,
            auto_mask_on_blur: true,
            dark_mode: true,
            app_icon: AppIconStyle::default(),
            split_copy_parts: DEFAULT_SPLIT_PARTS,
            search_anim: SearchAnimStyle::default(),
            auto_cycle_search_anim: false,
            sidebar_collapsed: false,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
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
        let mut settings: Self = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        settings.split_copy_parts = normalize_split_parts(settings.split_copy_parts);
        settings.clipboard_clear_secs = clamp_clipboard_clear_secs(settings.clipboard_clear_secs);
        settings.sidebar_width = clamp_sidebar_width(settings.sidebar_width);
        settings
    }

    /// Atomically writes preferences to `path` via a temporary sibling file and rename.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body)?;
        if fs::rename(&tmp, path).is_err() {
            // Windows rename can fail if target exists; fall back to direct overwrite.
            fs::write(path, fs::read(&tmp)?)?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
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
        assert_eq!(defaults.app_icon, AppIconStyle::Monolith);
        assert_eq!(defaults.split_copy_parts, DEFAULT_SPLIT_PARTS);
        assert_eq!(defaults.search_anim, SearchAnimStyle::PageScanner);
        assert!(!defaults.auto_cycle_search_anim);
        assert!(!defaults.sidebar_collapsed);
        assert_eq!(defaults.sidebar_width, DEFAULT_SIDEBAR_WIDTH);

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");

        let custom = AppSettings {
            prevent_screen_capture: false,
            auto_clear_clipboard: true,
            clipboard_clear_secs: 45,
            auto_mask_on_blur: false,
            dark_mode: false,
            app_icon: AppIconStyle::RubyShield,
            split_copy_parts: 6,
            search_anim: SearchAnimStyle::OrbitalPrism,
            auto_cycle_search_anim: true,
            sidebar_collapsed: true,
            sidebar_width: 340,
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
    }
}
