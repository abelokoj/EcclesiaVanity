//! Application state, background GPU/CPU search orchestration, Privacy Shield coordination,
//! clipboard auto-wipe timer, vault persistence, and file dialogs.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use ecclesia_vanity_core::{
    CompiledFilter, ContainsMode, CpuSearchConfig, DerivationPath, DifficultyEstimate, EntropyBits,
    GenerationMode, RunMode, SearchStats, VanitySpec, Wallet, run_cpu_search,
};
use ecclesia_vanity_gpu::{
    DeviceSelection, GpuDeviceInfo, GpuSearchConfig, list_devices, run_gpu_search,
};
use ecclesia_vanity_store::{StoredWallet, VaultStore, load_passphrases_from_file};
use nsh_core::{
    file_dialog::{FileFilter, OpenDialog, SaveDialog},
    platform::Lifecycle,
    prelude::*,
};

use crate::{
    APP_ID,
    app_icon::{self, AppIconStyle},
    privacy_shield,
    settings::AppSettings,
};

/// Active tab in the right-hand results workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultsTab {
    /// Matches discovered during the current or latest run.
    #[default]
    LiveMatches,
    /// Persistent SQLite vault history.
    Vault,
}

/// GPU device target selection in the desktop UI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GpuTargetChoice {
    /// Automatically select the primary OpenCL GPU (device 0).
    #[default]
    Auto,
    /// Run across every detected OpenCL GPU concurrently.
    All,
    /// Run on one specific zero-based GPU device index.
    Single(usize),
}

impl GpuTargetChoice {
    /// Converts the UI choice into a `DeviceSelection` for `ecclesia-vanity-gpu`.
    #[must_use]
    pub fn to_device_selection(&self) -> DeviceSelection {
        match self {
            Self::Auto => DeviceSelection::Auto,
            Self::All => DeviceSelection::All,
            Self::Single(idx) => DeviceSelection::Single(*idx),
        }
    }
}

/// Shared synchronization handles for an active background search worker.
struct ActiveRun {
    stop: Arc<AtomicBool>,
    stats: Arc<SearchStats>,
    pending_matches: Arc<Mutex<VecDeque<Wallet>>>,
    finished: Arc<Mutex<Option<Result<(), String>>>>,
    target_limit: Option<u64>,
}

/// Central reactive controller for Ecclesia Vanity.
#[derive(Clone)]
pub struct AppController {
    /// Mode 1 (`true`) vs Mode 2 Direct Private Key (`false`).
    pub mode_is_mnemonic: Signal<bool>,
    /// 256-bit / 24-word (`true`) vs 128-bit / 12-word (`false`).
    pub bits_256: Signal<bool>,
    /// BIP-32/BIP-44 HD derivation path string.
    pub hd_path: Signal<String>,
    /// Inline passphrases (comma- or newline-separated).
    pub passphrases_text: Signal<String>,
    /// Passphrases imported from a UTF-8 file.
    pub file_passphrases: Signal<Vec<String>>,
    /// Display name of the imported passphrase file, if any.
    pub file_passphrase_name: Signal<Option<String>>,

    /// Hexadecimal prefix filter.
    pub prefix: Signal<String>,
    /// Hexadecimal suffix filter.
    pub suffix: Signal<String>,
    /// Comma-separated hexadecimal `contains` filter.
    pub contains: Signal<String>,
    /// Require ALL `contains` substrings (`true`) vs ANY (`false`).
    pub strict_contains: Signal<bool>,
    /// Optional regular expression filter.
    pub regex_pattern: Signal<String>,
    /// Target match limit (`"0"` or empty = unlimited).
    pub limit_text: Signal<String>,
    /// Benchmark dry-run flag (skip SQLite persistence).
    pub dry_run: Signal<bool>,

