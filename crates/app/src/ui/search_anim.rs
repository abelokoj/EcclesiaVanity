//! Native 2D Canvas search animations (Razor-Sharp Lifecycle Color Edition) rendered at 30 fps
//! while vanity grinding is active.
//!
//! Every candidate hex code (`0xC0DE`, `0xC0FFEE`, `0xFEED`, `0xBABE`, `0xDEAD`, `0xBADE`,
//! `0xF00D`, `0xFADE`, `0x0000`, `0x0101`, ...) visibly shifts through three user-customizable
//! high-contrast lifecycle colors as it travels through the active scanning zone:
//! - **Before (Incoming):** default Sapphire Blue (`blue`), customizable via presets or `#RRGGBB`.
//! - **Current (Active Zone):** default Vivid Citrus (`citrus`), customizable via presets or `#RRGGBB`.
//! - **After (Scanned):** default Warm Amber (`amber`), customizable via presets or `#RRGGBB`.

use std::f32::consts::{PI, TAU};

use nsh_core::{
    canvas::{CanvasGradient, CanvasTextAlign, CanvasTextBaseline, LineCap, LineJoin},
    element::{AdaptiveColor, rgb},
    geometry::{Bounds, point, size},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use super::theme::colors;

/// Curated 48-entry catalog of catchy, 100% valid hexadecimal (`0-9`, `A-F`) EVM vanity address
/// beginnings rendered across the background stream, Page Scanner cards, Radar blips, and Hex
/// Tumbler reels.
pub const VANITY_BG_PREFIXES: [&str; 48] = [
    "0xC0DE", "0xC0FFEE", "0xFEED", "0xBABE", "0xDEAD", "0xBADE", "0xF00D", "0xFADE", "0x0000",
    "0x0101", "0xBEEF", "0xCAFE", "0xFACE", "0xACED", "0xBEAD", "0xDEED", "0xC001", "0xABBA",
    "0xDADA", "0xF001", "0xD00D", "0x1DEA", "0xDEC0DE", "0xDEFACE", "0xFACADE", "0xACCEDE",
    "0xC0DED", "0xFADED", "0xBEADED", "0xABE1", "0x1337", "0x7777", "0x8888", "0xFFFF", "0xAAAA",
    "0xCCCC", "0x0ACE", "0xB10C", "0xD1CE", "0x1CED", "0xA1DE", "0xCE11", "0xCA11", "0xFA11",
    "0xB01D", "0xD011", "0x0DD0", "0x0007",
];

/// Named Day/Night-adaptive color swatch available for Before, Current, and After animation zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimColorPreset {
    /// Stable serialized token (e.g. `"blue"`, `"citrus"`, `"amber"`).
    pub id: &'static str,
    /// Human-readable swatch label shown in tooltips and accessibility names.
    pub label: &'static str,
    /// RGB hex value used in Light mode.
    pub light_hex: u32,
    /// RGB hex value used in Dark mode.
    pub dark_hex: u32,
}

impl AnimColorPreset {
    /// Converts this preset into an NSH Day/Night [`AdaptiveColor`].
    #[must_use]
    pub fn adaptive(self) -> AdaptiveColor {
        AdaptiveColor::new(rgb(self.light_hex).to_hsla(), rgb(self.dark_hex).to_hsla())
    }
}

/// Curated 8-color high-contrast palette usable for Before, Current, and After scan zones.
pub const ANIM_COLOR_PRESETS: [AnimColorPreset; 8] = [
    AnimColorPreset {
        id: "blue",
        label: "Blue",
        light_hex: 0x3d63d1,
        dark_hex: 0x7ea8ff,
    },
    AnimColorPreset {
        id: "citrus",
        label: "Citrus",
        light_hex: 0x4a840a,
        dark_hex: 0xc8f26d,
    },
    AnimColorPreset {
        id: "amber",
        label: "Amber",
        light_hex: 0xb26a00,
        dark_hex: 0xffb547,
    },
    AnimColorPreset {
        id: "emerald",
        label: "Emerald",
        light_hex: 0x138a5a,
        dark_hex: 0x45d49a,
    },
    AnimColorPreset {
        id: "crimson",
        label: "Crimson",
        light_hex: 0xd43a4a,
        dark_hex: 0xff6170,
    },
    AnimColorPreset {
        id: "violet",
        label: "Violet",
        light_hex: 0x6d3bd1,
        dark_hex: 0xb78cff,
    },
    AnimColorPreset {
        id: "cyan",
        label: "Cyan",
        light_hex: 0x0a7e8c,
        dark_hex: 0x38d9e8,
    },
    AnimColorPreset {
        id: "slate",
        label: "Slate",
        light_hex: 0x525760,
        dark_hex: 0xb4bac4,
    },
];

/// Which lifecycle color slot is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimColorSlot {
    /// Incoming candidates before entering the active search area.
    Before,
    /// Candidates currently inside the active search area.
    Current,
    /// Candidates after exiting the active search area.
    After,
}

