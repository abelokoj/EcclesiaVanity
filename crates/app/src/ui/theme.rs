//! Multi-theme tactile design system for Ecclesia Vanity (4 Dark + 4 Light curated themes).
//!
//! Provides eight cohesive themes - **Graphite**, **Obsidian**, **Ruby Forge**, and **Quiet Dark**
//! (Dark) plus **Paper**, **Glacier**, **Parchment**, and **Quiet Light** (Light) - with matching
//! NSH CSS tokens, top-to-bottom lighting gradients, specular 1px inner highlights, lifted drop
//! shadows (`Finish`), and native spring motion presets.

use std::sync::atomic::{AtomicU8, AtomicU16, Ordering};

use nsh_base::tokens_of;
use nsh_core::{
    animation::{Curve, EaseMode},
    element::{
        AdaptiveColor, Appearance, BoxShadow, Easing, Rgba, Spring, StyleRefinement, Styled,
        Timing, Tokens, percentage, rgb, rgba,
    },
    geometry::px,
};
use serde::{Deserialize, Serialize};

/// `#rrggbb` at opacity `alpha`.
pub(crate) const fn rgb_a(hex: u32, alpha: f32) -> Rgba {
    rgba(hex << 8 | (alpha * 255.0 + 0.5) as u32)
}

/// Solid color wrapped as an [`AdaptiveColor`] for the active concrete theme.
const fn solid(hex: u32) -> AdaptiveColor {
    let c = rgb(hex).to_hsla();
    AdaptiveColor { light: c, dark: c }
}

/// Translucent solid color wrapped as an [`AdaptiveColor`].
const fn solid_a(hex: u32, alpha: f32) -> AdaptiveColor {
    let c = rgb_a(hex, alpha).to_hsla();
    AdaptiveColor { light: c, dark: c }
}

/// Selectable merged titlebar and top-chrome layout style (switchable live in Settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HeaderStyle {
    /// Design A: Compact 48px single-row merged titlebar with inline GPU pill.
    UnifiedStudio,
    /// Design B: 50px full-height split chrome where sidebar and workspace reach the top edge.
    FullHeightSplit,
    /// Design C: 56px two-line brand chrome with centered status pill and full-height window controls.
    TwoLineBrand,
    /// Design D: Design C's 56px header with slim 32px top-right native window controls (default).
    #[default]
    SlimCaptionBrand,
}

impl HeaderStyle {
    /// All four selectable header styles in Settings display order.
    pub const ALL: [Self; 4] = [
        Self::UnifiedStudio,
        Self::FullHeightSplit,
        Self::TwoLineBrand,
        Self::SlimCaptionBrand,
    ];

    /// Short letter tag shown on layout cards (`Design A`..`Design D`).
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::UnifiedStudio => "Design A",
            Self::FullHeightSplit => "Design B",
            Self::TwoLineBrand => "Design C",
            Self::SlimCaptionBrand => "Design D",
        }
    }

    /// Display name shown on the Settings picker tile and status line.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::UnifiedStudio => "Design A: Unified Studio",
            Self::FullHeightSplit => "Design B: Full-Height Split",
            Self::TwoLineBrand => "Design C: Two-Line Brand",
            Self::SlimCaptionBrand => "Design D: Slim-Caption C",
        }
    }

    /// Concise architectural summary shown under each Settings card.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::UnifiedStudio => "48px single-row bar with inline GPU pill & 2cm drag zone",
            Self::FullHeightSplit => "50px split top bar; sidebar & tabs reach window top edge",
            Self::TwoLineBrand => "56px 2-line brand + centered status pill (56px controls)",
            Self::SlimCaptionBrand => "56px Design C header with slim 32px top-right controls",
        }
    }

    /// Total height of the merged top header bar in points.
    #[must_use]
    pub const fn bar_height(self) -> f32 {
        match self {
            Self::UnifiedStudio => 48.0,
            Self::FullHeightSplit => 50.0,
            Self::TwoLineBrand | Self::SlimCaptionBrand => 56.0,
        }
    }

    /// Height requested for the native OS window caption buttons (`-`, `[]`, `x`) in points.
    #[must_use]
    pub const fn caption_height(self) -> f32 {
        match self {
            Self::UnifiedStudio => 48.0,
            Self::FullHeightSplit => 50.0,
            Self::TwoLineBrand => 56.0,
            Self::SlimCaptionBrand => 32.0,
        }
    }

    /// Scaled height of the merged top header bar accounting for active UI and font scaling.
    #[must_use]
    pub(crate) fn scaled_bar_height(self) -> f32 {
        cs(self.bar_height())
    }

    /// Scaled height for native OS window caption buttons (Design D keeps its slim `32px` cap).
    #[must_use]
    pub(crate) fn scaled_caption_height(self) -> f32 {
        match self {
            Self::SlimCaptionBrand => self.caption_height(),
            _ => self.scaled_bar_height(),
        }
    }
}

/// Selectable desktop application theme (4 Dark themes + 4 Light themes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppTheme {
    /// Deep charcoal graphite with signature vivid citrus accent (default dark).
    #[default]
    Graphite,
    /// Deep midnight navy slate with electric cyan accent (dark #2).
    Obsidian,
    /// Warm obsidian ink with luminous ruby accent (dark #3).
    RubyForge,
    /// Calm neutral charcoal dark palette patterned after Quiet (`quiet.md`) with crisp cobalt blue accent (dark #4).
    QuietDark,
    /// Warm architectural paper with crisp botanical citrus accent (default light).
    Paper,
    /// Cool arctic frost with ocean blue accent (light #2).
    Glacier,
    /// Soft warm linen parchment with burnished copper accent (light #3).
    Parchment,
    /// Calm neutral light palette patterned after Quiet (`quiet.md`): sunken #EFF0F1 ground, pure white cards, and #3A85F7 blue accent (light #4).
    QuietLight,
}

impl AppTheme {
    /// All four built-in dark themes in picker order.
    pub const ALL_DARK: [Self; 4] = [
        Self::Graphite,
        Self::Obsidian,
        Self::RubyForge,
        Self::QuietDark,
    ];