    /// Use OpenCL GPU (`true`) vs multi-threaded CPU (`false`).
    pub use_gpu: Signal<bool>,
    /// Enumerated OpenCL GPU devices.
    pub gpu_devices: Signal<Vec<GpuDeviceInfo>>,
    /// Selected GPU targeting mode.
    pub gpu_target: Signal<GpuTargetChoice>,
    /// Optional GPU batch size override.
    pub gpu_batch_text: Signal<String>,
    /// CPU thread count (`"0"` = auto).
    pub cpu_threads_text: Signal<String>,

    /// Live run active flag.
    pub running: Signal<bool>,
    /// Total candidates checked in the active/latest run.
    pub checked: Signal<u64>,
    /// Total verified matches in the active/latest run.
    pub matched: Signal<u64>,
    /// Target limit for the active run (if bounded).
    pub active_limit: Signal<Option<u64>>,
    /// Current generation throughput in wallets/second.
    pub rate_per_sec: Signal<f64>,
    /// Elapsed milliseconds in the active/latest run.
    pub elapsed_ms: Signal<u64>,

    /// Active tab in the results workspace.
    pub active_tab: Signal<ResultsTab>,
    /// Reveal sensitive seeds/private keys (`false` = masked by default).
    pub reveal_secrets: Signal<bool>,
    /// Live matches captured during the current session (newest first).
    pub live_matches: Signal<Vec<Wallet>>,
    /// Persisted SQLite vault rows matching `vault_search`.
    pub vault_rows: Signal<Vec<StoredWallet>>,
    /// Total rows stored in the SQLite vault.
    pub vault_total: Signal<u64>,
    /// Live filter query for the SQLite vault tab.
    pub vault_search: Signal<String>,

    /// Native OS screen-capture protection state ("Privacy Shield").
    pub prevent_screen_capture: Signal<bool>,
    /// Short OS protection mode label (e.g. `Exclude from Capture`, `NSWindowSharingNone`, `Off`).
    pub shield_mode_label: Signal<String>,
    /// Automatically wipe sensitive clipboard entries after copying.
    pub auto_clear_clipboard: Signal<bool>,
    /// Remaining seconds before copied secret is cleared from clipboard (`None` = idle).
    pub clipboard_countdown: Signal<Option<u64>>,
    /// Automatically mask revealed secrets when the window loses focus.
    pub auto_mask_on_blur: Signal<bool>,

    /// Dark appearance flag (`true` = dark graphite, `false` = crisp paper light).
    pub dark_mode: Signal<bool>,
    /// Selected desktop application icon family (follows Day/Night mode automatically).
    pub app_icon: Signal<AppIconStyle>,
    /// Concise status line text.
    pub status_message: Signal<String>,
    /// Current error banner text, if any.
    pub error_message: Signal<Option<String>>,

    /// Configured auto-clear delay in seconds.
    clipboard_clear_secs: u64,
    /// Monotonic counter invalidating earlier clipboard auto-clear timers on new copies.
    clipboard_gen: Arc<AtomicU64>,
    /// Path to the SQLite vault database.
    vault_path: PathBuf,
    /// Optional settings file path (`None` in ephemeral unit tests).
    settings_path: Option<PathBuf>,
    /// Handle to the active background run, if running.
    active_run: Arc<Mutex<Option<Arc<ActiveRun>>>>,
}

impl AppController {
    /// Creates and initializes a new controller with live OpenCL discovery, saved privacy settings,
    /// and SQLite vault load.
    #[must_use]
    pub fn new() -> Self {
        let vault_path = resolve_vault_path();
        let settings_path = AppSettings::default_path();
        let saved = AppSettings::load_from(&settings_path);
        Self::with_paths(vault_path, Some(settings_path), saved)
    }