/// User-configurable color palette for the Before, Current, and After search animation zones.
///
/// Each field accepts either a named preset (`"blue"`, `"citrus"`, `"amber"`, `"emerald"`,
/// `"crimson"`, `"violet"`, `"cyan"`, `"slate"`) or any custom 6-digit hex color (`"#RRGGBB"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchAnimPalette {
    /// Color for incoming candidates before entering the active search area.
    pub before: String,
    /// Color for candidates currently inside the active search area.
    pub current: String,
    /// Color for candidates after exiting the active search area.
    pub after: String,
}

impl Default for SearchAnimPalette {
    fn default() -> Self {
        Self {
            before: "blue".to_owned(),
            current: "citrus".to_owned(),
            after: "amber".to_owned(),
        }
    }
}

impl SearchAnimPalette {
    /// Normalizes all three slots, restoring defaults if any value is invalid.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        let def = Self::default();
        self.before = normalize_anim_color(&self.before).unwrap_or(def.before);
        self.current = normalize_anim_color(&self.current).unwrap_or(def.current);
        self.after = normalize_anim_color(&self.after).unwrap_or(def.after);
        self
    }

    /// Resolves the [`AdaptiveColor`] for the Before (incoming) zone.
    #[must_use]
    pub fn before_adaptive(&self) -> AdaptiveColor {
        resolve_anim_color(&self.before, colors::info())
    }

    /// Resolves the [`AdaptiveColor`] for the Current (active) zone.
    #[must_use]
    pub fn current_adaptive(&self) -> AdaptiveColor {
        resolve_anim_color(&self.current, colors::accent())
    }

    /// Resolves the [`AdaptiveColor`] for the After (scanned) zone.
    #[must_use]
    pub fn after_adaptive(&self) -> AdaptiveColor {
        resolve_anim_color(&self.after, colors::warn())
    }

    fn resolve(&self) -> ResolvedAnimColors {
        ResolvedAnimColors {
            before: color(self.before_adaptive()),
            current: color(self.current_adaptive()),
            after: color(self.after_adaptive()),
        }
    }
}

/// Parses and normalizes a named preset or `#RRGGBB` / `RRGGBB` color token.
#[must_use]
pub fn normalize_anim_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if ANIM_COLOR_PRESETS.iter().any(|p| p.id == lower) {
        return Some(lower);
    }
    let hex = lower.strip_prefix('#').unwrap_or(&lower);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{hex}"));
    }
    None
}

/// Resolves a preset token or `#RRGGBB` string into an [`AdaptiveColor`], falling back to
/// `fallback` if invalid.
#[must_use]
pub fn resolve_anim_color(spec: &str, fallback: AdaptiveColor) -> AdaptiveColor {
    let trimmed = spec.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(preset) = ANIM_COLOR_PRESETS.iter().find(|p| p.id == lower) {
        return preset.adaptive();
    }
    let hex = lower.strip_prefix('#').unwrap_or(&lower);
    if hex.len() == 6
        && let Ok(val) = u32::from_str_radix(hex, 16)
    {
        return AdaptiveColor::from(rgb(val));
    }
    fallback
}

/// Resolved concrete `Hsla` colors for the current frame's Dark/Light appearance.
#[derive(Clone, Copy)]
struct ResolvedAnimColors {
    before: Hsla,
    current: Hsla,
    after: Hsla,
}

/// Lifecycle stage of a candidate relative to the active search area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanStage {
    /// Incoming candidate approaching the active search area.
    Before,
    /// Candidate currently inside the active search zone.
    During,
    /// Candidate that has passed through the active search zone.
    After,
}

impl ScanStage {
    /// Classifies a point moving right-to-left (`x` decreasing) against an active circular/banded
    /// zone centered at `center_x` with half-span `active_half_w`.
    #[inline]
    pub(crate) fn from_rtl_position(x: f32, center_x: f32, active_half_w: f32) -> Self {
        if (x - center_x).abs() <= active_half_w {
            Self::During
        } else if x > center_x {
            Self::Before
        } else {
            Self::After
        }
    }

    /// Classifies a point moving top-to-bottom (`y` increasing) against a horizontal scan band
    /// centered at `scan_y` with half-height `band_half_h`.
    #[inline]
    pub(crate) fn from_ttb_position(y: f32, scan_y: f32, band_half_h: f32) -> Self {
        if (y - scan_y).abs() <= band_half_h {
            Self::During
        } else if y < scan_y {
            Self::Before
        } else {
            Self::After
        }
    }

    /// Classifies a point moving right-to-left against a circular active search radius.
    #[inline]
    pub(crate) fn from_rtl_circle(x: f32, y: f32, cx: f32, cy: f32, radius: f32) -> Self {
        let dist = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if dist <= radius {
            Self::During
        } else if x > cx {
            Self::Before
        } else {
            Self::After
        }
    }

    /// Resolves the active user-chosen color for this lifecycle stage.
    #[inline]
    fn color_from(self, palette: ResolvedAnimColors) -> Hsla {
        match self {
            Self::Before => palette.before,
            Self::During => palette.current,
            Self::After => palette.after,
        }
    }
}

/// Selectable live search animation displayed while GPU/CPU vanity search is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchAnimStyle {
    /// Continuous wallet card conveyor filled with sharp EVM hex codes beneath a crystal lens (default).
    #[default]
    PageScanner,
    /// Concentric cryptographic sonar radar sweep with live hex-labeled candidate blips.
    RadarSweep,
    /// Rotating 3D Ethereum octahedron core over a sharp streaming EVM hex backdrop.
    OrbitalPrism,
    /// Cascading vertical hex-reel columns tumbling sharp EVM hex prefixes through a lock-on band.
    HexTumbler,
}