    /// All four built-in light themes in picker order.
    pub const ALL_LIGHT: [Self; 4] = [
        Self::Paper,
        Self::Glacier,
        Self::Parchment,
        Self::QuietLight,
    ];

    /// All eight built-in themes (4 dark followed by 4 light).
    pub const ALL: [Self; 8] = [
        Self::Graphite,
        Self::Obsidian,
        Self::RubyForge,
        Self::QuietDark,
        Self::Paper,
        Self::Glacier,
        Self::Parchment,
        Self::QuietLight,
    ];

    /// Returns `true` for the four dark themes and `false` for the four light themes.
    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(
            self,
            Self::Graphite | Self::Obsidian | Self::RubyForge | Self::QuietDark
        )
    }

    /// Returns the matching NSH [`Appearance`] for OS window chrome and adaptive widgets.
    #[must_use]
    pub const fn appearance(self) -> Appearance {
        if self.is_dark() {
            Appearance::Dark
        } else {
            Appearance::Light
        }
    }

    /// Concise display name shown on theme tiles and status messages.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Obsidian => "Obsidian",
            Self::RubyForge => "Ruby Forge",
            Self::QuietDark => "Quiet Dark",
            Self::Paper => "Paper",
            Self::Glacier => "Glacier",
            Self::Parchment => "Parchment",
            Self::QuietLight => "Quiet Light",
        }
    }

    /// Short tagline shown in hover tooltips.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Graphite => "Charcoal graphite dark studio with vivid citrus highlights",
            Self::Obsidian => "Midnight sapphire dark studio with electric cyan accents",
            Self::RubyForge => "Warm obsidian dark studio with luminous ruby accents",
            Self::QuietDark => {
                "Quiet neutral charcoal (#1C1C1C) with elevated #262626 cards and blue accent"
            }
            Self::Paper => "Warm architectural paper light studio with citrus accents",
            Self::Glacier => "Crisp arctic frost light studio with ocean blue accents",
            Self::Parchment => "Soft warm linen light studio with burnished copper accents",
            Self::QuietLight => {
                "Quiet sunken neutral (#EFF0F1) with pure white cards and #3A85F7 blue accent"
            }
        }
    }

    /// Three representative RGB hex swatches `(background, surface, accent)` for theme preview tiles.
    #[must_use]
    pub const fn preview_swatches(self) -> (u32, u32, u32) {
        let p = self.palette();
        (p.background, p.surface, p.accent)
    }

    const fn to_u8(self) -> u8 {
        match self {
            Self::Graphite => 0,
            Self::Obsidian => 1,
            Self::RubyForge => 2,
            Self::Paper => 3,
            Self::Glacier => 4,
            Self::Parchment => 5,
            Self::QuietDark => 6,
            Self::QuietLight => 7,
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Obsidian,
            2 => Self::RubyForge,
            3 => Self::Paper,
            4 => Self::Glacier,
            5 => Self::Parchment,
            6 => Self::QuietDark,
            7 => Self::QuietLight,
            _ => Self::Graphite,
        }
    }

    /// Returns the full color and finish specification for this theme.
    #[must_use]
    pub(crate) const fn palette(self) -> &'static ThemePalette {
        match self {
            Self::Graphite => &GRAPHITE,
            Self::Obsidian => &OBSIDIAN,
            Self::RubyForge => &RUBY_FORGE,
            Self::QuietDark => &QUIET_DARK,
            Self::Paper => &PAPER,
            Self::Glacier => &GLACIER,
            Self::Parchment => &PARCHMENT,
            Self::QuietLight => &QUIET_LIGHT,
        }
    }

    /// Generates NSH base design [`Tokens`] matching this theme for popovers, dropdowns, and inputs.
    #[must_use]
    pub fn tokens(self) -> Tokens {
        let p = self.palette();
        let vars = format!(
            concat!(
                "{{",
                "\"background\":\"#{bg:06x}\",",
                "\"foreground\":\"#{fg:06x}\",",
                "\"card\":\"#{card:06x}\",",
                "\"card-foreground\":\"#{fg:06x}\",",
                "\"popover\":\"#{pop:06x}\",",
                "\"popover-foreground\":\"#{fg:06x}\",",
                "\"primary\":\"#{pri:06x}\",",
                "\"primary-foreground\":\"#{pri_fg:06x}\",",
                "\"secondary\":\"#{sec:06x}\",",
                "\"secondary-foreground\":\"#{fg:06x}\",",
                "\"muted\":\"#{muted_bg:06x}\",",
                "\"muted-foreground\":\"#{muted_fg:06x}\",",
                "\"accent\":\"#{acc:06x}\",",
                "\"accent-foreground\":\"#{acc_fg:06x}\",",
                "\"destructive\":\"#{danger:06x}\",",
                "\"border\":\"#{border:06x}\",",
                "\"input\":\"#{border:06x}\",",
                "\"ring\":\"#{ring:06x}\"",
                "}}"
            ),
            bg = p.background,
            fg = p.text,
            card = p.surface,
            pop = p.popover,
            pri = p.light,
            pri_fg = p.on_light,
            sec = p.raised,
            muted_bg = p.inset,
            muted_fg = p.muted,
            acc = p.accent_fill,
            acc_fg = p.on_accent,
            danger = p.danger,
            border = p.border,
            ring = p.accent,
        );
        let json = format!(
            "{{\"name\":\"Ecclesia Vanity {}\",\"cssVars\":{{\"theme\":{{\"radius\":\"12px\"}},\"light\":{vars},\"dark\":{vars}}}}}",
            self.label()
        );
        tokens_of(Some(&json)).unwrap_or_default()
    }
}

/// Complete palette definition for one concrete [`AppTheme`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThemePalette {
    pub background: u32,
    pub surface: u32,
    pub popover: u32,
    pub inset: u32,
    pub raised: u32,
    pub border: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub accent_fill: u32,
    pub on_accent: u32,
    pub light: u32,
    pub on_light: u32,
    pub track: u32,
    pub knob: u32,
    pub code: u32,
    pub info: u32,
    pub warn: u32,
    pub danger: u32,
    pub up: u32,
    pub accent_tint: u32,
    pub card_top: u32,
    pub card_bot: u32,
    pub raised_top: u32,
    pub raised_bot: u32,
    pub pill_top: u32,
    pub pill_bot: u32,
    pub light_top: u32,
    pub light_bot: u32,
    pub accent_top: u32,
    pub accent_bot: u32,
    pub danger_top: u32,
    pub danger_bot: u32,
    pub is_dark: bool,
}

