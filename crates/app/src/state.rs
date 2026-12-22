//! Application state, background GPU/CPU search orchestration, Privacy Shield coordination,
//! clipboard auto-wipe timer, sectioned secret copy tracking, run grouping, and vault persistence.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ecclesia_vanity_core::{
    CompiledFilter, ContainsMode, CpuSearchConfig, DerivationPath, DifficultyEstimate, EntropyBits,
    GenerationMode, PrefixSuffixRule, RegexEngine, RunMode, SearchStats, VanitySpec, Wallet,
    inspect_mnemonic_accounts, inspect_private_key_hex, parse_hex_20, parse_hex_32, run_cpu_search,
};
use ecclesia_vanity_gpu::{
    DeviceSelection, GpuDeviceInfo, GpuSearchConfig, list_devices, run_gpu_search,
};
use ecclesia_vanity_store::{
    BackupRestoreReport, KdfParams, StoredWallet, VaultCipher, VaultStore, export_wallets_csv,
    export_wallets_encrypted_backup_with_params, export_wallets_json, load_passphrases_from_file,
};
use nsh_core::{
    element::{Owner, on_key},
    file_dialog::{FileFilter, OpenDialog, SaveDialog},
    platform::Lifecycle,
    prelude::*,
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{
    APP_ID,
    app_icon::{self, AppIconStyle},
    hd_presets::{CUSTOM_HD_PRESET_ID, find_preset, preset_id_for_path},
    os_hardening, privacy_shield,
    secret_split::{SecretSection, next_split_parts, normalize_split_parts},
    settings::{
        AppSettings, DEFAULT_ANIM_SPEED_PERCENT, DEFAULT_FONT_SCALE_PERCENT,
        DEFAULT_UI_SCALE_PERCENT, MAX_ANIM_SPEED_PERCENT, MAX_CLIPBOARD_CLEAR_SECS,
        MAX_FONT_SCALE_PERCENT, MAX_RUN_PRESET_NAME_LEN, MAX_SAVED_RUNS, MAX_UI_SCALE_PERCENT,
        MIN_ANIM_SPEED_PERCENT, MIN_CLIPBOARD_CLEAR_SECS, MIN_FONT_SCALE_PERCENT,
        MIN_UI_SCALE_PERCENT, RunPresetConfig, SIDEBAR_WIDTH_STEP, SavedGpuTarget, SavedPairRule,
        SavedRunPreset, anim_phase_step_for_percent, clamp_anim_speed_percent,
        clamp_clipboard_clear_secs, clamp_font_scale_percent, clamp_sidebar_width,
        clamp_ui_scale_percent,
    },
    system_fonts::{self, SystemFontEntry},
    ui::{
        search_anim::{AnimColorSlot, SearchAnimPalette, SearchAnimStyle, normalize_anim_color},
        theme::{self, AppTheme, HeaderStyle},
    },
    updater::{self, UpdateChannel, UpdateInfo, UpdatePhase},
};

const ACTIVE_KDF_PARAMS: KdfParams = if cfg!(test) {
    KdfParams::FAST_TEST
} else {
    KdfParams::PRODUCTION
};

const MAX_PAIR_ROWS: usize = 16;
const MAX_REGEX_ROWS: usize = 12;
const MAX_RUN_HISTORY: usize = 40;
const MAX_ENTRIES_PER_RUN: usize = 500;
const DEFAULT_LIVE_VISIBLE_CARDS: usize = 50;
const LIVE_CARDS_PAGE_STEP: usize = 50;
const DEFAULT_VAULT_LIMIT: usize = 200;
const VAULT_PAGE_STEP: usize = 200;

/// Wallet generation mode selected in the desktop UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WalletModeKind {
    /// Mode 1: BIP-39 recovery phrase + optional passphrases + HD derivation path.
    #[default]
    Mnemonic,
    /// Mode 2: Direct 256-bit secp256k1 private key without mnemonic.
    PrivateKey,
    /// Mode 3: EIP-1014 `CREATE2` deterministic contract / PQ-upgradable smart-account salt.
    Create2,
}

impl WalletModeKind {
    /// Converts to persisted numeric code (`0` = Mnemonic, `1` = PrivateKey, `2` = Create2).
    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Mnemonic => 0,
            Self::PrivateKey => 1,
            Self::Create2 => 2,
        }
    }

    /// Restores from persisted numeric code.
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::PrivateKey,
            2 => Self::Create2,
            _ => Self::Mnemonic,
        }
    }
}

/// Storage persistence behavior for matched wallets during a search run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunStorageMode {
    /// Save verified matches to the local SQLite WAL vault (encrypted when vault encryption is ON).
    #[default]
    SaveToVault,
    /// Ephemeral RAM-only mode: display verified matches in Live Matches without writing to disk.
    MemoryOnly,
    /// Benchmark dry-run: measure raw speed without retaining or persisting matches.
    DryRun,
}

impl RunStorageMode {
    /// Converts to persisted numeric code (`0` = SaveToVault, `1` = MemoryOnly, `2` = DryRun).
    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::SaveToVault => 0,
            Self::MemoryOnly => 1,
            Self::DryRun => 2,
        }
    }

    /// Restores from persisted numeric code.
    #[must_use]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::MemoryOnly,
            2 => Self::DryRun,
            _ => Self::SaveToVault,
        }
    }
}

/// Active tab in the right-hand results workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultsTab {
    /// Matches discovered during the current or recent runs, grouped per run.
    #[default]
    LiveMatches,
    /// Persistent SQLite vault history.
    Vault,
    /// Offline mnemonic / passphrase / HD-path & private-key verifier.
    Inspector,
}

/// Active page inside the Quiet-patterned dockable/undockable Settings view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsTab {
    /// Header layout (A/B/C/D), 8 Dark/Light themes, App Icon, Display/Font Scale, Address Font.
    #[default]
    LayoutAndTheme,
    /// Search animation style, motion preview, and Before/Current/After scan colors.
    Animations,
    /// Privacy Shield, auto-clear clipboard delay, auto-mask on blur, encrypted vault, entropy.
    Privacy,
    /// OpenCL GPU / Multi-Core CPU device targeting, thermal duty, and batch/thread tuning.
    Hardware,
    /// Version, architecture summary, project repository, and Settings window docking info.
    About,
}

impl SettingsTab {
    /// Ordered sidebar navigation pages for the Quiet-patterned Settings layout.
    pub const ALL: [Self; 5] = [
        Self::LayoutAndTheme,
        Self::Animations,
        Self::Privacy,
        Self::Hardware,
        Self::About,
    ];

    /// Sidebar navigation label and page heading.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LayoutAndTheme => "Layout & Theme",
            Self::Animations => "Animations",
            Self::Privacy => "Privacy",
            Self::Hardware => "Hardware",
            Self::About => "About",
        }
    }

    /// Concise one-line page description shown beneath the page title.
    #[must_use]
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::LayoutAndTheme => {
                "Titlebar layout, color themes, app icon, UI & font scaling, and address display font."
            }
            Self::Animations => {
                "Live search canvas visuals, automatic run rotation, and scan-zone highlight colors."
            }
            Self::Privacy => {
                "OS capture shield, clipboard wipe timer, sectioned secret copy, encrypted vault, and entropy."
            }
            Self::Hardware => {
                "Zero-SDK OpenCL GPU selection, laptop thermal duty cycle, and CPU thread configuration."
            }
            Self::About => "Build version, post-quantum security architecture, and project links.",
        }
    }
}

/// Identifies each independently scrollable pane whose vertical scroll offset survives theme and
/// header-layout rebuilds without jumping back to the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollSlot {
    /// Left configuration sidebar scroll container.
    Sidebar,
    /// Settings: `Layout & Theme` page.
    SettingsLayout,
    /// Settings: `Animations` page.
    SettingsAnimations,
    /// Settings: `Privacy` page.
    SettingsPrivacy,
    /// Settings: `Hardware` page.
    SettingsHardware,
    /// Settings: `About` page.
    SettingsAbout,
    /// Main workspace: `Live Matches` scroll container.
    LiveMatches,
    /// Main workspace: `SQLite Vault` scroll container.
    Vault,
    /// Main workspace: `Offline Inspector` scroll container.
    Inspector,
}

impl ScrollSlot {
    const COUNT: usize = 9;

    const fn index(self) -> usize {
        match self {
            Self::Sidebar => 0,
            Self::SettingsLayout => 1,
            Self::SettingsAnimations => 2,
            Self::SettingsPrivacy => 3,
            Self::SettingsHardware => 4,
            Self::SettingsAbout => 5,
            Self::LiveMatches => 6,
            Self::Vault => 7,
            Self::Inspector => 8,
        }
    }

    /// Maps a [`SettingsTab`] to its dedicated scroll offset slot.
    #[must_use]
    pub const fn for_settings_tab(tab: SettingsTab) -> Self {
        match tab {
            SettingsTab::LayoutAndTheme => Self::SettingsLayout,
            SettingsTab::Animations => Self::SettingsAnimations,
            SettingsTab::Privacy => Self::SettingsPrivacy,
            SettingsTab::Hardware => Self::SettingsHardware,
            SettingsTab::About => Self::SettingsAbout,
        }
    }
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

    /// Converts the UI choice into a serializable [`SavedGpuTarget`].
    #[must_use]
    pub fn to_saved(&self) -> SavedGpuTarget {
        match self {
            Self::Auto => SavedGpuTarget::Auto,
            Self::All => SavedGpuTarget::All,
            Self::Single(idx) => SavedGpuTarget::Single(*idx),
        }
    }

    /// Restores a UI choice from a persisted [`SavedGpuTarget`].
    #[must_use]
    pub fn from_saved(saved: SavedGpuTarget) -> Self {
        match saved {
            SavedGpuTarget::Auto => Self::Auto,
            SavedGpuTarget::All => Self::All,
            SavedGpuTarget::Single(idx) => Self::Single(idx),
        }
    }
}

/// State for one independent Prefix/Suffix filter pair row (plain value so it survives theme rebuilds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairRowState {
    /// Stable row identifier for keyed reactive list rendering.
    pub id: u64,
    /// Comma-separated hexadecimal prefixes for this rule row.
    pub prefix: String,
    /// Comma-separated hexadecimal suffixes for this rule row.
    pub suffix: String,
}

/// State for one regular expression pattern row (plain value so it survives theme rebuilds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexRowState {
    /// Stable row identifier for keyed reactive list rendering.
    pub id: u64,
    /// Regular expression pattern text.
    pub pattern: String,
}

/// One matched wallet indexed within its originating search run (`1..=N`).
#[derive(Debug, Clone, PartialEq)]
pub struct LiveMatchEntry {
    /// One-based sequence number within the originating run (`1`, `2`, ..., `N`).
    pub index_in_run: usize,
    /// Verified matched Ethereum wallet.
    pub wallet: Wallet,
}

/// A single search run's header metadata and discovered matches, kept visually separated from
/// other runs in the Live Matches tab.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveRunGroup {
    /// Monotonic one-based run number (`Run #1`, `Run #2`, ...).
    pub run_id: u32,
    /// UTC start timestamp (`HH:MM:SS UTC`).
    pub started_at: String,
    /// Mode description (e.g. `12w BIP-39 (m/44'/60'/0'/0/0)` or `Direct Key`).
    pub mode_summary: String,
    /// Concise summary of the vanity filter rules used for this run.
    pub filter_summary: String,
    /// Compute engine description used for this run.
    pub engine_summary: String,
    /// Optional target match limit for this run.
    pub target_limit: Option<u64>,
    /// Whether this run is currently executing.
    pub is_running: bool,
    /// Latest count of checked candidates for this run.
    pub checked_count: u64,
    /// Full reusable configuration snapshot captured when this run started.
    pub config: RunPresetConfig,
    /// Whether this run's matches have been persisted to the SQLite vault (`false` for unsaved
    /// Memory-Only runs or runs whose vault persistence failed).
    pub persisted_to_vault: bool,
    /// Number of wallet cards currently expanded in the UI for this run (all matches remain in
    /// `entries` for bulk Save/Export so UI layout stays smooth even at 500 matches).
    pub visible_limit: usize,
    /// Ordered matches discovered during this run (`index_in_run = 1..=N`).
    pub entries: Vec<LiveMatchEntry>,
}

/// Shared synchronization handles for an active background search worker.
struct ActiveRun {
    run_id: u32,
    run_mode: RunMode,
    capped_by_memory_only: bool,
    stop: Arc<AtomicBool>,
    force_stopped: Arc<AtomicBool>,
    save_failed: Arc<AtomicBool>,
    stats: Arc<SearchStats>,
    pending_matches: Arc<Mutex<VecDeque<Wallet>>>,
    save_errors: Arc<Mutex<VecDeque<String>>>,
    finished: Arc<Mutex<Option<Result<(), String>>>>,
    target_limit: Option<u64>,
}

/// Central reactive controller for Ecclesia Vanity.
#[derive(Clone)]
pub struct AppController {
    /// Mode 1 (`true`) vs non-mnemonic mode (`false`); kept synchronized with `wallet_mode`.
    pub mode_is_mnemonic: Signal<bool>,
    /// Active 3-way wallet generation mode (`Mnemonic`, `PrivateKey`, or `Create2`).
    pub wallet_mode: Signal<WalletModeKind>,
    /// Mode 3 (`CREATE2`) deployer/factory address (`0x` + 40 hex chars).
    pub create2_deployer: Signal<String>,
    /// Mode 3 (`CREATE2`) contract `keccak256(init_code)` (`0x` + 64 hex chars).
    pub create2_init_code_hash: Signal<String>,
    /// 256-bit / 24-word (`true`) vs 128-bit / 12-word (`false`).
    pub bits_256: Signal<bool>,
    /// Selected HD path preset ID (or `"custom"` for user-entered paths).
    pub hd_preset: Signal<String>,
    /// BIP-32/BIP-44 HD derivation path string.
    pub hd_path: Signal<String>,
    /// Inline passphrases (comma- or newline-separated).
    pub passphrases_text: Signal<String>,
    /// Whether inline BIP-39 passphrases are shown in plaintext in the sidebar input (`false` = masked).
    pub passphrase_input_visible: Signal<bool>,
    /// Passphrases imported from a UTF-8 file.
    pub file_passphrases: Signal<Vec<String>>,
    /// Display name of the imported passphrase file, if any.
    pub file_passphrase_name: Signal<Option<String>>,

    /// Independent Prefix/Suffix pair rows (OR across rows, comma-separated Cartesian within a row).
    pub pair_rows: Signal<Vec<PairRowState>>,
    /// Comma-separated hexadecimal `contains` filter.
    pub contains: Signal<String>,
    /// Require ALL `contains` substrings (`true`) vs ANY (`false`).
    pub strict_contains: Signal<bool>,
    /// Require exact EIP-55 checksum casing on prefix, suffix, and contains hex rules.
    pub case_sensitive_hex: Signal<bool>,
    /// Multiple optional regular expression pattern rows.
    pub regex_rows: Signal<Vec<RegexRowState>>,
    /// Require ALL non-empty regex patterns (`true`) vs ANY (`false`).
    pub regex_all: Signal<bool>,
    /// Selected regular expression engine/dialect (`RE2`, `PCRE`, or `Oniguruma`).
    pub regex_engine: Signal<RegexEngine>,
    /// Match regex case-sensitively against EIP-55 checksummed addresses (`true`) vs lowercase (`false`).
    pub regex_case_sensitive: Signal<bool>,
    /// Target match limit (`"0"` or empty = unlimited).
    pub limit_text: Signal<String>,
    /// Benchmark dry-run flag (kept synchronized with `run_storage_mode`).
    pub dry_run: Signal<bool>,
    /// 3-way run storage mode (`SaveToVault`, `MemoryOnly`, or `DryRun`).
    pub run_storage_mode: Signal<RunStorageMode>,

    /// Use OpenCL GPU (`true`) vs multi-threaded CPU (`false`).
    pub use_gpu: Signal<bool>,
    /// Enumerated OpenCL GPU devices.
    pub gpu_devices: Signal<Vec<GpuDeviceInfo>>,
    /// Selected GPU targeting mode.
    pub gpu_target: Signal<GpuTargetChoice>,
    /// Optional GPU batch size override.
    pub gpu_batch_text: Signal<String>,
    /// GPU thermal duty cycle percentage (`100` = Full, `75` = Cool, `50` = Quiet).
    pub gpu_duty_percent: Signal<u8>,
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
    /// Global default reveal toggle for sensitive seeds/private keys (`false` = masked by default).
    pub reveal_secrets: Signal<bool>,
    /// Per-card reveal overrides keyed by stable item key (`live:<run>:<idx>` or `vault:<id>`).
    pub item_reveal_overrides: Signal<HashMap<String, bool>>,
    /// Session search runs (newest run first), keeping consecutive runs cleanly separated.
    pub live_runs: Signal<Vec<LiveRunGroup>>,
    /// Persisted SQLite vault rows matching `vault_search`.
    pub vault_rows: Signal<Vec<StoredWallet>>,
    /// Total rows stored in the SQLite vault.
    pub vault_total: Signal<u64>,
    /// Maximum newest vault rows currently loaded into the Vault tab (paginates in steps of 200).
    pub vault_limit: Signal<usize>,
    /// Live filter query for the SQLite vault tab.
    pub vault_search: Signal<String>,

    /// Native OS screen-capture protection state ("Privacy Shield").
    pub prevent_screen_capture: Signal<bool>,
    /// Whether the host OS exposes a native window capture-exclusion API (Windows, macOS).
    pub shield_supported: Signal<bool>,
    /// Whether the host OS capture-exclusion API is best-effort only (e.g. macOS 15.4+ ScreenCaptureKit).
    pub shield_best_effort: Signal<bool>,
    /// Short OS protection mode label (e.g. `Exclude from Capture`, `Best-Effort (macOS)`, `Not Available`, `Off`).
    pub shield_mode_label: Signal<String>,
    /// Automatically wipe sensitive clipboard entries after copying.
    pub auto_clear_clipboard: Signal<bool>,
    /// Configured auto-clear delay in seconds (`1..=3600`, default `30`).
    pub clipboard_clear_secs: Signal<u64>,
    /// Editable text representation of `clipboard_clear_secs` in the Privacy card.
    pub clipboard_clear_secs_text: Signal<String>,
    /// Remaining seconds before copied secret is cleared from clipboard (`None` = idle).
    pub clipboard_countdown: Signal<Option<u64>>,
    /// Automatically mask revealed secrets when the window loses focus.
    pub auto_mask_on_blur: Signal<bool>,
    /// Global default number of split copy sections (`1` = full, `3`..`6` = sectioned).
    pub split_copy_parts: Signal<u8>,
    /// Per-item split section count overrides keyed by item key.
    pub item_split_overrides: Signal<HashMap<String, u8>>,
    /// Per-item set of already-copied section indices for out-of-order copy feedback.
    pub copied_parts: Signal<HashMap<String, HashSet<usize>>>,

    /// Active desktop color theme (4 Dark themes + 4 Light themes).
    pub theme: Signal<AppTheme>,
    /// Active merged titlebar & header chrome style (Design A, B, C, or D).
    pub header_style: Signal<HeaderStyle>,
    /// Whether Settings is currently open (either docked or in its own standalone OS window).
    pub settings_open: Signal<bool>,
    /// Whether Settings pops out into its own standalone desktop window (`true`) or stays docked
    /// inside the main window (`false`).
    pub settings_undocked: Signal<bool>,
    /// Active page inside Settings.
    pub settings_tab: Signal<SettingsTab>,
    /// Last selected dark theme remembered for the quick Dark/Light toggle button.
    last_dark_theme: Signal<AppTheme>,
    /// Last selected light theme remembered for the quick Dark/Light toggle button.
    last_light_theme: Signal<AppTheme>,
    /// Dark appearance flag kept synchronized with `theme.is_dark()`.
    pub dark_mode: Signal<bool>,
    /// Selected desktop application icon family.
    pub app_icon: Signal<AppIconStyle>,
    /// When `true`, automatically switches the app icon between Dark and Light artwork when
    /// switching themes. Off (`false`) by default.
    pub app_icon_follow_theme: Signal<bool>,
    /// Explicit Dark (`true`) or Light (`false`) app icon artwork used when
    /// `app_icon_follow_theme` is `false`.
    pub app_icon_dark_variant: Signal<bool>,
    /// Overall application UI scale percentage (`70..=200`, scales chrome + fonts together).
    pub ui_scale_percent: Signal<u16>,
    /// Editable percentage input buffer for overall app UI scale.
    pub ui_scale_text: Signal<String>,
    /// Overall application font scale percentage (`70..=200`, scales text on top of UI scale).
    pub font_scale_percent: Signal<u16>,
    /// Editable percentage input buffer for overall app font scale.
    pub font_scale_text: Signal<String>,
    /// Selected installed system font family for displaying Ethereum addresses (`""` = System
    /// Default Monospace).
    pub address_font: Signal<String>,
    /// Installed OS font families discovered on this machine (monospace first, then proportional).
    pub system_fonts: Signal<Vec<SystemFontEntry>>,
    /// Active live search animation style.
    pub search_anim: Signal<SearchAnimStyle>,
    /// Live search animation playback speed percentage (`50..=300`, default `150` = `1.50x`).
    pub search_anim_speed_percent: Signal<u16>,
    /// Editable percentage input buffer for live search animation speed.
    pub search_anim_speed_text: Signal<String>,
    /// User-configurable Before / Current / After scan-zone animation colors.
    pub search_anim_colors: Signal<SearchAnimPalette>,
    /// Editable custom color text for the Before (incoming) zone.
    pub anim_before_text: Signal<String>,
    /// Editable custom color text for the Current (active) zone.
    pub anim_current_text: Signal<String>,
    /// Editable custom color text for the After (scanned) zone.
    pub anim_after_text: Signal<String>,
    /// Automatically cycle to the next search animation on each new search run.
    pub auto_cycle_search_anim: Signal<bool>,
    /// Continuous animation phase (`[0.0, 1000.0)`) driving 2D canvas search animations.
    pub anim_phase: Signal<f32>,
    /// Whether the user enabled live animation preview while idle in the Appearance card.
    pub anim_previewing: Signal<bool>,
    /// Whether the left configuration sidebar is collapsed into a slim icon rail.
    pub sidebar_collapsed: Signal<bool>,
    /// Current expanded width of the left configuration sidebar in points (`280..=520`).
    pub sidebar_width: Signal<u16>,

