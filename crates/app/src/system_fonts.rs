//! Cross-platform installed system font discovery and safe CSS font-family formatting
//! for displaying Ethereum vanity addresses.

use std::{collections::BTreeMap, sync::LazyLock};

use nsh_core::prelude::SharedString;

/// Sentinel value representing the default platform monospace stack (`ui-monospace, monospace`).
pub const SYSTEM_DEFAULT_FONT_ID: &str = "";

/// Default fallback font stack used when no custom system font is selected (and appended as a
/// graceful glyph fallback after any user-selected system font).
pub const DEFAULT_MONO_STACK: &str = "ui-monospace, monospace";

/// Maximum accepted character length for a persisted font family name.
pub const MAX_FONT_FAMILY_LEN: usize = 128;

/// One installed OS font family available for rendering Ethereum addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFontEntry {
    /// Canonical family name passed to NSH's native text engine (`DirectWrite` / `CoreText` / `Pango`).
    pub family: String,
    /// `true` when the font is fixed-width / monospaced (recommended for EIP-55 address scanning).
    pub monospaced: bool,
}

static CACHED_SYSTEM_FONTS: LazyLock<Vec<SystemFontEntry>> = LazyLock::new(scan_system_fonts);

/// Returns the cached list of installed OS fonts (monospace first, then proportional, sorted A-Z).
#[must_use]
pub fn cached_system_fonts() -> Vec<SystemFontEntry> {
    CACHED_SYSTEM_FONTS.clone()
}

/// Scans the host operating system's installed font directories freshly (Windows, macOS, Linux,
/// Android, and iOS), deduplicates families case-insensitively, filters hidden system-internal
/// `@`/`.` faces, and orders monospace fonts before proportional fonts.
#[must_use]
pub fn scan_system_fonts() -> Vec<SystemFontEntry> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    // `fontdb` does not auto-scan mobile system font paths; mirror NSH's SVG loader paths.
    #[cfg(target_os = "android")]
    db.load_fonts_dir("/system/fonts");
    #[cfg(target_os = "ios")]
    {
        db.load_fonts_dir("/System/Library/Fonts");
        db.load_fonts_dir("/Library/Fonts");
    }

    let mut by_key: BTreeMap<String, SystemFontEntry> = BTreeMap::new();
    for face in db.faces() {
        let preferred = face
            .families
            .iter()
            .find(|(_, lang)| *lang == fontdb::Language::English_UnitedStates)
            .or_else(|| face.families.first());
        let Some((raw_name, _)) = preferred else {
            continue;
        };
        let cleaned = sanitize_family_name(raw_name);
        if is_hidden_system_family(&cleaned) {
            continue;
        }
        let is_mono = face.monospaced || name_looks_monospace(&cleaned);
        let key = cleaned.to_ascii_lowercase();
        by_key
            .entry(key)
            .and_modify(|entry| {
                entry.monospaced |= is_mono;
            })
            .or_insert(SystemFontEntry {
                family: cleaned,
                monospaced: is_mono,
            });
    }

    let mut fonts: Vec<SystemFontEntry> = by_key.into_values().collect();
    fonts.sort_by(|a, b| {
        b.monospaced.cmp(&a.monospaced).then_with(|| {
            a.family
                .to_ascii_lowercase()
                .cmp(&b.family.to_ascii_lowercase())
        })
    });
    fonts
}

/// Normalizes a user-selected or persisted address font family name.
///
/// Empty strings or generic default sentinels resolve to [`SYSTEM_DEFAULT_FONT_ID`] (`""`).
#[must_use]
pub fn normalize_address_font(raw: &str) -> String {
    let cleaned = sanitize_family_name(raw);
    if cleaned.is_empty()
        || cleaned.eq_ignore_ascii_case("default")
        || cleaned.eq_ignore_ascii_case("system default")
        || cleaned.eq_ignore_ascii_case("system default (monospace)")
        || cleaned.eq_ignore_ascii_case("ui-monospace")
        || cleaned.eq_ignore_ascii_case(DEFAULT_MONO_STACK)
    {
        return String::new();
    }
    cleaned
}

/// Formats a CSS `font-family` stack for NSH's [`Styled::font_family`] with safe quoting and a
/// monospace fallback (`"<family>", ui-monospace, monospace`).
#[must_use]
pub fn address_font_css_stack(family: &str) -> SharedString {
    let norm = normalize_address_font(family);
    if norm.is_empty() {
        return SharedString::from(DEFAULT_MONO_STACK);
    }
    let escaped = norm.replace('\\', "\\\\").replace('"', "\\\"");
    let raw_stack = format!("\"{escaped}\", {DEFAULT_MONO_STACK}");
    SharedString::from(nsh_core::css_font_families(&raw_stack))
}

/// Concise human label for the currently active address font (`"System Default"` or family name).
#[must_use]
pub fn display_font_label(family: &str) -> String {
    let norm = normalize_address_font(family);
    if norm.is_empty() {
        "System Default (Monospace)".to_owned()
    } else {
        norm
    }
}

fn sanitize_family_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_FONT_FAMILY_LEN)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn is_hidden_system_family(name: &str) -> bool {
    name.is_empty() || name.starts_with('.') || name.starts_with('@')
}

fn name_looks_monospace(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == "hack" || lower.starts_with("hack ") || lower == "terminal" {
        return true;
    }
    const HINTS: &[&str] = &[
        "mono",
        "console",
        "consolas",
        "courier",
        "menlo",
        "monaco",
        "fira code",
        "cascadia",
        "source code",
        "inconsolata",
        "iosevka",
        "fixedsys",
        "pragmatapro",
        "anonymous pro",
        "ocr-a",
        "ocr-b",
        "ocr a",
        "ocr b",
        "lucida console",
    ];
    HINTS.iter().any(|hint| lower.contains(hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_formats_css_font_stacks_safely() {
        assert_eq!(normalize_address_font(""), "");
        assert_eq!(normalize_address_font("  System Default  "), "");
        assert_eq!(normalize_address_font("ui-monospace"), "");
        assert_eq!(normalize_address_font("  Consolas\n\t "), "Consolas");

        assert_eq!(address_font_css_stack("").as_ref(), DEFAULT_MONO_STACK);
        assert_eq!(
            address_font_css_stack("JetBrains Mono").as_ref(),
            "\"JetBrains Mono\", ui-monospace, monospace"
        );
        assert_eq!(
            address_font_css_stack("ACME, \"Mono\" Font").as_ref(),
            "\"ACME, \\\"Mono\\\" Font\", ui-monospace, monospace"
        );
    }

    #[test]
    fn discovers_installed_system_fonts_without_hidden_entries() {
        let fonts = cached_system_fonts();
        assert!(
            !fonts.is_empty(),
            "host OS should report at least one installed font family"
        );
        assert!(
            fonts.iter().all(|f| !f.family.is_empty()
                && !f.family.starts_with('.')
                && !f.family.starts_with('@')),
            "hidden system-private fonts must be excluded"
        );
        // Monospace fonts are always grouped before proportional fonts.
        let mut seen_proportional = false;
        for f in &fonts {
            if !f.monospaced {
                seen_proportional = true;
            } else {
                assert!(
                    !seen_proportional,
                    "monospace font `{}` appeared after proportional fonts",
                    f.family
                );
            }
        }
    }
}