const GRAPHITE: ThemePalette = ThemePalette {
    background: 0x101113,
    surface: 0x18191c,
    popover: 0x1e2024,
    inset: 0x0c0d0f,
    raised: 0x24262a,
    border: 0x2c2e33,
    line: 0x24262a,
    text: 0xeceef1,
    muted: 0x8d9198,
    faint: 0x5a5e65,
    accent: 0xc8f26d,
    accent_fill: 0xc8f26d,
    on_accent: 0x13160c,
    light: 0xeef0f2,
    on_light: 0x111214,
    track: 0x24262a,
    knob: 0x8d9198,
    code: 0xd9dde3,
    info: 0x7ea8ff,
    warn: 0xffb547,
    danger: 0xff6170,
    up: 0x45d49a,
    accent_tint: 0xc8f26d,
    card_top: 0x1b1c20,
    card_bot: 0x191a1d,
    raised_top: 0x2b2d32,
    raised_bot: 0x24262a,
    pill_top: 0x2f3136,
    pill_bot: 0x2a2c30,
    light_top: 0xfbfbfc,
    light_bot: 0xe3e5e8,
    accent_top: 0xd6f78a,
    accent_bot: 0xc1ea5c,
    danger_top: 0xff6b79,
    danger_bot: 0xe04958,
    is_dark: true,
};

const OBSIDIAN: ThemePalette = ThemePalette {
    background: 0x090d16,
    surface: 0x111726,
    popover: 0x161f33,
    inset: 0x070a12,
    raised: 0x1b2438,
    border: 0x25324d,
    line: 0x1b253a,
    text: 0xeaf1ff,
    muted: 0x8a9bb8,
    faint: 0x566886,
    accent: 0x38d9e8,
    accent_fill: 0x38d9e8,
    on_accent: 0x061318,
    light: 0xe6f0ff,
    on_light: 0x0b101b,
    track: 0x1b253a,
    knob: 0x8a9bb8,
    code: 0xd3e2ff,
    info: 0x818cf8,
    warn: 0xfbbf24,
    danger: 0xfb7185,
    up: 0x34d399,
    accent_tint: 0x38d9e8,
    card_top: 0x141b2c,
    card_bot: 0x101624,
    raised_top: 0x222d45,
    raised_bot: 0x1a2336,
    pill_top: 0x25314b,
    pill_bot: 0x1d273d,
    light_top: 0xf5f9ff,
    light_bot: 0xdbe6f8,
    accent_top: 0x5ce5f2,
    accent_bot: 0x24c6d6,
    danger_top: 0xff7588,
    danger_bot: 0xe14b61,
    is_dark: true,
};

const RUBY_FORGE: ThemePalette = ThemePalette {
    background: 0x120c0f,
    surface: 0x1b1317,
    popover: 0x24191f,
    inset: 0x0d080a,
    raised: 0x2b1e24,
    border: 0x3c2932,
    line: 0x2c1e25,
    text: 0xf6ecee,
    muted: 0xa88e97,
    faint: 0x6e5660,
    accent: 0xff6b81,
    accent_fill: 0xdc3250,
    on_accent: 0xffffff,
    light: 0xf8eef0,
    on_light: 0x140d10,
    track: 0x2d1f26,
    knob: 0xa88e97,
    code: 0xeedae0,
    info: 0xf5b963,
    warn: 0xffb547,
    danger: 0xff5268,
    up: 0x45d49a,
    accent_tint: 0xff6b81,
    card_top: 0x20161b,
    card_bot: 0x1a1216,
    raised_top: 0x34242b,
    raised_bot: 0x291c22,
    pill_top: 0x38262e,
    pill_bot: 0x2c1e24,
    light_top: 0xfef8f9,
    light_bot: 0xe8dce0,
    accent_top: 0xeb4260,
    accent_bot: 0xc92543,
    danger_top: 0xff6b79,
    danger_bot: 0xe04958,
    is_dark: true,
};

const QUIET_DARK: ThemePalette = ThemePalette {
    // Patterned after Quiet (`s1dashu/quiet-md`): #1c1c1c page ground, #262626 Neutral-800 cards,
    // #2c2c2e raised popovers, #fafafa foreground, #a1a1a1 muted text, and #3a85f7/#5d99f8 blue.
    background: 0x1c1c1c,
    surface: 0x262626,
    popover: 0x2c2c2e,
    inset: 0x171717,
    raised: 0x2f2f2f,
    border: 0x363638,
    line: 0x2f2f31,
    text: 0xfafafa,
    muted: 0xa1a1a1,
    faint: 0x8a8a8e,
    accent: 0x5d99f8,
    accent_fill: 0x3a85f7,
    on_accent: 0xffffff,
    light: 0xe5e5e5,
    on_light: 0x171717,
    track: 0x383838,
    knob: 0xfafafa,
    code: 0xe5e5e5,
    info: 0x5d99f8,
    warn: 0xffb900,
    danger: 0xff6467,
    up: 0x00c950,
    accent_tint: 0x3a85f7,
    card_top: 0x282828,
    card_bot: 0x252525,
    raised_top: 0x333335,
    raised_bot: 0x2c2c2e,
    pill_top: 0x363638,
    pill_bot: 0x2f2f31,
    light_top: 0xf0f0f0,
    light_bot: 0xdcdcdc,
    accent_top: 0x4b92fa,
    accent_bot: 0x2f74e0,
    danger_top: 0xff7073,
    danger_bot: 0xe64d52,
    is_dark: true,
};