    /// Most recently started run configuration (available to save under a name or reuse).
    pub last_run_config: Signal<Option<RunPresetConfig>>,
    /// Saved named run presets persisted across sessions for one-click reuse.
    pub saved_runs: Signal<Vec<SavedRunPreset>>,
    /// Editable name text field for saving the last run under a custom label.
    pub save_run_name: Signal<String>,
    /// Opt-in toggle controlling whether BIP-39 passphrases are saved inside a named preset.
    pub save_run_include_passphrases: Signal<bool>,

    /// RAM-only extra user entropy mixed into OS CSPRNG via HKDF-SHA512 (never persisted to disk).
    pub extra_entropy_text: Signal<String>,

    /// Whether the local SQLite vault has Argon2id + AES-256-GCM encryption enabled at rest.
    pub vault_encrypted: Signal<bool>,
    /// Whether an encrypted vault is currently unlocked in RAM.
    pub vault_unlocked: Signal<bool>,
    /// RAM-only password input for enabling encryption or unlocking the encrypted vault.
    pub vault_pass_input: Signal<String>,
    /// RAM-only password confirmation input when enabling vault encryption.
    pub vault_pass_confirm: Signal<String>,
    /// RAM-only password input for encrypted `.evault.json` backups and Web3 Keystore V3 exports.
    pub export_pass_input: Signal<String>,
    /// Two-step destructive confirmation flag for shredding all rows in the SQLite vault.
    pub confirm_clear_vault: Signal<bool>,
    /// Two-step destructive confirmation flag for resetting an encrypted vault (deleting all saved
    /// wallets and removing encryption metadata so the user can start fresh).
    pub confirm_reset_vault: Signal<bool>,
    /// Two-step destructive confirmation target for deleting a single wallet from the SQLite vault.
    pub pending_delete_vault_id: Signal<Option<i64>>,
    /// Two-step destructive confirmation flag for clearing unsaved Memory-Only live matches.
    pub confirm_clear_live: Signal<bool>,
    /// Two-step close confirmation flag when closing the app with unsaved Memory-Only live matches.
    pub confirm_close_unsaved: Signal<bool>,
    /// Two-step warning target before restoring an encrypted `.evault.json` backup into an
    /// unencrypted local SQLite vault (plaintext disk storage guard, N6).
    pub pending_plaintext_restore_path: Signal<Option<PathBuf>>,
    /// Non-blocking warning banner when one or more encrypted vault rows failed integrity checks
    /// and were skipped so intact wallets remained accessible (N5).
    pub vault_corrupted_warning: Signal<Option<String>>,

    /// Offline Inspector: mnemonic phrase or 64-hex private key input (RAM-only).
    pub inspector_input: Signal<String>,
    /// Offline Inspector: whether the mnemonic/private-key input is shown in plaintext (`false` = masked).
    pub inspector_input_visible: Signal<bool>,
    /// Offline Inspector: optional BIP-39 passphrase (RAM-only).
    pub inspector_passphrase: Signal<String>,
    /// Offline Inspector: selected HD derivation path preset ID (or `"custom"`).
    pub inspector_hd_preset: Signal<String>,
    /// Offline Inspector: base BIP-32/BIP-44 derivation path.
    pub inspector_hd_path: Signal<String>,
    /// Offline Inspector: verified derived wallet accounts (`1..=5`).
    pub inspector_results: Signal<Vec<Wallet>>,
    /// Offline Inspector: validation error message, if any.
    pub inspector_error: Signal<Option<String>>,
    /// Offline Inspector: verification summary note, if valid.
    pub inspector_note: Signal<Option<String>>,

    /// Opt-in automatic update check on startup (`false` by default for strict zero-network operation).
    pub auto_check_updates: Signal<bool>,
    /// Selected release channel for signed updates (`Stable` or `Beta`).
    pub update_channel: Signal<UpdateChannel>,
    /// Optional release version skipped by the user for quiet startup update checks.
    pub skipped_update_version: Signal<Option<String>>,
    /// Live reactive status of the signed self-updater state machine.
    pub update_phase: Signal<UpdatePhase>,

    /// Concise status line text.
    pub status_message: Signal<String>,
    /// Current error banner text, if any.
    pub error_message: Signal<Option<String>>,

    /// Active zeroized 256-bit vault cipher while an encrypted vault is unlocked in RAM.
    vault_cipher: Arc<Mutex<Option<VaultCipher>>>,

    /// Root reactive owner of the controller so all spawned tasks (search polling, 30 fps
    /// animation loop, clipboard countdown, file dialogs) survive theme and header-layout rebuilds.
    owner: Owner,
    /// Monotonic counter invalidating earlier search polling tasks on instant force-stop.
    search_gen: Arc<AtomicU64>,
    /// Monotonic counter invalidating earlier clipboard auto-clear timers on new copies.
    clipboard_gen: Arc<AtomicU64>,
    /// SHA-256 digest of the last secret placed on the clipboard so auto-clear never clobbers
    /// unrelated text copied later by the user.
    last_copied_secret_hash: Arc<Mutex<Option<[u8; 32]>>>,
    /// Monotonic counter invalidating earlier animation loops.
    anim_gen: Arc<AtomicU64>,
    /// Monotonic counter invalidating superseded background update checks/downloads.
    update_op_gen: Arc<AtomicU64>,
    /// Shared cancellation flag for an active update archive download.
    update_cancel: Arc<Mutex<Arc<AtomicBool>>>,
    /// Monotonic row ID generator for dynamic pair/regex filter rows.
    next_row_id: Arc<AtomicU64>,
    /// Monotonic run counter (`1`, `2`, `3`, ...).
    next_run_id: Arc<AtomicU64>,
    /// Monotonic saved preset ID generator.
    next_preset_id: Arc<AtomicU64>,
    /// Path to the SQLite vault database.
    vault_path: PathBuf,
    /// Optional settings file path (`None` in ephemeral unit tests).
    settings_path: Option<PathBuf>,
    /// Non-reactive vertical scroll offsets (`f32::to_bits()`) preserved across theme and header
    /// rebuilds so switching themes or header styles never jumps any scroll view back to the top.
    scroll_offsets_y: Arc<[AtomicU32; ScrollSlot::COUNT]>,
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
        let initial_theme = saved.theme;
        let initial_dark = initial_theme.is_dark();
        let initial_ui_scale = clamp_ui_scale_percent(saved.ui_scale_percent);
        let initial_font_scale = clamp_font_scale_percent(saved.font_scale_percent);
        let initial_icon_dark = if saved.app_icon_follow_theme {
            initial_dark
        } else {
            saved.app_icon_dark_variant
        };
        theme::set_active_theme(initial_theme);
        theme::set_active_scales(initial_ui_scale, initial_font_scale);
        let shield_report =
            privacy_shield::apply_screen_capture_protection(saved.prevent_screen_capture);
        app_icon::set_active_icon_quiet(saved.app_icon, initial_icon_dark);
        let shield_tag = if !shield_report.supported {
            "N/A"
        } else if shield_report.enabled && shield_report.best_effort {
            "Best-Effort"
        } else if shield_report.enabled {
            "ON"
        } else {
            "OFF"
        };
        let initial_status = if has_gpu {
            format!(
                "Ready - {} OpenCL GPU(s) detected | Privacy Shield {shield_tag}",
                devices.len()
            )
        } else {
            format!("Ready - CPU engine active | Privacy Shield {shield_tag}")
        };

        let default_hd = "m/44'/60'/0'/0/0";
        let initial_pairs = vec![PairRowState {
            id: 1,
            prefix: "0x000".to_owned(),
            suffix: String::new(),
        }];
        let initial_regexes = vec![RegexRowState {
            id: 2,
            pattern: String::new(),
        }];

        let initial_clear_secs = clamp_clipboard_clear_secs(saved.clipboard_clear_secs);
        let initial_sidebar_w = clamp_sidebar_width(saved.sidebar_width);
        let initial_anim_speed = clamp_anim_speed_percent(saved.search_anim_speed_percent);
        let initial_anim_colors = saved.search_anim_colors.normalized();
        let next_preset_start = saved
            .saved_runs
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let root_owner = Owner::current();