    /// Creates a controller with explicit paths and settings (ideal for isolated tests).
    #[must_use]
    pub fn with_paths(
        vault_path: PathBuf,
        settings_path: Option<PathBuf>,
        saved: AppSettings,
    ) -> Self {
        let devices = list_devices().unwrap_or_default();
        let has_gpu = !devices.is_empty();
        let shield_report =
            privacy_shield::apply_screen_capture_protection(saved.prevent_screen_capture);
        app_icon::set_active_icon_quiet(saved.app_icon, saved.dark_mode);
        let initial_status = if has_gpu {
            format!(
                "Ready - {} OpenCL GPU(s) detected | Privacy Shield {}",
                devices.len(),
                if shield_report.enabled { "ON" } else { "OFF" }
            )
        } else {
            format!(
                "Ready - CPU engine active | Privacy Shield {}",
                if shield_report.enabled { "ON" } else { "OFF" }
            )
        };

        let ctrl = Self {
            mode_is_mnemonic: signal(true),
            bits_256: signal(false),
            hd_path: signal("m/44'/60'/0'/0/0".to_owned()),
            passphrases_text: signal(String::new()),
            file_passphrases: signal(Vec::new()),
            file_passphrase_name: signal(None),
            prefix: signal("0x000".to_owned()),
            suffix: signal(String::new()),
            contains: signal(String::new()),
            strict_contains: signal(false),
            regex_pattern: signal(String::new()),
            limit_text: signal("5".to_owned()),
            dry_run: signal(false),
            use_gpu: signal(has_gpu),
            gpu_devices: signal(devices),
            gpu_target: signal(GpuTargetChoice::Auto),
            gpu_batch_text: signal(String::new()),
            cpu_threads_text: signal("0".to_owned()),
            running: signal(false),
            checked: signal(0),
            matched: signal(0),
            active_limit: signal(Some(5)),
            rate_per_sec: signal(0.0),
            elapsed_ms: signal(0),
            active_tab: signal(ResultsTab::LiveMatches),
            reveal_secrets: signal(false),
            live_matches: signal(Vec::new()),
            vault_rows: signal(Vec::new()),
            vault_total: signal(0),
            vault_search: signal(String::new()),
            prevent_screen_capture: signal(saved.prevent_screen_capture),
            shield_mode_label: signal(shield_report.mode_label.to_owned()),
            auto_clear_clipboard: signal(saved.auto_clear_clipboard),
            clipboard_countdown: signal(None),
            auto_mask_on_blur: signal(saved.auto_mask_on_blur),
            dark_mode: signal(saved.dark_mode),
            app_icon: signal(saved.app_icon),
            status_message: signal(initial_status),
            error_message: signal(None),
            clipboard_clear_secs: saved.clipboard_clear_secs.max(5),
            clipboard_gen: Arc::new(AtomicU64::new(0)),
            vault_path,
            settings_path,
            active_run: Arc::new(Mutex::new(None)),
        };
        ctrl.refresh_vault();
        ctrl
    }

    /// Installs a reactive lifecycle watcher that hides revealed secrets when the app loses focus.
    pub fn install_lifecycle_privacy_guard(&self) {
        let auto_mask = self.auto_mask_on_blur;
        let reveal = self.reveal_secrets;
        let status = self.status_message;
        effect(move || {
            let state = lifecycle();
            if state != Lifecycle::Active && auto_mask.get_untracked() && reveal.get_untracked() {
                reveal.set(false);
                status.set("Secrets automatically masked when window lost focus".to_owned());
            }
        });
    }

    /// Persists current privacy and appearance settings atomically when a settings file is active.
    fn persist_settings(&self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let snapshot = AppSettings {
            prevent_screen_capture: self.prevent_screen_capture.get_untracked(),
            auto_clear_clipboard: self.auto_clear_clipboard.get_untracked(),
            clipboard_clear_secs: self.clipboard_clear_secs,
            auto_mask_on_blur: self.auto_mask_on_blur.get_untracked(),
            dark_mode: self.dark_mode.get_untracked(),
            app_icon: self.app_icon.get_untracked(),
        };
        let _ = snapshot.save_to(path);
    }

    /// Applies OS screen-capture protection instantaneously without restarting.
    pub fn set_privacy_shield(&self, enabled: bool) {
        let report = privacy_shield::apply_screen_capture_protection(enabled);
        batch(|| {
            self.prevent_screen_capture.set(report.enabled);
            self.shield_mode_label.set(report.mode_label.to_owned());
            self.status_message
                .set(privacy_shield::status_message(report).to_owned());
        });
        self.persist_settings();
    }