const PAPER: ThemePalette = ThemePalette {
    background: 0xf4f4f2,
    surface: 0xffffff,
    popover: 0xffffff,
    inset: 0xf0f0ec,
    raised: 0xfbfbf9,
    border: 0xd8d8d1,
    line: 0xe2e2dc,
    text: 0x16171a,
    muted: 0x5f636a,
    faint: 0x9a9ea4,
    accent: 0x4a840a,
    accent_fill: 0xc8f26d,
    on_accent: 0x13160c,
    light: 0x16171a,
    on_light: 0xffffff,
    track: 0xe2e2dd,
    knob: 0xffffff,
    code: 0x2a2d33,
    info: 0x3d63d1,
    warn: 0xb26a00,
    danger: 0xd43a4a,
    up: 0x138a5a,
    accent_tint: 0x7caa14,
    card_top: 0xffffff,
    card_bot: 0xfdfdfc,
    raised_top: 0xffffff,
    raised_bot: 0xf6f6f2,
    pill_top: 0xffffff,
    pill_bot: 0xf6f6f2,
    light_top: 0x2e3035,
    light_bot: 0x1b1c20,
    accent_top: 0xd6f78a,
    accent_bot: 0xc1ea5c,
    danger_top: 0xe04858,
    danger_bot: 0xc93040,
    is_dark: false,
};

const GLACIER: ThemePalette = ThemePalette {
    background: 0xedf3f8,
    surface: 0xffffff,
    popover: 0xffffff,
    inset: 0xe4edf5,
    raised: 0xf7fbff,
    border: 0xc7d7e6,
    line: 0xd6e2ee,
    text: 0x0f1b2d,
    muted: 0x4d6078,
    faint: 0x8296ae,
    accent: 0x0369a1,
    accent_fill: 0x0284c7,
    on_accent: 0xffffff,
    light: 0x0f1b2d,
    on_light: 0xffffff,
    track: 0xd2dfec,
    knob: 0xffffff,
    code: 0x1c2d42,
    info: 0x4f46e5,
    warn: 0xb45309,
    danger: 0xdc2626,
    up: 0x0f766e,
    accent_tint: 0x0284c7,
    card_top: 0xffffff,
    card_bot: 0xf8fbfe,
    raised_top: 0xffffff,
    raised_bot: 0xeef5fc,
    pill_top: 0xffffff,
    pill_bot: 0xedf5fc,
    light_top: 0x1e2f47,
    light_bot: 0x0f1b2d,
    accent_top: 0x0ea5e9,
    accent_bot: 0x0277b5,
    danger_top: 0xef4444,
    danger_bot: 0xc81e1e,
    is_dark: false,
};

const PARCHMENT: ThemePalette = ThemePalette {
    background: 0xf6f1e7,
    surface: 0xfffdf8,
    popover: 0xfffdf8,
    inset: 0xede6d8,
    raised: 0xfdf9f0,
    border: 0xddd2be,
    line: 0xe7dece,
    text: 0x231a12,
    muted: 0x69594a,
    faint: 0x9c8c7b,
    accent: 0xb45309,
    accent_fill: 0xc2590a,
    on_accent: 0xffffff,
    light: 0x231a12,
    on_light: 0xfffdf8,
    track: 0xdfd5c4,
    knob: 0xfffdf8,
    code: 0x36281c,
    info: 0x2c5aa0,
    warn: 0xb45309,
    danger: 0xc8333f,
    up: 0x1d7a55,
    accent_tint: 0xb45309,
    card_top: 0xfffefb,
    card_bot: 0xfcf8ef,
    raised_top: 0xfffdf9,
    raised_bot: 0xf4ecdd,
    pill_top: 0xfffdf9,
    pill_bot: 0xf4ecdd,
    light_top: 0x382a1e,
    light_bot: 0x231a12,
    accent_top: 0xd46512,
    accent_bot: 0xa84a06,
    danger_top: 0xd94450,
    danger_bot: 0xb82935,
    is_dark: false,
};

const QUIET_LIGHT: ThemePalette = ThemePalette {
    // Patterned after Quiet (`s1dashu/quiet-md`): sunken #eff0f1 window surface, pure white #ffffff
    // cards, #e5e5e5 Neutral-200 borders, #1f2225 text, #737373 muted text, and #3a85f7 blue accent.
    background: 0xeff0f1,
    surface: 0xffffff,
    popover: 0xffffff,
    inset: 0xf5f5f5,
    raised: 0xfafafa,
    border: 0xe5e5e5,
    line: 0xeaebeb,
    text: 0x1f2225,
    muted: 0x5c5f63,
    faint: 0x6b6f75,
    accent: 0x2f74e0,
    accent_fill: 0x3a85f7,
    on_accent: 0xffffff,
    light: 0x171717,
    on_light: 0xfafafa,
    track: 0xe5e5e5,
    knob: 0xffffff,
    code: 0x303335,
    info: 0x3a85f7,
    warn: 0xbb4d00,
    danger: 0xe7000b,
    up: 0x00a63e,
    accent_tint: 0x3a85f7,
    card_top: 0xffffff,
    card_bot: 0xfefefe,
    raised_top: 0xffffff,
    raised_bot: 0xf5f5f5,
    pill_top: 0xffffff,
    pill_bot: 0xf5f5f5,
    light_top: 0x262626,
    light_bot: 0x171717,
    accent_top: 0x4b92fa,
    accent_bot: 0x2f74e0,
    danger_top: 0xef1f2a,
    danger_bot: 0xc9000a,
    is_dark: false,
};

static ACTIVE_THEME: AtomicU8 = AtomicU8::new(0);
static ACTIVE_UI_SCALE_PCT: AtomicU16 = AtomicU16::new(100);
static ACTIVE_FONT_SCALE_PCT: AtomicU16 = AtomicU16::new(100);

/// Returns the currently active [`AppTheme`].
#[must_use]
pub(crate) fn active_theme() -> AppTheme {
    AppTheme::from_u8(ACTIVE_THEME.load(Ordering::Acquire))
}

/// Updates the globally active [`AppTheme`] used by all color roles and finishes.
pub(crate) fn set_active_theme(theme: AppTheme) {
    ACTIVE_THEME.store(theme.to_u8(), Ordering::Release);
}