        let ctrl = Self {
            mode_is_mnemonic: signal(true),
            wallet_mode: signal(WalletModeKind::Mnemonic),
            create2_deployer: signal(String::new()),
            create2_init_code_hash: signal(String::new()),
            bits_256: signal(false),
            hd_preset: signal(preset_id_for_path(default_hd).to_owned()),
            hd_path: signal(default_hd.to_owned()),
            passphrases_text: signal(String::new()),
            passphrase_input_visible: signal(false),
            file_passphrases: signal(Vec::new()),
            file_passphrase_name: signal(None),
            pair_rows: signal(initial_pairs),
            contains: signal(String::new()),
            strict_contains: signal(false),
            case_sensitive_hex: signal(false),
            regex_rows: signal(initial_regexes),
            regex_all: signal(false),
            regex_engine: signal(RegexEngine::RustDfa),
            regex_case_sensitive: signal(false),
            limit_text: signal("5".to_owned()),
            dry_run: signal(false),
            run_storage_mode: signal(RunStorageMode::SaveToVault),
            use_gpu: signal(has_gpu),
            gpu_devices: signal(devices),
            gpu_target: signal(GpuTargetChoice::Auto),
            gpu_batch_text: signal(String::new()),
            gpu_duty_percent: signal(saved.gpu_duty_percent.clamp(25, 100)),
            cpu_threads_text: signal("0".to_owned()),
            running: signal(false),
            checked: signal(0),
            matched: signal(0),
            active_limit: signal(Some(5)),
            rate_per_sec: signal(0.0),
            elapsed_ms: signal(0),
            active_tab: signal(ResultsTab::LiveMatches),
            reveal_secrets: signal(false),
            item_reveal_overrides: signal(HashMap::new()),
            live_runs: signal(Vec::new()),
            vault_rows: signal(Vec::new()),
            vault_total: signal(0),
            vault_limit: signal(DEFAULT_VAULT_LIMIT),
            vault_search: signal(String::new()),
            prevent_screen_capture: signal(shield_report.enabled),
            shield_supported: signal(shield_report.supported),
            shield_best_effort: signal(shield_report.best_effort),
            shield_mode_label: signal(shield_report.mode_label.to_owned()),
            auto_clear_clipboard: signal(saved.auto_clear_clipboard),
            clipboard_clear_secs: signal(initial_clear_secs),
            clipboard_clear_secs_text: signal(initial_clear_secs.to_string()),
            clipboard_countdown: signal(None),
            auto_mask_on_blur: signal(saved.auto_mask_on_blur),
            split_copy_parts: signal(normalize_split_parts(saved.split_copy_parts)),
            item_split_overrides: signal(HashMap::new()),
            copied_parts: signal(HashMap::new()),
            theme: signal(initial_theme),
            header_style: signal(saved.header_style),
            settings_open: signal(false),
            settings_undocked: signal(saved.settings_undocked),
            settings_tab: signal(SettingsTab::LayoutAndTheme),
            last_dark_theme: signal(if initial_theme.is_dark() {
                initial_theme
            } else {
                AppTheme::Graphite
            }),
            last_light_theme: signal(if initial_theme.is_dark() {
                AppTheme::Paper
            } else {
                initial_theme
            }),
            dark_mode: signal(initial_dark),
            app_icon: signal(saved.app_icon),
            app_icon_follow_theme: signal(saved.app_icon_follow_theme),
            app_icon_dark_variant: signal(saved.app_icon_dark_variant),
            ui_scale_percent: signal(initial_ui_scale),
            ui_scale_text: signal(initial_ui_scale.to_string()),
            font_scale_percent: signal(initial_font_scale),
            font_scale_text: signal(initial_font_scale.to_string()),
            address_font: signal(system_fonts::normalize_address_font(&saved.address_font)),
            system_fonts: signal(system_fonts::cached_system_fonts()),
            search_anim: signal(saved.search_anim),
            search_anim_speed_percent: signal(initial_anim_speed),
            search_anim_speed_text: signal(initial_anim_speed.to_string()),
            anim_before_text: signal(initial_anim_colors.before.clone()),
            anim_current_text: signal(initial_anim_colors.current.clone()),
            anim_after_text: signal(initial_anim_colors.after.clone()),
            search_anim_colors: signal(initial_anim_colors),
            auto_cycle_search_anim: signal(saved.auto_cycle_search_anim),
            anim_phase: signal(0.22_f32),
            anim_previewing: signal(false),
            sidebar_collapsed: signal(saved.sidebar_collapsed),
            sidebar_width: signal(initial_sidebar_w),
            last_run_config: signal(saved.last_run),
            saved_runs: signal(saved.saved_runs),
            save_run_name: signal(String::new()),
            save_run_include_passphrases: signal(false),
            extra_entropy_text: signal(String::new()),
            vault_encrypted: signal(false),
            vault_unlocked: signal(false),
            vault_pass_input: signal(String::new()),
            vault_pass_confirm: signal(String::new()),
            export_pass_input: signal(String::new()),
            confirm_clear_vault: signal(false),
            confirm_reset_vault: signal(false),
            pending_delete_vault_id: signal(None),
            confirm_clear_live: signal(false),
            confirm_close_unsaved: signal(false),
            pending_plaintext_restore_path: signal(None),
            vault_corrupted_warning: signal(None),
            inspector_input: signal(String::new()),
            inspector_input_visible: signal(false),
            inspector_passphrase: signal(String::new()),
            inspector_hd_preset: signal(preset_id_for_path(default_hd).to_owned()),
            inspector_hd_path: signal(default_hd.to_owned()),
            inspector_results: signal(Vec::new()),
            inspector_error: signal(None),
            inspector_note: signal(None),
            auto_check_updates: signal(saved.auto_check_updates),
            update_channel: signal(saved.update_channel),
            skipped_update_version: signal(saved.skipped_update_version),
            update_phase: signal(if updater::UPDATER_COMPILED {
                UpdatePhase::Idle
            } else {
                UpdatePhase::OfflineBuild
            }),
            status_message: signal(initial_status),
            error_message: signal(None),
            vault_cipher: Arc::new(Mutex::new(None)),
            owner: root_owner,
            search_gen: Arc::new(AtomicU64::new(0)),
            clipboard_gen: Arc::new(AtomicU64::new(0)),
            last_copied_secret_hash: Arc::new(Mutex::new(None)),
            anim_gen: Arc::new(AtomicU64::new(0)),
            update_op_gen: Arc::new(AtomicU64::new(0)),
            update_cancel: Arc::new(Mutex::new(Arc::new(AtomicBool::new(false)))),
            next_row_id: Arc::new(AtomicU64::new(3)),
            next_run_id: Arc::new(AtomicU64::new(1)),
            next_preset_id: Arc::new(AtomicU64::new(next_preset_start)),
            vault_path,
            settings_path,
            scroll_offsets_y: Arc::new(std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits()))),
            active_run: Arc::new(Mutex::new(None)),
        };
        ctrl.refresh_vault();
        if !ctrl.vault_encrypted.get_untracked() {
            // Default to ephemeral RAM-only runs until the user enables vault encryption or
            // explicitly opts into unencrypted SQLite storage.
            ctrl.run_storage_mode.set(RunStorageMode::MemoryOnly);
        }
        ctrl.schedule_opt_in_startup_update_check();
        ctrl
    }

    /// Spawns an async task under the controller's root [`Owner`] so it is never cancelled when
    /// switching themes or header styles rebuilds `workbench_body`, while still cancelling cleanly
    /// when the root app window exits.
    fn spawn_owned<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + 'static,
    {
        self.owner.run(move || {
            spawn(fut);
        });
    }

    /// Installs a reactive lifecycle watcher that hides all globally or individually revealed
    /// secrets when the application window loses foreground focus.
    pub fn install_lifecycle_privacy_guard(&self) {
        let auto_mask = self.auto_mask_on_blur;
        let reveal = self.reveal_secrets;
        let overrides = self.item_reveal_overrides;
        let status = self.status_message;
        self.owner.run(move || {
            effect(move || {
                let state = lifecycle();
                if state != Lifecycle::Active && auto_mask.get_untracked() {
                    let any_individual = overrides.get_untracked().values().any(|&v| v);
                    if reveal.get_untracked() || any_individual {
                        batch(|| {
                            reveal.set(false);
                            overrides.set(HashMap::new());
                            status.set(
                                "Secrets automatically masked when window lost focus".to_owned(),
                            );
                        });
                    }
                }
            });
        });
    }

    /// Installs cross-platform global keyboard shortcuts owned by the root controller:
    /// - `Ctrl/Cmd+Enter`: Start or Force-Stop search
    /// - `Ctrl/Cmd+L`: Privacy Lock (mask secrets, wipe clipboard, lock encrypted vault, shield ON)
    /// - `Ctrl/Cmd+,`: Toggle dedicated Settings drawer
    /// - `Ctrl/Cmd+=` / `Ctrl/Cmd+-` / `Ctrl/Cmd+0`: Increase, decrease, or reset overall UI scale
    /// - `Escape`: Close Settings drawer or cancel destructive clear-vault confirmation
    pub fn install_global_shortcuts(&self) {
        let c_start = self.clone();
        let c_lock = self.clone();
        let c_settings = self.clone();
        let c_zoom_in = self.clone();
        let c_zoom_out = self.clone();
        let c_zoom_reset = self.clone();
        let c_esc = self.clone();
        self.owner.run(move || {
            on_key("mod+enter", move |_| {
                if c_start.running.get_untracked() {
                    c_start.stop_search();
                } else {
                    c_start.start_search();
                }
            });
            on_key("mod+l", move |_| {
                c_lock.lock_privacy();
            });
            on_key("mod+,", move |_| {
                c_settings.toggle_settings();
            });
            on_key("mod+plus", move |_| {
                c_zoom_in.step_ui_scale(crate::settings::UI_SCALE_STEP_PERCENT as i16);
            });
            on_key("mod+minus", move |_| {
                c_zoom_out.step_ui_scale(-(crate::settings::UI_SCALE_STEP_PERCENT as i16));
            });
            on_key("mod+0", move |_| {
                c_zoom_reset.reset_ui_scale();
            });
            on_key("escape", move |_| {
                if c_esc.settings_open.get_untracked() {
                    c_esc.close_settings();
                } else if c_esc.confirm_close_unsaved.get_untracked() {
                    c_esc.cancel_close_unsaved();
                } else if c_esc.confirm_clear_live.get_untracked() {
                    c_esc.cancel_clear_live();
                } else if c_esc
                    .pending_plaintext_restore_path
                    .get_untracked()
                    .is_some()
                {
                    c_esc.cancel_plaintext_restore();
                } else if c_esc.confirm_clear_vault.get_untracked() {
                    c_esc.cancel_clear_vault();
                } else if c_esc.confirm_reset_vault.get_untracked() {
                    c_esc.cancel_reset_vault();
                } else if c_esc.pending_delete_vault_id.get_untracked().is_some() {
                    c_esc.cancel_delete_vault_wallet();
                }
            });
        });
    }

    /// Installs keyboard shortcuts scoped to the standalone popped-out Settings window so `Escape`,
    /// `Ctrl/Cmd+,`, `Ctrl/Cmd+L`, and zoom shortcuts work identically when Settings has focus.
    pub fn install_settings_window_shortcuts(&self) {
        let c_esc = self.clone();
        let c_toggle = self.clone();
        let c_lock = self.clone();
        let c_zoom_in = self.clone();
        let c_zoom_out = self.clone();
        let c_zoom_reset = self.clone();
        on_key("escape", move |_| {
            if c_esc.confirm_reset_vault.get_untracked() {
                c_esc.cancel_reset_vault();
            } else {
                c_esc.close_settings();
            }
        });
        on_key("mod+,", move |_| {
            c_toggle.toggle_settings();
        });
        on_key("mod+l", move |_| {
            c_lock.lock_privacy();
        });
        on_key("mod+plus", move |_| {
            c_zoom_in.step_ui_scale(crate::settings::UI_SCALE_STEP_PERCENT as i16);
        });
        on_key("mod+minus", move |_| {
            c_zoom_out.step_ui_scale(-(crate::settings::UI_SCALE_STEP_PERCENT as i16));
        });
        on_key("mod+0", move |_| {
            c_zoom_reset.reset_ui_scale();
        });
    }

    /// Selects the active wallet generation mode (`Mnemonic`, `PrivateKey`, or `Create2`).
    pub fn set_wallet_mode(&self, mode: WalletModeKind) {
        batch(|| {
            self.wallet_mode.set(mode);
            self.mode_is_mnemonic.set(mode == WalletModeKind::Mnemonic);
        });
    }

    /// Selects the run storage mode (`SaveToVault`, `MemoryOnly`, or `DryRun`).
    pub fn set_run_storage_mode(&self, mode: RunStorageMode) {
        batch(|| {
            self.run_storage_mode.set(mode);
            self.dry_run.set(mode == RunStorageMode::DryRun);
        });
    }

    /// Updates the GPU thermal duty cycle percentage (`25..=100`) and persists it.
    pub fn set_gpu_duty_percent(&self, percent: u8) {
        let clamped = percent.clamp(25, 100);
        self.gpu_duty_percent.set(clamped);
        let label = match clamped {
            100 => "100% Full Speed",
            75 => "75% Cool",
            50 => "50% Quiet",
            _ => "Custom",
        };
        self.status_message.set(format!(
            "GPU thermal duty limit set to {clamped}% ({label})"
        ));
        self.persist_settings();
    }

    /// Clears the RAM-only extra user entropy input.
    pub fn clear_extra_entropy(&self) {
        self.extra_entropy_text.set(String::new());
        self.status_message
            .set("Cleared RAM-only extra user entropy".to_owned());
    }

    /// Persists current privacy and appearance settings atomically when a settings file is active.
    fn persist_settings(&self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let snapshot = AppSettings {
            prevent_screen_capture: self.prevent_screen_capture.get_untracked(),
            auto_clear_clipboard: self.auto_clear_clipboard.get_untracked(),
            clipboard_clear_secs: clamp_clipboard_clear_secs(
                self.clipboard_clear_secs.get_untracked(),
            ),
            auto_mask_on_blur: self.auto_mask_on_blur.get_untracked(),
            theme: self.theme.get_untracked(),
            header_style: self.header_style.get_untracked(),
            settings_undocked: self.settings_undocked.get_untracked(),
            dark_mode: self.theme.get_untracked().is_dark(),
            app_icon: self.app_icon.get_untracked(),
            app_icon_follow_theme: self.app_icon_follow_theme.get_untracked(),
            app_icon_dark_variant: self.app_icon_dark_variant.get_untracked(),
            ui_scale_percent: clamp_ui_scale_percent(self.ui_scale_percent.get_untracked()),
            font_scale_percent: clamp_font_scale_percent(self.font_scale_percent.get_untracked()),
            address_font: system_fonts::normalize_address_font(&self.address_font.get_untracked()),
            split_copy_parts: normalize_split_parts(self.split_copy_parts.get_untracked()),
            search_anim: self.search_anim.get_untracked(),
            search_anim_speed_percent: clamp_anim_speed_percent(
                self.search_anim_speed_percent.get_untracked(),
            ),
            search_anim_colors: self.search_anim_colors.get_untracked().normalized(),
            auto_cycle_search_anim: self.auto_cycle_search_anim.get_untracked(),
            sidebar_collapsed: self.sidebar_collapsed.get_untracked(),
            sidebar_width: clamp_sidebar_width(self.sidebar_width.get_untracked()),
            gpu_duty_percent: self.gpu_duty_percent.get_untracked().clamp(25, 100),
            auto_check_updates: self.auto_check_updates.get_untracked(),
            update_channel: self.update_channel.get_untracked(),
            skipped_update_version: self.skipped_update_version.get_untracked(),
            last_run: self
                .last_run_config
                .get_untracked()
                .map(|c| c.without_passphrases()),
            saved_runs: self.saved_runs.get_untracked(),
        };
        let _ = snapshot.save_to(path);
    }

    // -------------------------------------------------------------------------
    // HD Derivation Path Presets
    // -------------------------------------------------------------------------

    /// Selects an HD derivation path preset from the dropdown (or activates custom manual entry).
    pub fn select_hd_preset(&self, preset_id: &str) {
        batch(|| {
            self.hd_preset.set(preset_id.to_owned());
            if preset_id != CUSTOM_HD_PRESET_ID
                && let Some(preset) = find_preset(preset_id)
                && !preset.path.is_empty()
            {
                self.hd_path.set(preset.path.to_owned());
            }
        });
    }

    /// Updates the custom HD derivation path text and keeps preset selection aligned.
    pub fn set_custom_hd_path(&self, path: String) {
        self.hd_path.set(path);
    }

    /// Selects an HD derivation path preset for the Offline Wallet Inspector (or activates custom
    /// manual path entry).
    pub fn select_inspector_hd_preset(&self, preset_id: &str) {
        batch(|| {
            self.inspector_hd_preset.set(preset_id.to_owned());
            if preset_id != CUSTOM_HD_PRESET_ID
                && let Some(preset) = find_preset(preset_id)
                && !preset.path.is_empty()
            {
                self.inspector_hd_path.set(preset.path.to_owned());
            }
        });
    }

    // -------------------------------------------------------------------------
    // Dynamic Prefix/Suffix Pair Rows & Multi-Regex Rows
    // -------------------------------------------------------------------------

    /// Appends a new independent Prefix/Suffix rule pair row (OR'd with existing rows).
    pub fn add_pair_row(&self) {
        if self.running.get_untracked() {
            return;
        }
        let mut added = false;
        self.pair_rows.update(|rows| {
            if rows.len() < MAX_PAIR_ROWS {
                let id = self.next_row_id.fetch_add(1, Ordering::Relaxed);
                rows.push(PairRowState {
                    id,
                    prefix: String::new(),
                    suffix: String::new(),
                });
                added = true;
            }
        });
        if added {
            self.status_message
                .set("Added independent Prefix/Suffix filter pair (OR)".to_owned());
        }
    }

    /// Updates the comma-separated prefix text for pair row `id`.
    pub fn set_pair_prefix(&self, id: u64, value: String) {
        self.pair_rows.update(|rows| {
            if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                row.prefix = value;
            }
        });
    }

    /// Updates the comma-separated suffix text for pair row `id`.
    pub fn set_pair_suffix(&self, id: u64, value: String) {
        self.pair_rows.update(|rows| {
            if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                row.suffix = value;
            }
        });
    }

    /// Removes a Prefix/Suffix pair row by ID (if it is the last row, clears its inputs instead).
    pub fn remove_pair_row(&self, id: u64) {
        if self.running.get_untracked() {
            return;
        }
        self.pair_rows.update(|rows| {
            if rows.len() <= 1 {
                if let Some(first) = rows.first_mut() {
                    first.prefix.clear();
                    first.suffix.clear();
                }
            } else {
                rows.retain(|r| r.id != id);
            }
        });
    }

    /// Appends an additional regular expression input row.
    pub fn add_regex_row(&self) {
        if self.running.get_untracked() {
            return;
        }
        let mut added = false;
        self.regex_rows.update(|rows| {
            if rows.len() < MAX_REGEX_ROWS {
                let id = self.next_row_id.fetch_add(1, Ordering::Relaxed);
                rows.push(RegexRowState {
                    id,
                    pattern: String::new(),
                });
                added = true;
            }
        });
        if added {
            self.status_message
                .set("Added additional regex pattern row".to_owned());
        }
    }

    /// Updates the regular expression text for regex row `id`.
    pub fn set_regex_pattern(&self, id: u64, value: String) {
        self.regex_rows.update(|rows| {
            if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                row.pattern = value;
            }
        });
    }

    /// Removes a regular expression row by ID (or clears it when only one row exists).
    pub fn remove_regex_row(&self, id: u64) {
        if self.running.get_untracked() {
            return;
        }
        self.regex_rows.update(|rows| {
            if rows.len() <= 1 {
                if let Some(first) = rows.first_mut() {
                    first.pattern.clear();
                }
            } else {
                rows.retain(|r| r.id != id);
            }
        });
    }

    /// Selects the active regular expression engine/dialect (`RustDfa`, `PcreBackref`, `Oniguruma`).
    pub fn set_regex_engine(&self, engine: RegexEngine) {
        self.regex_engine.set(engine);
        self.status_message
            .set(format!("Regex engine set to {}", engine.short_label()));
    }

    // -------------------------------------------------------------------------
    // Per-Item Secret Visibility & Sectioned Split Copying
    // -------------------------------------------------------------------------

    /// Returns whether the wallet identified by `item_key` currently has its secret revealed.
    #[must_use]
    pub fn is_item_revealed(&self, item_key: &str) -> bool {
        let global = self.reveal_secrets.get();
        self.item_reveal_overrides
            .get()
            .get(item_key)
            .copied()
            .unwrap_or(global)
    }

    /// Toggles secret visibility for one individual wallet card without changing other cards.
    pub fn toggle_item_reveal(&self, item_key: String) {
        let current = untracked(|| self.is_item_revealed(&item_key));
        self.item_reveal_overrides.update(|map| {
            map.insert(item_key, !current);
        });
    }

    /// Toggles global secret visibility and clears per-card overrides so all cards align.
    pub fn toggle_global_reveal(&self) {
        let next = !self.reveal_secrets.get_untracked();
        batch(|| {
            self.reveal_secrets.set(next);
            self.item_reveal_overrides.set(HashMap::new());
        });
    }

    /// Sets the global default split-copy section count (`1` = full, `3`..`6` = parts) and persists it.
    pub fn set_global_split_parts(&self, parts: u8) {
        let norm = normalize_split_parts(parts);
        batch(|| {
            self.split_copy_parts.set(norm);
            self.copied_parts.set(HashMap::new());
            self.status_message.set(if norm == 1 {
                "Default secret copy set to Full (single clipboard copy)".to_owned()
            } else {
                format!(
                    "Default secret copy set to {norm} sections (P1..P{norm}) for out-of-order copying"
                )
            });
        });
        self.persist_settings();
    }

    /// Returns the effective split section count for `item_key` (per-item override or global default).
    #[must_use]
    pub fn effective_split_parts(&self, item_key: &str) -> u8 {
        let global = self.split_copy_parts.get();
        self.item_split_overrides
            .get()
            .get(item_key)
            .copied()
            .map(normalize_split_parts)
            .unwrap_or_else(|| normalize_split_parts(global))
    }

    /// Sets an explicit per-item split section count override (`1`, `3`, `4`, `5`, or `6`).
    pub fn set_item_split_parts(&self, item_key: String, parts: u8) {
        let norm = normalize_split_parts(parts);
        batch(|| {
            self.item_split_overrides.update(|map| {
                map.insert(item_key.clone(), norm);
            });
            self.copied_parts.update(|map| {
                map.remove(&item_key);
            });
        });
    }

    /// Cycles the per-item split section count (`Full -> 3 -> 4 -> 5 -> 6 -> Full`).
    pub fn cycle_item_split_parts(&self, item_key: String) {
        let cur = untracked(|| self.effective_split_parts(&item_key));
        let next = next_split_parts(cur);
        self.set_item_split_parts(item_key, next);
        self.status_message.set(if next == 1 {
            "Item copy mode overridden to Full secret".to_owned()
        } else {
            format!("Item copy mode overridden to {next} parts (P1..P{next})")
        });
    }

    /// Returns whether section `part_idx` of `item_key` has already been copied in this session.
    #[must_use]
    pub fn is_part_copied(&self, item_key: &str, part_idx: usize) -> bool {
        self.copied_parts
            .get()
            .get(item_key)
            .is_some_and(|set| set.contains(&part_idx))
    }

    /// Copies one secret section to the clipboard (with auto-clear timer) and marks it copied so
    /// users can track out-of-order copying (e.g. `P4 -> P3 -> P1 -> P2`).
    pub fn copy_secret_part(&self, item_key: String, section: SecretSection, total_parts: usize) {
        let mut copied_count = 0usize;
        self.copied_parts.update(|map| {
            let entry = map.entry(item_key).or_default();
            entry.insert(section.index);
            copied_count = entry.len();
        });
        let label = if total_parts <= 1 {
            format!("full secret ({})", section.range_hint)
        } else {
            format!(
                "{} ({}) [{copied_count}/{total_parts} copied]",
                section.label, section.range_hint
            )
        };
        self.copy_text(label, section.value, true);
    }

    // -------------------------------------------------------------------------
    // Privacy Shield & Clipboard Hygiene
    // -------------------------------------------------------------------------

    /// Applies OS screen-capture protection instantaneously without restarting.
    pub fn set_privacy_shield(&self, enabled: bool) {
        let report = privacy_shield::apply_screen_capture_protection(enabled);
        batch(|| {
            self.prevent_screen_capture.set(report.enabled);
            self.shield_supported.set(report.supported);
            self.shield_best_effort.set(report.best_effort);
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
        let secs = self.clipboard_clear_secs.get_untracked();
        self.status_message.set(if enabled {
            format!("Auto-clear clipboard enabled ({secs}s timer for copied secrets)")
        } else {
            "Auto-clear clipboard disabled".to_owned()
        });
        self.persist_settings();
    }

    /// Updates the editable clipboard clear delay text and applies valid values (`1..=3600`s).
    pub fn set_clipboard_clear_secs_text(&self, raw: String) {
        self.clipboard_clear_secs_text.set(raw.clone());
        let trimmed = raw.trim();
        if let Ok(parsed) = trimmed.parse::<u64>()
            && (MIN_CLIPBOARD_CLEAR_SECS..=MAX_CLIPBOARD_CLEAR_SECS).contains(&parsed)
        {
            self.clipboard_clear_secs.set(parsed);
            self.status_message
                .set(format!("Clipboard auto-clear delay set to {parsed}s"));
            self.persist_settings();
        }
    }

    /// Sets the clipboard auto-clear delay directly (used by quick preset buttons).
    pub fn set_clipboard_clear_secs(&self, secs: u64) {
        let clamped = clamp_clipboard_clear_secs(secs);
        batch(|| {
            self.clipboard_clear_secs.set(clamped);
            self.clipboard_clear_secs_text.set(clamped.to_string());
            self.status_message
                .set(format!("Clipboard auto-clear delay set to {clamped}s"));
        });
        self.persist_settings();
    }

    // -------------------------------------------------------------------------
    // Left Sidebar Shrink / Expand / Collapse Controls
    // -------------------------------------------------------------------------

    /// Toggles the left configuration sidebar between collapsed slim rail and expanded view.
    pub fn toggle_sidebar_collapsed(&self) {
        let next = !self.sidebar_collapsed.get_untracked();
        self.set_sidebar_collapsed(next);
    }

    /// Explicitly sets whether the left configuration sidebar is collapsed.
    pub fn set_sidebar_collapsed(&self, collapsed: bool) {
        self.sidebar_collapsed.set(collapsed);
        self.status_message.set(if collapsed {
            "Left sidebar collapsed to slim rail".to_owned()
        } else {
            format!(
                "Left sidebar expanded ({}px)",
                self.sidebar_width.get_untracked()
            )
        });
        self.persist_settings();
    }

    /// Sets the expanded left sidebar width directly (used by cursor drag on the splitter border).
    pub fn set_sidebar_width(&self, width: u16, persist: bool) {
        let clamped = clamp_sidebar_width(width);
        self.sidebar_width.set(clamped);
        if persist {
            self.status_message
                .set(format!("Left sidebar width set to {clamped}px"));
            self.persist_settings();
        }
    }

    /// Resets the expanded left sidebar width to the comfortable default (`384px`).
    pub fn reset_sidebar_width(&self) {
        self.set_sidebar_width(crate::settings::DEFAULT_SIDEBAR_WIDTH, true);
    }

    /// Shrinks the expanded left sidebar width by one step (`44px`, down to `280px`).
    pub fn shrink_sidebar(&self) {
        let cur = self.sidebar_width.get_untracked();
        let next = clamp_sidebar_width(cur.saturating_sub(SIDEBAR_WIDTH_STEP));
        batch(|| {
            self.sidebar_collapsed.set(false);
            self.sidebar_width.set(next);
            self.status_message
                .set(format!("Left sidebar width set to {next}px"));
        });
        self.persist_settings();
    }

    /// Expands the left sidebar (restoring if collapsed, or widening by `44px` up to `520px`).
    pub fn widen_sidebar(&self) {
        if self.sidebar_collapsed.get_untracked() {
            self.set_sidebar_collapsed(false);
            return;
        }
        let cur = self.sidebar_width.get_untracked();
        let next = clamp_sidebar_width(cur.saturating_add(SIDEBAR_WIDTH_STEP));
        batch(|| {
            self.sidebar_width.set(next);
            self.status_message
                .set(format!("Left sidebar width set to {next}px"));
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

    /// Immediately stops any active search (so no worker retains a cloned vault cipher), hides all
    /// revealed secrets (global and per-card), locks any unlocked encrypted vault, wipes RAM-only
    /// inputs (passwords, extra entropy, inspector text), clears clipboard, clears copied-part
    /// markers, and enforces Privacy Shield where supported.
    pub fn lock_privacy(&self) {
        if self.running.get_untracked() {
            self.stop_search();
        }
        self.clipboard_gen.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut h) = self.last_copied_secret_hash.lock() {
            *h = None;
        }
        if let Ok(mut guard) = self.vault_cipher.lock() {
            *guard = None;
        }
        let report = privacy_shield::apply_screen_capture_protection(true);
        let was_encrypted = self.vault_encrypted.get_untracked();
        batch(|| {
            self.reveal_secrets.set(false);
            self.item_reveal_overrides.set(HashMap::new());
            self.copied_parts.set(HashMap::new());
            self.clipboard_countdown.set(None);
            self.prevent_screen_capture.set(report.enabled);
            self.shield_supported.set(report.supported);
            self.shield_best_effort.set(report.best_effort);
            self.shield_mode_label.set(report.mode_label.to_owned());
            self.vault_unlocked.set(false);
            self.vault_pass_input.set(String::new());
            self.vault_pass_confirm.set(String::new());
            self.export_pass_input.set(String::new());
            self.extra_entropy_text.set(String::new());
            self.passphrase_input_visible.set(false);
            self.inspector_input.set(String::new());
            self.inspector_input_visible.set(false);
            self.inspector_passphrase.set(String::new());
            self.inspector_results.set(Vec::new());
            self.inspector_error.set(None);
            self.inspector_note.set(None);
            self.confirm_clear_vault.set(false);
            self.confirm_reset_vault.set(false);
            self.pending_delete_vault_id.set(None);
            if was_encrypted {
                self.vault_rows.set(Vec::new());
            }
        });
        self.persist_settings();

        let shield_note = if !report.supported {
            "shield N/A on this OS"
        } else if report.best_effort {
            "shield best-effort"
        } else {
            "shield ON"
        };
        let status = self.status_message;
        self.spawn_owned(async move {
            let _ = set_clipboard_text(String::new()).await;
            status.set(if was_encrypted {
                format!(
                    "Privacy Lock applied: secrets masked, vault locked, clipboard cleared, {shield_note}"
                )
            } else {
                format!("Privacy Lock applied: secrets masked, clipboard cleared, {shield_note}")
            });
        });
    }

    /// Immediately clears the OS clipboard and cancels any pending auto-clear timer.
    pub fn clear_clipboard_now(&self) {
        self.clipboard_gen.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut h) = self.last_copied_secret_hash.lock() {
            *h = None;
        }
        self.clipboard_countdown.set(None);
        let status = self.status_message;
        self.spawn_owned(async move {
            let _ = set_clipboard_text(String::new()).await;
            status.set("Clipboard cleared".to_owned());
        });
    }

    // -------------------------------------------------------------------------
    // Search Animations
    // -------------------------------------------------------------------------

    /// Selects a live search animation style and persists it.
    pub fn set_search_anim(&self, style: SearchAnimStyle) {
        self.search_anim.set(style);
        self.status_message
            .set(format!("Search animation set to {}", style.label()));
        self.persist_settings();
    }

    /// Cycles to the next live search animation style.
    pub fn cycle_search_anim(&self) {
        let next = self.search_anim.get_untracked().next();
        self.set_search_anim(next);
    }

    /// Toggles automatic rotation of the search animation between consecutive runs.
    pub fn set_auto_cycle_search_anim(&self, enabled: bool) {
        self.auto_cycle_search_anim.set(enabled);
        self.status_message.set(if enabled {
            "Auto-cycle search animation enabled (rotates each run)".to_owned()
        } else {
            "Auto-cycle search animation disabled".to_owned()
        });
        self.persist_settings();
    }

    /// Sets the live search animation speed percentage (`50..=300`, default `150` = `1.50x`),
    /// taking effect on the very next animation tick, and persists the preference.
    pub fn set_search_anim_speed_percent(&self, percent: u16) {
        let clamped = clamp_anim_speed_percent(percent);
        let mult = f32::from(clamped) / 100.0;
        batch(|| {
            self.search_anim_speed_percent.set(clamped);
            self.search_anim_speed_text.set(clamped.to_string());
            self.error_message.set(None);
            self.status_message.set(format!(
                "Search animation speed set to {clamped}% ({mult:.2}x)"
            ));
        });
        self.persist_settings();
    }

    /// Steps the live search animation speed by `delta` percentage points (e.g. `-25` or `+25`).
    pub fn step_search_anim_speed(&self, delta: i16) {
        let cur = i32::from(self.search_anim_speed_percent.get_untracked());
        let next = (cur + i32::from(delta)).clamp(
            i32::from(MIN_ANIM_SPEED_PERCENT),
            i32::from(MAX_ANIM_SPEED_PERCENT),
        ) as u16;
        self.set_search_anim_speed_percent(next);
    }

    /// Parses and applies a user-entered search animation speed percentage (accepting `"175"` or
    /// `"175%"`).
    pub fn apply_search_anim_speed_raw(&self, raw: &str) {
        match parse_scale_percent_input(raw) {
            Some(parsed) => {
                let clamped = clamp_anim_speed_percent(parsed);
                self.set_search_anim_speed_percent(clamped);
                if clamped != parsed {
                    self.status_message.set(format!(
                        "Search animation speed clamped to {clamped}% (range {MIN_ANIM_SPEED_PERCENT}%-{MAX_ANIM_SPEED_PERCENT}%)"
                    ));
                }
            }
            None => {
                self.status_message.set(format!(
                    "Enter an animation speed percentage between {MIN_ANIM_SPEED_PERCENT}% and {MAX_ANIM_SPEED_PERCENT}%"
                ));
            }
        }
    }

    /// Applies the current editable `search_anim_speed_text` value to live search animation speed.
    pub fn apply_search_anim_speed_text(&self) {
        let raw = self.search_anim_speed_text.get_untracked();
        self.apply_search_anim_speed_raw(&raw);
    }

    /// Resets the live search animation speed back to the default `150%` (`1.50x`).
    pub fn reset_search_anim_speed(&self) {
        self.set_search_anim_speed_percent(DEFAULT_ANIM_SPEED_PERCENT);
    }

    /// Toggles live 30 fps animation preview while idle inside the Appearance card.
    pub fn toggle_anim_preview(&self) {
        let next = !self.anim_previewing.get_untracked();
        self.anim_previewing.set(next);
        if next {
            self.ensure_anim_loop();
        }
    }

    /// Selects a preset or custom `#RRGGBB` color for one of the animation scan zones (Before,
    /// Current, or After) and persists the updated palette.
    pub fn set_anim_color(&self, slot: AnimColorSlot, spec: impl Into<String>) {
        let raw = spec.into();
        let Some(norm) = normalize_anim_color(&raw) else {
            return;
        };
        let slot_name = match slot {
            AnimColorSlot::Before => "Before",
            AnimColorSlot::Current => "Current",
            AnimColorSlot::After => "After",
        };
        batch(|| {
            self.search_anim_colors.update(|pal| match slot {
                AnimColorSlot::Before => pal.before = norm.clone(),
                AnimColorSlot::Current => pal.current = norm.clone(),
                AnimColorSlot::After => pal.after = norm.clone(),
            });
            match slot {
                AnimColorSlot::Before => self.anim_before_text.set(norm.clone()),
                AnimColorSlot::Current => self.anim_current_text.set(norm.clone()),
                AnimColorSlot::After => self.anim_after_text.set(norm.clone()),
            }
            self.status_message
                .set(format!("Animation {slot_name} color set to {norm}"));
        });
        self.persist_settings();
    }

    /// Updates an editable animation color text field and applies it live whenever valid.
    pub fn set_anim_color_text(&self, slot: AnimColorSlot, raw: String) {
        match slot {
            AnimColorSlot::Before => self.anim_before_text.set(raw.clone()),
            AnimColorSlot::Current => self.anim_current_text.set(raw.clone()),
            AnimColorSlot::After => self.anim_after_text.set(raw.clone()),
        }
        if let Some(norm) = normalize_anim_color(&raw) {
            self.search_anim_colors.update(|pal| match slot {
                AnimColorSlot::Before => pal.before = norm.clone(),
                AnimColorSlot::Current => pal.current = norm.clone(),
                AnimColorSlot::After => pal.after = norm.clone(),
            });
            self.persist_settings();
        }
    }

    /// Restores the default animation scan colors (Before: Blue, Current: Citrus, After: Amber).
    pub fn reset_anim_colors(&self) {
        let def = SearchAnimPalette::default();
        batch(|| {
            self.anim_before_text.set(def.before.clone());
            self.anim_current_text.set(def.current.clone());
            self.anim_after_text.set(def.after.clone());
            self.search_anim_colors.set(def);
            self.status_message
                .set("Animation colors reset to defaults (Blue / Citrus / Amber)".to_owned());
        });
        self.persist_settings();
    }

    /// Starts (or refreshes) the 30 fps animation ticker while a search or preview is active.
    fn ensure_anim_loop(&self) {
        let my_gen = self.anim_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let anim_gen = Arc::clone(&self.anim_gen);
        let running = self.running;
        let previewing = self.anim_previewing;
        let phase = self.anim_phase;
        let speed_pct = self.search_anim_speed_percent;

        self.spawn_owned(async move {
            loop {
                timer(Duration::from_millis(33)).await;
                if anim_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }
                if !running.get_untracked() && !previewing.get_untracked() {
                    break;
                }
                let step = anim_phase_step_for_percent(speed_pct.get_untracked());
                phase.update(|p| {
                    *p += step;
                    if *p >= 4800.0 {
                        *p -= 4800.0;
                    }
                });
            }
        });
    }

    // -------------------------------------------------------------------------
    // Vanity Filter Compilation & Summaries
    // -------------------------------------------------------------------------

    /// Builds a [`VanitySpec`] from the current reactive filter signals (all pair rows, contains,
    /// multi-regex patterns, regex engine, and EIP-55 case sensitivity).
    #[must_use]
    pub fn current_vanity_spec(&self) -> VanitySpec {
        let rules: Vec<PrefixSuffixRule> = self
            .pair_rows
            .get()
            .into_iter()
            .map(|row| PrefixSuffixRule::from_csv(&row.prefix, &row.suffix))
            .filter(|rule| !rule.is_empty())
            .collect();

        let contains: Vec<String> = self
            .contains
            .get()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();

        let regex_patterns: Vec<String> = self
            .regex_rows
            .get()
            .into_iter()
            .map(|row| row.pattern)
            .filter(|p| !p.trim().is_empty())
            .collect();

        VanitySpec {
            prefix: String::new(),
            suffix: String::new(),
            rules,
            contains,
            contains_mode: if self.strict_contains.get() {
                ContainsMode::All
            } else {
                ContainsMode::Any
            },
            regex_pattern: None,
            regex_patterns,
            regex_mode: if self.regex_all.get() {
                ContainsMode::All
            } else {
                ContainsMode::Any
            },
            regex_engine: self.regex_engine.get(),
            regex_case_sensitive: self.regex_case_sensitive.get(),
            case_sensitive_hex: self.case_sensitive_hex.get(),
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

    /// Returns total live matches across all displayed runs.
    #[must_use]
    pub fn live_match_count(&self) -> usize {
        self.live_runs.get().iter().map(|r| r.entries.len()).sum()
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

    /// Returns whether the active app icon should render its Dark artwork (`true`) or Light artwork
    /// (`false`), respecting `app_icon_follow_theme`.
    #[must_use]
    pub fn effective_icon_dark(&self) -> bool {
        if self.app_icon_follow_theme.get() {
            self.dark_mode.get()
        } else {
            self.app_icon_dark_variant.get()
        }
    }

    /// Untracked variant of [`Self::effective_icon_dark`] for imperative OS icon sync actions.
    #[must_use]
    pub fn effective_icon_dark_untracked(&self) -> bool {
        if self.app_icon_follow_theme.get_untracked() {
            self.dark_mode.get_untracked()
        } else {
            self.app_icon_dark_variant.get_untracked()
        }
    }

    /// Switches to any of the six curated themes live, updates NSH tokens and color scheme,
    /// optionally adapts the OS app icon when `app_icon_follow_theme` is enabled, and saves
    /// preferences.
    pub fn set_theme(&self, next: AppTheme) {
        let next_dark = next.is_dark();
        theme::set_active_theme(next);
        set_color_scheme(next.appearance());
        set_tokens(next.tokens());
        let icon = self.app_icon.get_untracked();
        let follow_icon = self.app_icon_follow_theme.get_untracked();
        if follow_icon {
            app_icon::apply_style_os_wide(icon, next_dark, true);
        }
        batch(|| {
            if next_dark {
                self.last_dark_theme.set(next);
            } else {
                self.last_light_theme.set(next);
            }
            self.dark_mode.set(next_dark);
            self.theme.set(next);
            self.status_message.set(if follow_icon {
                format!(
                    "Theme switched to {} ({} mode, {} icon updated)",
                    next.label(),
                    if next_dark { "Dark" } else { "Light" },
                    icon.short_label()
                )
            } else {
                format!(
                    "Theme switched to {} ({} mode)",
                    next.label(),
                    if next_dark { "Dark" } else { "Light" }
                )
            });
        });
        self.persist_settings();
    }

    /// Sets the active Day/Night appearance live using the last chosen Dark or Light theme.
    pub fn set_dark_mode(&self, next_dark: bool) {
        let target = if next_dark {
            self.last_dark_theme.get_untracked()
        } else {
            self.last_light_theme.get_untracked()
        };
        self.set_theme(target);
    }

    /// Toggles between the last chosen Dark and Light theme live and updates the app icon.
    pub fn toggle_appearance(&self) {
        let next_dark = !self.dark_mode.get_untracked();
        self.set_dark_mode(next_dark);
    }

    /// Selects one of the four merged titlebar / header chrome designs (A, B, C, or D) live and
    /// persists the choice.
    pub fn set_header_style(&self, style: HeaderStyle) {
        self.header_style.set(style);
        self.status_message
            .set(format!("Header layout set to {}", style.label()));
        self.persist_settings();
    }

    /// Toggles Settings open or closed (either in its standalone window or docked inside the main window).
    pub fn toggle_settings(&self) {
        let next = !self.settings_open.get_untracked();
        self.settings_open.set(next);
    }

    /// Opens Settings directly to `tab`.
    pub fn open_settings(&self, tab: SettingsTab) {
        batch(|| {
            self.settings_tab.set(tab);
            self.settings_open.set(true);
        });
    }

    /// Closes Settings (both docked drawer and standalone window).
    pub fn close_settings(&self) {
        batch(|| {
            self.settings_open.set(false);
            self.confirm_reset_vault.set(false);
        });
    }

    /// Switches Settings between standalone popped-out window (`undocked = true`) and docked
    /// in-window panel (`undocked = false`), keeping the active page and scroll position intact.
    pub fn set_settings_undocked(&self, undocked: bool) {
        batch(|| {
            self.settings_undocked.set(undocked);
            self.status_message.set(if undocked {
                "Settings undocked into standalone window".to_owned()
            } else {
                "Settings docked inside main window".to_owned()
            });
        });
        self.persist_settings();
    }

    /// Toggles Settings between standalone popped-out window and docked inside the main window.
    pub fn toggle_settings_docked(&self) {
        let next = !self.settings_undocked.get_untracked();
        self.set_settings_undocked(next);
    }

    /// Returns the last recorded vertical scroll offset (in points) for `slot`.
    #[must_use]
    pub fn scroll_offset_y(&self, slot: ScrollSlot) -> f32 {
        let y = f32::from_bits(self.scroll_offsets_y[slot.index()].load(Ordering::Relaxed));
        if y.is_finite() && y > 0.0 { y } else { 0.0 }
    }

    /// Records the latest vertical scroll offset (in points) for `slot`.
    pub fn set_scroll_offset_y(&self, slot: ScrollSlot, y: f32) {
        let clamped = if y.is_finite() && y > 0.0 { y } else { 0.0 };
        self.scroll_offsets_y[slot.index()].store(clamped.to_bits(), Ordering::Relaxed);
    }

    /// Selects a new application icon family, immediately hot-swaps all open OS window icons,
    /// refreshes Start Menu, Desktop, and Pinned Taskbar shortcuts, and persists the choice.
    pub fn set_app_icon(&self, style: AppIconStyle) {
        let dark = self.effective_icon_dark_untracked();
        self.app_icon.set(style);
        app_icon::apply_style_os_wide(style, dark, true);
        self.status_message.set(format!(
            "App icon set to {} ({} variant)",
            style.label(),
            if dark { "Dark" } else { "Light" }
        ));
        self.persist_settings();
    }

    /// Enables or disables automatic Dark/Light app icon switching when changing app themes.
    pub fn set_app_icon_follow_theme(&self, follow: bool) {
        let icon = self.app_icon.get_untracked();
        let next_dark = if follow {
            self.dark_mode.get_untracked()
        } else {
            self.app_icon_dark_variant.get_untracked()
        };
        app_icon::apply_style_os_wide(icon, next_dark, true);
        batch(|| {
            self.app_icon_follow_theme.set(follow);
            self.status_message.set(if follow {
                format!(
                    "App icon auto-switch enabled ({} {} active)",
                    icon.short_label(),
                    if next_dark { "Dark" } else { "Light" }
                )
            } else {
                format!(
                    "App icon auto-switch disabled (stays {} regardless of theme)",
                    if next_dark { "Dark" } else { "Light" }
                )
            });
        });
        self.persist_settings();
    }

    /// Manually selects the Dark (`true`) or Light (`false`) app icon artwork when auto-switch
    /// with app theme is disabled.
    pub fn set_app_icon_dark_variant(&self, dark: bool) {
        let icon = self.app_icon.get_untracked();
        let follow = self.app_icon_follow_theme.get_untracked();
        self.app_icon_dark_variant.set(dark);
        if !follow {
            app_icon::apply_style_os_wide(icon, dark, true);
            self.status_message.set(format!(
                "App icon set to {} ({} variant)",
                icon.label(),
                if dark { "Dark" } else { "Light" }
            ));
        }
        self.persist_settings();
    }

    // -------------------------------------------------------------------------
    // Overall App UI Scale (%) & Overall App Font Scale (%)
    // -------------------------------------------------------------------------

    /// Sets the overall application UI scale percentage (`70..=200`), scaling chrome, controls,
    /// spacing, icons, and fonts proportionally, and persists the preference.
    pub fn set_ui_scale_percent(&self, percent: u16) {
        let clamped = clamp_ui_scale_percent(percent);
        let font_pct = clamp_font_scale_percent(self.font_scale_percent.get_untracked());
        theme::set_active_scales(clamped, font_pct);
        let eff_text = theme::effective_text_percent(clamped, font_pct);
        batch(|| {
            self.ui_scale_percent.set(clamped);
            self.ui_scale_text.set(clamped.to_string());
            self.error_message.set(None);
            self.status_message.set(format!(
                "Overall app UI scale set to {clamped}% (effective text: {eff_text}%)"
            ));
        });
        self.persist_settings();
    }

    /// Steps the overall application UI scale by `delta` percentage points (e.g. `-5` or `+5`).
    pub fn step_ui_scale(&self, delta: i16) {
        let cur = i32::from(self.ui_scale_percent.get_untracked());
        let next = (cur + i32::from(delta)).clamp(
            i32::from(MIN_UI_SCALE_PERCENT),
            i32::from(MAX_UI_SCALE_PERCENT),
        ) as u16;
        self.set_ui_scale_percent(next);
    }

    /// Parses and applies a user-entered overall UI scale percentage (accepting `"125"` or `"125%"`).
    pub fn apply_ui_scale_raw(&self, raw: &str) {
        match parse_scale_percent_input(raw) {
            Some(parsed) => {
                let clamped = clamp_ui_scale_percent(parsed);
                self.set_ui_scale_percent(clamped);
                if clamped != parsed {
                    self.status_message.set(format!(
                        "Overall app UI scale clamped to {clamped}% (range {MIN_UI_SCALE_PERCENT}%-{MAX_UI_SCALE_PERCENT}%)"
                    ));
                }
            }
            None => {
                self.status_message.set(format!(
                    "Enter a UI scale percentage between {MIN_UI_SCALE_PERCENT}% and {MAX_UI_SCALE_PERCENT}%"
                ));
            }
        }
    }

    /// Applies the current editable `ui_scale_text` value to the live overall app UI scale.
    pub fn apply_ui_scale_text(&self) {
        let raw = self.ui_scale_text.get_untracked();
        self.apply_ui_scale_raw(&raw);
    }

    /// Resets the overall application UI scale back to `100%`.
    pub fn reset_ui_scale(&self) {
        self.set_ui_scale_percent(DEFAULT_UI_SCALE_PERCENT);
    }

    /// Sets the overall application font scale percentage (`70..=200`), scaling all text sizes
    /// independently on top of the overall UI scale, and persists the preference.
    pub fn set_font_scale_percent(&self, percent: u16) {
        let clamped = clamp_font_scale_percent(percent);
        let ui_pct = clamp_ui_scale_percent(self.ui_scale_percent.get_untracked());
        theme::set_active_scales(ui_pct, clamped);
        let eff_text = theme::effective_text_percent(ui_pct, clamped);
        batch(|| {
            self.font_scale_percent.set(clamped);
            self.font_scale_text.set(clamped.to_string());
            self.error_message.set(None);
            self.status_message.set(format!(
                "Overall app font scale set to {clamped}% (effective text: {eff_text}%)"
            ));
        });
        self.persist_settings();
    }

    /// Steps the overall application font scale by `delta` percentage points (e.g. `-5` or `+5`).
    pub fn step_font_scale(&self, delta: i16) {
        let cur = i32::from(self.font_scale_percent.get_untracked());
        let next = (cur + i32::from(delta)).clamp(
            i32::from(MIN_FONT_SCALE_PERCENT),
            i32::from(MAX_FONT_SCALE_PERCENT),
        ) as u16;
        self.set_font_scale_percent(next);
    }

    /// Parses and applies a user-entered overall font scale percentage (accepting `"115"` or `"115%"`).
    pub fn apply_font_scale_raw(&self, raw: &str) {
        match parse_scale_percent_input(raw) {
            Some(parsed) => {
                let clamped = clamp_font_scale_percent(parsed);
                self.set_font_scale_percent(clamped);
                if clamped != parsed {
                    self.status_message.set(format!(
                        "Overall app font scale clamped to {clamped}% (range {MIN_FONT_SCALE_PERCENT}%-{MAX_FONT_SCALE_PERCENT}%)"
                    ));
                }
            }
            None => {
                self.status_message.set(format!(
                    "Enter a font scale percentage between {MIN_FONT_SCALE_PERCENT}% and {MAX_FONT_SCALE_PERCENT}%"
                ));
            }
        }
    }

    /// Applies the current editable `font_scale_text` value to the live overall app font scale.
    pub fn apply_font_scale_text(&self) {
        let raw = self.font_scale_text.get_untracked();
        self.apply_font_scale_raw(&raw);
    }

    /// Resets the overall application font scale back to `100%`.
    pub fn reset_font_scale(&self) {
        self.set_font_scale_percent(DEFAULT_FONT_SCALE_PERCENT);
    }

    /// Resets both overall app UI scale and overall app font scale back to `100%`.
    pub fn reset_display_scales(&self) {
        theme::set_active_scales(DEFAULT_UI_SCALE_PERCENT, DEFAULT_FONT_SCALE_PERCENT);
        batch(|| {
            self.ui_scale_percent.set(DEFAULT_UI_SCALE_PERCENT);
            self.ui_scale_text.set(DEFAULT_UI_SCALE_PERCENT.to_string());
            self.font_scale_percent.set(DEFAULT_FONT_SCALE_PERCENT);
            self.font_scale_text
                .set(DEFAULT_FONT_SCALE_PERCENT.to_string());
            self.error_message.set(None);
            self.status_message
                .set("UI scale and font scale reset to 100%".to_owned());
        });
        self.persist_settings();
    }

    // -------------------------------------------------------------------------
    // Signed Self-Updater (Opt-In, Ed25519 Verified via `nsh-updater`)
    // -------------------------------------------------------------------------

    /// Schedules a quiet startup update check ONLY when compiled with the `updater` feature,
    /// outside unit tests, and explicitly opted in by the user (`auto_check_updates == true`).
    pub fn schedule_opt_in_startup_update_check(&self) {
        if !updater::UPDATER_COMPILED || cfg!(test) || !self.auto_check_updates.get_untracked() {
            return;
        }
        let ctrl = self.clone();
        self.spawn_owned(async move {
            timer(Duration::from_secs(3)).await;
            if ctrl.auto_check_updates.get_untracked()
                && matches!(ctrl.update_phase.get_untracked(), UpdatePhase::Idle)
            {
                ctrl.check_for_updates(true);
            }
        });
    }

    /// Toggles opt-in automatic startup update checks (`false` by default for zero network traffic).
    pub fn set_auto_check_updates(&self, enabled: bool) {
        self.auto_check_updates.set(enabled);
        self.status_message.set(if enabled {
            "Startup update checks enabled (manual confirmation still required before downloading)"
                .to_owned()
        } else {
            "Startup update checks disabled (strictly manual checks only)".to_owned()
        });
        self.persist_settings();
    }

    /// Switches the release feed channel (`Stable` or `Beta`) and resets any stale non-staged state.
    pub fn set_update_channel(&self, channel: UpdateChannel) {
        self.update_channel.set(channel);
        if updater::UPDATER_COMPILED
            && matches!(
                self.update_phase.get_untracked(),
                UpdatePhase::UpToDate { .. }
                    | UpdatePhase::Available(_)
                    | UpdatePhase::Error { .. }
            )
        {
            self.update_phase.set(UpdatePhase::Idle);
        }
        self.status_message.set(format!(
            "Update channel set to {} ({})",
            channel.label(),
            updater::active_release_repo()
        ));
        self.persist_settings();
    }

    /// Marks `version` as skipped for quiet startup update checks (manual checks still display it).
    pub fn skip_update_version(&self, version: String) {
        let trimmed = version.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        batch(|| {
            self.skipped_update_version.set(Some(trimmed.clone()));
            if matches!(self.update_phase.get_untracked(), UpdatePhase::Available(_)) {
                self.update_phase.set(UpdatePhase::Idle);
            }
            self.status_message.set(format!(
                "Skipped v{trimmed} for startup checks (manual Check for Updates still shows it)"
            ));
        });
        self.persist_settings();
    }

    /// Checks the configured GitHub release channel for a cryptographically signed update.
    ///
    /// When `quiet` is `true` (opt-in startup check), up-to-date responses, skipped versions, and
    /// offline errors remain silent without disturbing the user.
    pub fn check_for_updates(&self, quiet: bool) {
        if !updater::UPDATER_COMPILED {
            self.update_phase.set(UpdatePhase::OfflineBuild);
            if !quiet {
                self.status_message
                    .set("In-app updates are compiled out in this offline build".to_owned());
            }
            return;
        }
        if self.update_phase.get_untracked().is_busy() {
            return;
        }

        let channel = self.update_channel.get_untracked();
        let skipped = self.skipped_update_version.get_untracked();
        let my_gen = self.update_op_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let op_gen = Arc::clone(&self.update_op_gen);
        let phase_sig = self.update_phase;
        let status_sig = self.status_message;

        if !quiet {
            batch(|| {
                phase_sig.set(UpdatePhase::Checking { channel });
                status_sig.set(format!(
                    "Checking {} ({} channel) for signed updates...",
                    updater::active_release_repo(),
                    channel.label()
                ));
            });
        }

        type UpdateCheckOutcome = Result<Option<UpdateInfo>, String>;
        let slot: Arc<Mutex<Option<UpdateCheckOutcome>>> = Arc::new(Mutex::new(None));
        let worker_slot = Arc::clone(&slot);
        thread::spawn(move || {
            let outcome = updater::check_for_update_blocking(channel);
            if let Ok(mut guard) = worker_slot.lock() {
                *guard = Some(outcome);
            }
        });

        self.spawn_owned(async move {
            loop {
                timer(Duration::from_millis(80)).await;
                if op_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }
                let finished = slot.lock().ok().and_then(|mut g| g.take());
                let Some(outcome) = finished else {
                    continue;
                };
                match outcome {
                    Ok(Some(info)) => {
                        if quiet && skipped.as_deref() == Some(info.version.as_str()) {
                            break;
                        }
                        let ver = info.version.clone();
                        batch(|| {
                            phase_sig.set(UpdatePhase::Available(info));
                            if !quiet {
                                status_sig.set(format!(
                                    "Verified signed update v{ver} available ({} channel)",
                                    channel.label()
                                ));
                            }
                        });
                    }
                    Ok(None) => {
                        if !quiet {
                            let checked_at = utc_hms_now();
                            batch(|| {
                                phase_sig.set(UpdatePhase::UpToDate {
                                    channel,
                                    checked_at,
                                });
                                status_sig.set(format!(
                                    "Ecclesia Vanity is up to date (v{})",
                                    ecclesia_vanity_core::APP_VERSION
                                ));
                            });
                        }
                    }
                    Err(message) => {
                        if !quiet {
                            batch(|| {
                                phase_sig.set(UpdatePhase::Error { message });
                                status_sig.set("Update check failed".to_owned());
                            });
                        }
                    }
                }
                break;
            }
        });
    }

    /// Streams and SHA-256 verifies the currently available signed release archive in the
    /// background, reporting live byte progress into `update_phase`.
    pub fn download_available_update(&self) {
        if !updater::UPDATER_COMPILED {
            return;
        }
        let info = match self.update_phase.get_untracked() {
            UpdatePhase::Available(info) if info.can_install => info,
            _ => return,
        };

        let my_gen = self.update_op_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let op_gen = Arc::clone(&self.update_op_gen);
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.update_cancel.lock() {
            guard.store(true, Ordering::Release);
            *guard = Arc::clone(&cancel);
        }

        let received_atomic = Arc::new(AtomicU64::new(0));
        let total_atomic = Arc::new(AtomicU64::new(info.size.unwrap_or(0)));
        let slot: Arc<Mutex<Option<Result<PathBuf, String>>>> = Arc::new(Mutex::new(None));

        let phase_sig = self.update_phase;
        let status_sig = self.status_message;
        let initial_total = info.size;
        batch(|| {
            phase_sig.set(UpdatePhase::Downloading {
                info: info.clone(),
                received: 0,
                total: initial_total,
            });
            status_sig.set(format!("Downloading verified update v{}...", info.version));
        });

        let worker_info = info.clone();
        let worker_cancel = Arc::clone(&cancel);
        let worker_received = Arc::clone(&received_atomic);
        let worker_total = Arc::clone(&total_atomic);
        let worker_slot = Arc::clone(&slot);
        thread::spawn(move || {
            let outcome =
                updater::download_update_blocking(&worker_info, &worker_cancel, |rec, tot| {
                    worker_received.store(rec, Ordering::Relaxed);
                    if let Some(t) = tot {
                        worker_total.store(t, Ordering::Relaxed);
                    }
                });
            if let Ok(mut guard) = worker_slot.lock() {
                *guard = Some(outcome);
            }
        });

        self.spawn_owned(async move {
            loop {
                timer(Duration::from_millis(60)).await;
                if op_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }
                let finished = slot.lock().ok().and_then(|mut g| g.take());
                if let Some(outcome) = finished {
                    match outcome {
                        Ok(archive_path) => {
                            let ver = info.version.clone();
                            batch(|| {
                                phase_sig.set(UpdatePhase::ReadyToInstall { info, archive_path });
                                status_sig.set(format!(
                                    "Update v{ver} downloaded and SHA-256 verified - ready to install"
                                ));
                            });
                        }
                        Err(message) => {
                            if cancel.load(Ordering::Acquire) {
                                batch(|| {
                                    phase_sig.set(UpdatePhase::Available(info));
                                    status_sig.set("Update download cancelled".to_owned());
                                });
                            } else {
                                batch(|| {
                                    phase_sig.set(UpdatePhase::Error { message });
                                    status_sig.set("Update download failed".to_owned());
                                });
                            }
                        }
                    }
                    break;
                }
                let rec = received_atomic.load(Ordering::Relaxed);
                let tot_raw = total_atomic.load(Ordering::Relaxed);
                let tot = (tot_raw > 0).then_some(tot_raw);
                phase_sig.set(UpdatePhase::Downloading {
                    info: info.clone(),
                    received: rec,
                    total: tot,
                });
            }
        });
    }

    /// Requests immediate cancellation of an active update download (deleting any partial file).
    pub fn cancel_update_download(&self) {
        if let Ok(guard) = self.update_cancel.lock() {
            guard.store(true, Ordering::Release);
        }
        self.status_message
            .set("Cancelling update download...".to_owned());
    }

    /// Stages a verified update archive beside the app so it applies automatically on normal quit.
    pub fn stage_update_on_quit(&self) {
        let (info, archive_path) = match self.update_phase.get_untracked() {
            UpdatePhase::ReadyToInstall { info, archive_path } => (info, archive_path),
            _ => return,
        };

        let my_gen = self.update_op_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let op_gen = Arc::clone(&self.update_op_gen);
        let phase_sig = self.update_phase;
        let status_sig = self.status_message;
        let ver = info.version.clone();
        batch(|| {
            phase_sig.set(UpdatePhase::Installing {
                version: ver.clone(),
            });
            status_sig.set(format!("Staging verified update v{ver} for next quit..."));
        });

        let slot: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let worker_slot = Arc::clone(&slot);
        thread::spawn(move || {
            let outcome = updater::stage_for_quit(&archive_path);
            if let Ok(mut guard) = worker_slot.lock() {
                *guard = Some(outcome);
            }
        });

        self.spawn_owned(async move {
            loop {
                timer(Duration::from_millis(60)).await;
                if op_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }
                let Some(outcome) = slot.lock().ok().and_then(|mut g| g.take()) else {
                    continue;
                };
                match outcome {
                    Ok(()) => {
                        batch(|| {
                            phase_sig.set(UpdatePhase::StagedForQuit { info });
                            status_sig.set(format!(
                                "Update v{ver} staged - close Ecclesia Vanity to apply automatically"
                            ));
                        });
                    }
                    Err(message) => {
                        batch(|| {
                            phase_sig.set(UpdatePhase::Error { message });
                            status_sig.set("Failed to stage update".to_owned());
                        });
                    }
                }
                break;
            }
        });
    }

    /// Checks crypto-safety preconditions (no active search and no unsaved Memory-Only live
    /// matches), installs the verified update in place, performs full cryptographic teardown, and
    /// relaunches into the new version via `nsh_core::element::desktop::restart()`.
    pub fn install_update_and_relaunch(&self) {
        if self.running.get_untracked() {
            self.error_message.set(Some(
                "Stop the active search before restarting to install an update.".to_owned(),
            ));
            return;
        }
        let unsaved = self.unsaved_live_match_count();
        if unsaved > 0 {
            self.error_message.set(Some(format!(
                "Save or export {unsaved} unsaved Memory-Only live match(es) before restarting, or choose Install on Quit."
            )));
            return;
        }

        let (version, archive_path) = match self.update_phase.get_untracked() {
            UpdatePhase::ReadyToInstall { info, archive_path } => {
                (info.version, Some(archive_path))
            }
            UpdatePhase::StagedForQuit { info } => (info.version, None),
            _ => return,
        };

        let my_gen = self.update_op_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let op_gen = Arc::clone(&self.update_op_gen);
        let ctrl = self.clone();
        let phase_sig = self.update_phase;
        let status_sig = self.status_message;
        let ver_display = version.clone();
        batch(|| {
            self.error_message.set(None);
            phase_sig.set(UpdatePhase::Installing { version });
            status_sig.set(format!(
                "Installing verified update v{ver_display} and relaunching..."
            ));
        });

        let slot: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let worker_slot = Arc::clone(&slot);
        thread::spawn(move || {
            let outcome = updater::install_for_immediate_restart(archive_path.as_deref());
            if let Ok(mut guard) = worker_slot.lock() {
                *guard = Some(outcome);
            }
        });

        self.spawn_owned(async move {
            loop {
                timer(Duration::from_millis(60)).await;
                if op_gen.load(Ordering::Acquire) != my_gen {
                    break;
                }
                let Some(outcome) = slot.lock().ok().and_then(|mut g| g.take()) else {
                    continue;
                };
                match outcome {
                    Ok(()) => {
                        // Zeroize vault keys, clear RAM-only passwords/entropy, wipe pending
                        // secret clipboard entries, persist preferences, then relaunch cleanly.
                        if let Ok(mut guard) = ctrl.vault_cipher.lock() {
                            *guard = None;
                        }
                        batch(|| {
                            ctrl.vault_unlocked.set(false);
                            ctrl.vault_pass_input.set(String::new());
                            ctrl.vault_pass_confirm.set(String::new());
                            ctrl.export_pass_input.set(String::new());
                            ctrl.extra_entropy_text.set(String::new());
                            ctrl.inspector_input.set(String::new());
                            ctrl.inspector_passphrase.set(String::new());
                            ctrl.reveal_secrets.set(false);
                            ctrl.item_reveal_overrides.set(HashMap::new());
                        });
                        ctrl.persist_settings();
                        ctrl.prepare_clean_shutdown();
                        nsh_core::element::desktop::restart();
                    }
                    Err(message) => {
                        batch(|| {
                            phase_sig.set(UpdatePhase::Error { message });
                            status_sig.set("Failed to install update".to_owned());
                        });
                    }
                }
                break;
            }
        });
    }

    /// Opens the verified update download URL (or GitHub Releases page) in the user's browser,
    /// falling back to copying the URL when `open_url` is unavailable.
    pub fn open_update_download_url(&self) {
        let url = self
            .update_phase
            .get_untracked()
            .available_info()
            .map(|info| info.url.clone())
            .unwrap_or_else(updater::releases_page_url);
        let ctrl = self.clone();
        self.spawn_owned(async move {
            let opened = open_url(url.clone()).await;
            if !opened {
                ctrl.copy_text("update URL", url, false);
            }
        });
    }

    /// Opens Settings directly to the About / Software Updates page.
    pub fn open_updates_settings(&self) {
        batch(|| {
            self.settings_tab.set(SettingsTab::About);
            self.settings_open.set(true);
        });
    }

    // -------------------------------------------------------------------------
    // System Font Selection for Ethereum Address Display
    // -------------------------------------------------------------------------

    /// Reactive CSS `font-family` stack applied to displayed Ethereum addresses (with automatic
    /// `ui-monospace, monospace` fallback for any missing glyph or unavailable font).
    #[must_use]
    pub fn address_font_css(&self) -> SharedString {
        let family = self.address_font.get();
        system_fonts::address_font_css_stack(&family)
    }

    /// Selects an installed system font family for displaying Ethereum addresses (or `""` for
    /// System Default Monospace) and persists the choice immediately.
    pub fn set_address_font(&self, family: impl Into<String>) {
        let raw = family.into();
        let norm = system_fonts::normalize_address_font(&raw);
        let msg = if norm.is_empty() {
            "Address display font reset to System Default (Monospace)".to_owned()
        } else {
            format!("Address display font set to {norm}")
        };
        batch(|| {
            self.address_font.set(norm);
            self.error_message.set(None);
            self.status_message.set(msg);
        });
        self.persist_settings();
    }

    /// Restores the Ethereum address display font to System Default Monospace.
    pub fn reset_address_font(&self) {
        self.set_address_font(system_fonts::SYSTEM_DEFAULT_FONT_ID);
    }

    /// Rescans installed OS system fonts so newly installed fonts appear without restarting.
    pub fn refresh_system_fonts(&self) {
        let fonts = system_fonts::scan_system_fonts();
        let total = fonts.len();
        let mono = fonts.iter().filter(|f| f.monospaced).count();
        batch(|| {
            self.system_fonts.set(fonts);
            self.status_message.set(format!(
                "Detected {total} installed system font(s) ({mono} monospace)"
            ));
        });
    }

    fn active_vault_cipher(&self) -> Option<VaultCipher> {
        self.vault_cipher.lock().ok().and_then(|g| g.clone())
    }

    /// Lightweight SQLite count refresh (`SELECT COUNT(*)`) used during live searches so the
    /// Vault tab badge stays current in `< 0.1 ms` without stalling the UI thread re-deriving
    /// hundreds of encrypted rows on every match (N10).
    pub fn refresh_vault_count_only(&self) {
        if let Ok(store) = VaultStore::open(&self.vault_path)
            && let Ok(total) = store.count()
        {
            self.vault_total.set(total);
        }
    }

    /// Reloads persisted wallets from the SQLite vault using the current search query, pagination
    /// limit, and active encryption cipher (if vault encryption is enabled). Damaged rows are
    /// skipped and surfaced via `vault_corrupted_warning` rather than blocking the entire vault.
    pub fn refresh_vault(&self) {
        let query = self.vault_search.get_untracked();
        let limit = self.vault_limit.get_untracked().max(DEFAULT_VAULT_LIMIT);
        let cipher = self.active_vault_cipher();
        match VaultStore::open(&self.vault_path) {
            Ok(store) => {
                let encrypted = store.is_encrypted().unwrap_or(false);
                let total = store.count().unwrap_or(0);
                if encrypted && cipher.is_none() {
                    batch(|| {
                        self.vault_encrypted.set(true);
                        self.vault_unlocked.set(false);
                        self.vault_total.set(total);
                        self.vault_rows.set(Vec::new());
                        self.vault_corrupted_warning.set(None);
                    });
                    return;
                }
                match store.list_recent_resilient(Some(&query), limit, cipher.as_ref()) {
                    Ok(report) => {
                        let corrupt_warn = if report.corrupted.is_empty() {
                            None
                        } else {
                            let ids: Vec<String> = report
                                .corrupted
                                .iter()
                                .take(5)
                                .map(|c| format!("#{}", c.id))
                                .collect();
                            let suffix = if report.corrupted.len() > 5 {
                                format!(", +{} more", report.corrupted.len() - 5)
                            } else {
                                String::new()
                            };
                            Some(format!(
                                "Skipped {} damaged encrypted row(s) ({}{suffix}); remaining intact wallets loaded safely",
                                report.corrupted.len(),
                                ids.join(", "),
                            ))
                        };
                        batch(|| {
                            self.vault_encrypted.set(encrypted);
                            self.vault_unlocked.set(encrypted && cipher.is_some());
                            self.vault_total.set(total);
                            self.vault_rows.set(report.wallets);
                            self.vault_corrupted_warning.set(corrupt_warn);
                        });
                    }
                    Err(err) => {
                        self.error_message
                            .set(Some(format!("Vault read failed: {err}")));
                    }
                }
            }
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Increases the Vault tab page size by 200 rows and reloads from SQLite.
    pub fn load_more_vault(&self) {
        let next = self
            .vault_limit
            .get_untracked()
            .saturating_add(VAULT_PAGE_STEP);
        self.vault_limit.set(next);
        self.refresh_vault();
    }

    /// Encrypts the local SQLite vault at rest using Argon2id (64 MiB, t=3, p=4) + AES-256-GCM,
    /// migrating any existing plaintext rows and scrubbing freed SQLite pages/WAL.
    pub fn enable_vault_encryption(&self) {
        if self.running.get_untracked() {
            self.error_message.set(Some(
                "Stop the active search before encrypting the vault".to_owned(),
            ));
            return;
        }
        let pass = self.vault_pass_input.get_untracked();
        let confirm = self.vault_pass_confirm.get_untracked();
        if pass.len() < 8 {
            self.error_message.set(Some(
                "Vault master password must be at least 8 characters".to_owned(),
            ));
            return;
        }
        if pass != confirm {
            self.error_message.set(Some(
                "Vault password and confirmation do not match".to_owned(),
            ));
            return;
        }
        match VaultStore::open(&self.vault_path) {
            Ok(mut store) => match store.enable_encryption_with_params(&pass, ACTIVE_KDF_PARAMS) {
                Ok(cipher) => {
                    if let Ok(mut guard) = self.vault_cipher.lock() {
                        *guard = Some(cipher);
                    }
                    batch(|| {
                        self.vault_pass_input.set(String::new());
                        self.vault_pass_confirm.set(String::new());
                        self.vault_encrypted.set(true);
                        self.vault_unlocked.set(true);
                        if self.run_storage_mode.get_untracked() == RunStorageMode::MemoryOnly {
                            self.run_storage_mode.set(RunStorageMode::SaveToVault);
                            self.dry_run.set(false);
                        }
                        self.error_message.set(None);
                        self.status_message.set(
                            "Vault encrypted with Argon2id + AES-256-GCM and freed pages scrubbed (Vault storage enabled)"
                                .to_owned(),
                        );
                    });
                    self.refresh_vault();
                }
                Err(err) => {
                    self.error_message
                        .set(Some(format!("Vault encryption failed: {err}")));
                }
            },
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Unlocks an encrypted SQLite vault using the password in `vault_pass_input`.
    pub fn unlock_vault(&self) {
        let pass = self.vault_pass_input.get_untracked();
        if pass.is_empty() {
            self.error_message.set(Some(
                "Enter your vault master password to unlock".to_owned(),
            ));
            return;
        }
        match VaultStore::open(&self.vault_path) {
            Ok(store) => match store.unlock(&pass) {
                Ok(cipher) => {
                    if let Ok(mut guard) = self.vault_cipher.lock() {
                        *guard = Some(cipher);
                    }
                    batch(|| {
                        self.vault_pass_input.set(String::new());
                        self.vault_encrypted.set(true);
                        self.vault_unlocked.set(true);
                        self.error_message.set(None);
                        self.status_message.set(
                            "Encrypted vault unlocked (AES-256-GCM key active in RAM)".to_owned(),
                        );
                    });
                    self.refresh_vault();
                }
                Err(err) => {
                    self.error_message
                        .set(Some(format!("Vault unlock failed: {err}")));
                }
            },
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Locks the encrypted vault immediately, zeroizing the in-memory 256-bit key and clearing
    /// decrypted vault rows from UI memory.
    pub fn lock_vault(&self) {
        if let Ok(mut guard) = self.vault_cipher.lock() {
            *guard = None;
        }
        batch(|| {
            self.vault_unlocked.set(false);
            self.vault_rows.set(Vec::new());
            self.vault_pass_input.set(String::new());
            self.status_message
                .set("Encrypted vault locked (AES-256-GCM key zeroized from RAM)".to_owned());
        });
    }

    /// Arms two-step destructive confirmation before shredding all rows in the SQLite vault.
    pub fn request_clear_vault(&self) {
        self.confirm_clear_vault.set(true);
        self.status_message.set(
            "Click Confirm Shred Vault to permanently erase and VACUUM all vault rows (Esc cancels)"
                .to_owned(),
        );
    }

    /// Cancels an armed clear-vault confirmation.
    pub fn cancel_clear_vault(&self) {
        self.confirm_clear_vault.set(false);
    }

    /// Permanently deletes all rows from the SQLite vault and scrubs freed pages/WAL frames.
    pub fn confirm_clear_vault_now(&self) {
        self.confirm_clear_vault.set(false);
        match VaultStore::open(&self.vault_path) {
            Ok(store) => match store.clear_all() {
                Ok(removed) => {
                    batch(|| {
                        self.error_message.set(None);
                        self.status_message.set(format!(
                            "Shredded {removed} wallet(s) from vault and scrubbed SQLite pages"
                        ));
                    });
                    self.refresh_vault();
                }
                Err(err) => {
                    self.error_message
                        .set(Some(format!("Vault shred failed: {err}")));
                }
            },
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Arms two-step destructive confirmation before resetting the encrypted vault (deleting all
    /// saved wallets and removing vault encryption metadata).
    pub fn request_reset_vault(&self) {
        self.confirm_reset_vault.set(true);
        self.status_message.set(
            "Click Confirm Reset Vault to permanently delete all saved items and remove vault encryption (Esc cancels)"
                .to_owned(),
        );
    }

    /// Cancels an armed reset-vault confirmation.
    pub fn cancel_reset_vault(&self) {
        self.confirm_reset_vault.set(false);
    }

    /// Permanently resets the vault: stops any running search, zeroizes the in-memory cipher,
    /// deletes all saved wallets and encryption metadata, scrubs freed SQLite pages/WAL frames,
    /// and switches storage safely back to `Memory-Only` until re-encrypted.
    pub fn confirm_reset_vault_now(&self) {
        self.confirm_reset_vault.set(false);
        if self.running.get_untracked() {
            self.stop_search();
        }
        if let Ok(mut guard) = self.vault_cipher.lock() {
            *guard = None;
        }
        match VaultStore::open(&self.vault_path) {
            Ok(mut store) => match store.reset_vault() {
                Ok(removed) => {
                    batch(|| {
                        self.vault_encrypted.set(false);
                        self.vault_unlocked.set(false);
                        self.vault_total.set(0);
                        self.vault_rows.set(Vec::new());
                        self.vault_pass_input.set(String::new());
                        self.vault_pass_confirm.set(String::new());
                        self.confirm_clear_vault.set(false);
                        self.pending_delete_vault_id.set(None);
                        if self.run_storage_mode.get_untracked() == RunStorageMode::SaveToVault {
                            self.run_storage_mode.set(RunStorageMode::MemoryOnly);
                            self.dry_run.set(false);
                        }
                        self.error_message.set(None);
                        self.status_message.set(format!(
                            "Vault reset: permanently deleted {removed} saved wallet(s), cleared encryption, and scrubbed SQLite pages"
                        ));
                    });
                    self.refresh_vault();
                }
                Err(err) => {
                    self.error_message
                        .set(Some(format!("Vault reset failed: {err}")));
                }
            },
            Err(err) => {
                self.error_message
                    .set(Some(format!("Vault open failed: {err}")));
            }
        }
    }

    /// Runs the Offline Wallet Inspector on `inspector_input` (auto-detects 12/24-word BIP-39
    /// mnemonic with full checksum validation + 5 sequential accounts, or 64-hex private key).
    pub fn run_offline_inspector(&self) {
        let raw = self.inspector_input.get_untracked();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            batch(|| {
                self.inspector_results.set(Vec::new());
                self.inspector_note.set(None);
                self.inspector_error.set(Some(
                    "Paste a 12/24-word BIP-39 recovery phrase or a 64-hex secp256k1 private key"
                        .to_owned(),
                ));
            });
            return;
        }

        if trimmed.contains(char::is_whitespace) {
            let path_str = self.inspector_hd_path.get_untracked();
            let base_path: DerivationPath = match path_str.parse() {
                Ok(p) => p,
                Err(err) => {
                    batch(|| {
                        self.inspector_results.set(Vec::new());
                        self.inspector_note.set(None);
                        self.inspector_error.set(Some(err.to_string()));
                    });
                    return;
                }
            };
            let pass = self.inspector_passphrase.get_untracked();
            match inspect_mnemonic_accounts(trimmed, &pass, &base_path, 5) {
                Ok(accounts) => {
                    let bits = accounts.first().map(|w| w.bits).unwrap_or(128);
                    let words = if bits == 256 { 24 } else { 12 };
                    let pass_note = if pass.is_empty() {
                        "empty passphrase"
                    } else {
                        "custom NFKD passphrase applied"
                    };
                    batch(|| {
                        self.inspector_error.set(None);
                        self.inspector_note.set(Some(format!(
                            "Valid {words}-word BIP-39 phrase (SHA-256 checksum verified, {pass_note}) - derived 5 sequential accounts"
                        )));
                        self.inspector_results.set(accounts);
                        self.status_message
                            .set("Offline Inspector verified BIP-39 mnemonic checksum".to_owned());
                    });
                }
                Err(err) => {
                    batch(|| {
                        self.inspector_results.set(Vec::new());
                        self.inspector_note.set(None);
                        self.inspector_error.set(Some(err.to_string()));
                    });
                }
            }
        } else {
            match inspect_private_key_hex(trimmed) {
                Ok(wallet) => {
                    batch(|| {
                        self.inspector_error.set(None);
                        self.inspector_note.set(Some(
                            "Valid 256-bit secp256k1 private key - verified EIP-55 Ethereum address"
                                .to_owned(),
                        ));
                        self.inspector_results.set(vec![wallet]);
                        self.status_message
                            .set("Offline Inspector verified secp256k1 private key".to_owned());
                    });
                }
                Err(err) => {
                    batch(|| {
                        self.inspector_results.set(Vec::new());
                        self.inspector_note.set(None);
                        self.inspector_error.set(Some(err.to_string()));
                    });
                }
            }
        }
    }

    /// Clears all Offline Wallet Inspector inputs and verified output rows from RAM.
    pub fn clear_inspector(&self) {
        batch(|| {
            self.inspector_input.set(String::new());
            self.inspector_passphrase.set(String::new());
            self.inspector_results.set(Vec::new());
            self.inspector_error.set(None);
            self.inspector_note.set(None);
            self.status_message
                .set("Cleared Offline Wallet Inspector".to_owned());
        });
    }

    /// Arms two-step destructive confirmation before permanently deleting a single wallet from
    /// the SQLite vault and scrubbing freed pages.
    pub fn request_delete_vault_wallet(&self, id: i64, short_addr: &str) {
        self.pending_delete_vault_id.set(Some(id));
        self.status_message.set(format!(
            "Click Confirm Delete to permanently remove {short_addr} and scrub SQLite pages (Esc cancels)"
        ));
    }

    /// Cancels an armed single-wallet delete confirmation.
    pub fn cancel_delete_vault_wallet(&self) {
        self.pending_delete_vault_id.set(None);
    }

    /// Confirms and permanently deletes the armed single wallet from the SQLite vault.
    pub fn confirm_delete_vault_wallet_now(&self, id: i64) {
        self.pending_delete_vault_id.set(None);
        self.delete_vault_wallet(id);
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

    /// Returns the total number of unsaved live matches currently held only in RAM (N1).
    #[must_use]
    pub fn unsaved_live_match_count(&self) -> usize {
        self.live_runs.with_untracked(|runs| {
            runs.iter()
                .filter(|g| !g.persisted_to_vault)
                .map(|g| g.entries.len())
                .sum()
        })
    }

    /// Reactive count of unsaved live matches currently held only in RAM.
    #[must_use]
    pub fn unsaved_live_match_count_tracked(&self) -> usize {
        self.live_runs.with(|runs| {
            runs.iter()
                .filter(|g| !g.persisted_to_vault)
                .map(|g| g.entries.len())
                .sum()
        })
    }

    /// Collects all live session matches across runs (newest run first) as [`StoredWallet`] rows
    /// suitable for bulk CSV, JSON, or `.evault.json` export without writing to SQLite.
    #[must_use]
    pub fn collect_live_matches_for_export(&self) -> Vec<StoredWallet> {
        let mut rows = Vec::new();
        let mut seq: i64 = 1;
        self.live_runs.with_untracked(|runs| {
            for group in runs {
                for entry in &group.entries {
                    rows.push(StoredWallet {
                        id: seq,
                        wallet: entry.wallet.clone(),
                        created_at: group.started_at.clone(),
                    });
                    seq += 1;
                }
            }
        });
        rows
    }

    /// Saves all unsaved Memory-Only live matches into the local SQLite vault in one atomic batch,
    /// respecting vault encryption and marking saved runs as persisted (N1).
    pub fn save_live_matches_to_vault(&self) -> Result<usize, String> {
        if self.vault_encrypted.get_untracked() && !self.vault_unlocked.get_untracked() {
            let msg =
                "Vault is locked - unlock it in Settings -> Privacy before saving live matches"
                    .to_owned();
            self.error_message.set(Some(msg.clone()));
            return Err(msg);
        }
        let wallets: Vec<Wallet> = self.live_runs.with_untracked(|runs| {
            runs.iter()
                .filter(|g| !g.persisted_to_vault)
                .flat_map(|g| g.entries.iter().map(|e| e.wallet.clone()))
                .collect()
        });
        if wallets.is_empty() {
            self.status_message
                .set("All live matches are already saved to the vault".to_owned());
            return Ok(0);
        }
        let cipher = self.active_vault_cipher();
        let mut store = VaultStore::open(&self.vault_path).map_err(|e| {
            let msg = format!("Vault open failed: {e}");
            self.error_message.set(Some(msg.clone()));
            msg
        })?;
        let inserted = store
            .insert_batch_with_cipher(&wallets, cipher.as_ref())
            .map_err(|e| {
                let msg = format!("Save live matches failed: {e}");
                self.error_message.set(Some(msg.clone()));
                msg
            })?;
        let skipped = wallets.len().saturating_sub(inserted);
        batch(|| {
            self.live_runs.update(|runs| {
                for group in runs.iter_mut() {
                    if !group.persisted_to_vault {
                        group.persisted_to_vault = true;
                    }
                }
            });
            self.confirm_clear_live.set(false);
            self.confirm_close_unsaved.set(false);
            self.error_message.set(None);
            let dup_note = if skipped > 0 {
                format!(" ({skipped} duplicate(s) already in vault)")
            } else {
                String::new()
            };
            let enc_note = if self.vault_encrypted.get_untracked() {
                ""
            } else {
                " (unencrypted vault; encrypt in Settings -> Privacy)"
            };
            self.status_message.set(format!(
                "Saved {inserted} live match(es) to SQLite vault{dup_note}{enc_note}"
            ));
        });
        self.refresh_vault();
        Ok(inserted)
    }

    /// Exports all current live session matches directly to CSV or JSON without writing to SQLite.
    pub fn export_live_matches(&self, as_json: bool) {
        let rows = self.collect_live_matches_for_export();
        if rows.is_empty() {
            self.error_message
                .set(Some("No live matches to export yet".to_owned()));
            return;
        }
        let status = self.status_message;
        let error = self.error_message;
        self.spawn_owned(async move {
            let (title, default_name, filter) = if as_json {
                (
                    "Export Live Matches as JSON",
                    "ecclesia_vanity_live.json",
                    FileFilter::new("JSON", ["json"]),
                )
            } else {
                (
                    "Export Live Matches as CSV",
                    "ecclesia_vanity_live.csv",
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
                let res = if as_json {
                    export_wallets_json(&dest, &rows)
                } else {
                    export_wallets_csv(&dest, &rows)
                };
                match res {
                    Ok(count) => {
                        error.set(None);
                        status.set(format!(
                            "Exported {count} live match(es) to {}",
                            dest.display()
                        ));
                    }
                    Err(err) => {
                        error.set(Some(format!("Live export failed: {err}")));
                    }
                }
            }
        });
    }

    /// Exports all current live session matches into an Argon2id + AES-256-GCM encrypted backup
    /// (`*.evault.json`) directly from RAM without writing plaintext to disk (N1).
    pub fn export_live_encrypted_backup(&self) {
        let rows = self.collect_live_matches_for_export();
        if rows.is_empty() {
            self.error_message
                .set(Some("No live matches to back up yet".to_owned()));
            return;
        }
        let pass = self.export_pass_input.get_untracked();
        if pass.len() < 8 {
            self.error_message.set(Some(
                "Enter an Export Password (>= 8 chars) before creating an encrypted live backup"
                    .to_owned(),
            ));
            return;
        }
        let pass_sig = self.export_pass_input;
        let status = self.status_message;
        let error = self.error_message;
        self.spawn_owned(async move {
            let picked = pick_save_path(
                SaveDialog::new()
                    .title("Backup Live Matches (Argon2id + AES-256-GCM)")
                    .file_name("ecclesia_vanity_live.evault.json")
                    .filter(FileFilter::new("Ecclesia Encrypted Vault", ["json"])),
            )
            .await;
            if let Ok(Some(dest)) = picked {
                match export_wallets_encrypted_backup_with_params(
                    &dest,
                    &rows,
                    &pass,
                    ACTIVE_KDF_PARAMS,
                ) {
                    Ok(count) => {
                        batch(|| {
                            pass_sig.set(String::new());
                            error.set(None);
                            status.set(format!(
                                "Backed up {count} live match(es) to AES-256-GCM file {}",
                                dest.display()
                            ));
                        });
                    }
                    Err(err) => {
                        error.set(Some(format!("Live encrypted backup failed: {err}")));
                    }
                }
            }
        });
    }

    /// Arms two-step confirmation before discarding unsaved Memory-Only live matches; clears
    /// immediately when every live match has already been persisted to the vault (N1).
    pub fn request_clear_live_matches(&self) {
        let unsaved = self.unsaved_live_match_count();
        if unsaved == 0 {
            self.clear_live_matches();
            return;
        }
        self.confirm_clear_live.set(true);
        self.status_message.set(format!(
            "Warning: {unsaved} unsaved Memory-Only match(es) will be lost. Save/export first, or click Confirm Discard Live (Esc cancels)."
        ));
    }

    /// Expands the visible live card pagination window for a specific run by 50 cards.
    pub fn show_more_live_run(&self, run_id: u32) {
        self.live_runs.update(|runs| {
            if let Some(group) = runs.iter_mut().find(|r| r.run_id == run_id) {
                group.visible_limit = group
                    .visible_limit
                    .saturating_add(LIVE_CARDS_PAGE_STEP)
                    .min(group.entries.len().max(DEFAULT_LIVE_VISIBLE_CARDS));
            }
        });
    }

    /// Expands all remaining live cards for a specific run.
    pub fn show_all_live_run(&self, run_id: u32) {
        self.live_runs.update(|runs| {
            if let Some(group) = runs.iter_mut().find(|r| r.run_id == run_id) {
                group.visible_limit = group.entries.len().max(DEFAULT_LIVE_VISIBLE_CARDS);
            }
        });
    }

    /// Cancels an armed clear-live confirmation.
    pub fn cancel_clear_live(&self) {
        self.confirm_clear_live.set(false);
    }

    /// Cancels an armed unsaved-matches close prompt.
    pub fn cancel_close_unsaved(&self) {
        self.confirm_close_unsaved.set(false);
    }

    /// Performs clean shutdown hygiene (stops any running search, closes Settings popup, and wipes
    /// any pending sensitive clipboard entry before the process exits, closing L11).
    pub fn prepare_clean_shutdown(&self) {
        if self.running.get_untracked() {
            self.stop_search();
        }
        self.close_settings();
        self.confirm_close_unsaved.set(false);
        // Cancel any pending countdown and wipe clipboard if a secret copy was armed.
        let had_secret = self
            .last_copied_secret_hash
            .lock()
            .ok()
            .and_then(|mut h| h.take())
            .is_some();
        self.clipboard_gen.fetch_add(1, Ordering::AcqRel);
        self.clipboard_countdown.set(None);
        if had_secret && !os_hardening::set_sensitive_clipboard_text("") {
            self.spawn_owned(async {
                let _ = set_clipboard_text(String::new()).await;
            });
        }
    }

    /// Clears all live session run groups and their per-card reveal/copy state.
    pub fn clear_live_matches(&self) {
        self.set_scroll_offset_y(ScrollSlot::LiveMatches, 0.0);
        batch(|| {
            self.confirm_clear_live.set(false);
            self.confirm_close_unsaved.set(false);
            self.live_runs.set(Vec::new());
            self.item_reveal_overrides.update(|m| {
                m.retain(|k, _| !k.starts_with("live:"));
            });
            self.item_split_overrides.update(|m| {
                m.retain(|k, _| !k.starts_with("live:"));
            });
            self.copied_parts.update(|m| {
                m.retain(|k, _| !k.starts_with("live:"));
            });
            self.status_message
                .set("Cleared live session runs".to_owned());
        });
    }

    /// Copies text to the OS clipboard; when `is_secret` and auto-clear are enabled, schedules
    /// an automatic clipboard wipe with a live countdown that only clears if the clipboard still
    /// matches the copied secret (never clobbering unrelated user copies).
    pub fn copy_text(&self, label: impl Into<String>, value: String, is_secret: bool) {
        let label = label.into();
        let status = self.status_message;
        let auto_clear = is_secret && self.auto_clear_clipboard.get_untracked();
        let clear_secs = clamp_clipboard_clear_secs(self.clipboard_clear_secs.get_untracked());
        let countdown = self.clipboard_countdown;
        let gen_counter = Arc::clone(&self.clipboard_gen);
        let hash_slot = Arc::clone(&self.last_copied_secret_hash);
        let my_gen = gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
        let expected_hash: Option<[u8; 32]> = if auto_clear {
            let digest: [u8; 32] = Sha256::digest(value.as_bytes()).into();
            if let Ok(mut h) = hash_slot.lock() {
                *h = Some(digest);
            }
            Some(digest)
        } else {
            if let Ok(mut h) = hash_slot.lock() {
                *h = None;
            }
            None
        };

        self.spawn_owned(async move {
            let wrote_hardened = is_secret && os_hardening::set_sensitive_clipboard_text(&value);
            if !wrote_hardened {
                let _ = set_clipboard_text(value).await;
            }
            let shield_tag = if wrote_hardened {
                " [history/cloud excluded]"
            } else {
                ""
            };
            if !auto_clear {
                countdown.set(None);
                status.set(format!("Copied {label} to clipboard{shield_tag}"));
                return;
            }
            status.set(format!(
                "Copied {label} to clipboard{shield_tag} (auto-clearing in {clear_secs}s)"
            ));
            for remaining in (1..=clear_secs).rev() {
                if gen_counter.load(Ordering::Acquire) != my_gen {
                    return;
                }
                countdown.set(Some(remaining));
                timer(Duration::from_secs(1)).await;
            }
            if gen_counter.load(Ordering::Acquire) == my_gen {
                let current = clipboard_text().await;
                // Fail-safe (N12): clear when clipboard still matches the copied secret OR when
                // `clipboard_text()` returns empty (which can indicate either already empty or a
                // failed OS clipboard read). Skip only when a different non-empty user copy exists.
                let should_clear = current.is_empty()
                    || expected_hash.is_some_and(|expected| {
                        <[u8; 32]>::from(Sha256::digest(current.as_bytes())) == expected
                    });
                if let Ok(mut h) = hash_slot.lock() {
                    *h = None;
                }
                countdown.set(None);
                if should_clear {
                    let _ = set_clipboard_text(String::new()).await;
                    status.set("Sensitive clipboard entry automatically cleared".to_owned());
                } else {
                    status.set("Clipboard changed by user; skipped auto-clear".to_owned());
                }
            }
        });
    }

    /// Opens a native OS file picker to load a newline-delimited passphrase file.
    pub fn pick_passphrase_file(&self) {
        let file_passphrases = self.file_passphrases;
        let file_name = self.file_passphrase_name;
        let status = self.status_message;
        let error = self.error_message;

        self.spawn_owned(async move {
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
        if self.vault_encrypted.get_untracked() && !self.vault_unlocked.get_untracked() {
            self.error_message.set(Some(
                "Vault is locked - unlock it in Settings -> Privacy before exporting".to_owned(),
            ));
            return;
        }
        let vault_path = self.vault_path.clone();
        let cipher = self.active_vault_cipher();
        let status = self.status_message;
        let error = self.error_message;

        self.spawn_owned(async move {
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
                            store.export_json_resilient(&dest, cipher.as_ref())
                        } else {
                            store.export_csv_resilient(&dest, cipher.as_ref())
                        };
                        match res {
                            Ok(report) => {
                                error.set(None);
                                let corrupt_note = if report.corrupted.is_empty() {
                                    String::new()
                                } else {
                                    format!(" (skipped {} damaged row(s))", report.corrupted.len())
                                };
                                status.set(format!(
                                    "Exported {} wallet(s) to {}{corrupt_note}",
                                    report.exported,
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

    /// Exports the full SQLite vault into a post-quantum-aligned Argon2id + AES-256-GCM encrypted
    /// backup (`*.evault.json`) sealed with `export_pass_input`.
    pub fn export_encrypted_backup(&self) {
        if self.vault_encrypted.get_untracked() && !self.vault_unlocked.get_untracked() {
            self.error_message.set(Some(
                "Vault is locked - unlock it in Settings -> Privacy before exporting".to_owned(),
            ));
            return;
        }
        let pass = self.export_pass_input.get_untracked();
        if pass.len() < 8 {
            self.error_message.set(Some(
                "Enter an Export Password (>= 8 chars) in Settings -> Privacy or the Vault bar before creating an encrypted backup"
                    .to_owned(),
            ));
            return;
        }
        let vault_path = self.vault_path.clone();
        let cipher = self.active_vault_cipher();
        let pass_sig = self.export_pass_input;
        let status = self.status_message;
        let error = self.error_message;

        self.spawn_owned(async move {
            let picked = pick_save_path(
                SaveDialog::new()
                    .title("Export Encrypted Vault Backup (Argon2id + AES-256-GCM)")
                    .file_name("ecclesia_vanity_backup.evault.json")
                    .filter(FileFilter::new("Ecclesia Encrypted Vault", ["json"])),
            )
            .await;

            if let Ok(Some(dest)) = picked {
                match VaultStore::open(&vault_path) {
                    Ok(store) => {
                        match store.export_encrypted_backup_resilient_with_params(
                            &dest,
                            &pass,
                            cipher.as_ref(),
                            ACTIVE_KDF_PARAMS,
                        ) {
                            Ok(report) => {
                                let corrupt_note = if report.corrupted.is_empty() {
                                    String::new()
                                } else {
                                    format!(
                                        " (skipped {} damaged row(s))",
                                        report.corrupted.len()
                                    )
                                };
                                batch(|| {
                                    pass_sig.set(String::new());
                                    error.set(None);
                                    status.set(format!(
                                        "Exported {} wallet(s) to AES-256-GCM backup {}{corrupt_note}",
                                        report.exported,
                                        dest.display()
                                    ));
                                });
                            }
                            Err(err) => {
                                error.set(Some(format!("Encrypted backup failed: {err}")));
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

    /// Restores wallets from an encrypted `*.evault.json` backup at `path` into the active SQLite
    /// vault using the password currently entered in `export_pass_input`.
    pub fn restore_encrypted_backup_from_path(
        &self,
        path: PathBuf,
    ) -> Result<BackupRestoreReport, String> {
        if self.vault_encrypted.get_untracked() && !self.vault_unlocked.get_untracked() {
            let msg = "Vault is locked - unlock it before restoring an encrypted backup".to_owned();
            self.error_message.set(Some(msg.clone()));
            return Err(msg);
        }
        let pass = self.export_pass_input.get_untracked();
        if pass.is_empty() {
            let msg =
                "Enter the backup password in the Export Password box before restoring an encrypted backup"
                    .to_owned();
            self.error_message.set(Some(msg.clone()));
            return Err(msg);
        }
        let cipher = self.active_vault_cipher();
        let mut store = VaultStore::open(&self.vault_path).map_err(|e| {
            let msg = format!("Vault open failed: {e}");
            self.error_message.set(Some(msg.clone()));
            msg
        })?;
        match store.import_encrypted_backup(&path, &pass, cipher.as_ref()) {
            Ok(report) => {
                batch(|| {
                    self.export_pass_input.set(String::new());
                    self.error_message.set(None);
                    self.status_message.set(format!(
                        "Restored {} wallet(s) from encrypted backup ({} duplicate(s) skipped)",
                        report.inserted, report.skipped_duplicates
                    ));
                });
                self.refresh_vault();
                Ok(report)
            }
            Err(err) => {
                let msg = format!("Encrypted backup restore failed: {err}");
                self.error_message.set(Some(msg.clone()));
                Err(msg)
            }
        }
    }

    /// Opens a native OS file picker to restore an encrypted `*.evault.json` backup into the local
    /// SQLite vault (re-encrypting imported rows with the active vault cipher if encrypted).
    pub fn restore_encrypted_backup(&self) {
        if self.vault_encrypted.get_untracked() && !self.vault_unlocked.get_untracked() {
            self.error_message.set(Some(
                "Vault is locked - unlock it before restoring an encrypted backup".to_owned(),
            ));
            return;
        }
        let pass = self.export_pass_input.get_untracked();
        if pass.is_empty() {
            self.error_message.set(Some(
                "Enter the backup password in the Export Password box before clicking Restore Backup"
                    .to_owned(),
            ));
            return;
        }
        let ctrl = self.clone();
        self.spawn_owned(async move {
            let picked = pick_paths(
                OpenDialog::files()
                    .title("Restore Encrypted Vault Backup (*.evault.json)")
                    .filter(FileFilter::new("Ecclesia Encrypted Vault", ["json"])),
            )
            .await;

            if let Ok(Some(paths)) = picked
                && let Some(path) = paths.into_iter().next()
            {
                if !ctrl.vault_encrypted.get_untracked() {
                    let fname = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    batch(|| {
                        ctrl.pending_plaintext_restore_path.set(Some(path));
                        ctrl.error_message.set(None);
                        ctrl.status_message.set(format!(
                            "Warning: local vault is unencrypted. Restoring {fname} will store private keys in plaintext. Encrypt your vault first, or confirm plaintext restore."
                        ));
                    });
                } else {
                    let _ = ctrl.restore_encrypted_backup_from_path(path);
                }
            }
        });
    }

    /// Confirms restoring a staged encrypted `.evault.json` backup into an unencrypted SQLite vault.
    pub fn confirm_plaintext_restore_now(&self) {
        if let Some(path) = self.pending_plaintext_restore_path.get_untracked() {
            self.pending_plaintext_restore_path.set(None);
            let _ = self.restore_encrypted_backup_from_path(path);
        }
    }

    /// Cancels an armed plaintext restore warning without modifying the vault.
    pub fn cancel_plaintext_restore(&self) {
        self.pending_plaintext_restore_path.set(None);
        self.status_message
            .set("Cancelled restore into unencrypted vault".to_owned());
    }

    /// Exports a single EOA wallet private key to a standard Ethereum Web3 Secret Storage V3
    /// JSON keystore (`keystore-*.json`, `aes-128-ctr` + `pbkdf2-hmac-sha256`) for MetaMask /
    /// Geth / Foundry `cast`.
    pub fn export_wallet_keystore_v3(&self, wallet: Wallet) {
        if wallet.is_create2() {
            self.error_message.set(Some(
                "CREATE2 deployment salts cannot be exported as Web3 Keystore V3".to_owned(),
            ));
            return;
        }
        let pass = self.export_pass_input.get_untracked();
        if pass.len() < 8 {
            self.error_message.set(Some(
                "Set an Export Password (>= 8 chars) in the toolbar or Settings -> Privacy before exporting a Web3 Keystore V3 file"
                    .to_owned(),
            ));
            return;
        }
        let short_addr: String = wallet
            .address
            .trim_start_matches("0x")
            .chars()
            .take(10)
            .collect();
        let default_name = format!("keystore-{short_addr}.json");
        let pass_sig = self.export_pass_input;
        let status = self.status_message;
        let error = self.error_message;

        self.spawn_owned(async move {
            let picked = pick_save_path(
                SaveDialog::new()
                    .title("Export Ethereum Web3 Keystore V3 (MetaMask / Geth / Foundry)")
                    .file_name(&default_name)
                    .filter(FileFilter::new("Web3 Keystore V3 JSON", ["json"])),
            )
            .await;

            if let Ok(Some(dest)) = picked {
                match VaultStore::export_wallet_web3_v3(&wallet, &dest, &pass) {
                    Ok(()) => {
                        batch(|| {
                            pass_sig.set(String::new());
                            error.set(None);
                            status.set(format!(
                                "Exported Web3 Keystore V3 (legacy AES-128-CTR) to {}",
                                dest.display()
                            ));
                        });
                    }
                    Err(err) => {
                        error.set(Some(format!("Keystore V3 export failed: {err}")));
                    }
                }
            }
        });
    }

    // -------------------------------------------------------------------------
    // Saved Run Presets (Save Last Run Under a Name & Reuse)
    // -------------------------------------------------------------------------

    /// Captures a complete reusable [`RunPresetConfig`] snapshot of the current sidebar and
    /// hardware settings. Passphrases are only included when `include_passphrases` is `true`.
    #[must_use]
    pub fn snapshot_current_run_config(&self, include_passphrases: bool) -> RunPresetConfig {
        let pairs: Vec<SavedPairRule> = self
            .pair_rows
            .get_untracked()
            .into_iter()
            .map(|row| SavedPairRule {
                prefix: row.prefix,
                suffix: row.suffix,
            })
            .collect();
        let pairs = if pairs.is_empty() {
            vec![SavedPairRule::default()]
        } else {
            pairs
        };

        let regex_patterns: Vec<String> = self
            .regex_rows
            .get_untracked()
            .into_iter()
            .map(|row| row.pattern)
            .collect();
        let regex_patterns = if regex_patterns.is_empty() {
            vec![String::new()]
        } else {
            regex_patterns
        };

        let passphrases_text = if include_passphrases {
            untracked(|| self.effective_passphrases()).join(", ")
        } else {
            String::new()
        };

        let raw_wmode = self.wallet_mode.get_untracked();
        let wmode =
            if raw_wmode == WalletModeKind::Mnemonic && !self.mode_is_mnemonic.get_untracked() {
                WalletModeKind::PrivateKey
            } else {
                raw_wmode
            };
        let raw_smode = self.run_storage_mode.get_untracked();
        let smode = if raw_smode == RunStorageMode::SaveToVault && self.dry_run.get_untracked() {
            RunStorageMode::DryRun
        } else {
            raw_smode
        };

        RunPresetConfig {
            mode_is_mnemonic: wmode == WalletModeKind::Mnemonic,
            wallet_mode: Some(wmode.to_u8()),
            create2_deployer: self.create2_deployer.get_untracked(),
            create2_init_code_hash: self.create2_init_code_hash.get_untracked(),
            bits_256: self.bits_256.get_untracked(),
            hd_preset: self.hd_preset.get_untracked(),
            hd_path: self.hd_path.get_untracked(),
            passphrases_text,
            pairs,
            contains: self.contains.get_untracked(),
            strict_contains: self.strict_contains.get_untracked(),
            case_sensitive_hex: self.case_sensitive_hex.get_untracked(),
            regex_patterns,
            regex_all: self.regex_all.get_untracked(),
            regex_engine: self.regex_engine.get_untracked(),
            regex_case_sensitive: self.regex_case_sensitive.get_untracked(),
            limit_text: self.limit_text.get_untracked(),
            dry_run: smode == RunStorageMode::DryRun,
            run_storage_mode: Some(smode.to_u8()),
            use_gpu: self.use_gpu.get_untracked(),
            gpu_target: self.gpu_target.get_untracked().to_saved(),
            gpu_batch_text: self.gpu_batch_text.get_untracked(),
            cpu_threads_text: self.cpu_threads_text.get_untracked(),
        }
    }

    /// Applies a saved [`RunPresetConfig`] back into the live configuration signals so the user
    /// can immediately inspect or start the reused run.
    pub fn apply_run_config(&self, cfg: &RunPresetConfig, source_label: &str) {
        if self.running.get_untracked() {
            self.error_message.set(Some(
                "Stop the active search before loading a saved run".to_owned(),
            ));
            return;
        }

        let pairs: Vec<PairRowState> = if cfg.pairs.is_empty() {
            vec![PairRowState {
                id: self.next_row_id.fetch_add(1, Ordering::Relaxed),
                prefix: String::new(),
                suffix: String::new(),
            }]
        } else {
            cfg.pairs
                .iter()
                .take(MAX_PAIR_ROWS)
                .map(|row| PairRowState {
                    id: self.next_row_id.fetch_add(1, Ordering::Relaxed),
                    prefix: row.prefix.clone(),
                    suffix: row.suffix.clone(),
                })
                .collect()
        };

        let regex_rows: Vec<RegexRowState> = if cfg.regex_patterns.is_empty() {
            vec![RegexRowState {
                id: self.next_row_id.fetch_add(1, Ordering::Relaxed),
                pattern: String::new(),
            }]
        } else {
            cfg.regex_patterns
                .iter()
                .take(MAX_REGEX_ROWS)
                .map(|pat| RegexRowState {
                    id: self.next_row_id.fetch_add(1, Ordering::Relaxed),
                    pattern: pat.clone(),
                })
                .collect()
        };

        let resolved_preset = if find_preset(&cfg.hd_preset).is_some() {
            cfg.hd_preset.clone()
        } else {
            preset_id_for_path(&cfg.hd_path).to_owned()
        };

        let has_gpu = !self.gpu_devices.get_untracked().is_empty();
        let use_gpu = cfg.use_gpu && has_gpu;
        let gpu_target = GpuTargetChoice::from_saved(cfg.gpu_target);
        let parsed_limit = cfg.limit_text.trim().parse::<u64>().ok().filter(|&v| v > 0);

        let resolved_wmode = WalletModeKind::from_u8(cfg.resolved_wallet_mode());
        let resolved_smode = RunStorageMode::from_u8(cfg.resolved_storage_mode());

        batch(|| {
            self.wallet_mode.set(resolved_wmode);
            self.mode_is_mnemonic
                .set(resolved_wmode == WalletModeKind::Mnemonic);
            self.create2_deployer.set(cfg.create2_deployer.clone());
            self.create2_init_code_hash
                .set(cfg.create2_init_code_hash.clone());
            self.bits_256.set(cfg.bits_256);
            self.hd_preset.set(resolved_preset);
            self.hd_path.set(cfg.hd_path.clone());
            self.passphrases_text.set(cfg.passphrases_text.clone());
            self.file_passphrases.set(Vec::new());
            self.file_passphrase_name.set(None);
            self.pair_rows.set(pairs);
            self.contains.set(cfg.contains.clone());
            self.strict_contains.set(cfg.strict_contains);
            self.case_sensitive_hex.set(cfg.case_sensitive_hex);
            self.regex_rows.set(regex_rows);
            self.regex_all.set(cfg.regex_all);
            self.regex_engine.set(cfg.regex_engine);
            self.regex_case_sensitive.set(cfg.regex_case_sensitive);
            self.limit_text.set(cfg.limit_text.clone());
            self.active_limit.set(parsed_limit);
            self.run_storage_mode.set(resolved_smode);
            self.dry_run.set(resolved_smode == RunStorageMode::DryRun);
            self.use_gpu.set(use_gpu);
            self.gpu_target.set(gpu_target);
            self.gpu_batch_text.set(cfg.gpu_batch_text.clone());
            self.cpu_threads_text.set(cfg.cpu_threads_text.clone());
            self.error_message.set(None);
            self.status_message
                .set(format!("Loaded {source_label}: {}", cfg.summary()));
        });
    }

    /// Saves the last executed run under the user-supplied name in `save_run_name` for reuse.
    /// Updating an existing preset with the same name (case-insensitive) refreshes it in place.
    pub fn save_last_run_preset(&self) {
        let Some(last) = self.last_run_config.get_untracked() else {
            self.error_message.set(Some(
                "No completed or active run yet - start a search before saving the last run"
                    .to_owned(),
            ));
            return;
        };

        let raw_name = self.save_run_name.get_untracked();
        let trimmed: String = raw_name
            .trim()
            .chars()
            .take(MAX_RUN_PRESET_NAME_LEN)
            .collect();
        if trimmed.is_empty() {
            self.error_message
                .set(Some("Enter a name to save the last run".to_owned()));
            return;
        }

        let include_pass = self.save_run_include_passphrases.get_untracked();
        let config = if include_pass {
            last
        } else {
            last.without_passphrases()
        };
        let saved_at = utc_hms_now();
        let key_lower = trimmed.to_ascii_lowercase();
        let mut replaced = false;

        self.saved_runs.update(|list| {
            if let Some(pos) = list
                .iter()
                .position(|p| p.name.to_ascii_lowercase() == key_lower)
            {
                let mut existing = list.remove(pos);
                existing.name = trimmed.clone();
                existing.saved_at = saved_at.clone();
                existing.config = config.clone();
                list.insert(0, existing);
                replaced = true;
            } else {
                let id = self.next_preset_id.fetch_add(1, Ordering::Relaxed);
                list.insert(
                    0,
                    SavedRunPreset {
                        id,
                        name: trimmed.clone(),
                        saved_at: saved_at.clone(),
                        config: config.clone(),
                    },
                );
                if list.len() > MAX_SAVED_RUNS {
                    list.truncate(MAX_SAVED_RUNS);
                }
            }
        });

        batch(|| {
            self.save_run_name.set(String::new());
            self.error_message.set(None);
            self.status_message.set(if replaced {
                format!("Updated saved run \"{trimmed}\" ({})", config.summary())
            } else {
                format!("Saved last run as \"{trimmed}\" ({})", config.summary())
            });
        });
        self.persist_settings();
    }

    /// Loads a named saved run preset by its stable `id` back into the configuration sidebar.
    pub fn load_saved_run(&self, id: u64) {
        let found = self
            .saved_runs
            .with_untracked(|list| list.iter().find(|p| p.id == id).cloned());
        if let Some(preset) = found {
            self.apply_run_config(&preset.config, &format!("saved run \"{}\"", preset.name));
        }
    }

    /// Deletes a named saved run preset by its stable `id` and persists the updated list.
    pub fn delete_saved_run(&self, id: u64) {
        let mut removed_name = None;
        self.saved_runs.update(|list| {
            if let Some(pos) = list.iter().position(|p| p.id == id) {
                removed_name = Some(list.remove(pos).name);
            }
        });
        if let Some(name) = removed_name {
            self.status_message
                .set(format!("Deleted saved run \"{name}\""));
            self.persist_settings();
        }
    }

    /// Reloads the exact configuration from a past `Run #N` group shown in Live Matches.
    pub fn reuse_run_group(&self, run_id: u32) {
        let found = self.live_runs.with_untracked(|runs| {
            runs.iter()
                .find(|r| r.run_id == run_id)
                .map(|r| r.config.clone())
        });
        if let Some(cfg) = found {
            self.apply_run_config(&cfg, &format!("Run #{run_id}"));
        }
    }

    /// Validates configuration and starts a background GPU or CPU vanity search as a distinct
    /// numbered run (`Run #N`).
    pub fn start_search(&self) {
        if self.running.get_untracked() {
            return;
        }

        let spec = untracked(|| self.current_vanity_spec());
        let filter = match CompiledFilter::compile(&spec) {
            Ok(f) => f,
            Err(err) => {
                let msg = err.to_string();
                batch(|| {
                    self.error_message.set(Some(msg.clone()));
                    self.status_message
                        .set(format!("Cannot start search: {msg}"));
                });
                return;
            }
        };

        let mode_summary: String;
        let effective_wmode = if self.wallet_mode.get_untracked() == WalletModeKind::Mnemonic
            && !self.mode_is_mnemonic.get_untracked()
        {
            WalletModeKind::PrivateKey
        } else {
            self.wallet_mode.get_untracked()
        };
        let mode = match effective_wmode {
            WalletModeKind::Mnemonic => {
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
                let word_tag = if bits == EntropyBits::Bits256 {
                    "24w BIP-39"
                } else {
                    "12w BIP-39"
                };
                mode_summary = format!("{word_tag} ({})", hd_str.trim());
                GenerationMode::Mnemonic {
                    bits,
                    passphrases,
                    hd_path,
                }
            }
            WalletModeKind::PrivateKey => {
                mode_summary = "Direct Private Key".to_owned();
                GenerationMode::PrivateKeyOnly
            }
            WalletModeKind::Create2 => {
                let dep_raw = self.create2_deployer.get_untracked();
                let init_raw = self.create2_init_code_hash.get_untracked();
                let deployer = match parse_hex_20("deployer", &dep_raw) {
                    Ok(v) => v,
                    Err(err) => {
                        self.error_message.set(Some(err.to_string()));
                        return;
                    }
                };
                let init_code_hash = match parse_hex_32("init_code_hash", &init_raw) {
                    Ok(v) => v,
                    Err(err) => {
                        self.error_message.set(Some(err.to_string()));
                        return;
                    }
                };
                mode_summary = "CREATE2 Salt (PQ-Upgradable)".to_owned();
                GenerationMode::Create2 {
                    deployer,
                    init_code_hash,
                }
            }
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

        let storage_mode = if self.dry_run.get_untracked()
            && self.run_storage_mode.get_untracked() == RunStorageMode::SaveToVault
        {
            RunStorageMode::DryRun
        } else {
            self.run_storage_mode.get_untracked()
        };
        let run_mode = match storage_mode {
            RunStorageMode::SaveToVault => RunMode::Live,
            RunStorageMode::MemoryOnly => RunMode::MemoryOnly,
            RunStorageMode::DryRun => RunMode::DryRun,
        };

        let active_cipher = self.active_vault_cipher();
        if run_mode == RunMode::Live
            && self.vault_encrypted.get_untracked()
            && active_cipher.is_none()
        {
            let msg =
                "Encrypted vault is locked - unlock it in Settings -> Privacy or switch to Memory-Only mode"
                    .to_owned();
            batch(|| {
                self.error_message.set(Some(msg.clone()));
                self.status_message.set(msg);
            });
            return;
        }

        let use_gpu = self.use_gpu.get_untracked();
        let gpu_selection = self.gpu_target.get_untracked().to_device_selection();
        let gpu_duty = self.gpu_duty_percent.get_untracked().clamp(25, 100);
        let extra_entropy_raw = self.extra_entropy_text.get_untracked();
        let extra_entropy = if extra_entropy_raw.is_empty() {
            None
        } else {
            Some(Zeroizing::new(extra_entropy_raw.into_bytes()))
        };
        let vault_path = self.vault_path.clone();

        let run_id = self.next_run_id.fetch_add(1, Ordering::Relaxed) as u32;
        let engine_label = if matches!(mode, GenerationMode::Create2 { .. }) {
            let cores = thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1);
            format!("CPU Keccak ({cores} threads)")
        } else {
            untracked(|| self.engine_badge())
        };
        let storage_suffix = match run_mode {
            RunMode::Live => "",
            RunMode::MemoryOnly => " [Memory-Only]",
            RunMode::DryRun => " [Dry-Run]",
        };
        let filter_summary = format!("{}{storage_suffix}", summarize_vanity_spec(&spec));

        // Rotate live search animation automatically when enabled (after the first run).
        if self.auto_cycle_search_anim.get_untracked() && run_id > 1 {
            let next_style = self.search_anim.get_untracked().next();
            self.search_anim.set(next_style);
            self.persist_settings();
        }

        let capped_by_memory_only = run_mode == RunMode::MemoryOnly
            && (limit.is_none() || limit.is_some_and(|l| l > MAX_ENTRIES_PER_RUN as u64));
        let effective_limit = if capped_by_memory_only {
            Some(MAX_ENTRIES_PER_RUN as u64)
        } else {
            limit
        };

        let stop = Arc::new(AtomicBool::new(false));
        let force_stopped = Arc::new(AtomicBool::new(false));
        let save_failed = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(SearchStats::new());
        let pending_matches: Arc<Mutex<VecDeque<Wallet>>> = Arc::new(Mutex::new(VecDeque::new()));
        let save_errors: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let finished: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));

        let active = Arc::new(ActiveRun {
            run_id,
            run_mode,
            capped_by_memory_only,
            stop: Arc::clone(&stop),
            force_stopped: Arc::clone(&force_stopped),
            save_failed: Arc::clone(&save_failed),
            stats: Arc::clone(&stats),
            pending_matches: Arc::clone(&pending_matches),
            save_errors: Arc::clone(&save_errors),
            finished: Arc::clone(&finished),
            target_limit: effective_limit,
        });
        if let Ok(mut guard) = self.active_run.lock() {
            *guard = Some(Arc::clone(&active));
        }

        let run_config = self.snapshot_current_run_config(true);
        let my_search_gen = self.search_gen.fetch_add(1, Ordering::AcqRel) + 1;

        let new_group = LiveRunGroup {
            run_id,
            started_at: utc_hms_now(),
            mode_summary,
            filter_summary,
            engine_summary: engine_label.clone(),
            target_limit: effective_limit,
            is_running: true,
            checked_count: 0,
            config: run_config.clone(),
            persisted_to_vault: run_mode == RunMode::Live,
            visible_limit: DEFAULT_LIVE_VISIBLE_CARDS,
            entries: Vec::new(),
        };

        let mut kept_unsaved_history = false;
        batch(|| {
            self.error_message.set(None);
            self.confirm_clear_live.set(false);
            self.running.set(true);
            self.checked.set(0);
            self.matched.set(0);
            self.active_limit.set(effective_limit);
            self.rate_per_sec.set(0.0);
            self.elapsed_ms.set(0);
            self.last_run_config.set(Some(run_config));
            self.active_tab.set(ResultsTab::LiveMatches);
            self.live_runs.update(|runs| {
                runs.insert(0, new_group);
                // Evict only already-persisted or empty runs past MAX_RUN_HISTORY; never silently
                // discard an older unsaved Memory-Only run containing unbacked keys (N1).
                while runs.len() > MAX_RUN_HISTORY {
                    if let Some(pos) = runs
                        .iter()
                        .rposition(|r| r.persisted_to_vault || r.entries.is_empty())
                    {
                        runs.remove(pos);
                    } else {
                        kept_unsaved_history = true;
                        break;
                    }
                }
            });
            let mut status_txt = format!("Run #{run_id} active on {engine_label}...");
            if capped_by_memory_only {
                status_txt.push_str(&format!(
                    " (Memory-Only capped at {MAX_ENTRIES_PER_RUN} matches so no keys are dropped)"
                ));
            }
            if kept_unsaved_history {
                status_txt.push_str(
                    " (Retained >40 unsaved Memory-Only runs; save or export older runs)",
                );
            }
            self.status_message.set(status_txt);
        });
        self.persist_settings();

        self.ensure_anim_loop();

        thread::spawn(move || {
            let store_lock = if run_mode == RunMode::Live {
                match VaultStore::open(&vault_path) {
                    Ok(store) => Some(Mutex::new(store)),
                    Err(err) => {
                        save_failed.store(true, Ordering::Release);
                        stop.store(true, Ordering::Release);
                        if let Ok(mut errs) = save_errors.lock() {
                            errs.push_back(format!(
                                "Vault open failed (search stopped so no keys are lost): {err}"
                            ));
                        }
                        if let Ok(mut guard) = finished.lock() {
                            *guard = Some(Err(format!("Vault open failed: {err}")));
                        }
                        return;
                    }
                }
            } else {
                None
            };

            let pending_cb = Arc::clone(&pending_matches);
            let save_errs_cb = Arc::clone(&save_errors);
            let force_cb = Arc::clone(&force_stopped);
            let stop_cb = Arc::clone(&stop);
            let save_failed_cb = Arc::clone(&save_failed);
            let cipher_cb = active_cipher;
            let on_match = move |wallet: Wallet| {
                // Never record late matches after an explicit force-stop (natural limit hits still
                // complete `on_match` cleanly because `claim_match_slot` sets `stop`, not `force_stopped`).
                if force_cb.load(Ordering::Acquire) {
                    return;
                }
                if let Some(store) = &store_lock
                    && let Ok(guard) = store.lock()
                    && let Err(err) = guard.insert_wallet_with_cipher(&wallet, cipher_cb.as_ref())
                {
                    // N4: stop searching immediately on vault write failure so subsequent matches
                    // are never lost or silently dropped, while keeping this match in Live Matches.
                    save_failed_cb.store(true, Ordering::Release);
                    stop_cb.store(true, Ordering::Release);
                    if let Ok(mut errs) = save_errs_cb.lock() {
                        errs.push_back(format!(
                            "Vault save failed for {} (search stopped; match kept in Live Matches): {err}",
                            wallet.checksum_address
                        ));
                    }
                }
                if let Ok(mut q) = pending_cb.lock() {
                    q.push_back(wallet);
                }
            };

            let outcome = if use_gpu {
                let cfg = GpuSearchConfig {
                    mode,
                    filter,
                    limit: effective_limit,
                    run_mode,
                    devices: gpu_selection,
                    batch_size: batch_override,
                    duty_percent: gpu_duty,
                    extra_entropy,
                };
                run_gpu_search(&cfg, stop, stats, on_match).map_err(|e| e.to_string())
            } else {
                let cfg = CpuSearchConfig {
                    mode,
                    filter,
                    limit: effective_limit,
                    run_mode,
                    threads: cpu_threads,
                    extra_entropy,
                };
                run_cpu_search(&cfg, stop, stats, on_match).map_err(|e| e.to_string())
            };

            if let Ok(mut guard) = finished.lock() {
                *guard = Some(outcome);
            }
        });

        let ctrl = self.clone();
        let search_gen = Arc::clone(&self.search_gen);
        self.spawn_owned(async move {
            loop {
                timer(Duration::from_millis(80)).await;
                if search_gen.load(Ordering::Acquire) != my_search_gen {
                    break;
                }

                let mut drained = Vec::new();
                if let Ok(mut q) = active.pending_matches.lock() {
                    while let Some(w) = q.pop_front() {
                        drained.push(w);
                    }
                }
                let mut last_save_err = None;
                if let Ok(mut errs) = active.save_errors.lock() {
                    while let Some(e) = errs.pop_front() {
                        last_save_err = Some(e);
                    }
                }
                let had_save_failure = active.save_failed.load(Ordering::Acquire);

                let checked = active.stats.checked();
                let matched = active.stats.matched();
                let rate = active.stats.rate_per_sec();
                let elapsed_ms = active.stats.elapsed().as_millis() as u64;
                let done = active.finished.lock().ok().and_then(|mut g| g.take());

                let has_new = !drained.is_empty();
                let active_id = active.run_id;
                batch(|| {
                    ctrl.checked.set(checked);
                    ctrl.matched.set(matched);
                    ctrl.rate_per_sec.set(rate);
                    ctrl.elapsed_ms.set(elapsed_ms);
                    if let Some(err_msg) = last_save_err {
                        ctrl.error_message.set(Some(err_msg));
                    }

                    if has_new || done.is_some() || had_save_failure {
                        ctrl.live_runs.update(|runs| {
                            if let Some(group) = runs.iter_mut().find(|r| r.run_id == active_id) {
                                group.checked_count = checked;
                                if had_save_failure {
                                    group.persisted_to_vault = false;
                                }
                                for wallet in drained {
                                    // Never drop unsaved Memory-Only (or save-failed) matches (N1).
                                    if !group.persisted_to_vault
                                        || group.entries.len() < MAX_ENTRIES_PER_RUN
                                    {
                                        let next_idx = group.entries.len() + 1;
                                        group.entries.push(LiveMatchEntry {
                                            index_in_run: next_idx,
                                            wallet,
                                        });
                                    }
                                }
                                if done.is_some() {
                                    group.is_running = false;
                                }
                            }
                        });
                    }
                });

                // N10: avoid re-deriving 200+ encrypted vault rows on the UI thread every 80ms;
                // update only the O(1) SQLite count while on Live Matches, and refresh rows on
                // Vault tab view or search completion.
                if has_new && active.run_mode == RunMode::Live {
                    ctrl.refresh_vault_count_only();
                }

                if let Some(outcome) = done {
                    if let Ok(mut guard) = ctrl.active_run.lock() {
                        *guard = None;
                    }
                    batch(|| {
                        ctrl.running.set(false);
                        match outcome {
                            Ok(()) => {
                                if active.capped_by_memory_only
                                    && matched >= MAX_ENTRIES_PER_RUN as u64
                                {
                                    let warn = format!(
                                        "Memory-Only buffer reached {MAX_ENTRIES_PER_RUN} matches - search paused so no keys are dropped. Save to Vault or Export Live Matches before continuing."
                                    );
                                    ctrl.error_message.set(Some(warn.clone()));
                                    ctrl.status_message.set(warn);
                                } else if had_save_failure {
                                    ctrl.status_message.set(format!(
                                        "Run #{active_id} stopped after vault save error ({matched} match(es) preserved in Live Matches)"
                                    ));
                                } else {
                                    let suffix =
                                        if active.target_limit.is_some_and(|l| matched >= l) {
                                            "Target reached"
                                        } else {
                                            "Stopped"
                                        };
                                    ctrl.status_message.set(format!(
                                        "Run #{active_id} {suffix}: {matched} match(es) across {} checked ({})",
                                        crate::format::format_count(checked),
                                        crate::format::format_rate(rate),
                                    ));
                                }
                            }
                            Err(err) => {
                                ctrl.error_message.set(Some(err));
                                ctrl.status_message
                                    .set(format!("Run #{active_id} aborted with error"));
                            }
                        }
                    });
                    if active.run_mode == RunMode::Live {
                        if ctrl.active_tab.get_untracked() == ResultsTab::Vault {
                            ctrl.refresh_vault();
                        } else {
                            ctrl.refresh_vault_count_only();
                        }
                    }
                    break;
                }
            }
        });
    }

    /// Force-stops the active search immediately: signals the GPU/CPU worker to abort on its
    /// next check, detaches the polling loop, stops the live search animation, drains any
    /// already-verified matches, and unlocks the UI synchronously in 0 ms.
    pub fn stop_search(&self) {
        self.search_gen.fetch_add(1, Ordering::AcqRel);
        if !self.anim_previewing.get_untracked() {
            self.anim_gen.fetch_add(1, Ordering::AcqRel);
        }

        let taken = self.active_run.lock().ok().and_then(|mut g| g.take());
        if let Some(active) = taken {
            active.force_stopped.store(true, Ordering::Release);
            active.stop.store(true, Ordering::Release);

            let mut drained = Vec::new();
            if let Ok(mut q) = active.pending_matches.lock() {
                while let Some(w) = q.pop_front() {
                    drained.push(w);
                }
            }
            let mut last_save_err = None;
            if let Ok(mut errs) = active.save_errors.lock() {
                while let Some(e) = errs.pop_front() {
                    last_save_err = Some(e);
                }
            }
            let had_save_failure = active.save_failed.load(Ordering::Acquire);

            let checked = active.stats.checked();
            let matched = active.stats.matched();
            let rate = active.stats.rate_per_sec();
            let elapsed_ms = active.stats.elapsed().as_millis() as u64;
            let active_id = active.run_id;
            let has_new = !drained.is_empty();

            batch(|| {
                self.running.set(false);
                self.checked.set(checked);
                self.matched.set(matched);
                self.rate_per_sec.set(rate);
                self.elapsed_ms.set(elapsed_ms);
                if let Some(err_msg) = last_save_err {
                    self.error_message.set(Some(err_msg));
                }
                self.live_runs.update(|runs| {
                    if let Some(group) = runs.iter_mut().find(|r| r.run_id == active_id) {
                        group.checked_count = checked;
                        if had_save_failure {
                            group.persisted_to_vault = false;
                        }
                        for wallet in drained {
                            if !group.persisted_to_vault
                                || group.entries.len() < MAX_ENTRIES_PER_RUN
                            {
                                let next_idx = group.entries.len() + 1;
                                group.entries.push(LiveMatchEntry {
                                    index_in_run: next_idx,
                                    wallet,
                                });
                            }
                        }
                        group.is_running = false;
                    }
                });
                self.status_message.set(format!(
                    "Run #{active_id} Force-stopped: {matched} match(es) across {} checked ({})",
                    crate::format::format_count(checked),
                    crate::format::format_rate(rate),
                ));
            });

            if has_new && active.run_mode == RunMode::Live {
                if self.active_tab.get_untracked() == ResultsTab::Vault {
                    self.refresh_vault();
                } else {
                    self.refresh_vault_count_only();
                }
            }
        } else {
            batch(|| {
                self.running.set(false);
                self.status_message.set("Search stopped".to_owned());
            });
        }
    }
}

impl Default for AppController {
    fn default() -> Self {
        Self::new()
    }
}

/// Formats a compact human-readable summary of a [`VanitySpec`] for per-run headers.
fn summarize_vanity_spec(spec: &VanitySpec) -> String {
    let mut parts = Vec::new();

    if !spec.rules.is_empty() {
        let rule_strs: Vec<String> = spec
            .rules
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| {
                let p = if r.prefixes.is_empty() {
                    "*".to_owned()
                } else {
                    r.prefixes.join(",")
                };
                let s = if r.suffixes.is_empty() {
                    "*".to_owned()
                } else {
                    r.suffixes.join(",")
                };
                format!("{p}..{s}")
            })
            .collect();
        if !rule_strs.is_empty() {
            parts.push(rule_strs.join(" OR "));
        }
    }

    if !spec.contains.is_empty() {
        let mode = if spec.contains_mode == ContainsMode::All {
            "all"
        } else {
            "any"
        };
        parts.push(format!("contains({mode}): {}", spec.contains.join(",")));
    }

    let regex_count = spec
        .regex_patterns
        .iter()
        .filter(|s| !s.trim().is_empty())
        .count();
    if regex_count > 0 {
        let cs = if spec.regex_case_sensitive {
            ", EIP-55"
        } else {
            ""
        };
        parts.push(format!(
            "{regex_count} regex ({}{cs})",
            spec.regex_engine.short_label()
        ));
    }

    if spec.case_sensitive_hex {
        parts.push("EIP-55 hex".to_owned());
    }

    if parts.is_empty() {
        "any address".to_owned()
    } else {
        parts.join(" | ")
    }
}

/// Formats current UTC time as `HH:MM:SS UTC` without external date crate dependencies.
fn utc_hms_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day_secs = secs % 86_400;
    let hh = day_secs / 3_600;
    let mm = (day_secs % 3_600) / 60;
    let ss = day_secs % 60;
    format!("{hh:02}:{mm:02}:{ss:02} UTC")
}

/// Parses a user-entered percentage string (such as `"125"`, `" 125% "`, or `"112.5%"`) into a
/// rounded whole percentage.
#[must_use]
pub fn parse_scale_percent_input(raw: &str) -> Option<u16> {
    let trimmed = raw.trim().trim_end_matches('%').trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(int_val) = trimmed.parse::<u16>() {
        return Some(int_val);
    }
    let float_val = trimmed.parse::<f32>().ok()?;
    if !float_val.is_finite() || float_val < 0.0 || float_val > f32::from(u16::MAX) {
        return None;
    }
    Some(float_val.round() as u16)
}

/// Resolves the SQLite vault database path inside NSH's platform application support directory.
#[must_use]
pub fn resolve_vault_path() -> PathBuf {
    nsh_engine::support_dir()
        .map(|base| base.join(APP_ID))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ecclesia_vanity.db")
}