impl SearchAnimStyle {
    /// All four built-in search animations in picker display order.
    pub const ALL: [Self; 4] = [
        Self::PageScanner,
        Self::RadarSweep,
        Self::OrbitalPrism,
        Self::HexTumbler,
    ];

    /// Advances to the next animation style (used by auto-cycle and click-to-cycle).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::PageScanner => Self::RadarSweep,
            Self::RadarSweep => Self::OrbitalPrism,
            Self::OrbitalPrism => Self::HexTumbler,
            Self::HexTumbler => Self::PageScanner,
        }
    }

    /// Concise display label for buttons and segmented controls.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PageScanner => "Page Scanner",
            Self::RadarSweep => "Radar Sweep",
            Self::OrbitalPrism => "Orbital Prism",
            Self::HexTumbler => "Hex Tumbler",
        }
    }

    /// Short description explaining the animation's visual style.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::PageScanner => {
                "Sharp hex cards shift Before -> Current inside the magnifying lens -> After"
            }
            Self::RadarSweep => {
                "4-row EVM hex stream shifts Before -> Current inside the radar radius -> After"
            }
            Self::OrbitalPrism => {
                "Candidates shift Before -> Current through the 3D Ethereum prism -> After"
            }
            Self::HexTumbler => {
                "4 hex reels tumble Before (above) -> Current (lock-on band) -> After (below)"
            }
        }
    }
}

/// Renders an animated NSH [`CanvasView`] (`width` x `height`) for the active [`SearchAnimStyle`]
/// and user-selected [`SearchAnimPalette`].
pub(crate) fn search_animation_canvas(
    style: Signal<SearchAnimStyle>,
    palette: Signal<SearchAnimPalette>,
    phase: Signal<f32>,
    width: f32,
    height: f32,
) -> impl IntoElement {
    canvas(move || {
        let t = phase.get();
        let active = style.get();
        let colors = palette.get().resolve();
        draw_search_animation(active, colors, t, width, height)
    })
    .w(px(width))
    .h(px(height))
}

/// Renders a fixed-style preview [`CanvasView`] (used inside the Appearance selector).
pub(crate) fn search_animation_preview(
    style: SearchAnimStyle,
    palette: Signal<SearchAnimPalette>,
    phase: Signal<f32>,
    width: f32,
    height: f32,
) -> impl IntoElement {
    canvas(move || {
        let colors = palette.get().resolve();
        draw_search_animation(style, colors, phase.get(), width, height)
    })
    .w(px(width))
    .h(px(height))
}

fn rect_bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Points> {
    Bounds {
        origin: point(px(x), px(y)),
        size: size(px(w), px(h)),
    }
}

/// Deterministic lookup into [`VANITY_BG_PREFIXES`] for any signed stream index.
#[inline]
pub(crate) fn prefix_for_slot(slot: i64) -> &'static str {
    let len = VANITY_BG_PREFIXES.len() as i64;
    let idx = slot.rem_euclid(len) as usize;
    VANITY_BG_PREFIXES[idx]
}

fn draw_search_animation(
    style: SearchAnimStyle,
    pal: ResolvedAnimColors,
    phase: f32,
    w: f32,
    h: f32,
) -> Painter {
    let mut p = Painter::new()
        .line_cap(LineCap::Round)
        .line_join(LineJoin::Round);

    // 1. Shared OpenSwap-inspired radial glow + lifecycle-colored streaming EVM hex backdrop
    p = draw_vanity_hex_backdrop(p, pal, phase, w, h, style);

    // 2. Foreground scanning animation using the user's Before / Current / After colors
    p = match style {
        SearchAnimStyle::PageScanner => draw_page_scanner(p, pal, phase, w, h),
        SearchAnimStyle::RadarSweep => draw_radar_sweep(p, pal, phase, w, h),
        SearchAnimStyle::OrbitalPrism => draw_orbital_prism(p, pal, phase, w, h),
        SearchAnimStyle::HexTumbler => draw_hex_tumbler(p, pal, phase, w, h),
    };

    // 3. Smooth OpenSwap-inspired left/right edge fade vignettes
    draw_edge_fade(p, w, h)
}