/// Returns the active overall app UI scale percentage (`70..=200`).
#[must_use]
pub(crate) fn active_ui_scale_percent() -> u16 {
    ACTIVE_UI_SCALE_PCT.load(Ordering::Acquire).clamp(70, 200)
}

/// Returns the active overall app font scale percentage (`70..=200`).
#[must_use]
pub(crate) fn active_font_scale_percent() -> u16 {
    ACTIVE_FONT_SCALE_PCT.load(Ordering::Acquire).clamp(70, 200)
}

/// Updates the globally active UI and font scale percentages (`70..=200`).
pub(crate) fn set_active_scales(ui_percent: u16, font_percent: u16) {
    ACTIVE_UI_SCALE_PCT.store(ui_percent.clamp(70, 200), Ordering::Release);
    ACTIVE_FONT_SCALE_PCT.store(font_percent.clamp(70, 200), Ordering::Release);
}

/// Active overall UI multiplier (`0.70..=2.00`).
#[inline]
#[must_use]
pub(crate) fn ui_scale() -> f32 {
    f32::from(active_ui_scale_percent()) / 100.0
}

/// Active overall font multiplier (`0.70..=2.00`).
#[inline]
#[must_use]
pub(crate) fn font_scale() -> f32 {
    f32::from(active_font_scale_percent()) / 100.0
}

/// Combined effective text percentage (`round(ui_percent * font_percent / 100)`).
#[inline]
#[must_use]
pub(crate) fn effective_text_percent(ui_percent: u16, font_percent: u16) -> u16 {
    ((u32::from(ui_percent) * u32::from(font_percent) + 50) / 100) as u16
}

/// Scales a UI geometry value (width, height, gap, padding, icon size, corner radius) by the
/// active overall UI scale percentage.
#[inline]
#[must_use]
pub(crate) fn s(points: f32) -> f32 {
    (points * ui_scale()).max(0.0)
}

/// Scales a text size by BOTH overall UI scale and overall font scale so increasing overall UI
/// scales text proportionally while font scale adjusts text independently on top.
#[inline]
#[must_use]
pub(crate) fn fs(points: f32) -> f32 {
    (points * ui_scale() * font_scale()).max(6.0)
}

/// Scales the vertical height of text-bearing controls (buttons, inputs, badges, segmented bars,
/// headers) so larger font scales never clip vertically inside fixed-height controls.
#[inline]
#[must_use]
pub(crate) fn cs(points: f32) -> f32 {
    (points * ui_scale() * font_scale().max(1.0)).max(0.0)
}

/// Semantic color roles resolved dynamically from the active [`AppTheme`].
pub(crate) mod colors {
    use super::{AdaptiveColor, active_theme, solid};

    #[inline]
    fn p() -> &'static super::ThemePalette {
        active_theme().palette()
    }

    /// Base canvas behind elevated cards.
    pub(crate) fn background() -> AdaptiveColor {
        solid(p().background)
    }
    /// Elevated card surface.
    pub(crate) fn surface() -> AdaptiveColor {
        solid(p().surface)
    }
    /// Recessed inset surface inside a card.
    pub(crate) fn inset() -> AdaptiveColor {
        solid(p().inset)
    }
    /// Tactile control surface (buttons, inputs, tiles).
    pub(crate) fn raised() -> AdaptiveColor {
        solid(p().raised)
    }
    /// Card and control borders.
    pub(crate) fn border() -> AdaptiveColor {
        solid(p().border)
    }
    /// Hairline dividers inside insets.
    pub(crate) fn line() -> AdaptiveColor {
        solid(p().line)
    }
    /// Primary foreground text.
    pub(crate) fn text() -> AdaptiveColor {
        solid(p().text)
    }
    /// Secondary muted text.
    pub(crate) fn muted() -> AdaptiveColor {
        solid(p().muted)
    }
    /// Quiet annotations and tabular hints.
    pub(crate) fn faint() -> AdaptiveColor {
        solid(p().faint)
    }
    /// Theme accent foreground (highlights, icons, addresses).
    pub(crate) fn accent() -> AdaptiveColor {
        solid(p().accent)
    }
    /// Theme accent button/toggle fill.
    pub(crate) fn accent_fill() -> AdaptiveColor {
        solid(p().accent_fill)
    }
    /// High-contrast ink over `accent_fill()`.
    pub(crate) fn on_accent() -> AdaptiveColor {
        solid(p().on_accent)
    }
    /// High-contrast neutral primary action surface.
    pub(crate) fn light() -> AdaptiveColor {
        solid(p().light)
    }
    /// Foreground over `light()`.
    pub(crate) fn on_light() -> AdaptiveColor {
        solid(p().on_light)
    }
    /// Toggle track when off.
    pub(crate) fn track() -> AdaptiveColor {
        solid(p().track)
    }
    /// Toggle knob when off.
    pub(crate) fn knob() -> AdaptiveColor {
        solid(p().knob)
    }
    /// Code / hex foreground inside recessed wells.
    pub(crate) fn code() -> AdaptiveColor {
        solid(p().code)
    }
    /// Informational accent.
    pub(crate) fn info() -> AdaptiveColor {
        solid(p().info)
    }
    /// Amber warning.
    pub(crate) fn warn() -> AdaptiveColor {
        solid(p().warn)
    }
    /// Destructive crimson.
    pub(crate) fn danger() -> AdaptiveColor {
        solid(p().danger)
    }
    /// Active/positive emerald.
    pub(crate) fn up() -> AdaptiveColor {
        solid(p().up)
    }
}

/// Translucent tinted fills for badges and status banners.
pub(crate) mod tints {
    use super::{AdaptiveColor, active_theme, solid_a};

