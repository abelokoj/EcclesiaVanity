//! Adaptive Day/Night selectable application icons (`RT_GROUP_ICON` resources `1..=16`) and live
//! Windows Shell icon hot-swapper.
//!
//! [`AppIconStyle::Monolith`] (`0xC0DE Monolith`) is the default application icon. Every selectable
//! style ships paired Dark and Light artwork (manual selection by default, with an optional
//! Settings toggle to auto-switch with Light/Dark app themes). Changing either the icon style or
//! its active Dark/Light variant instantaneously updates:
//! - In-app brand and picker previews (`data:image/png;base64,...`),
//! - Live Windows title bars, `Alt+Tab`, System Menu, and running Taskbar buttons (`WM_SETICON`
//!   and `SetClassLongPtrW`, clearing any stale `PKEY_AppUserModel_RelaunchIconResource`),
//! - Installed `.ico`, Start Menu `.lnk`, Desktop `.lnk`, **Pinned Taskbar `.lnk`**, and `HKCU`
//!   Uninstall `DisplayIcon` entries using a distinct per-(style, mode) `.ico` path so Windows
//!   Shell refreshes immediately without stale `IconCache` lag or restart.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(any(target_os = "windows", test))]
use std::path::Path;
use std::sync::{
    OnceLock,
    atomic::{AtomicU16, Ordering},
};

use serde::{Deserialize, Serialize};

/// Total number of selectable icon families (each has paired Dark and Light variants).
pub const ICON_STYLE_COUNT: usize = 8;
/// Total embedded `(style, dark_mode)` variants (`8 * 2 = 16`).
pub const ICON_VARIANT_COUNT: usize = ICON_STYLE_COUNT * 2;

const ICON_01_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-01-dark.png");
const ICON_01_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-01-light.png");
const ICON_02_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-02-dark.png");
const ICON_02_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-02-light.png");
const ICON_03_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-03-dark.png");
const ICON_03_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-03-light.png");
const ICON_04_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-04-dark.png");
const ICON_04_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-04-light.png");
const ICON_05_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-05-dark.png");
const ICON_05_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-05-light.png");
const ICON_06_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-06-dark.png");
const ICON_06_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-06-light.png");
const ICON_07_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-07-dark.png");
const ICON_07_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-07-light.png");
const ICON_08_DARK_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-08-dark.png");
const ICON_08_LIGHT_PNG: &[u8] = include_bytes!("../assets/app_icons/app-icon-08-light.png");

const ICON_01_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-01-dark.ico");
const ICON_01_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-01-light.ico");
const ICON_02_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-02-dark.ico");
const ICON_02_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-02-light.ico");
const ICON_03_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-03-dark.ico");
const ICON_03_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-03-light.ico");
const ICON_04_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-04-dark.ico");
const ICON_04_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-04-light.ico");
const ICON_05_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-05-dark.ico");
const ICON_05_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-05-light.ico");
const ICON_06_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-06-dark.ico");
const ICON_06_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-06-light.ico");
const ICON_07_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-07-dark.ico");
const ICON_07_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-07-light.ico");
const ICON_08_DARK_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-08-dark.ico");
const ICON_08_LIGHT_ICO: &[u8] =
    include_bytes!("../../../platforms/windows/Assets/app_icons/app-icon-08-light.ico");

/// Selectable application icon style (each ships paired Dark and Light variants).
///
/// Embedded Windows `RT_GROUP_ICON` resource IDs (`1..=16`) stay synchronized with `build.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppIconStyle {
    /// Default: `0xC0DE Monolith` (`RT_GROUP_ICON` 1 Dark / 2 Light).
    #[default]
    Monolith,
    /// `Ruby Shield` (`RT_GROUP_ICON` 3 Dark / 4 Light).
    RubyShield,
    /// `Ruby 0x000` (`RT_GROUP_ICON` 5 Dark / 6 Light).
    RubyZero,
    /// `Obsidian Citrus` (`RT_GROUP_ICON` 7 Dark / 8 Light).
    ObsidianCitrus,
    /// `Vanity Scanner` (`RT_GROUP_ICON` 9 Dark / 10 Light).
    VanityScanner,
    /// `Hex Bezel Vault` (`RT_GROUP_ICON` 11 Dark / 12 Light).
    HexVault,
    /// `GPU Die 0xC0FFEE` (`RT_GROUP_ICON` 13 Dark / 14 Light).
    GpuDie,
    /// `Sanctum Arch` (`RT_GROUP_ICON` 15 Dark / 16 Light).
    SanctumArch,
}

impl AppIconStyle {
    /// All 8 selectable icon styles in Settings display order (`Monolith` default first).
    pub const ALL: [Self; ICON_STYLE_COUNT] = [
        Self::Monolith,
        Self::RubyShield,
        Self::RubyZero,
        Self::ObsidianCitrus,
        Self::VanityScanner,
        Self::HexVault,
        Self::GpuDie,
        Self::SanctumArch,
    ];

    /// Zero-based slot index (`0..8`).
    #[must_use]
    pub const fn slot_index(self) -> usize {
        match self {
            Self::Monolith => 0,
            Self::RubyShield => 1,
            Self::RubyZero => 2,
            Self::ObsidianCitrus => 3,
            Self::VanityScanner => 4,
            Self::HexVault => 5,
            Self::GpuDie => 6,
            Self::SanctumArch => 7,
        }
    }