/// Draws the ambient radial spotlight glow and crisp, lifecycle-colored multi-lane stream of
/// catchy EVM vanity hex prefixes behind every search animation.
fn draw_vanity_hex_backdrop(
    mut p: Painter,
    pal: ResolvedAnimColors,
    phase: f32,
    w: f32,
    h: f32,
    style: SearchAnimStyle,
) -> Painter {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let glow_r = w.max(h) * 0.54;
    let spotlight = CanvasGradient::radial(
        point(px(cx), px(cy)),
        px(2.0),
        point(px(cx), px(cy)),
        px(glow_r),
    )
    .add_color_stop(Percentage(0.0), pal.current.opacity(0.14))
    .add_color_stop(Percentage(0.52), pal.before.opacity(0.05))
    .add_color_stop(Percentage(1.0), pal.current.opacity(0.0));

    p = p.fill_style(spotlight).fill_rect(0.0, 0.0, w, h);

    let compact = h < 80.0;
    let font_spec = if compact {
        "700 8.5px monospace"
    } else {
        "700 10.5px monospace"
    };
    let token_pitch = if compact { 52.0_f32 } else { 70.0_f32 };

    let lens_cx = w * 0.50 + (phase * TAU).sin() * (w * 0.05);
    let lens_r = (h * 0.34).clamp(18.0, 34.0);
    let radar_r = (w.min(h) * 0.44).max(12.0);
    let prism_rx = (w.min(h) * 0.40).max(12.0) * 1.18;
    let tumbler_pad_y = 6.0;
    let tumbler_track_h = (h - tumbler_pad_y * 2.0).max(24.0);
    let tumbler_scan_y =
        (tumbler_pad_y + tumbler_track_h * (0.5 + 0.28 * (phase * TAU * 0.5).sin())).round();

    let lanes: &[(f32, f32, i64)] = match style {
        SearchAnimStyle::RadarSweep => &[
            (0.13, 0.55, 0),
            (0.37, 0.75, 13),
            (0.63, 0.65, 27),
            (0.87, 0.48, 39),
        ],
        SearchAnimStyle::OrbitalPrism => &[(0.14, 0.55, 0), (0.50, 0.75, 17), (0.86, 0.65, 31)],
        SearchAnimStyle::PageScanner | SearchAnimStyle::HexTumbler => {
            &[(0.11, 0.55, 0), (0.89, 0.65, 31)]
        }
    };

    p = p
        .font(font_spec)
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    let visible_tokens = ((w / token_pitch).ceil() as i64) + 3;

    for &(y_frac, speed, salt) in lanes {
        let y = (h * y_frac).round();
        let total_slots = phase * speed;
        let base_slot = total_slots.floor() as i64;
        let frac = total_slots.fract();

        for local in -1..=visible_tokens {
            let x = ((local as f32 - frac) * token_pitch).round();
            if x + token_pitch < -10.0 || x > w + 10.0 {
                continue;
            }
            let stream_id = base_slot + local;
            let label = prefix_for_slot(stream_id * 3 + salt);
            let tok_cx = x + token_pitch * 0.38;

            let stage = match style {
                SearchAnimStyle::PageScanner => {
                    ScanStage::from_rtl_position(tok_cx, lens_cx, lens_r * 1.15)
                }
                SearchAnimStyle::RadarSweep => {
                    ScanStage::from_rtl_circle(tok_cx, y, cx, cy, radar_r * 1.05)
                }
                SearchAnimStyle::OrbitalPrism => ScanStage::from_rtl_position(tok_cx, cx, prism_rx),
                SearchAnimStyle::HexTumbler => {
                    ScanStage::from_ttb_position(y, tumbler_scan_y, 12.0)
                }
            };

            let alpha = match (style, stage) {
                (SearchAnimStyle::PageScanner | SearchAnimStyle::HexTumbler, ScanStage::During) => {
                    0.82
                }
                (SearchAnimStyle::PageScanner | SearchAnimStyle::HexTumbler, _) => 0.56,
                (_, ScanStage::During) => 0.96,
                (_, ScanStage::Before) => 0.72,
                (_, ScanStage::After) => 0.66,
            };

            p = p
                .fill_color(stage.color_from(pal).opacity(alpha))
                .fill_text(label, x, y);
        }
    }

    p
}

/// Draws smooth OpenSwap-style edge fade vignettes on the outer left/right edges of the viewport.
fn draw_edge_fade(p: Painter, w: f32, h: f32) -> Painter {
    let inset = color(colors::inset());
    let fade_w = (w * 0.09).clamp(10.0, 26.0);

    let left_grad = CanvasGradient::linear(point(px(0.0), px(0.0)), point(px(fade_w), px(0.0)))
        .add_color_stop(Percentage(0.0), inset)
        .add_color_stop(Percentage(1.0), inset.opacity(0.0));

    let right_grad = CanvasGradient::linear(point(px(w - fade_w), px(0.0)), point(px(w), px(0.0)))
        .add_color_stop(Percentage(0.0), inset.opacity(0.0))
        .add_color_stop(Percentage(1.0), inset);

    p.fill_style(left_grad)
        .fill_rect(0.0, 0.0, fade_w, h)
        .fill_style(right_grad)
        .fill_rect(w - fade_w, 0.0, fade_w, h)
}