    #[inline]
    fn p() -> &'static super::ThemePalette {
        active_theme().palette()
    }

    pub(crate) fn accent() -> AdaptiveColor {
        let pal = p();
        solid_a(pal.accent_tint, 0.14)
    }
    pub(crate) fn info() -> AdaptiveColor {
        let pal = p();
        solid_a(pal.info, if pal.is_dark { 0.16 } else { 0.10 })
    }
    pub(crate) fn warn() -> AdaptiveColor {
        let pal = p();
        solid_a(pal.warn, if pal.is_dark { 0.16 } else { 0.11 })
    }
    pub(crate) fn danger() -> AdaptiveColor {
        let pal = p();
        solid_a(pal.danger, if pal.is_dark { 0.16 } else { 0.10 })
    }
    pub(crate) fn up() -> AdaptiveColor {
        let pal = p();
        solid_a(pal.up, if pal.is_dark { 0.16 } else { 0.10 })
    }
}

/// Semantic tone driving badge/status foreground and translucent tint fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tone {
    #[default]
    Neutral,
    Accent,
    Info,
    Warn,
    Danger,
    Up,
}

nsh_core::static_reactive!(Tone: Tone);

impl Tone {
    pub(crate) fn color(self) -> AdaptiveColor {
        match self {
            Self::Neutral => colors::muted(),
            Self::Accent => colors::accent(),
            Self::Info => colors::info(),
            Self::Warn => colors::warn(),
            Self::Danger => colors::danger(),
            Self::Up => colors::up(),
        }
    }

    pub(crate) fn tint(self) -> AdaptiveColor {
        match self {
            Self::Neutral => colors::raised(),
            Self::Accent => tints::accent(),
            Self::Info => tints::info(),
            Self::Warn => tints::warn(),
            Self::Danger => tints::danger(),
            Self::Up => tints::up(),
        }
    }
}

/// Corner radii matching Native Shell gallery proportions.
pub(crate) mod radius {
    pub(crate) const CARD: f32 = 16.0;
    pub(crate) const INSET: f32 = 12.0;
    pub(crate) const CONTROL: f32 = 10.0;
}

/// Shared native spring and timing presets.
pub(crate) mod motion {
    use super::{Curve, EaseMode, Easing, Spring, Timing};

    /// Snappy tactile press response.
    pub(crate) const PRESS: Spring = Spring {
        stiffness: 520.0,
        damping: 34.0,
        mass: 1.0,
        velocity: None,
        frame_rate: None,
    };

    /// Smooth knob and segmented pill settle.
    pub(crate) const SETTLE: Spring = Spring {
        stiffness: 320.0,
        damping: 30.0,
        mass: 1.0,
        velocity: None,
        frame_rate: None,
    };

    #[allow(dead_code)]
    pub(crate) const ENTER: Timing = Timing::new(360.0, Easing::Curve(Curve::Cubic, EaseMode::Out));
}

const fn drop_shadow(y: f32, blur: f32, color: Rgba) -> BoxShadow {
    BoxShadow {
        offset_x: px(0.0),
        offset_y: px(y),
        blur: px(blur),
        spread: px(0.0),
        color: color.to_packed(),
        inset: false,
    }
}

const fn lift_shadow(y: f32, blur: f32, spread: f32, color: Rgba) -> BoxShadow {
    BoxShadow {
        offset_x: px(0.0),
        offset_y: px(y),
        blur: px(blur),
        spread: px(spread),
        color: color.to_packed(),
        inset: false,
    }
}

const fn inner_shadow(y: f32, blur: f32, spread: f32, color: Rgba) -> BoxShadow {
    BoxShadow {
        offset_x: px(0.0),
        offset_y: px(y),
        blur: px(blur),
        spread: px(spread),
        color: color.to_packed(),
        inset: true,
    }
}

const WHITE: u32 = 0xffffff;
const BLACK: u32 = 0x000000;
const INK: u32 = 0x14140a;

/// Tactile surface finishes combining subtle lighting gradients, specular rims, and shadows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Finish {
    Card,
    Inset,
    Raised,
    Light,
    Accent,
    Danger,
    Track,
    Knob,
    Pill,
    Chip,
}

struct DynamicLook {
    fill: Option<AdaptiveColor>,
    grad: Option<(AdaptiveColor, AdaptiveColor)>,
    light: &'static [BoxShadow],
    dark: &'static [BoxShadow],
    border: Option<AdaptiveColor>,
}

const CARD_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
    drop_shadow(1.0, 1.0, rgb_a(INK, 0.04)),
    lift_shadow(12.0, 28.0, -16.0, rgb_a(INK, 0.16)),
];
const CARD_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.04)),
    lift_shadow(14.0, 32.0, -18.0, rgb_a(BLACK, 0.65)),
];
const INSET_LIGHT_SHADOWS: &[BoxShadow] = &[inner_shadow(1.0, 2.0, 0.0, rgb_a(INK, 0.07))];
const INSET_DARK_SHADOWS: &[BoxShadow] = &[inner_shadow(1.0, 3.0, 0.0, rgb_a(BLACK, 0.55))];
const RAISED_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
    drop_shadow(1.0, 1.0, rgb_a(INK, 0.06)),
    lift_shadow(5.0, 12.0, -6.0, rgb_a(INK, 0.18)),
];
const RAISED_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.07)),
    drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
    lift_shadow(6.0, 14.0, -7.0, rgb_a(BLACK, 0.7)),
];
const LIGHT_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.16)),
    drop_shadow(1.0, 1.0, rgb_a(INK, 0.2)),
    lift_shadow(7.0, 14.0, -7.0, rgb_a(INK, 0.5)),
];
const LIGHT_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
    drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
    lift_shadow(8.0, 18.0, -8.0, rgb_a(BLACK, 0.75)),
];
const ACCENT_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.42)),
    drop_shadow(1.0, 1.0, rgb_a(INK, 0.16)),
    lift_shadow(7.0, 14.0, -7.0, rgb_a(INK, 0.28)),
];
const ACCENT_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.42)),
    drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
    lift_shadow(8.0, 20.0, -9.0, rgb_a(BLACK, 0.55)),
];
const DANGER_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.25)),
    drop_shadow(1.0, 1.0, rgb_a(INK, 0.2)),
    lift_shadow(7.0, 14.0, -7.0, rgb_a(0xd43a4a, 0.45)),
];
const DANGER_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.2)),
    drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
    lift_shadow(8.0, 18.0, -8.0, rgb_a(0xff6170, 0.35)),
];
const TRACK_LIGHT_SHADOWS: &[BoxShadow] = &[inner_shadow(1.0, 2.0, 0.0, rgb_a(INK, 0.08))];
const TRACK_DARK_SHADOWS: &[BoxShadow] = &[inner_shadow(1.0, 2.0, 0.0, rgb_a(BLACK, 0.5))];
const KNOB_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
    drop_shadow(1.0, 4.0, rgb_a(INK, 0.28)),
];
const KNOB_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.35)),
    drop_shadow(2.0, 6.0, rgb_a(BLACK, 0.45)),
];
const PILL_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
    drop_shadow(1.0, 1.0, rgb_a(INK, 0.06)),
    lift_shadow(5.0, 12.0, -6.0, rgb_a(INK, 0.18)),
];
const PILL_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.08)),
    drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
    lift_shadow(6.0, 14.0, -7.0, rgb_a(BLACK, 0.7)),
];
const CHIP_LIGHT_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.65)),
    inner_shadow(-1.0, 0.0, 0.0, rgb_a(INK, 0.04)),
];
const CHIP_DARK_SHADOWS: &[BoxShadow] = &[
    inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.07)),
    inner_shadow(-1.0, 0.0, 0.0, rgb_a(BLACK, 0.18)),
];