    /// Stable two-digit slot code (`"01".."08"`).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Monolith => "01",
            Self::RubyShield => "02",
            Self::RubyZero => "03",
            Self::ObsidianCitrus => "04",
            Self::VanityScanner => "05",
            Self::HexVault => "06",
            Self::GpuDie => "07",
            Self::SanctumArch => "08",
        }
    }

    /// Full human-readable display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Monolith => "0xC0DE Monolith (Default)",
            Self::RubyShield => "Ruby Shield",
            Self::RubyZero => "Ruby Shield 0x000",
            Self::ObsidianCitrus => "Obsidian Citrus",
            Self::VanityScanner => "Vanity Scanner",
            Self::HexVault => "Hex Bezel Vault",
            Self::GpuDie => "GPU Die 0xC0FFEE",
            Self::SanctumArch => "Sanctum Arch",
        }
    }

    /// Concise tile label for the 4x2 Settings picker grid.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Monolith => "0xC0DE",
            Self::RubyShield => "Ruby Shield",
            Self::RubyZero => "Ruby 0x000",
            Self::ObsidianCitrus => "Citrus",
            Self::VanityScanner => "Scanner",
            Self::HexVault => "Hex Vault",
            Self::GpuDie => "GPU Die",
            Self::SanctumArch => "Sanctum",
        }
    }

    /// Embedded Windows `RT_GROUP_ICON` resource identifier (`1..=16`) for `(self, dark_mode)`.
    #[must_use]
    pub const fn resource_id(self, dark_mode: bool) -> u16 {
        let base = (self.slot_index() as u16) * 2 + 1;
        if dark_mode { base } else { base + 1 }
    }

    /// Decodes an embedded `RT_GROUP_ICON` resource identifier (`1..=16`) into `(style, dark_mode)`.
    #[must_use]
    pub const fn from_resource_id(res_id: u16) -> (Self, bool) {
        let clamped = if res_id >= 1 && res_id <= (ICON_VARIANT_COUNT as u16) {
            res_id - 1
        } else {
            0
        };
        let dark_mode = clamped.is_multiple_of(2);
        let style = match clamped / 2 {
            1 => Self::RubyShield,
            2 => Self::RubyZero,
            3 => Self::ObsidianCitrus,
            4 => Self::VanityScanner,
            5 => Self::HexVault,
            6 => Self::GpuDie,
            7 => Self::SanctumArch,
            _ => Self::Monolith,
        };
        (style, dark_mode)
    }

    /// Windows Shell icon index passed to `IShellLinkW::SetIconLocation(exe, index)` when falling
    /// back to embedded executable resources (`0` for primary default, `-<res_id>` otherwise).
    #[must_use]
    pub const fn shortcut_icon_index(self, dark_mode: bool) -> i32 {
        let id = self.resource_id(dark_mode);
        if id == 1 { 0 } else { -(id as i32) }
    }

    /// Embedded 96x96 transparent squircle RGBA PNG bytes for `(self, dark_mode)`.
    #[must_use]
    pub const fn png_bytes(self, dark_mode: bool) -> &'static [u8] {
        match (self, dark_mode) {
            (Self::Monolith, true) => ICON_01_DARK_PNG,
            (Self::Monolith, false) => ICON_01_LIGHT_PNG,
            (Self::RubyShield, true) => ICON_02_DARK_PNG,
            (Self::RubyShield, false) => ICON_02_LIGHT_PNG,
            (Self::RubyZero, true) => ICON_03_DARK_PNG,
            (Self::RubyZero, false) => ICON_03_LIGHT_PNG,
            (Self::ObsidianCitrus, true) => ICON_04_DARK_PNG,
            (Self::ObsidianCitrus, false) => ICON_04_LIGHT_PNG,
            (Self::VanityScanner, true) => ICON_05_DARK_PNG,
            (Self::VanityScanner, false) => ICON_05_LIGHT_PNG,
            (Self::HexVault, true) => ICON_06_DARK_PNG,
            (Self::HexVault, false) => ICON_06_LIGHT_PNG,
            (Self::GpuDie, true) => ICON_07_DARK_PNG,
            (Self::GpuDie, false) => ICON_07_LIGHT_PNG,
            (Self::SanctumArch, true) => ICON_08_DARK_PNG,
            (Self::SanctumArch, false) => ICON_08_LIGHT_PNG,
        }
    }

    /// Cached `data:image/png;base64,...` URI for rendering inside NSH `image(...)` elements.
    #[must_use]
    pub fn data_uri(self, dark_mode: bool) -> String {
        static CACHE: [OnceLock<String>; ICON_VARIANT_COUNT] =
            [const { OnceLock::new() }; ICON_VARIANT_COUNT];
        let slot = usize::from(self.resource_id(dark_mode) - 1);
        CACHE[slot]
            .get_or_init(|| {
                let encoded = encode_base64(self.png_bytes(dark_mode));
                format!("data:image/png;base64,{encoded}")
            })
            .clone()
    }
}

/// Returns the embedded 11-size Windows `.ico` payload for `(style, dark_mode)`.
#[must_use]
pub const fn ico_bytes(style: AppIconStyle, dark_mode: bool) -> &'static [u8] {
    match (style, dark_mode) {
        (AppIconStyle::Monolith, true) => ICON_01_DARK_ICO,
        (AppIconStyle::Monolith, false) => ICON_01_LIGHT_ICO,
        (AppIconStyle::RubyShield, true) => ICON_02_DARK_ICO,
        (AppIconStyle::RubyShield, false) => ICON_02_LIGHT_ICO,
        (AppIconStyle::RubyZero, true) => ICON_03_DARK_ICO,
        (AppIconStyle::RubyZero, false) => ICON_03_LIGHT_ICO,
        (AppIconStyle::ObsidianCitrus, true) => ICON_04_DARK_ICO,
        (AppIconStyle::ObsidianCitrus, false) => ICON_04_LIGHT_ICO,
        (AppIconStyle::VanityScanner, true) => ICON_05_DARK_ICO,
        (AppIconStyle::VanityScanner, false) => ICON_05_LIGHT_ICO,
        (AppIconStyle::HexVault, true) => ICON_06_DARK_ICO,
        (AppIconStyle::HexVault, false) => ICON_06_LIGHT_ICO,
        (AppIconStyle::GpuDie, true) => ICON_07_DARK_ICO,
        (AppIconStyle::GpuDie, false) => ICON_07_LIGHT_ICO,
        (AppIconStyle::SanctumArch, true) => ICON_08_DARK_ICO,
        (AppIconStyle::SanctumArch, false) => ICON_08_LIGHT_ICO,
    }
}

/// Process-wide active `RT_GROUP_ICON` resource ID (`1..=16`, defaulting to `1` = Monolith Dark).
static ACTIVE_RESOURCE_ID: AtomicU16 = AtomicU16::new(1);

/// Returns the currently active `(AppIconStyle, dark_mode)` pair for this process.
#[must_use]
pub fn active_icon_variant() -> (AppIconStyle, bool) {
    AppIconStyle::from_resource_id(ACTIVE_RESOURCE_ID.load(Ordering::Relaxed))
}

/// Records `(style, dark_mode)` as active without invoking OS shell synchronization.
pub fn set_active_icon_quiet(style: AppIconStyle, dark_mode: bool) {
    ACTIVE_RESOURCE_ID.store(style.resource_id(dark_mode), Ordering::Relaxed);
}

/// Re-applies the active `(style, dark_mode)` icon to every open top-level OS window of this process.
pub fn apply_process_window_icons() {
    let (style, dark_mode) = active_icon_variant();
    #[cfg(target_os = "windows")]
    win::apply_to_all_process_windows(style, dark_mode);
    #[cfg(not(target_os = "windows"))]
    let _ = (style, dark_mode);
}