/// Page Scanner: brisk, continuous conveyor of sharp 3-row EVM hex cards shifting color as they
/// travel right-to-left: `before` -> `current` inside the magnifying glass -> `after`.
fn draw_page_scanner(
    mut p: Painter,
    pal: ResolvedAnimColors,
    phase: f32,
    w: f32,
    h: f32,
) -> Painter {
    let surface = color(colors::surface());
    let border = color(colors::border());
    let muted = color(colors::muted());
    let text_col = color(colors::text());

    let cy = (h * 0.50).round();
    let compact = h < 80.0;

    let rail_dy = (h * 0.37).round();
    p = p
        .stroke_color(border.opacity(0.45))
        .line_width(1.0)
        .begin_path()
        .move_to(4.0, cy - rail_dy)
        .line_to(w - 4.0, cy - rail_dy)
        .move_to(4.0, cy + rail_dy)
        .line_to(w - 4.0, cy + rail_dy)
        .stroke();

    let card_w = (w * 0.30).clamp(54.0, 96.0);
    let card_h = (h * 0.66).clamp(42.0, 70.0);
    let pitch = card_w + 10.0;

    let total_cards = phase * 1.25;
    let base_id = total_cards.floor() as i64;
    let frac = total_cards.fract();
    let visible_slots = ((w / pitch).ceil() as i64) + 2;

    let lens_cx = w * 0.50 + (phase * TAU).sin() * (w * 0.05);
    let lens_cy = cy - 1.5 + (phase * TAU).cos() * (h * 0.045);
    let lens_r = (h * 0.34).clamp(18.0, 34.0);

    let card_font = if compact {
        "700 9px monospace"
    } else {
        "700 11.5px monospace"
    };
    p = p
        .font(card_font)
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    let row_y_fracs: [f32; 3] = [0.22, 0.51, 0.80];

    for slot in -1..=visible_slots {
        let base_x = ((slot as f32 - frac) * pitch).round();
        if base_x + card_w < -6.0 || base_x > w + 6.0 {
            continue;
        }
        let card_id = base_id + slot;
        let card_y = (cy - card_h * 0.5).round();
        let card_cx = base_x + card_w * 0.5;

        let edge_fade = ((card_cx / (w * 0.11)).min((w - card_cx) / (w * 0.11))).clamp(0.28, 1.0);
        let card_stage = ScanStage::from_rtl_circle(card_cx, cy, lens_cx, lens_cy, lens_r * 1.22);
        let is_during = card_stage == ScanStage::During;

        let card_fill = surface.opacity((if is_during { 0.98 } else { 0.93 }) * edge_fade);
        let card_stroke = card_stage.color_from(pal);
        let stroke_alpha = if is_during { 1.0 } else { 0.62 } * edge_fade;

        p = p
            .fill_color(card_fill)
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(6.0))
            .fill()
            .stroke_color(card_stroke.opacity(stroke_alpha))
            .line_width(if is_during { 2.0 } else { 1.25 })
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(6.0))
            .stroke();

        let pad_x = 7.0;
        let inner_w = (card_w - pad_x * 2.0).max(14.0);

        for (row_idx, y_frac) in row_y_fracs.into_iter().enumerate() {
            let row_y = (card_y + card_h * y_frac).round();
            let hex_code = prefix_for_slot(card_id * 3 + row_idx as i64);

            let row_stage =
                ScanStage::from_rtl_circle(card_cx, row_y, lens_cx, lens_cy, lens_r * 1.16);
            let row_alpha = match row_stage {
                ScanStage::During => 1.0,
                ScanStage::Before => 0.90,
                ScanStage::After => 0.86,
            } * edge_fade;

            p = p
                .fill_color(row_stage.color_from(pal).opacity(row_alpha))
                .fill_text_max_width(hex_code, (base_x + pad_x).round(), row_y, px(inner_w));
        }
    }

    let angle = 0.74_f32;
    let h_start_x = lens_cx + angle.cos() * (lens_r + 1.0);
    let h_start_y = lens_cy + angle.sin() * (lens_r + 1.0);
    let h_end_x = lens_cx + angle.cos() * (lens_r + lens_r * 0.65);
    let h_end_y = lens_cy + angle.sin() * (lens_r + lens_r * 0.65);

    p = p
        .stroke_color(text_col.opacity(0.95))
        .line_width(4.4)
        .begin_path()
        .move_to(h_start_x, h_start_y)
        .line_to(h_end_x, h_end_y)
        .stroke()
        .stroke_color(pal.current)
        .line_width(1.6)
        .begin_path()
        .move_to(h_start_x, h_start_y)
        .line_to(h_end_x, h_end_y)
        .stroke();

    p = p
        .fill_color(pal.current.opacity(0.06))
        .begin_path()
        .arc(lens_cx, lens_cy, lens_r, 0.0, TAU)
        .fill()
        .stroke_color(text_col.opacity(0.95))
        .line_width(2.5)
        .begin_path()
        .arc(lens_cx, lens_cy, lens_r, 0.0, TAU)
        .stroke()
        .stroke_color(muted.opacity(0.75))
        .line_width(1.3)
        .begin_path()
        .arc(lens_cx, lens_cy, lens_r * 0.72, PI * 1.12, PI * 1.44)
        .stroke();

    p
}