impl Finish {
    fn look(self) -> DynamicLook {
        let p = active_theme().palette();
        match self {
            Self::Card => DynamicLook {
                fill: None,
                grad: Some((solid(p.card_top), solid(p.card_bot))),
                light: CARD_LIGHT_SHADOWS,
                dark: CARD_DARK_SHADOWS,
                border: None,
            },
            Self::Inset => DynamicLook {
                fill: None,
                grad: None,
                light: INSET_LIGHT_SHADOWS,
                dark: INSET_DARK_SHADOWS,
                border: None,
            },
            Self::Raised => DynamicLook {
                fill: None,
                grad: Some((solid(p.raised_top), solid(p.raised_bot))),
                light: RAISED_LIGHT_SHADOWS,
                dark: RAISED_DARK_SHADOWS,
                border: None,
            },
            Self::Light => DynamicLook {
                fill: None,
                grad: Some((solid(p.light_top), solid(p.light_bot))),
                light: LIGHT_LIGHT_SHADOWS,
                dark: LIGHT_DARK_SHADOWS,
                border: None,
            },
            Self::Accent => DynamicLook {
                fill: None,
                grad: Some((solid(p.accent_top), solid(p.accent_bot))),
                light: ACCENT_LIGHT_SHADOWS,
                dark: ACCENT_DARK_SHADOWS,
                border: None,
            },
            Self::Danger => DynamicLook {
                fill: None,
                grad: Some((solid(p.danger_top), solid(p.danger_bot))),
                light: DANGER_LIGHT_SHADOWS,
                dark: DANGER_DARK_SHADOWS,
                border: None,
            },
            Self::Track => DynamicLook {
                fill: None,
                grad: None,
                light: TRACK_LIGHT_SHADOWS,
                dark: TRACK_DARK_SHADOWS,
                border: None,
            },
            Self::Knob => DynamicLook {
                fill: None,
                grad: None,
                light: KNOB_LIGHT_SHADOWS,
                dark: KNOB_DARK_SHADOWS,
                border: None,
            },
            Self::Pill => DynamicLook {
                fill: Some(solid(p.pill_top)),
                grad: Some((solid(p.pill_top), solid(p.pill_bot))),
                light: PILL_LIGHT_SHADOWS,
                dark: PILL_DARK_SHADOWS,
                border: Some(if p.is_dark {
                    solid_a(WHITE, 0.09)
                } else {
                    solid_a(INK, 0.14)
                }),
            },
            Self::Chip => DynamicLook {
                fill: None,
                grad: None,
                light: CHIP_LIGHT_SHADOWS,
                dark: CHIP_DARK_SHADOWS,
                border: None,
            },
        }
    }

    pub(crate) fn shadows(self) -> (&'static [BoxShadow], &'static [BoxShadow]) {
        let look = self.look();
        (look.light, look.dark)
    }
}

/// Extension trait applying gallery [`Finish`] lighting, gradients, and adaptive shadows.
pub(crate) trait Finished: Styled + Sized {
    fn finish(self, finish: Finish) -> Self {
        let look = finish.look();
        let mut this = self.finish_fill(finish).finish_shadow(finish);
        if let Some(border) = look.border {
            this = this.border_color(border);
        }
        this
    }

    fn finish_fill(self, finish: Finish) -> Self {
        let look = finish.look();
        let mut this = self;
        if let Some(fill) = look.fill {
            this = this.bg(fill);
        }
        if let Some((from, to)) = look.grad {
            this = this
                .bg_linear_to_b()
                .gradient_from(from)
                .gradient_from_position(percentage(0.0))
                .gradient_to(to)
                .gradient_to_position(percentage(1.0));
        }
        this
    }

    fn finish_shadow(self, finish: Finish) -> Self {
        let (light, dark) = finish.shadows();
        self.adaptive_shadow(light.iter().copied(), dark.iter().copied())
    }

    fn adaptive_shadow(
        self,
        light: impl IntoIterator<Item = BoxShadow>,
        dark: impl IntoIterator<Item = BoxShadow>,
    ) -> Self {
        let dark: Vec<BoxShadow> = dark.into_iter().collect();
        self.shadow(light)
            .dark(move |s: StyleRefinement| s.shadow(dark))
    }
}

impl<T: Styled + Sized> Finished for T {}

/// Single inset shadow layer helper.
pub(crate) const fn inset_shadow(y: f32, blur: f32, color: Rgba) -> BoxShadow {
    inner_shadow(y, blur, 0.0, color)
}