/// Applies `(style, dark_mode)` live across all open process windows and, when
/// `sync_shell_shortcuts` is `true`, asynchronously updates installed `.ico`, Start Menu, Desktop,
/// Pinned Taskbar `.lnk` shortcuts, and `HKCU` Uninstall `DisplayIcon` so changes appear instantly.
pub fn apply_style_os_wide(style: AppIconStyle, dark_mode: bool, sync_shell_shortcuts: bool) {
    set_active_icon_quiet(style, dark_mode);
    #[cfg(target_os = "windows")]
    {
        win::apply_to_all_process_windows(style, dark_mode);
        if sync_shell_shortcuts {
            win::spawn_shell_icon_sync();
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = sync_shell_shortcuts;
}

/// Zero-dependency RFC 4648 standard Base64 encoder for embedded PNG data URIs.
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Compares `target_path`'s trailing filename case-insensitively against `expected_exe_name`.
#[cfg(any(target_os = "windows", test))]
fn same_exe_name(target_path: &str, expected_exe_name: &str) -> bool {
    let target_name = target_path.rsplit(['\\', '/']).next().unwrap_or("");
    !target_name.is_empty() && target_name.eq_ignore_ascii_case(expected_exe_name)
}

/// Returns `true` for Inno Setup uninstaller filenames (`unins000.exe`, `unins001.exe`, ...).
#[cfg(any(target_os = "windows", test))]
fn is_inno_uninstaller_name(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    let Some(mid) = lower
        .strip_prefix("unins")
        .and_then(|rest| rest.strip_suffix(".exe"))
    else {
        return false;
    };
    !mid.is_empty() && mid.bytes().all(|b| b.is_ascii_digit())
}

/// Splits a Windows path string into `(parent_dir, file_name)` handling both `\` and `/`.
#[cfg(any(target_os = "windows", test))]
fn split_path_components(path: &str) -> (&str, &str) {
    match path.rfind(['\\', '/']) {
        Some(idx) => (&path[..idx], &path[idx + 1..]),
        None => ("", path),
    }
}

/// Compares two directory paths case-insensitively with normalized separators and trailing slashes.
#[cfg(any(target_os = "windows", test))]
fn same_normalized_dir(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let na = norm(a);
    let nb = norm(b);
    !na.is_empty() && na == nb
}

/// Returns `true` when shortcut `lnk` (pointing to `target_path`) belongs to Ecclesia Vanity or its
/// Inno Setup uninstaller (`unins*.exe`), without ever matching another application's uninstaller.
#[cfg(any(target_os = "windows", test))]
fn matches_app_or_uninstaller_shortcut(lnk: &Path, target_path: &str, exe_path: &Path) -> bool {
    let Some(exe_str) = exe_path.to_str() else {
        return false;
    };
    let (exe_dir, exe_name) = split_path_components(exe_str);
    if exe_name.is_empty() {
        return false;
    }
    if same_exe_name(target_path, exe_name) {
        return true;
    }

    let (target_dir, target_name) = split_path_components(target_path);
    if !is_inno_uninstaller_name(target_name) {
        return false;
    }

    if !exe_dir.is_empty() && same_normalized_dir(target_dir, exe_dir) {
        return true;
    }

    lnk.to_str()
        .map(|s| split_path_components(s).1)
        .is_some_and(|name| name.eq_ignore_ascii_case("Uninstall Ecclesia Vanity.lnk"))
}

/// Formats a Windows icon resource location string (`"{exe_path},{shortcut_icon_index}"`).
#[cfg(any(target_os = "windows", test))]
fn format_icon_resource_location(exe_path: &Path, style: AppIconStyle, dark_mode: bool) -> String {
    format!(
        "{},{}",
        exe_path.display(),
        style.shortcut_icon_index(dark_mode)
    )
}

#[cfg(target_os = "windows")]
mod win {
    use std::{
        ffi::{OsStr, c_void},
        os::windows::ffi::OsStrExt,
        path::{Path, PathBuf},
        ptr::NonNull,
        sync::Mutex,
    };

    use super::{
        AppIconStyle, active_icon_variant, format_icon_resource_location, ico_bytes,
        matches_app_or_uninstaller_shortcut,
    };

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Handle = *mut c_void;
    type Hkey = *mut c_void;
    type Bool = i32;
    type Hresult = i32;

    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x0000_8000;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;
    const GCLP_HICON: i32 = -14;
    const GCLP_HICONSM: i32 = -34;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const ICON_RES_VER: u32 = 0x0003_0000;

    const COINIT_APARTMENTTHREADED: u32 = 0x0000_0002;
    const CLSCTX_INPROC_SERVER: u32 = 0x0000_0001;
    const STGM_READWRITE: u32 = 0x0000_0002;
    const VT_EMPTY: u16 = 0;

    const SHCNE_UPDATEITEM: i32 = 0x0000_2000;
    const SHCNE_UPDATEDIR: i32 = 0x0000_1000;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;
    const SHCNF_PATHW: u32 = 0x0005;
    const SHCNF_FLUSHNOWAIT: u32 = 0x2000;

    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;
    /// Sign-extended `((HKEY)(ULONG_PTR)((LONG)0x80000001))` from `winreg.h`.
    const HKEY_CURRENT_USER_RAW: usize = (0x8000_0001u32 as i32 as isize) as usize;
    /// Sign-extended `((HKEY)(ULONG_PTR)((LONG)0x80000002))` from `winreg.h`.
    const HKEY_LOCAL_MACHINE_RAW: usize = (0x8000_0002u32 as i32 as isize) as usize;

    /// Existing Uninstall `(subkey, value_name)` entries updated when installed via Inno Setup.
    const UNINSTALL_ICON_TARGETS: &[(&str, &str)] = &[(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{8E3C9F12-6D4A-4B87-9C51-2A7F3E91B40D}_is1",
        "DisplayIcon",
    )];

    /// Serializes background `.ico`, `.lnk`, and registry updates across rapid clicks.
    static SHELL_SYNC_LOCK: Mutex<()> = Mutex::new(());
    /// Process-lifetime cache of decoded fallback `HICON` handles (`(res_id, cx, cy, raw_hicon)`).
    static DECODED_HICONS: Mutex<Vec<(u16, i32, i32, usize)>> = Mutex::new(Vec::new());

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct Guid {
        _data1: u32,
        _data2: u16,
        _data3: u16,
        _data4: [u8; 8],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct PropertyKey {
        _fmtid: Guid,
        _pid: u32,
    }

    #[repr(C, align(8))]
    pub(super) struct PropVariant {
        _vt: u16,
        _w_reserved1: u16,
        _w_reserved2: u16,
        _w_reserved3: u16,
        pub(super) _pwsz_val: *const u16,
        _pad: usize,
    }

    static CLSID_SHELL_LINK: Guid = Guid {
        _data1: 0x0002_1401,
        _data2: 0x0000,
        _data3: 0x0000,
        _data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    static IID_I_SHELL_LINK_W: Guid = Guid {
        _data1: 0x0002_14F9,
        _data2: 0x0000,
        _data3: 0x0000,
        _data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    static IID_I_PERSIST_FILE: Guid = Guid {
        _data1: 0x0000_010B,
        _data2: 0x0000,
        _data3: 0x0000,
        _data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    static IID_I_PROPERTY_STORE: Guid = Guid {
        _data1: 0x886D_8EEB,
        _data2: 0x8CF2,
        _data3: 0x4446,
        _data4: [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99],
    };

    static PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE: PropertyKey = PropertyKey {
        _fmtid: Guid {
            _data1: 0x9F4C_2855,
            _data2: 0x9F79,
            _data3: 0x4B39,
            _data4: [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3],
        },
        _pid: 3,
    };

    #[repr(C)]
    struct IPropertyStore {
        vtbl: *const IPropertyStoreVtbl,
    }

    #[repr(C)]
    struct IPropertyStoreVtbl {
        _query_interface: unsafe extern "system" fn(
            *mut IPropertyStore,
            *const Guid,
            *mut *mut c_void,
        ) -> Hresult,
        _add_ref: unsafe extern "system" fn(*mut IPropertyStore) -> u32,
        release: unsafe extern "system" fn(*mut IPropertyStore) -> u32,
        _get_count: unsafe extern "system" fn(*mut IPropertyStore, *mut u32) -> Hresult,
        _get_at: unsafe extern "system" fn(*mut IPropertyStore, u32, *mut PropertyKey) -> Hresult,
        _get_value: unsafe extern "system" fn(
            *mut IPropertyStore,
            *const PropertyKey,
            *mut PropVariant,
        ) -> Hresult,
        set_value: unsafe extern "system" fn(
            *mut IPropertyStore,
            *const PropertyKey,
            *const PropVariant,
        ) -> Hresult,
        commit: unsafe extern "system" fn(*mut IPropertyStore) -> Hresult,
    }

    #[repr(C)]
    struct IShellLinkW {
        vtbl: *const IShellLinkWVtbl,
    }

    #[repr(C)]
    struct IShellLinkWVtbl {
        query_interface:
            unsafe extern "system" fn(*mut IShellLinkW, *const Guid, *mut *mut c_void) -> Hresult,
        _add_ref: unsafe extern "system" fn(*mut IShellLinkW) -> u32,
        release: unsafe extern "system" fn(*mut IShellLinkW) -> u32,
        get_path:
            unsafe extern "system" fn(*mut IShellLinkW, *mut u16, i32, *mut c_void, u32) -> Hresult,
        _get_id_list: unsafe extern "system" fn(*mut IShellLinkW, *mut *mut c_void) -> Hresult,
        _set_id_list: unsafe extern "system" fn(*mut IShellLinkW, *const c_void) -> Hresult,
        _get_description: unsafe extern "system" fn(*mut IShellLinkW, *mut u16, i32) -> Hresult,
        _set_description: unsafe extern "system" fn(*mut IShellLinkW, *const u16) -> Hresult,
        _get_working_directory:
            unsafe extern "system" fn(*mut IShellLinkW, *mut u16, i32) -> Hresult,
        _set_working_directory: unsafe extern "system" fn(*mut IShellLinkW, *const u16) -> Hresult,
        _get_arguments: unsafe extern "system" fn(*mut IShellLinkW, *mut u16, i32) -> Hresult,
        _set_arguments: unsafe extern "system" fn(*mut IShellLinkW, *const u16) -> Hresult,
        _get_hotkey: unsafe extern "system" fn(*mut IShellLinkW, *mut u16) -> Hresult,
        _set_hotkey: unsafe extern "system" fn(*mut IShellLinkW, u16) -> Hresult,
        _get_show_cmd: unsafe extern "system" fn(*mut IShellLinkW, *mut i32) -> Hresult,
        _set_show_cmd: unsafe extern "system" fn(*mut IShellLinkW, i32) -> Hresult,
        _get_icon_location:
            unsafe extern "system" fn(*mut IShellLinkW, *mut u16, i32, *mut i32) -> Hresult,
        set_icon_location: unsafe extern "system" fn(*mut IShellLinkW, *const u16, i32) -> Hresult,
        _set_relative_path: unsafe extern "system" fn(*mut IShellLinkW, *const u16, u32) -> Hresult,
        _resolve: unsafe extern "system" fn(*mut IShellLinkW, Hwnd, u32) -> Hresult,
        _set_path: unsafe extern "system" fn(*mut IShellLinkW, *const u16) -> Hresult,
    }

    #[repr(C)]
    struct IPersistFile {
        vtbl: *const IPersistFileVtbl,
    }

    #[repr(C)]
    struct IPersistFileVtbl {
        _query_interface:
            unsafe extern "system" fn(*mut IPersistFile, *const Guid, *mut *mut c_void) -> Hresult,
        _add_ref: unsafe extern "system" fn(*mut IPersistFile) -> u32,
        release: unsafe extern "system" fn(*mut IPersistFile) -> u32,
        _get_class_id: unsafe extern "system" fn(*mut IPersistFile, *mut Guid) -> Hresult,
        _is_dirty: unsafe extern "system" fn(*mut IPersistFile) -> Hresult,
        load: unsafe extern "system" fn(*mut IPersistFile, *const u16, u32) -> Hresult,
        save: unsafe extern "system" fn(*mut IPersistFile, *const u16, Bool) -> Hresult,
        _save_completed: unsafe extern "system" fn(*mut IPersistFile, *const u16) -> Hresult,
        _get_cur_file: unsafe extern "system" fn(*mut IPersistFile, *mut *mut u16) -> Hresult,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> Hinstance;
        fn GetCurrentProcessId() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(
            cb: Option<unsafe extern "system" fn(Hwnd, isize) -> Bool>,
            lparam: isize,
        ) -> Bool;
        fn GetWindowThreadProcessId(hwnd: Hwnd, process_id: *mut u32) -> u32;
        fn GetDpiForWindow(hwnd: Hwnd) -> u32;
        fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
        fn LoadImageW(
            hinst: Hinstance,
            name: *const u16,
            kind: u32,
            cx: i32,
            cy: i32,
            load_flags: u32,
        ) -> Handle;
        fn LookupIconIdFromDirectoryEx(
            presbits: *const u8,
            ficon: Bool,
            cxdesired: i32,
            cydesired: i32,
            flags: u32,
        ) -> i32;
        fn CreateIconFromResourceEx(
            presbits: *const u8,
            dwressize: u32,
            ficon: Bool,
            dwver: u32,
            cxdesired: i32,
            cydesired: i32,
            flags: u32,
        ) -> Handle;
        fn IsWindowVisible(hwnd: Hwnd) -> Bool;
        fn SetWindowPos(
            hwnd: Hwnd,
            hwnd_insert_after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> Bool;
        fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        #[cfg(target_pointer_width = "64")]
        fn SetClassLongPtrW(hwnd: Hwnd, index: i32, new_long: isize) -> usize;
        #[cfg(target_pointer_width = "32")]
        #[link_name = "SetClassLongW"]
        fn SetClassLongPtrW(hwnd: Hwnd, index: i32, new_long: isize) -> usize;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetPropertyStoreForWindow(
            hwnd: Hwnd,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> Hresult;
        fn SHChangeNotify(event_id: i32, flags: u32, item1: *const c_void, item2: *const c_void);
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, co_init: u32) -> Hresult;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> Hresult;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            hkey: Hkey,
            sub_key: *const u16,
            options: u32,
            sam_desired: u32,
            phk_result: *mut Hkey,
        ) -> i32;
        fn RegSetValueExW(
            hkey: Hkey,
            value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegCloseKey(hkey: Hkey) -> i32;
    }

    /// # Safety
    /// Implementors must be `#[repr(C)]` COM interfaces whose `release` delegates to `IUnknown::Release`.
    unsafe trait ComInterface {
        /// # Safety
        /// `this` must be a live, non-null COM interface pointer carrying an owned refcount.
        unsafe fn release(this: *mut Self);
    }

    unsafe impl ComInterface for IPropertyStore {
        unsafe fn release(this: *mut Self) {
            unsafe {
                let _ = ((*(*this).vtbl).release)(this);
            }
        }
    }

    unsafe impl ComInterface for IShellLinkW {
        unsafe fn release(this: *mut Self) {
            unsafe {
                let _ = ((*(*this).vtbl).release)(this);
            }
        }
    }

    unsafe impl ComInterface for IPersistFile {
        unsafe fn release(this: *mut Self) {
            unsafe {
                let _ = ((*(*this).vtbl).release)(this);
            }
        }
    }

    struct ComGuard<T: ComInterface>(NonNull<T>);

    impl<T: ComInterface> ComGuard<T> {
        unsafe fn from_raw(ptr: *mut T) -> Option<Self> {
            NonNull::new(ptr).map(Self)
        }

        fn as_ptr(&self) -> *mut T {
            self.0.as_ptr()
        }
    }

    impl<T: ComInterface> Drop for ComGuard<T> {
        fn drop(&mut self) {
            unsafe {
                T::release(self.0.as_ptr());
            }
        }
    }

    struct ComApartmentGuard {
        should_uninit: bool,
    }

    impl ComApartmentGuard {
        fn init() -> Self {
            let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
            Self {
                should_uninit: hr >= 0,
            }
        }
    }

    impl Drop for ComApartmentGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    struct RegKeyGuard(Hkey);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = RegCloseKey(self.0);
                }
            }
        }
    }

    struct EnumCtx {
        pid: u32,
        hinst: Hinstance,
        style: AppIconStyle,
        dark_mode: bool,
    }

    fn wide_nul(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn hkey_current_user() -> Hkey {
        std::ptr::without_provenance_mut(HKEY_CURRENT_USER_RAW)
    }

    fn hkey_local_machine() -> Hkey {
        std::ptr::without_provenance_mut(HKEY_LOCAL_MACHINE_RAW)
    }

    pub(super) fn resolve_hicon(
        hinst: Hinstance,
        style: AppIconStyle,
        dark_mode: bool,
        cx: i32,
        cy: i32,
    ) -> Handle {
        let res_id = style.resource_id(dark_mode);
        let resource_ordinal = std::ptr::without_provenance::<u16>(usize::from(res_id));
        if !hinst.is_null() {
            let shared =
                unsafe { LoadImageW(hinst, resource_ordinal, IMAGE_ICON, cx, cy, LR_SHARED) };
            if !shared.is_null() {
                return shared;
            }
        }

        if let Ok(cache) = DECODED_HICONS.lock()
            && let Some(&(_, _, _, raw)) = cache
                .iter()
                .find(|&&(id, w, h, _)| id == res_id && w == cx && h == cy)
        {
            return std::ptr::without_provenance_mut(raw);
        }

        let ico = ico_bytes(style, dark_mode);
        if ico.len() < 22 {
            return std::ptr::null_mut();
        }
        let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
        if ico.len() < 6 + count * 16 {
            return std::ptr::null_mut();
        }
        let mut best_entry: Option<(i32, usize, usize)> = None;
        for idx in 0..count {
            let base = 6 + idx * 16;
            let raw_w = ico[base];
            let side = if raw_w == 0 { 256 } else { i32::from(raw_w) };
            let size =
                u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]])
                    as usize;
            let offset = u32::from_le_bytes([
                ico[base + 12],
                ico[base + 13],
                ico[base + 14],
                ico[base + 15],
            ]) as usize;
            if size == 0 || offset.saturating_add(size) > ico.len() {
                continue;
            }
            let replace = match best_entry {
                None => true,
                Some((best_side, _, _)) => {
                    if best_side < cx && side > best_side {
                        true
                    } else {
                        side >= cx && best_side >= cx && side < best_side
                    }
                }
            };
            if replace {
                best_entry = Some((side, offset, size));
            }
        }

        let created = if let Some((_, offset, size)) = best_entry
            && let Ok(size_u32) = u32::try_from(size)
        {
            unsafe {
                let h = CreateIconFromResourceEx(
                    ico.as_ptr().add(offset),
                    size_u32,
                    1,
                    ICON_RES_VER,
                    cx,
                    cy,
                    0,
                );
                if !h.is_null() {
                    h
                } else {
                    let dir_off = LookupIconIdFromDirectoryEx(ico.as_ptr(), 1, cx, cy, 0);
                    if dir_off > 0 && (dir_off as usize) < ico.len() {
                        let rem = ico.len() - (dir_off as usize);
                        CreateIconFromResourceEx(
                            ico.as_ptr().add(dir_off as usize),
                            u32::try_from(rem).unwrap_or(0),
                            1,
                            ICON_RES_VER,
                            cx,
                            cy,
                            0,
                        )
                    } else {
                        std::ptr::null_mut()
                    }
                }
            }
        } else {
            std::ptr::null_mut()
        };

        if !created.is_null()
            && let Ok(mut cache) = DECODED_HICONS.lock()
        {
            cache.push((res_id, cx, cy, created as usize));
        }
        created
    }

    pub(super) fn apply_to_all_process_windows(style: AppIconStyle, dark_mode: bool) {
        let (hinst, pid) = unsafe { (GetModuleHandleW(std::ptr::null()), GetCurrentProcessId()) };
        let mut ctx = EnumCtx {
            pid,
            hinst,
            style,
            dark_mode,
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), (&raw mut ctx) as isize);
        }
    }

    unsafe extern "system" fn enum_proc(hwnd: Hwnd, lparam: isize) -> Bool {
        if lparam == 0 {
            return 0;
        }
        let ctx = unsafe { &*(lparam as *const EnumCtx) };
        let mut win_pid: u32 = 0;
        unsafe {
            let _ = GetWindowThreadProcessId(hwnd, &raw mut win_pid);
        }
        if win_pid == ctx.pid {
            apply_to_hwnd(hwnd, ctx.hinst, ctx.style, ctx.dark_mode);
        }
        1
    }

    fn apply_to_hwnd(hwnd: Hwnd, hinst: Hinstance, style: AppIconStyle, dark_mode: bool) {
        clear_window_relaunch_icon_override(hwnd);

        let raw_dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi = if raw_dpi == 0 { 96 } else { raw_dpi };

        let (big_cx, big_cy, sm_cx, sm_cy) = unsafe {
            (
                GetSystemMetricsForDpi(SM_CXICON, dpi).max(16),
                GetSystemMetricsForDpi(SM_CYICON, dpi).max(16),
                GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16),
                GetSystemMetricsForDpi(SM_CYSMICON, dpi).max(16),
            )
        };

        let hicon_big = resolve_hicon(hinst, style, dark_mode, big_cx, big_cy);
        let hicon_small = resolve_hicon(hinst, style, dark_mode, sm_cx, sm_cy);

        if !hicon_small.is_null() {
            unsafe {
                let _ = SetClassLongPtrW(hwnd, GCLP_HICONSM, hicon_small as isize);
                let _ = SendMessageW(hwnd, WM_SETICON, ICON_SMALL, hicon_small as isize);
            }
        }
        if !hicon_big.is_null() {
            unsafe {
                let _ = SetClassLongPtrW(hwnd, GCLP_HICON, hicon_big as isize);
                let _ = SendMessageW(hwnd, WM_SETICON, ICON_BIG, hicon_big as isize);
            }
        }

        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                let _ = SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    fn clear_window_relaunch_icon_override(hwnd: Hwnd) {
        let mut raw_store: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            SHGetPropertyStoreForWindow(hwnd, &raw const IID_I_PROPERTY_STORE, &raw mut raw_store)
        };
        if hr < 0 {
            return;
        }
        let Some(store_guard) = (unsafe { ComGuard::from_raw(raw_store.cast::<IPropertyStore>()) })
        else {
            return;
        };
        let empty_propvar = PropVariant {
            _vt: VT_EMPTY,
            _w_reserved1: 0,
            _w_reserved2: 0,
            _w_reserved3: 0,
            _pwsz_val: std::ptr::null(),
            _pad: 0,
        };
        let store = store_guard.as_ptr();
        unsafe {
            let set_hr = ((*(*store).vtbl).set_value)(
                store,
                &raw const PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE,
                &raw const empty_propvar,
            );
            if set_hr >= 0 {
                let _ = ((*(*store).vtbl).commit)(store);
            }
        }
    }

    pub(super) fn spawn_shell_icon_sync() {
        if cfg!(test) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("app-icon-shell-sync".to_owned())
            .spawn(move || {
                let _guard = SHELL_SYNC_LOCK
                    .lock()
                    .expect("app icon shell sync mutex poisoned");
                let (style, dark_mode) = active_icon_variant();
                sync_shell_artifacts(style, dark_mode);
            });
    }

    /// Materializes a distinct `.ico` file per `(style, dark_mode)` under
    /// `%LOCALAPPDATA%\EcclesiaVanity\icons\` so Windows Start Menu, Desktop, and Pinned Taskbar
    /// shortcuts bypass path-keyed `IconCache` entries immediately without restarting Explorer.
    fn materialize_user_local_style_ico(style: AppIconStyle, dark_mode: bool) -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)?;
        let icons_dir = base.join("EcclesiaVanity").join("icons");
        std::fs::create_dir_all(&icons_dir).ok()?;
        let mode_tag = if dark_mode { "dark" } else { "light" };
        let ico_file = icons_dir.join(format!("vanity-icon-{}-{mode_tag}.ico", style.id()));
        let expected = ico_bytes(style, dark_mode);
        let already_matches = std::fs::metadata(&ico_file)
            .map(|m| m.len() == expected.len() as u64)
            .unwrap_or(false);
        if !already_matches {
            let tmp = icons_dir.join(format!("vanity-icon-{}-{mode_tag}.ico.tmp", style.id()));
            std::fs::write(&tmp, expected).ok()?;
            if std::fs::rename(&tmp, &ico_file).is_err() {
                let _ = std::fs::copy(&tmp, &ico_file);
                let _ = std::fs::remove_file(&tmp);
            }
        }
        ico_file.is_file().then_some(ico_file)
    }

    fn sync_shell_artifacts(style: AppIconStyle, dark_mode: bool) {
        let Ok(exe_path) = std::env::current_exe() else {
            return;
        };
        let distinct_ico = materialize_user_local_style_ico(style, dark_mode);
        sync_installed_ico_file(&exe_path, style, dark_mode);

        let _com = ComApartmentGuard::init();
        sync_shell_shortcuts(&exe_path, distinct_ico.as_deref(), style, dark_mode);
        sync_existing_uninstall_registry_icons(
            &exe_path,
            distinct_ico.as_deref(),
            style,
            dark_mode,
        );

        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED,
                SHCNF_IDLIST | SHCNF_FLUSHNOWAIT,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }

    fn sync_installed_ico_file(exe_path: &Path, style: AppIconStyle, dark_mode: bool) {
        let Some(exe_dir) = exe_path.parent() else {
            return;
        };
        let ico_path = exe_dir.join("ecclesia-vanity.ico");
        if !ico_path.is_file() {
            return;
        }
        let tmp_path = exe_dir.join("ecclesia-vanity.ico.tmp");
        if std::fs::write(&tmp_path, ico_bytes(style, dark_mode)).is_err() {
            let _ = std::fs::remove_file(&tmp_path);
            return;
        }
        let replaced = if std::fs::rename(&tmp_path, &ico_path).is_ok() {
            true
        } else {
            let copied = std::fs::copy(&tmp_path, &ico_path).is_ok();
            let _ = std::fs::remove_file(&tmp_path);
            copied
        };
        if replaced {
            let ico_w = wide_nul(ico_path.as_os_str());
            unsafe {
                SHChangeNotify(
                    SHCNE_UPDATEITEM,
                    SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                    ico_w.as_ptr().cast::<c_void>(),
                    std::ptr::null(),
                );
            }
        }
    }

    fn collect_lnk_files(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_file() {
                if path
                    .extension()
                    .and_then(OsStr::to_str)
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                {
                    out.push(path);
                }
            } else if depth > 0 && file_type.is_dir() {
                collect_lnk_files(&path, depth - 1, out);
            }
        }
    }

    fn shortcut_candidates() -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let base = PathBuf::from(appdata);
            collect_lnk_files(
                &base.join(r"Microsoft\Windows\Start Menu\Programs"),
                3,
                &mut out,
            );
            collect_lnk_files(
                &base.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"),
                1,
                &mut out,
            );
            collect_lnk_files(
                &base.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\StartMenu"),
                1,
                &mut out,
            );
            collect_lnk_files(
                &base.join(
                    r"Microsoft\Internet Explorer\Quick Launch\User Pinned\ImplicitAppShortcuts",
                ),
                2,
                &mut out,
            );
        }
        if let Some(program_data) = std::env::var_os("PROGRAMDATA") {
            collect_lnk_files(
                &PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs"),
                3,
                &mut out,
            );
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            collect_lnk_files(&PathBuf::from(profile).join("Desktop"), 0, &mut out);
        }
        out
    }

    fn sync_shell_shortcuts(
        exe_path: &Path,
        distinct_ico: Option<&Path>,
        style: AppIconStyle,
        dark_mode: bool,
    ) {
        let (icon_target_w, icon_index) = match distinct_ico {
            Some(ico_path) => (wide_nul(ico_path.as_os_str()), 0),
            None => (
                wide_nul(exe_path.as_os_str()),
                style.shortcut_icon_index(dark_mode),
            ),
        };
        for lnk in shortcut_candidates() {
            update_one_shortcut(&lnk, exe_path, &icon_target_w, icon_index);
        }
    }

    fn update_one_shortcut(lnk: &Path, exe_path: &Path, icon_w: &[u16], icon_index: i32) {
        let mut raw_link: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            CoCreateInstance(
                &raw const CLSID_SHELL_LINK,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &raw const IID_I_SHELL_LINK_W,
                &raw mut raw_link,
            )
        };
        if hr < 0 {
            return;
        }
        let Some(link_guard) = (unsafe { ComGuard::from_raw(raw_link.cast::<IShellLinkW>()) })
        else {
            return;
        };
        let link = link_guard.as_ptr();

        let mut raw_persist: *mut c_void = std::ptr::null_mut();
        let qi_hr = unsafe {
            ((*(*link).vtbl).query_interface)(
                link,
                &raw const IID_I_PERSIST_FILE,
                &raw mut raw_persist,
            )
        };
        if qi_hr < 0 {
            return;
        }
        let Some(persist_guard) =
            (unsafe { ComGuard::from_raw(raw_persist.cast::<IPersistFile>()) })
        else {
            return;
        };
        let persist = persist_guard.as_ptr();

        let lnk_w = wide_nul(lnk.as_os_str());
        let load_hr = unsafe { ((*(*persist).vtbl).load)(persist, lnk_w.as_ptr(), STGM_READWRITE) };
        if load_hr < 0 {
            return;
        }

        let mut target_buf = [0u16; 1024];
        let path_hr = unsafe {
            ((*(*link).vtbl).get_path)(
                link,
                target_buf.as_mut_ptr(),
                i32::try_from(target_buf.len()).unwrap_or(1024),
                std::ptr::null_mut(),
                0,
            )
        };
        if path_hr < 0 {
            return;
        }
        let end = target_buf
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(target_buf.len());
        let target = String::from_utf16_lossy(&target_buf[..end]);
        if !matches_app_or_uninstaller_shortcut(lnk, &target, exe_path) {
            return;
        }

        let saved = unsafe {
            let icon_hr = ((*(*link).vtbl).set_icon_location)(link, icon_w.as_ptr(), icon_index);
            icon_hr >= 0 && ((*(*persist).vtbl).save)(persist, std::ptr::null(), 1) >= 0
        };
        if saved {
            unsafe {
                SHChangeNotify(
                    SHCNE_UPDATEITEM,
                    SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                    lnk_w.as_ptr().cast::<c_void>(),
                    std::ptr::null(),
                );
                if let Some(parent) = lnk.parent() {
                    let parent_w = wide_nul(parent.as_os_str());
                    SHChangeNotify(
                        SHCNE_UPDATEDIR,
                        SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                        parent_w.as_ptr().cast::<c_void>(),
                        std::ptr::null(),
                    );
                }
            }
        }
    }

    fn sync_existing_uninstall_registry_icons(
        exe_path: &Path,
        distinct_ico: Option<&Path>,
        style: AppIconStyle,
        dark_mode: bool,
    ) {
        let location = match distinct_ico {
            Some(ico_path) => format!("{},0", ico_path.display()),
            None => format_icon_resource_location(exe_path, style, dark_mode),
        };
        let data_w = wide_nul(OsStr::new(&location));
        let Some(cb_data) =
            u32::try_from(data_w.len().saturating_mul(std::mem::size_of::<u16>())).ok()
        else {
            return;
        };

        for root_key in [hkey_current_user(), hkey_local_machine()] {
            for &(subkey, value_name) in UNINSTALL_ICON_TARGETS {
                let subkey_w = wide_nul(OsStr::new(subkey));
                let mut raw_key: Hkey = std::ptr::null_mut();
                let open_status = unsafe {
                    RegOpenKeyExW(
                        root_key,
                        subkey_w.as_ptr(),
                        0,
                        KEY_SET_VALUE,
                        &raw mut raw_key,
                    )
                };
                if open_status != ERROR_SUCCESS || raw_key.is_null() {
                    continue;
                }
                let key_guard = RegKeyGuard(raw_key);
                let value_w = wide_nul(OsStr::new(value_name));
                let value_ptr = if value_name.is_empty() {
                    std::ptr::null()
                } else {
                    value_w.as_ptr()
                };
                unsafe {
                    let _ = RegSetValueExW(
                        key_guard.0,
                        value_ptr,
                        0,
                        REG_SZ,
                        data_w.as_ptr().cast::<u8>(),
                        cb_data,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn base64_encoder_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(b"\x89PNG\r\n\x1a\n"), "iVBORw0KGgo=");
    }

    #[test]
    fn all_sixteen_icon_variants_round_trip_and_embed_valid_png_and_ico_payloads() {
        assert_eq!(AppIconStyle::default(), AppIconStyle::Monolith);
        assert_eq!(AppIconStyle::ALL.len(), ICON_STYLE_COUNT);

        let mut seen_uris = HashSet::new();
        let mut seen_icos = HashSet::new();

        for style in AppIconStyle::ALL {
            for dark_mode in [true, false] {
                let res_id = style.resource_id(dark_mode);
                assert!((1..=16).contains(&res_id));
                assert_eq!(AppIconStyle::from_resource_id(res_id), (style, dark_mode));

                let png = style.png_bytes(dark_mode);
                assert!(
                    png.starts_with(b"\x89PNG\r\n\x1a\n"),
                    "PNG bytes invalid for ({style:?}, dark={dark_mode})"
                );
                let uri = style.data_uri(dark_mode);
                assert!(uri.starts_with("data:image/png;base64,"));
                assert!(seen_uris.insert(uri), "duplicate PNG data URI");

                let ico = ico_bytes(style, dark_mode);
                assert!(ico.len() >= 6 && ico[..4] == [0, 0, 1, 0]);
                let count = u16::from_le_bytes([ico[4], ico[5]]);
                assert_eq!(count, 11, "must embed all 11 Windows DPI sizes");

                let mut sizes = Vec::with_capacity(usize::from(count));
                for idx in 0..usize::from(count) {
                    let base = 6 + idx * 16;
                    let side = if ico[base] == 0 {
                        256u16
                    } else {
                        u16::from(ico[base])
                    };
                    let size = u32::from_le_bytes([
                        ico[base + 8],
                        ico[base + 9],
                        ico[base + 10],
                        ico[base + 11],
                    ]) as usize;
                    let offset = u32::from_le_bytes([
                        ico[base + 12],
                        ico[base + 13],
                        ico[base + 14],
                        ico[base + 15],
                    ]) as usize;
                    let frame = &ico[offset..offset + size];
                    if side <= 64 {
                        assert_eq!(
                            u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]),
                            40,
                            "{side}px frame must be a 32-bit BITMAPINFOHEADER DIB"
                        );
                        assert_eq!(u16::from_le_bytes([frame[14], frame[15]]), 32);
                    } else {
                        assert!(frame.starts_with(b"\x89PNG\r\n\x1a\n"));
                    }
                    sizes.push(side);
                }
                for req in [16u16, 20, 24, 28, 32, 40, 48, 56, 64, 128, 256] {
                    assert!(sizes.contains(&req), "missing {req}px frame");
                }
                assert!(seen_icos.insert(ico), "duplicate ICO payload");
            }
        }
        assert_eq!(seen_uris.len(), ICON_VARIANT_COUNT);
        assert_eq!(seen_icos.len(), ICON_VARIANT_COUNT);
    }

    #[test]
    fn exe_name_matching_and_resource_locations_are_exact() {
        assert!(same_exe_name(
            r"D:\Apps\Ecclesia Vanity\ecclesia-vanity.exe",
            "ecclesia-vanity.exe"
        ));
        assert!(same_exe_name(
            "D:/Apps/ECCLESIA-VANITY.EXE",
            "ecclesia-vanity.exe"
        ));
        assert!(!same_exe_name(
            r"D:\Apps\bin\ecclesia-vanity-cli.exe",
            "ecclesia-vanity.exe"
        ));

        let exe = Path::new(r"D:\Program Files\Ecclesia Vanity\ecclesia-vanity.exe");
        assert_eq!(
            format_icon_resource_location(exe, AppIconStyle::Monolith, true),
            r"D:\Program Files\Ecclesia Vanity\ecclesia-vanity.exe,0"
        );
        assert_eq!(
            format_icon_resource_location(exe, AppIconStyle::Monolith, false),
            r"D:\Program Files\Ecclesia Vanity\ecclesia-vanity.exe,-2"
        );
        assert_eq!(
            format_icon_resource_location(exe, AppIconStyle::RubyShield, true),
            r"D:\Program Files\Ecclesia Vanity\ecclesia-vanity.exe,-3"
        );

        // Uninstaller shortcuts in the same install directory or named Uninstall Ecclesia Vanity.lnk
        // match cleanly while unrelated applications' Inno Setup uninstallers are strictly ignored.
        let unins_lnk = Path::new(r"D:\StartMenu\Ecclesia Vanity\Uninstall Ecclesia Vanity.lnk");
        let other_lnk = Path::new(r"D:\StartMenu\Other App\Uninstall Other App.lnk");
        assert!(matches_app_or_uninstaller_shortcut(
            unins_lnk,
            r"D:\Program Files\Ecclesia Vanity\unins000.exe",
            exe
        ));
        assert!(matches_app_or_uninstaller_shortcut(
            Path::new(r"D:\StartMenu\CustomUninstall.lnk"),
            r"d:/Program Files/Ecclesia Vanity/UNINS001.EXE",
            exe
        ));
        assert!(matches_app_or_uninstaller_shortcut(
            unins_lnk,
            r"D:\AltInstall\Ecclesia Vanity\unins000.exe",
            exe
        ));
        assert!(!matches_app_or_uninstaller_shortcut(
            other_lnk,
            r"D:\Program Files\Other App\unins000.exe",
            exe
        ));
        assert!(!matches_app_or_uninstaller_shortcut(
            unins_lnk,
            r"D:\Program Files\Ecclesia Vanity\bin\ecclesia-vanity-cli.exe",
            exe
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win32_com_abi_layouts_and_all_sixteen_hicons_resolve_cleanly() {
        assert_eq!(std::mem::size_of::<win::Guid>(), 16);
        assert_eq!(std::mem::size_of::<win::PropertyKey>(), 20);
        assert_eq!(std::mem::align_of::<win::PropVariant>(), 8);
        assert_eq!(std::mem::offset_of!(win::PropVariant, _pwsz_val), 8);
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<win::PropVariant>(), 24);

        for side in [16, 24, 32, 48] {
            let mut seen = HashSet::new();
            for style in AppIconStyle::ALL {
                for dark_mode in [true, false] {
                    let hicon =
                        win::resolve_hicon(std::ptr::null_mut(), style, dark_mode, side, side);
                    assert!(
                        !hicon.is_null(),
                        "resolve_hicon({side}x{side}) returned null for ({style:?}, dark={dark_mode})"
                    );
                    assert!(seen.insert(hicon as usize));
                }
            }
        }
    }
}