/// Radar Sweep: concentric sonar scope where 4 streaming hex rows shift `before` -> `current`
/// (inside radar radius) -> `after`, and blips cycle `before` -> `current` (hit) -> `after`.
fn draw_radar_sweep(
    mut p: Painter,
    pal: ResolvedAnimColors,
    phase: f32,
    w: f32,
    h: f32,
) -> Painter {
    let border = color(colors::border());
    let faint = color(colors::faint());
    let compact = h < 80.0;

    let cx = w * 0.5;
    let cy = h * 0.5;
    let max_r = (w.min(h) * 0.44).max(12.0);
    let sweep = (phase * TAU) % TAU;

    for (idx, frac) in [0.35_f32, 0.68, 1.0].into_iter().enumerate() {
        let ring_col = if idx == 2 {
            pal.current.opacity(0.48)
        } else {
            border.opacity(0.76)
        };
        p = p
            .stroke_color(ring_col)
            .line_width(if idx == 2 { 1.3 } else { 1.0 })
            .begin_path()
            .arc(cx, cy, max_r * frac, 0.0, TAU)
            .stroke();
    }
    p = p
        .stroke_color(faint.opacity(0.40))
        .line_width(0.9)
        .begin_path()
        .move_to(cx - max_r, cy)
        .line_to(cx + max_r, cy)
        .move_to(cx, cy - max_r)
        .line_to(cx, cy + max_r)
        .stroke();

    let pulse_frac = (phase * 0.5).fract();
    let pulse_r = max_r * pulse_frac;
    let pulse_alpha = (1.0 - pulse_frac) * 0.50;
    p = p
        .stroke_color(pal.current.opacity(pulse_alpha))
        .line_width(1.5)
        .begin_path()
        .arc(cx, cy, pulse_r.max(2.0), 0.0, TAU)
        .stroke();

    for k in 0..8 {
        let lag = (k as f32) * 0.11;
        let ang = sweep - lag;
        let alpha = (1.0 - (k as f32) / 8.0).powf(1.8) * 0.48;
        p = p
            .stroke_color(pal.current.opacity(alpha))
            .line_width(2.6 - (k as f32) * 0.2)
            .begin_path()
            .move_to(cx, cy)
            .line_to(cx + ang.cos() * max_r, cy + ang.sin() * max_r)
            .stroke();
    }

    p = p
        .stroke_color(pal.current)
        .line_width(2.0)
        .begin_path()
        .move_to(cx, cy)
        .line_to(cx + sweep.cos() * max_r, cy + sweep.sin() * max_r)
        .stroke();

    let blips: [(f32, f32, i64); 5] = [
        (0.65, 0.58, 0),
        (2.10, 0.80, 3),
        (3.45, 0.52, 4),
        (4.80, 0.76, 6),
        (5.65, 0.64, 1),
    ];
    let cycle_idx = phase.floor() as i64;
    p = p
        .font(if compact {
            "700 8px monospace"
        } else {
            "700 10px monospace"
        })
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    for (ang, dist, seed) in blips {
        let bx = cx + ang.cos() * (max_r * dist);
        let by = cy + ang.sin() * (max_r * dist);
        let lag = (sweep - ang).rem_euclid(TAU);
        let (col, intensity, show_tag) = if lag < 0.72 {
            let t = 1.0 - lag / 0.72;
            (pal.current, 0.65 + t * 0.35, true)
        } else if lag < PI * 1.15 {
            let t = 1.0 - (lag - 0.72) / (PI * 1.15 - 0.72);
            (pal.after, 0.35 + t * 0.55, false)
        } else {
            let ahead = (TAU - lag) / (TAU - PI * 1.15);
            (pal.before, 0.35 + (1.0 - ahead) * 0.45, false)
        };

        p = p
            .fill_color(col.opacity(intensity * 0.35))
            .begin_path()
            .arc(bx, by, 5.5 * intensity + 1.5, 0.0, TAU)
            .fill()
            .fill_color(col.opacity(0.45 + intensity * 0.55))
            .begin_path()
            .arc(bx, by, 2.5, 0.0, TAU)
            .fill();

        if !compact && show_tag {
            let tag = prefix_for_slot(seed + cycle_idx * 5);
            p = p
                .fill_color(pal.current)
                .fill_text(tag, (bx + 6.0).round(), by.round());
        }
    }

    p.fill_color(pal.current)
        .begin_path()
        .arc(cx, cy, 3.0, 0.0, TAU)
        .fill()
}