#[cfg(test)]
pub(crate) static THEME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn eight_themes_cover_four_dark_and_four_light_distinct_palettes() {
        assert_eq!(AppTheme::ALL.len(), 8);
        assert_eq!(AppTheme::ALL_DARK.len(), 4);
        assert_eq!(AppTheme::ALL_LIGHT.len(), 4);

        for theme in AppTheme::ALL_DARK {
            assert!(theme.is_dark());
            assert_eq!(theme.appearance(), Appearance::Dark);
        }
        for theme in AppTheme::ALL_LIGHT {
            assert!(!theme.is_dark());
            assert_eq!(theme.appearance(), Appearance::Light);
        }

        let mut swatches = HashSet::new();
        for theme in AppTheme::ALL {
            assert!(!theme.label().is_empty());
            assert!(!theme.summary().is_empty());
            assert!(
                swatches.insert(theme.preview_swatches()),
                "duplicate palette swatch for {:?}",
                theme
            );
            // Verify NSH tokens JSON parses cleanly for every theme.
            let _ = theme.tokens();
        }
    }

    #[test]
    fn four_header_styles_expose_expected_bar_and_caption_heights() {
        assert_eq!(HeaderStyle::ALL.len(), 4);
        assert_eq!(HeaderStyle::default(), HeaderStyle::SlimCaptionBrand);
        assert_eq!(HeaderStyle::UnifiedStudio.bar_height(), 48.0);
        assert_eq!(HeaderStyle::UnifiedStudio.caption_height(), 48.0);
        assert_eq!(HeaderStyle::FullHeightSplit.bar_height(), 50.0);
        assert_eq!(HeaderStyle::FullHeightSplit.caption_height(), 50.0);
        assert_eq!(HeaderStyle::TwoLineBrand.bar_height(), 56.0);
        assert_eq!(HeaderStyle::TwoLineBrand.caption_height(), 56.0);
        assert_eq!(HeaderStyle::SlimCaptionBrand.bar_height(), 56.0);
        assert_eq!(HeaderStyle::SlimCaptionBrand.caption_height(), 32.0);
        for style in HeaderStyle::ALL {
            assert!(!style.badge().is_empty());
            assert!(!style.label().is_empty());
            assert!(!style.summary().is_empty());
        }
    }

    fn relative_luminance(hex: u32) -> f64 {
        let ch = |shift: u32| -> f64 {
            let v = f64::from((hex >> shift) & 0xff) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    }

    fn contrast_ratio(fg: u32, bg: u32) -> f64 {
        let l1 = relative_luminance(fg);
        let l2 = relative_luminance(bg);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn all_eight_themes_meet_wcag_aa_contrast_ratios() {
        for theme in AppTheme::ALL {
            let p = theme.palette();
            for (name, bg) in [
                ("background", p.background),
                ("surface", p.surface),
                ("raised", p.raised),
                ("inset", p.inset),
            ] {
                let ratio = contrast_ratio(p.text, bg);
                assert!(
                    ratio >= 4.5,
                    "{} primary text on {name} must meet WCAG AA 4.5:1 (got {ratio:.2}:1)",
                    theme.label()
                );
            }
            for (name, bg) in [("background", p.background), ("surface", p.surface)] {
                let ratio = contrast_ratio(p.muted, bg);
                assert!(
                    ratio >= 4.5,
                    "{} muted text on {name} must meet WCAG AA 4.5:1 (got {ratio:.2}:1)",
                    theme.label()
                );
            }
            let on_acc = contrast_ratio(p.on_accent, p.accent_fill);
            assert!(
                on_acc >= 3.5,
                "{} on_accent on accent_fill contrast too low (got {on_acc:.2}:1)",
                theme.label()
            );
            let on_lt = contrast_ratio(p.on_light, p.light);
            assert!(
                on_lt >= 7.0,
                "{} on_light on light contrast must exceed 7:1 (got {on_lt:.2}:1)",
                theme.label()
            );
            let acc_ui = contrast_ratio(p.accent, p.surface);
            assert!(
                acc_ui >= 3.5,
                "{} accent on surface must exceed 3.5:1 (got {acc_ui:.2}:1)",
                theme.label()
            );
        }
    }

    #[test]
    fn active_theme_roundtrips_through_atomic_store() {
        let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = active_theme();
        for theme in AppTheme::ALL {
            set_active_theme(theme);
            assert_eq!(active_theme(), theme);
            assert_eq!(colors::background(), solid(theme.palette().background));
            assert_eq!(colors::accent(), solid(theme.palette().accent));
        }
        set_active_theme(prev);
    }

    #[test]
    fn ui_and_font_scale_helpers_compose_multiplicatively_and_protect_control_heights() {
        let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev_ui = active_ui_scale_percent();
        let prev_font = active_font_scale_percent();

        set_active_scales(100, 100);
        assert!((s(20.0) - 20.0).abs() < 1e-4);
        assert!((fs(12.0) - 12.0).abs() < 1e-4);
        assert!((cs(34.0) - 34.0).abs() < 1e-4);

        // Scaling overall UI to 125% scales geometry, text, and control heights together.
        set_active_scales(125, 100);
        assert!((s(20.0) - 25.0).abs() < 1e-4);
        assert!((fs(12.0) - 15.0).abs() < 1e-4);
        assert!((cs(34.0) - 42.5).abs() < 1e-4);

        // Scaling font to 150% on top of 120% UI yields 180% effective text and keeps control heights tall.
        set_active_scales(120, 150);
        assert_eq!(effective_text_percent(120, 150), 180);
        assert!((s(20.0) - 24.0).abs() < 1e-4);
        assert!((fs(10.0) - 18.0).abs() < 1e-4);
        assert!((cs(30.0) - 54.0).abs() < 1e-4);

        // Shrinking font to 80% keeps UI chrome geometry at 100% while shrinking text cleanly.
        set_active_scales(100, 80);
        assert!((s(20.0) - 20.0).abs() < 1e-4);
        assert!((fs(10.0) - 8.0).abs() < 1e-4);
        assert!((cs(30.0) - 30.0).abs() < 1e-4);

        // Design D keeps its slim 32px caption height even when overall UI scales up.
        set_active_scales(150, 100);
        assert!((HeaderStyle::SlimCaptionBrand.scaled_caption_height() - 32.0).abs() < 1e-4);
        assert!((HeaderStyle::SlimCaptionBrand.scaled_bar_height() - 84.0).abs() < 1e-4);

        set_active_scales(prev_ui, prev_font);
    }
}