    /// Toggles OS screen-capture protection on or off immediately.
    pub fn toggle_privacy_shield(&self) {
        let next = !self.prevent_screen_capture.get_untracked();
        self.set_privacy_shield(next);
    }

    /// Updates automatic clipboard clearing after copying sensitive material.
    pub fn set_auto_clear_clipboard(&self, enabled: bool) {
        self.auto_clear_clipboard.set(enabled);
        if !enabled {
            self.clipboard_gen.fetch_add(1, Ordering::AcqRel);
            self.clipboard_countdown.set(None);
        }
        self.status_message.set(if enabled {
            format!(
                "Auto-clear clipboard enabled ({}s timer for copied secrets)",
                self.clipboard_clear_secs
            )
        } else {
            "Auto-clear clipboard disabled".to_owned()
        });
        self.persist_settings();
    }

    /// Updates automatic secret masking when the app leaves foreground focus.
    pub fn set_auto_mask_on_blur(&self, enabled: bool) {
        self.auto_mask_on_blur.set(enabled);
        self.status_message.set(if enabled {
            "Auto-mask on window unfocus enabled".to_owned()
        } else {
            "Auto-mask on window unfocus disabled".to_owned()
        });
        self.persist_settings();
    }

    /// Immediately hides all revealed secrets, wipes the clipboard, and enforces Privacy Shield.
    pub fn lock_privacy(&self) {
        self.reveal_secrets.set(false);
        self.clipboard_gen.fetch_add(1, Ordering::AcqRel);
        self.clipboard_countdown.set(None);
        let report = privacy_shield::apply_screen_capture_protection(true);
        batch(|| {
            self.prevent_screen_capture.set(report.enabled);
            self.shield_mode_label.set(report.mode_label.to_owned());
        });
        self.persist_settings();

        let status = self.status_message;
        spawn(async move {
            let _ = set_clipboard_text(String::new()).await;
            status.set(
                "Privacy Lock applied: secrets masked, clipboard cleared, shield ON".to_owned(),
            );
        });
    }

    /// Immediately clears the OS clipboard and cancels any pending auto-clear timer.
    pub fn clear_clipboard_now(&self) {
        self.clipboard_gen.fetch_add(1, Ordering::AcqRel);
        self.clipboard_countdown.set(None);
        let status = self.status_message;
        spawn(async move {
            let _ = set_clipboard_text(String::new()).await;
            status.set("Clipboard cleared".to_owned());
        });
    }

    /// Builds a [`VanitySpec`] from the current reactive filter signals.
    #[must_use]
    pub fn current_vanity_spec(&self) -> VanitySpec {
        let contains: Vec<String> = self
            .contains
            .get()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let regex_raw = self.regex_pattern.get();
        let regex_pattern = if regex_raw.trim().is_empty() {
            None
        } else {
            Some(regex_raw)
        };
        VanitySpec {
            prefix: self.prefix.get(),
            suffix: self.suffix.get(),
            contains,
            contains_mode: if self.strict_contains.get() {
                ContainsMode::All
            } else {
                ContainsMode::Any
            },
            regex_pattern,
        }
    }

    /// Compiles the active vanity filter and returns its difficulty estimate or validation error.
    pub fn compiled_difficulty(&self) -> Result<DifficultyEstimate, String> {
        let spec = self.current_vanity_spec();
        CompiledFilter::compile(&spec)
            .map(|f| f.difficulty())
            .map_err(|e| e.to_string())
    }