/// Orbital Prism: 3D-projected rotating Ethereum octahedron inside tilted orbital rings over the
/// lifecycle-colored EVM hex stream (`before` -> `current` through prism -> `after`).
fn draw_orbital_prism(
    mut p: Painter,
    pal: ResolvedAnimColors,
    phase: f32,
    w: f32,
    h: f32,
) -> Painter {
    let text_col = color(colors::text());

    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.40).max(12.0);
    let spin = phase * TAU;

    for (tilt, speed, col) in [
        (0.42_f32, 1.0_f32, pal.before),
        (-0.42_f32, -1.5_f32, pal.after),
    ] {
        let rx = r * 1.18;
        let ry = r * 0.39;
        let ct = tilt.cos();
        let st = tilt.sin();

        let mut path = p
            .stroke_color(col.opacity(0.50))
            .line_width(1.4)
            .begin_path();
        for s in 0..=36 {
            let a = (s as f32 / 36.0) * TAU;
            let ex = a.cos() * rx;
            let ey = a.sin() * ry;
            let px_pt = cx + ex * ct - ey * st;
            let py_pt = cy + ex * st + ey * ct;
            if s == 0 {
                path = path.move_to(px_pt, py_pt);
            } else {
                path = path.line_to(px_pt, py_pt);
            }
        }
        p = path.stroke();

        let pa = spin * speed;
        let ex = pa.cos() * rx;
        let ey = pa.sin() * ry;
        let sx = cx + ex * ct - ey * st;
        let sy = cy + ex * st + ey * ct;
        p = p
            .fill_color(col.opacity(0.35))
            .begin_path()
            .arc(sx, sy, 5.2, 0.0, TAU)
            .fill()
            .fill_color(col)
            .begin_path()
            .arc(sx, sy, 2.5, 0.0, TAU)
            .fill();
    }

    let top_y = cy - r * 0.78;
    let bot_y = cy + r * 0.78;
    let mid_y = cy;
    let eq_r = r * 0.50;

    let v0x = cx + spin.cos() * eq_r;
    let v1x = cx + (spin + PI * 0.5).cos() * eq_r;
    let v2x = cx + (spin + PI).cos() * eq_r;
    let v3x = cx + (spin + PI * 1.5).cos() * eq_r;

    let left_x = v0x.min(v1x).min(v2x).min(v3x);
    let right_x = v0x.max(v1x).max(v2x).max(v3x);
    let ridge_x = if spin.sin() >= 0.0 { v0x } else { v2x };

    p = p
        .fill_color(pal.current.opacity(0.28))
        .begin_path()
        .move_to(cx, top_y)
        .line_to(left_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(ridge_x, mid_y)
        .close_path()
        .fill()
        .fill_color(pal.current.opacity(0.52))
        .begin_path()
        .move_to(cx, top_y)
        .line_to(right_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(ridge_x, mid_y)
        .close_path()
        .fill();

    p.stroke_color(text_col.opacity(0.92))
        .line_width(1.6)
        .begin_path()
        .move_to(cx, top_y)
        .line_to(right_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(left_x, mid_y)
        .close_path()
        .stroke()
        .stroke_color(pal.current)
        .line_width(1.3)
        .begin_path()
        .move_to(cx, top_y)
        .line_to(ridge_x, mid_y)
        .line_to(cx, bot_y)
        .move_to(left_x, mid_y)
        .line_to(right_x, mid_y)
        .stroke()
}

/// Hex Tumbler: cascading vertical hex reels tumbling downward through a framed horizontal lock-on
/// band: `before` above -> `current` inside the lock-on row -> `after` below.
fn draw_hex_tumbler(
    mut p: Painter,
    pal: ResolvedAnimColors,
    phase: f32,
    w: f32,
    h: f32,
) -> Painter {
    let surface = color(colors::surface());
    let border = color(colors::border());

    let compact = h < 80.0;
    let cols = if w >= 240.0 { 4usize } else { 3usize };
    let pad_x = 10.0;
    let gap = 6.0;
    let col_w = ((w - pad_x * 2.0 - gap * ((cols - 1) as f32)) / (cols as f32)).max(36.0);
    let pad_y = 6.0;
    let track_h = (h - pad_y * 2.0).max(24.0);

    let reel_font = if compact {
        "700 8.5px monospace"
    } else {
        "700 11.5px monospace"
    };
    let row_pitch = if compact { 16.0_f32 } else { 22.0_f32 };
    let scan_y = (pad_y + track_h * (0.5 + 0.28 * (phase * TAU * 0.5).sin())).round();
    let band_h = (row_pitch * 0.94).round();
    let band_half_h = band_h * 0.55;

    p = p
        .font(reel_font)
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle);

    let visible_rows = ((track_h / row_pitch).ceil() as i64) + 2;

    for col in 0..cols {
        let x = (pad_x + (col as f32) * (col_w + gap)).round();
        let col_cx = (x + col_w * 0.5).round();
        let slot_bounds = rect_bounds(x, pad_y, col_w, track_h);

        p = p
            .fill_color(surface.opacity(0.92))
            .begin_path()
            .round_rect(slot_bounds, px(5.5))
            .fill()
            .stroke_color(border.opacity(0.75))
            .line_width(1.1)
            .begin_path()
            .round_rect(slot_bounds, px(5.5))
            .stroke();

        p = p
            .save()
            .begin_path()
            .round_rect(slot_bounds, px(5.5))
            .clip();

        p = p
            .fill_color(pal.current.opacity(0.16))
            .begin_path()
            .round_rect(
                rect_bounds(x + 2.0, scan_y - band_h * 0.5, col_w - 4.0, band_h),
                px(3.5),
            )
            .fill()
            .stroke_color(pal.current.opacity(0.82))
            .line_width(1.25)
            .begin_path()
            .move_to(x + 2.0, scan_y - band_h * 0.5)
            .line_to(x + col_w - 2.0, scan_y - band_h * 0.5)
            .move_to(x + 2.0, scan_y + band_h * 0.5)
            .line_to(x + col_w - 2.0, scan_y + band_h * 0.5)
            .stroke();

        let speed = 0.75 + (col as f32) * 0.25;
        let total_rows = phase * speed;
        let base_row = total_rows.floor() as i64;
        let frac = total_rows.fract();
        let col_salt = (col as i64) * 11;

        for r in -1..=visible_rows {
            let y = (pad_y + (r as f32 + frac) * row_pitch).round();
            if y < pad_y - row_pitch || y > pad_y + track_h + row_pitch {
                continue;
            }
            let row_id = base_row - r;
            let code = prefix_for_slot(row_id + col_salt);

            let stage = ScanStage::from_ttb_position(y, scan_y, band_half_h);
            let alpha = match stage {
                ScanStage::During => 1.0,
                ScanStage::Before => 0.88,
                ScanStage::After => 0.84,
            };

            p = p
                .fill_color(stage.color_from(pal).opacity(alpha))
                .fill_text_max_width(code, col_cx, y, px((col_w - 6.0).max(16.0)));
        }

        p = p.restore();
    }

    p.stroke_color(pal.current)
        .line_width(2.0)
        .begin_path()
        .move_to(3.0, scan_y)
        .line_to(pad_x - 2.0, scan_y)
        .move_to(w - pad_x + 2.0, scan_y)
        .line_to(w - 3.0, scan_y)
        .stroke()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_styles_cycle_cleanly_through_all_four_variants() {
        let mut cur = SearchAnimStyle::default();
        assert_eq!(cur, SearchAnimStyle::PageScanner);
        for expected in [
            SearchAnimStyle::RadarSweep,
            SearchAnimStyle::OrbitalPrism,
            SearchAnimStyle::HexTumbler,
            SearchAnimStyle::PageScanner,
        ] {
            cur = cur.next();
            assert_eq!(cur, expected);
            assert!(!cur.label().is_empty());
            assert!(!cur.summary().is_empty());
        }
    }

    #[test]
    fn palette_accepts_named_presets_and_custom_hex_and_normalizes_invalid() {
        assert_eq!(normalize_anim_color("Blue"), Some("blue".to_owned()));
        assert_eq!(
            normalize_anim_color(" #FF00AA "),
            Some("#ff00aa".to_owned())
        );
        assert_eq!(normalize_anim_color("00ff88"), Some("#00ff88".to_owned()));
        assert_eq!(normalize_anim_color("not-a-color"), None);
        assert_eq!(normalize_anim_color("#12345"), None);

        let cleaned = SearchAnimPalette {
            before: "CRIMSON".to_owned(),
            current: "#00ffcc".to_owned(),
            after: "bogus".to_owned(),
        }
        .normalized();
        assert_eq!(cleaned.before, "crimson");
        assert_eq!(cleaned.current, "#00ffcc");
        assert_eq!(cleaned.after, "amber");
    }

    #[test]
    fn all_background_vanity_prefixes_are_valid_evm_hexadecimal() {
        assert!(VANITY_BG_PREFIXES.len() >= 32);
        for required in [
            "0xC0DE", "0xC0FFEE", "0xFEED", "0xBABE", "0xDEAD", "0xBADE", "0xF00D", "0xFADE",
            "0x0000", "0x0101",
        ] {
            assert!(
                VANITY_BG_PREFIXES.contains(&required),
                "missing expected prefix {required}"
            );
        }
        for prefix in VANITY_BG_PREFIXES {
            let hex = prefix
                .strip_prefix("0x")
                .unwrap_or_else(|| panic!("prefix missing 0x: {prefix}"));
            assert!(!hex.is_empty(), "empty hex suffix in {prefix}");
            assert!(
                hex.chars().all(|c| c.is_ascii_hexdigit()),
                "non-hex character in EVM vanity prefix {prefix}"
            );
        }
    }

    #[test]
    fn scan_stage_classifies_before_during_and_after_across_all_geometries() {
        assert_eq!(
            ScanStage::from_rtl_position(220.0, 150.0, 30.0),
            ScanStage::Before
        );
        assert_eq!(
            ScanStage::from_rtl_position(160.0, 150.0, 30.0),
            ScanStage::During
        );
        assert_eq!(
            ScanStage::from_rtl_position(80.0, 150.0, 30.0),
            ScanStage::After
        );

        assert_eq!(
            ScanStage::from_rtl_circle(210.0, 50.0, 150.0, 50.0, 35.0),
            ScanStage::Before
        );
        assert_eq!(
            ScanStage::from_rtl_circle(165.0, 55.0, 150.0, 50.0, 35.0),
            ScanStage::During
        );
        assert_eq!(
            ScanStage::from_rtl_circle(90.0, 50.0, 150.0, 50.0, 35.0),
            ScanStage::After
        );

        assert_eq!(
            ScanStage::from_ttb_position(20.0, 55.0, 12.0),
            ScanStage::Before
        );
        assert_eq!(
            ScanStage::from_ttb_position(52.0, 55.0, 12.0),
            ScanStage::During
        );
        assert_eq!(
            ScanStage::from_ttb_position(88.0, 55.0, 12.0),
            ScanStage::After
        );
    }

    #[test]
    fn page_scanner_slot_mapping_is_continuous_across_integer_boundaries() {
        let pitch = 58.0_f32;
        let phase_before = 0.799_f32;
        let phase_after = 0.801_f32;

        let tc_a = phase_before * 1.25;
        let tc_b = phase_after * 1.25;

        let id = 3i64;
        let x_before = ((id - tc_a.floor() as i64) as f32 - tc_a.fract()) * pitch;
        let x_after = ((id - tc_b.floor() as i64) as f32 - tc_b.fract()) * pitch;
        let delta = x_before - x_after;
        assert!(
            (delta - 0.0025 * pitch).abs() < 0.05,
            "card jumped across boundary: x_before={x_before}, x_after={x_after}, delta={delta}"
        );
        assert_eq!(prefix_for_slot(id), prefix_for_slot(id));
    }
}