    /// Returns the combined deduplicated passphrases list (inline + imported file).
    #[must_use]
    pub fn effective_passphrases(&self) -> Vec<String> {
        let mut out = Vec::new();
        for part in self.passphrases_text.get().split([',', '\n']) {
            let trimmed = part.trim();
            if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
                out.push(trimmed.to_owned());
            }
        }
        for item in self.file_passphrases.get() {
            if !item.is_empty() && !out.iter().any(|x| x == &item) {
                out.push(item);
            }
        }
        out
    }

    /// Returns a concise summary of the currently selected compute engine.
    #[must_use]
    pub fn engine_badge(&self) -> String {
        if self.use_gpu.get() {
            let devs = self.gpu_devices.get();
            if devs.is_empty() {
                return "GPU (none detected)".to_owned();
            }
            match self.gpu_target.get() {
                GpuTargetChoice::Auto => format!("GPU: {}", devs[0].name),
                GpuTargetChoice::All => format!("Multi-GPU ({} devices)", devs.len()),
                GpuTargetChoice::Single(idx) => devs
                    .get(idx)
                    .map(|d| format!("GPU [{idx}]: {}", d.name))
                    .unwrap_or_else(|| format!("GPU [{idx}]")),
            }
        } else {
            let t = self
                .cpu_threads_text
                .get()
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            if t == 0 {
                let cores = thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(1);
                format!("CPU ({cores} threads)")
            } else {
                format!("CPU ({t} threads)")
            }
        }
    }

    /// Re-enumerates OpenCL GPU devices.
    pub fn refresh_gpus(&self) {
        let devs = list_devices().unwrap_or_default();
        let count = devs.len();
        self.gpu_devices.set(devs);
        if count == 0 {
            self.use_gpu.set(false);
            self.status_message
                .set("No OpenCL GPUs found; switched to CPU engine".to_owned());
        } else {
            self.status_message
                .set(format!("Detected {count} OpenCL GPU device(s)"));
        }
    }

    /// Sets the active Day/Night appearance live, adapts the OS app icon (window, Start Menu,
    /// Desktop, and Pinned Taskbar) to the matching Dark or Light artwork, and saves preferences.
    pub fn set_dark_mode(&self, next_dark: bool) {
        self.dark_mode.set(next_dark);
        set_color_scheme(if next_dark {
            Appearance::Dark
        } else {
            Appearance::Light
        });
        let icon = self.app_icon.get_untracked();
        app_icon::apply_style_os_wide(icon, next_dark, true);
        self.status_message.set(format!(
            "Switched to {} mode ({} icon updated)",
            if next_dark { "Dark" } else { "Light" },
            icon.short_label()
        ));
        self.persist_settings();
    }

    /// Toggles dark/light theme live via NSH's color scheme controller and updates the app icon.
    pub fn toggle_appearance(&self) {
        let next_dark = !self.dark_mode.get_untracked();
        self.set_dark_mode(next_dark);
    }

    /// Selects a new application icon family, immediately hot-swaps all open OS window icons,
    /// refreshes Start Menu, Desktop, and Pinned Taskbar shortcuts, and persists the choice.
    pub fn set_app_icon(&self, style: AppIconStyle) {
        let dark = self.dark_mode.get_untracked();
        self.app_icon.set(style);
        app_icon::apply_style_os_wide(style, dark, true);
        self.status_message.set(format!(
            "App icon set to {} ({} mode)",
            style.label(),
            if dark { "Dark" } else { "Light" }
        ));
        self.persist_settings();
    }

    /// Reloads persisted wallets from the SQLite vault using the current search query.
    pub fn refresh_vault(&self) {
        let query = self.vault_search.get_untracked();
        match VaultStore::open(&self.vault_path) {
            Ok(store) => {
                let total = store.count().unwrap_or(0);
                let rows = store.list_recent(Some(&query), 200).unwrap_or_default();
                batch(|| {
                    self.vault_total.set(total);
                    self.vault_rows.set(rows);
                });
            }
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Deletes a stored wallet from the SQLite vault and refreshes the list.
    pub fn delete_vault_wallet(&self, id: i64) {
        match VaultStore::open(&self.vault_path) {
            Ok(store) => {
                if let Err(err) = store.delete_by_id(id) {
                    self.error_message
                        .set(Some(format!("Delete failed: {err}")));
                    return;
                }
                self.status_message
                    .set(format!("Deleted vault entry #{id}"));
                self.refresh_vault();
            }
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Clears the in-memory live matches list.
    pub fn clear_live_matches(&self) {
        self.live_matches.set(Vec::new());
        self.status_message
            .set("Cleared live session matches".to_owned());
    }

    /// Copies text to the OS clipboard; when `is_secret` and auto-clear are enabled, schedules
    /// an automatic clipboard wipe with a live countdown.
    pub fn copy_text(&self, label: &'static str, value: String, is_secret: bool) {
        let status = self.status_message;
        let auto_clear = is_secret && self.auto_clear_clipboard.get_untracked();
        let clear_secs = self.clipboard_clear_secs;
        let countdown = self.clipboard_countdown;
        let gen_counter = Arc::clone(&self.clipboard_gen);
        let my_gen = gen_counter.fetch_add(1, Ordering::AcqRel) + 1;

        spawn(async move {
            let _ = set_clipboard_text(value).await;
            if !auto_clear {
                countdown.set(None);
                status.set(format!("Copied {label} to clipboard"));
                return;
            }
            status.set(format!(
                "Copied {label} to clipboard (auto-clearing in {clear_secs}s)"
            ));
            for remaining in (1..=clear_secs).rev() {
                if gen_counter.load(Ordering::Acquire) != my_gen {
                    return;
                }
                countdown.set(Some(remaining));
                timer(Duration::from_secs(1)).await;
            }
            if gen_counter.load(Ordering::Acquire) == my_gen {
                let _ = set_clipboard_text(String::new()).await;
                countdown.set(None);
                status.set("Sensitive clipboard entry automatically cleared".to_owned());
            }
        });
    }

    /// Opens a native OS file picker to load a newline-delimited passphrase file.
    pub fn pick_passphrase_file(&self) {
        let file_passphrases = self.file_passphrases;
        let file_name = self.file_passphrase_name;
        let status = self.status_message;
        let error = self.error_message;

        spawn(async move {
            let picked = pick_paths(
                OpenDialog::files()
                    .title("Load Passphrase List")
                    .filter(FileFilter::new("Text files", ["txt", "list", "csv"])),
            )
            .await;

            if let Ok(Some(paths)) = picked
                && let Some(path) = paths.into_iter().next()
            {
                match load_passphrases_from_file(&path) {
                    Ok(list) => {
                        let count = list.len();
                        let display = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        batch(|| {
                            file_passphrases.set(list);
                            file_name.set(Some(display.clone()));
                            error.set(None);
                            status.set(format!("Loaded {count} passphrase(s) from {display}"));
                        });
                    }
                    Err(err) => {
                        error.set(Some(format!("Failed to read passphrase file: {err}")));
                    }
                }
            }
        });
    }

    /// Clears any imported passphrase file.
    pub fn clear_passphrase_file(&self) {
        batch(|| {
            self.file_passphrases.set(Vec::new());
            self.file_passphrase_name.set(None);
            self.status_message
                .set("Cleared imported passphrase file".to_owned());
        });
    }

    /// Exports the SQLite vault to CSV or JSON using a native OS save file dialog.
    pub fn export_vault(&self, as_json: bool) {
        let vault_path = self.vault_path.clone();
        let status = self.status_message;
        let error = self.error_message;

        spawn(async move {
            let (title, default_name, filter) = if as_json {
                (
                    "Export Vault as JSON",
                    "ecclesia_vanity_vault.json",
                    FileFilter::new("JSON", ["json"]),
                )
            } else {
                (
                    "Export Vault as CSV",
                    "ecclesia_vanity_vault.csv",
                    FileFilter::new("CSV", ["csv"]),
                )
            };

            let picked = pick_save_path(
                SaveDialog::new()
                    .title(title)
                    .file_name(default_name)
                    .filter(filter),
            )
            .await;

            if let Ok(Some(dest)) = picked {
                match VaultStore::open(&vault_path) {
                    Ok(store) => {
                        let res = if as_json {
                            store.export_json(&dest)
                        } else {
                            store.export_csv(&dest)
                        };
                        match res {
                            Ok(count) => {
                                error.set(None);
                                status.set(format!(
                                    "Exported {count} wallet(s) to {}",
                                    dest.display()
                                ));
                            }
                            Err(err) => {
                                error.set(Some(format!("Export failed: {err}")));
                            }
                        }
                    }
                    Err(err) => {
                        error.set(Some(format!("Vault open failed: {err}")));
                    }
                }
            }
        });
    }

    /// Validates configuration and starts a background GPU or CPU vanity search.
    pub fn start_search(&self) {
        if self.running.get_untracked() {
            return;
        }

        let spec = untracked(|| self.current_vanity_spec());
        let filter = match CompiledFilter::compile(&spec) {
            Ok(f) => f,
            Err(err) => {
                self.error_message.set(Some(err.to_string()));
                return;
            }
        };

        let mode = if self.mode_is_mnemonic.get_untracked() {
            let hd_str = self.hd_path.get_untracked();
            let hd_path: DerivationPath = match hd_str.parse() {
                Ok(p) => p,
                Err(err) => {
                    self.error_message.set(Some(err.to_string()));
                    return;
                }
            };
            let bits = if self.bits_256.get_untracked() {
                EntropyBits::Bits256
            } else {
                EntropyBits::Bits128
            };
            let mut passphrases = untracked(|| self.effective_passphrases());
            if passphrases.is_empty() {
                passphrases.push(String::new());
            }
            GenerationMode::Mnemonic {
                bits,
                passphrases,
                hd_path,
            }
        } else {
            GenerationMode::PrivateKeyOnly
        };

        let limit_raw = self.limit_text.get_untracked();
        let limit = match limit_raw.trim() {
            "" | "0" => None,
            s => match s.parse::<u64>() {
                Ok(n) if n > 0 => Some(n),
                _ => {
                    self.error_message
                        .set(Some(format!("Invalid match limit `{s}`")));
                    return;
                }
            },
        };

        let batch_override = match self.gpu_batch_text.get_untracked().trim() {
            "" | "0" => None,
            s => match s.parse::<u32>() {
                Ok(n) if n > 0 => Some(n),
                _ => {
                    self.error_message
                        .set(Some(format!("Invalid GPU batch size `{s}`")));
                    return;
                }
            },
        };

        let cpu_threads = match self.cpu_threads_text.get_untracked().trim() {
            "" | "0" => 0usize,
            s => match s.parse::<usize>() {
                Ok(n) => n,
                Err(_) => {
                    self.error_message
                        .set(Some(format!("Invalid CPU thread count `{s}`")));
                    return;
                }
            },
        };

        let run_mode = if self.dry_run.get_untracked() {
            RunMode::DryRun
        } else {
            RunMode::Live
        };
        let use_gpu = self.use_gpu.get_untracked();
        let gpu_selection = self.gpu_target.get_untracked().to_device_selection();
        let vault_path = self.vault_path.clone();

        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let pending_matches: Arc<Mutex<VecDeque<Wallet>>> = Arc::new(Mutex::new(VecDeque::new()));
        let finished: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));

        let active = Arc::new(ActiveRun {
            stop: Arc::clone(&stop),
            stats: Arc::clone(&stats),
            pending_matches: Arc::clone(&pending_matches),
            finished: Arc::clone(&finished),
            target_limit: limit,
        });
        if let Ok(mut guard) = self.active_run.lock() {
            *guard = Some(Arc::clone(&active));
        }

        let engine_label = untracked(|| self.engine_badge());
        batch(|| {
            self.error_message.set(None);
            self.running.set(true);
            self.checked.set(0);
            self.matched.set(0);
            self.active_limit.set(limit);
            self.rate_per_sec.set(0.0);
            self.elapsed_ms.set(0);
            self.active_tab.set(ResultsTab::LiveMatches);
            self.status_message
                .set(format!("Running on {engine_label}..."));
        });

        thread::spawn(move || {
            let store_lock = if run_mode == RunMode::Live {
                VaultStore::open(&vault_path).ok().map(Mutex::new)
            } else {
                None
            };

            let pending_cb = Arc::clone(&pending_matches);
            let on_match = move |wallet: Wallet| {
                if let Some(store) = &store_lock
                    && let Ok(guard) = store.lock()
                {
                    let _ = guard.insert_wallet(&wallet);
                }
                if let Ok(mut q) = pending_cb.lock() {
                    q.push_back(wallet);
                }
            };

            let outcome = if use_gpu {
                let cfg = GpuSearchConfig {
                    mode,
                    filter,
                    limit,
                    run_mode,
                    devices: gpu_selection,
                    batch_size: batch_override,
                };
                run_gpu_search(&cfg, stop, stats, on_match).map_err(|e| e.to_string())
            } else {
                let cfg = CpuSearchConfig {
                    mode,
                    filter,
                    limit,
                    run_mode,
                    threads: cpu_threads,
                };
                run_cpu_search(&cfg, stop, stats, on_match).map_err(|e| e.to_string())
            };

            if let Ok(mut guard) = finished.lock() {
                *guard = Some(outcome);
            }
        });

        let ctrl = self.clone();
        spawn(async move {
            loop {
                timer(Duration::from_millis(100)).await;

                let mut drained = Vec::new();
                if let Ok(mut q) = active.pending_matches.lock() {
                    while let Some(w) = q.pop_front() {
                        drained.push(w);
                    }
                }

                let checked = active.stats.checked();
                let matched = active.stats.matched();
                let rate = active.stats.rate_per_sec();
                let elapsed_ms = active.stats.elapsed().as_millis() as u64;
                let done = active.finished.lock().ok().and_then(|mut g| g.take());

                let has_new = !drained.is_empty();
                batch(|| {
                    ctrl.checked.set(checked);
                    ctrl.matched.set(matched);
                    ctrl.rate_per_sec.set(rate);
                    ctrl.elapsed_ms.set(elapsed_ms);

                    if has_new {
                        ctrl.live_matches.update(|list| {
                            for w in drained {
                                list.insert(0, w);
                            }
                            if list.len() > 500 {
                                list.truncate(500);
                            }
                        });
                    }
                });

                if has_new {
                    ctrl.refresh_vault();
                }

                if let Some(outcome) = done {
                    if let Ok(mut guard) = ctrl.active_run.lock() {
                        *guard = None;
                    }
                    batch(|| {
                        ctrl.running.set(false);
                        match outcome {
                            Ok(()) => {
                                let suffix = if active.target_limit.is_some_and(|l| matched >= l) {
                                    "Target reached"
                                } else {
                                    "Stopped"
                                };
                                ctrl.status_message.set(format!(
                                    "{suffix}: {matched} match(es) across {} checked ({})",
                                    crate::format::format_count(checked),
                                    crate::format::format_rate(rate),
                                ));
                            }
                            Err(err) => {
                                ctrl.error_message.set(Some(err));
                                ctrl.status_message
                                    .set("Search aborted with error".to_owned());
                            }
                        }
                    });
                    ctrl.refresh_vault();
                    break;
                }
            }
        });
    }

    /// Signals the active search worker to stop cleanly.
    pub fn stop_search(&self) {
        if let Ok(guard) = self.active_run.lock()
            && let Some(active) = guard.as_ref()
        {
            active.stop.store(true, Ordering::Release);
        }
        self.status_message.set("Stopping search...".to_owned());
    }
}

impl Default for AppController {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolves the SQLite vault database path inside NSH's platform application support directory.
#[must_use]
pub fn resolve_vault_path() -> PathBuf {
    nsh_engine::support_dir()
        .map(|base| base.join(APP_ID))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ecclesia_vanity.db")
}
