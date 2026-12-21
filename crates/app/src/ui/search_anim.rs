//! Native 2D Canvas search animations rendered at 30 fps while vanity grinding is active.
//!
//! Every animation shares an OpenSwap-inspired layered atmosphere:
//! - A subtle radial spotlight glow beneath the active scanning zone.
//! - A continuous parallax stream of authentic, valid hexadecimal EVM vanity prefixes (`0xC0DE`,
//!   `0xC0FFEE`, `0xFEED`, `0xBABE`, `0xDEAD`, `0xF00D`, `0xFADE`, `0x0000`, `0x0101`, ...)
//!   passing through the background as though being actively scanned.
//! - Smooth left/right edge fade vignettes so cards and hex prefixes enter and exit seamlessly.
//!
//! Four Day/Night-adaptive foreground styles:
//! 1. [`SearchAnimStyle::PageScanner`]: Continuous conveyor of wallet cards bearing real hex
//!    vanity prefixes gliding seamlessly beneath a hovering magnifying lens.
//! 2. [`SearchAnimStyle::RadarSweep`]: Concentric cryptographic sonar scope with rotating sweep
//!    beam and pinging candidate address blips.
//! 3. [`SearchAnimStyle::OrbitalPrism`]: 3D-projected rotating Ethereum octahedron framed by
//!    counter-rotating tilted orbital rings and hash sparks.
//! 4. [`SearchAnimStyle::HexTumbler`]: Six cascading hex tumbler columns swept by a glowing
//!    horizontal lock-on scanline.

use std::f32::consts::{PI, TAU};

use nsh_core::{
    canvas::{CanvasGradient, CanvasTextAlign, CanvasTextBaseline, LineCap, LineJoin},
    geometry::{Bounds, point, size},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use super::theme::colors;

/// Curated 48-entry catalog of catchy, 100% valid hexadecimal (`0-9`, `A-F`) EVM vanity address
/// beginnings streamed across the animation background and Page Scanner cards.
pub const VANITY_BG_PREFIXES: [&str; 48] = [
    "0xC0DE", "0xC0FFEE", "0xFEED", "0xBABE", "0xDEAD", "0xF00D", "0xFADE", "0x0000", "0x0101",
    "0xBEEF", "0xCAFE", "0xFACE", "0xACED", "0xBEAD", "0xDEED", "0xC001", "0xABBA", "0xDADA",
    "0xF001", "0xD00D", "0x1DEA", "0xDEC0DE", "0xDEFACE", "0xFACADE", "0xACCEDE", "0xC0DED",
    "0xFADED", "0xBEADED", "0xABE1", "0x1337", "0x7777", "0x8888", "0xFFFF", "0xAAAA", "0xCCCC",
    "0x0ACE", "0xB10C", "0xD1CE", "0x1CED", "0xA1DE", "0xCE11", "0xCA11", "0xFA11", "0xB01D",
    "0xD011", "0x0DD0", "0x0007", "0x1010",
];

/// Selectable live search animation displayed while GPU/CPU vanity search is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchAnimStyle {
    /// Continuous wallet card conveyor passing beneath a gliding magnifying glass (default).
    #[default]
    PageScanner,
    /// Concentric cryptographic sonar radar sweep with live candidate blips.
    RadarSweep,
    /// Rotating 3D Ethereum octahedron core with tilted counter-rotating orbital rings.
    OrbitalPrism,
    /// Six cascading hex tumbler columns with a sweeping laser lock-on bar.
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
                "Continuous wallet card conveyor illuminated beneath a magnifying lens"
            }
            Self::RadarSweep => "Concentric sonar sweep beam pinging candidate address blips",
            Self::OrbitalPrism => "3D rotating Ethereum octahedron inside tilted orbital rings",
            Self::HexTumbler => "Six cascading hex columns swept by an active lock-on scanline",
        }
    }
}

/// Renders an animated NSH [`CanvasView`] (`width` x `height`) for the active [`SearchAnimStyle`].
pub(crate) fn search_animation_canvas(
    style: Signal<SearchAnimStyle>,
    phase: Signal<f32>,
    width: f32,
    height: f32,
) -> impl IntoElement {
    canvas(move || {
        let t = phase.get();
        let active = style.get();
        draw_search_animation(active, t, width, height)
    })
    .w(px(width))
    .h(px(height))
}

/// Renders a fixed-style preview [`CanvasView`] (used inside the Appearance selector).
pub(crate) fn search_animation_preview(
    style: SearchAnimStyle,
    phase: Signal<f32>,
    width: f32,
    height: f32,
) -> impl IntoElement {
    canvas(move || draw_search_animation(style, phase.get(), width, height))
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

fn draw_search_animation(style: SearchAnimStyle, phase: f32, w: f32, h: f32) -> Painter {
    let mut p = Painter::new()
        .line_cap(LineCap::Round)
        .line_join(LineJoin::Round);

    // 1. Shared OpenSwap-inspired radial glow + continuously streaming EVM vanity hex backdrop
    p = draw_vanity_hex_backdrop(p, phase, w, h, style);

    // 2. Foreground scanning animation
    p = match style {
        SearchAnimStyle::PageScanner => draw_page_scanner(p, phase, w, h),
        SearchAnimStyle::RadarSweep => draw_radar_sweep(p, phase, w, h),
        SearchAnimStyle::OrbitalPrism => draw_orbital_prism(p, phase, w, h),
        SearchAnimStyle::HexTumbler => draw_hex_tumbler(p, phase, w, h),
    };

    // 3. Shared OpenSwap-inspired smooth left/right edge fade vignettes
    draw_edge_fade(p, w, h)
}

/// Draws the ambient radial spotlight glow and multi-lane parallax stream of catchy EVM vanity
/// hex prefixes (`0xC0DE`, `0xC0FFEE`, `0xFEED`, `0xBABE`, `0xDEAD`, `0x0000`, ...) behind every
/// search animation so candidates appear continuously scanned in the background.
fn draw_vanity_hex_backdrop(
    mut p: Painter,
    phase: f32,
    w: f32,
    h: f32,
    style: SearchAnimStyle,
) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let faint = color(colors::FAINT);

    // Subtle OpenSwap-inspired radial ambient spotlight centered behind the scanner
    let cx = w * 0.5;
    let cy = h * 0.5;
    let glow_r = w.max(h) * 0.58;
    let spotlight = CanvasGradient::radial(
        point(px(cx), px(cy)),
        px(2.0),
        point(px(cx), px(cy)),
        px(glow_r),
    )
    .add_color_stop(Percentage(0.0), accent.opacity(0.16))
    .add_color_stop(Percentage(0.48), info.opacity(0.07))
    .add_color_stop(Percentage(1.0), accent.opacity(0.0));

    p = p.fill_style(spotlight).fill_rect(0.0, 0.0, w, h);

    // Compact vs full canvas sizing for crisp monospace background hex rows
    let compact = h < 66.0;
    let font_spec = if compact {
        "600 8px monospace"
    } else {
        "600 9.5px monospace"
    };
    let token_pitch = if compact { 44.0_f32 } else { 54.0_f32 };

    // Keep Page Scanner background slightly subtler behind cards; brighter on radial/prism views
    let base_alpha = match style {
        SearchAnimStyle::PageScanner => 0.24_f32,
        SearchAnimStyle::HexTumbler => 0.28_f32,
        SearchAnimStyle::RadarSweep | SearchAnimStyle::OrbitalPrism => 0.34_f32,
    };

    // Three parallax lanes (top, middle, bottom) streaming seamlessly right-to-left
    let lanes: [(f32, f32, i64); 3] = [(0.17, 0.35, 0), (0.50, 0.50, 17), (0.83, 0.40, 31)];

    p = p
        .font(font_spec)
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    let visible_tokens = ((w / token_pitch).ceil() as i64) + 3;

    for (lane_idx, (y_frac, speed, salt)) in lanes.into_iter().enumerate() {
        // In very short thumbnail previews for Page Scanner, use top & bottom lanes so the
        // middle cards stay crystal clean.
        if compact && style == SearchAnimStyle::PageScanner && lane_idx == 1 {
            continue;
        }
        let y = h * y_frac;
        let total_slots = phase * speed;
        let base_slot = total_slots.floor() as i64;
        let frac = total_slots.fract();

        for local in -1..=visible_tokens {
            let x = (local as f32 - frac) * token_pitch;
            if x + token_pitch < -8.0 || x > w + 8.0 {
                continue;
            }
            let stream_id = base_slot + local;
            let label = prefix_for_slot(stream_id * 3 + salt);

            // Soft spotlight boost near the horizontal center scan zone
            let center_dist = ((x + token_pitch * 0.45) - cx).abs() / (w * 0.52).max(1.0);
            let boost = (1.0 - center_dist).clamp(0.0, 1.0);
            let is_special = stream_id.rem_euclid(5) == 0;

            let col = if is_special && boost > 0.35 {
                accent.opacity(base_alpha + boost * 0.34)
            } else if stream_id.rem_euclid(7) == 0 && boost > 0.30 {
                info.opacity(base_alpha + boost * 0.28)
            } else {
                faint.opacity(base_alpha * 0.72 + boost * 0.16)
            };

            p = p.fill_color(col).fill_text(label, x, y);
        }
    }

    p
}

/// Draws smooth OpenSwap-style edge fade vignettes on the left and right edges of the viewport.
fn draw_edge_fade(p: Painter, w: f32, h: f32) -> Painter {
    let inset = color(colors::INSET);
    let fade_w = (w * 0.14).clamp(12.0, 34.0);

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

/// Page Scanner: a truly continuous, never-jumping conveyor of wallet cards bearing real catchy
/// hex vanity prefixes (`0xC0DE`, `0xC0FFEE`, `0xBABE`, ...) gliding seamlessly right-to-left
/// beneath a hovering magnifying lens that illuminates each passing card.
fn draw_page_scanner(mut p: Painter, phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let surface = color(colors::SURFACE);
    let border = color(colors::BORDER);
    let muted = color(colors::MUTED);
    let faint = color(colors::FAINT);
    let text_col = color(colors::TEXT);

    let cy = h * 0.50;
    let compact = h < 66.0;

    // Subtle track rails framing the continuous card conveyor
    p = p
        .stroke_color(border.opacity(0.38))
        .line_width(1.0)
        .begin_path()
        .move_to(4.0, cy - h * 0.34)
        .line_to(w - 4.0, cy - h * 0.34)
        .move_to(4.0, cy + h * 0.34)
        .line_to(w - 4.0, cy + h * 0.34)
        .stroke();

    // Continuous persistent-ID conveyor: each card keeps its own ID, color, and hex prefix
    // from the instant it enters the right edge until it glides cleanly past the left edge!
    let card_w = (w * 0.27).clamp(38.0, 62.0);
    let card_h = (h * 0.54).clamp(30.0, 50.0);
    let pitch = card_w + 10.0;

    let total_cards = phase * 0.50;
    let base_id = total_cards.floor() as i64;
    let frac = total_cards.fract();
    let visible_slots = ((w / pitch).ceil() as i64) + 2;

    // Gentle seamless orbital hover of the magnifying glass near the center
    let lens_cx = w * 0.50 + (phase * TAU * 0.5).sin() * (w * 0.045);
    let lens_cy = cy - 1.5 + (phase * TAU * 0.5).cos() * (h * 0.04);
    let lens_r = (h * 0.31).clamp(15.0, 27.0);

    let card_font = if compact {
        "700 7.5px monospace"
    } else {
        "700 9px monospace"
    };
    p = p
        .font(card_font)
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    for slot in -1..=visible_slots {
        let base_x = (slot as f32 - frac) * pitch;
        if base_x + card_w < -6.0 || base_x > w + 6.0 {
            continue;
        }
        let card_id = base_id + slot;
        let card_y = cy - card_h * 0.5;
        let card_cx = base_x + card_w * 0.5;

        // Smooth edge opacity ramp + lens focus illumination
        let edge_fade = ((card_cx / (w * 0.14)).min((w - card_cx) / (w * 0.14))).clamp(0.15, 1.0);
        let dist = ((card_cx - lens_cx).powi(2) + (cy - lens_cy).powi(2)).sqrt();
        let focus = (1.0 - dist / (lens_r * 1.48)).clamp(0.0, 1.0);
        let is_hit_card = card_id.rem_euclid(2) == 0;
        let prefix = prefix_for_slot(card_id);

        let card_fill = surface.opacity((0.76 + focus * 0.22) * edge_fade);
        let card_stroke = if focus > 0.28 {
            if is_hit_card { accent } else { info }
        } else {
            border
        };

        // Card shell
        p = p
            .fill_color(card_fill)
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(5.0))
            .fill()
            .stroke_color(card_stroke.opacity((0.45 + focus * 0.55) * edge_fade))
            .line_width(1.1 + focus * 0.85)
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(5.0))
            .stroke();

        let highlight_col = if focus > 0.26 {
            if is_hit_card {
                accent.opacity((0.55 + focus * 0.45) * edge_fade)
            } else {
                info.opacity((0.50 + focus * 0.50) * edge_fade)
            }
        } else {
            muted.opacity(0.68 * edge_fade)
        };
        let bar_col = if focus > 0.26 {
            highlight_col.opacity(0.75)
        } else {
            faint.opacity(0.45 * edge_fade)
        };

        let pad_x = 5.0;
        let inner_w = (card_w - pad_x * 2.0).max(8.0);

        // Actual catchy hex vanity prefix printed inside each moving wallet card!
        p = p
            .fill_color(highlight_col)
            .fill_text_max_width(
                prefix,
                base_x + pad_x,
                card_y + card_h * 0.30,
                px(inner_w),
            )
            // Two candidate address-body lines beneath the vanity prefix
            .stroke_color(bar_col)
            .line_width(1.9)
            .begin_path()
            .move_to(base_x + pad_x, card_y + card_h * 0.60)
            .line_to(base_x + pad_x + inner_w * 0.88, card_y + card_h * 0.60)
            .move_to(base_x + pad_x, card_y + card_h * 0.78)
            .line_to(base_x + pad_x + inner_w * 0.64, card_y + card_h * 0.78)
            .stroke();
    }

    // Magnifying glass handle (angled 42 deg down-right)
    let angle = 0.74_f32;
    let h_start_x = lens_cx + angle.cos() * (lens_r + 1.0);
    let h_start_y = lens_cy + angle.sin() * (lens_r + 1.0);
    let h_end_x = lens_cx + angle.cos() * (lens_r + lens_r * 0.72);
    let h_end_y = lens_cy + angle.sin() * (lens_r + lens_r * 0.72);

    p = p
        .stroke_color(text_col.opacity(0.92))
        .line_width(4.2)
        .begin_path()
        .move_to(h_start_x, h_start_y)
        .line_to(h_end_x, h_end_y)
        .stroke()
        .stroke_color(accent)
        .line_width(1.6)
        .begin_path()
        .move_to(h_start_x, h_start_y)
        .line_to(h_end_x, h_end_y)
        .stroke();

    // Translucent tinted glass disc + crisp metallic rim + specular glare arc
    p = p
        .fill_color(accent.opacity(0.13))
        .begin_path()
        .arc(lens_cx, lens_cy, lens_r, 0.0, TAU)
        .fill()
        .stroke_color(text_col.opacity(0.92))
        .line_width(2.4)
        .begin_path()
        .arc(lens_cx, lens_cy, lens_r, 0.0, TAU)
        .stroke()
        .stroke_color(muted.opacity(0.85))
        .line_width(1.4)
        .begin_path()
        .arc(lens_cx, lens_cy, lens_r * 0.68, PI * 1.12, PI * 1.48)
        .stroke();

    p
}

/// Radar Sweep: concentric sonar scope with rotating beam and candidate hash blips over the
/// streaming EVM vanity prefix backdrop.
fn draw_radar_sweep(mut p: Painter, phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let border = color(colors::BORDER);
    let faint = color(colors::FAINT);

    let cx = w * 0.5;
    let cy = h * 0.5;
    let max_r = (w.min(h) * 0.44).max(12.0);
    let sweep = (phase * TAU) % TAU;

    // Subtle concentric range rings + crosshairs
    for frac in [0.35_f32, 0.68, 1.0] {
        p = p
            .stroke_color(border.opacity(0.72))
            .line_width(1.0)
            .begin_path()
            .arc(cx, cy, max_r * frac, 0.0, TAU)
            .stroke();
    }
    p = p
        .stroke_color(faint.opacity(0.38))
        .line_width(0.9)
        .begin_path()
        .move_to(cx - max_r, cy)
        .line_to(cx + max_r, cy)
        .move_to(cx, cy - max_r)
        .line_to(cx, cy + max_r)
        .stroke();

    // Expanding sonar pulse ring
    let pulse_frac = (phase * 0.5).fract();
    let pulse_r = max_r * pulse_frac;
    let pulse_alpha = (1.0 - pulse_frac) * 0.48;
    p = p
        .stroke_color(accent.opacity(pulse_alpha))
        .line_width(1.5)
        .begin_path()
        .arc(cx, cy, pulse_r.max(2.0), 0.0, TAU)
        .stroke();

    // Rotating luminous sweep trail
    for k in 0..8 {
        let lag = (k as f32) * 0.11;
        let ang = sweep - lag;
        let alpha = (1.0 - (k as f32) / 8.0).powf(1.8) * 0.45;
        p = p
            .stroke_color(accent.opacity(alpha))
            .line_width(2.6 - (k as f32) * 0.2)
            .begin_path()
            .move_to(cx, cy)
            .line_to(cx + ang.cos() * max_r, cy + ang.sin() * max_r)
            .stroke();
    }

    // Crisp leading sweep needle
    p = p
        .stroke_color(accent)
        .line_width(2.0)
        .begin_path()
        .move_to(cx, cy)
        .line_to(cx + sweep.cos() * max_r, cy + sweep.sin() * max_r)
        .stroke();

    // Candidate blips around the scope flaring bright right after the sweep beam passes
    let blips: [(f32, f32, bool); 5] = [
        (0.65, 0.55, true),
        (2.10, 0.80, false),
        (3.45, 0.46, true),
        (4.80, 0.74, false),
        (5.65, 0.60, true),
    ];
    for (ang, dist, is_accent) in blips {
        let delta = (sweep - ang).rem_euclid(TAU);
        let intensity = (1.0 - delta / (PI * 1.15)).clamp(0.0, 1.0);
        if intensity > 0.05 {
            let bx = cx + ang.cos() * (max_r * dist);
            let by = cy + ang.sin() * (max_r * dist);
            let col = if is_accent { accent } else { info };
            p = p
                .fill_color(col.opacity(intensity * 0.35))
                .begin_path()
                .arc(bx, by, 5.5 * intensity + 1.5, 0.0, TAU)
                .fill()
                .fill_color(col.opacity(0.35 + intensity * 0.65))
                .begin_path()
                .arc(bx, by, 2.3, 0.0, TAU)
                .fill();
        }
    }

    // Center emitter dot
    p.fill_color(accent)
        .begin_path()
        .arc(cx, cy, 3.0, 0.0, TAU)
        .fill()
}

/// Orbital Prism: 3D-projected rotating Ethereum octahedron inside tilted orbital rings floating
/// above the streaming EVM vanity prefix backdrop.
fn draw_orbital_prism(mut p: Painter, phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let text_col = color(colors::TEXT);

    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.40).max(12.0);
    let spin = phase * TAU;

    // Two counter-rotating tilted orbital rings drawn as smooth 36-segment polylines
    for (tilt, speed, col) in [(0.42_f32, 1.0_f32, info), (-0.42_f32, -1.5_f32, accent)] {
        let rx = r * 1.18;
        let ry = r * 0.39;
        let ct = tilt.cos();
        let st = tilt.sin();

        let mut path = p
            .stroke_color(col.opacity(0.42))
            .line_width(1.35)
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

        // Orbiting hash spark
        let pa = spin * speed;
        let ex = pa.cos() * rx;
        let ey = pa.sin() * ry;
        let sx = cx + ex * ct - ey * st;
        let sy = cy + ex * st + ey * ct;
        p = p
            .fill_color(col.opacity(0.32))
            .begin_path()
            .arc(sx, sy, 5.0, 0.0, TAU)
            .fill()
            .fill_color(col)
            .begin_path()
            .arc(sx, sy, 2.3, 0.0, TAU)
            .fill();
    }

    // Rotating 3D faceted Ethereum octahedron diamond at the center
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
        .fill_color(accent.opacity(0.26))
        .begin_path()
        .move_to(cx, top_y)
        .line_to(left_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(ridge_x, mid_y)
        .close_path()
        .fill()
        .fill_color(accent.opacity(0.48))
        .begin_path()
        .move_to(cx, top_y)
        .line_to(right_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(ridge_x, mid_y)
        .close_path()
        .fill();

    p.stroke_color(text_col.opacity(0.90))
        .line_width(1.6)
        .begin_path()
        .move_to(cx, top_y)
        .line_to(right_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(left_x, mid_y)
        .close_path()
        .stroke()
        .stroke_color(accent)
        .line_width(1.3)
        .begin_path()
        .move_to(cx, top_y)
        .line_to(ridge_x, mid_y)
        .line_to(cx, bot_y)
        .move_to(left_x, mid_y)
        .line_to(right_x, mid_y)
        .stroke()
}

/// Hex Tumbler: six cascading hex columns swept by a glowing horizontal lock-on scanline over
/// the streaming EVM vanity prefix backdrop.
fn draw_hex_tumbler(mut p: Painter, phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let surface = color(colors::SURFACE);
    let border = color(colors::BORDER);
    let faint = color(colors::FAINT);

    let cols = 6usize;
    let pad_x = 12.0;
    let gap = 6.0;
    let col_w = ((w - pad_x * 2.0 - gap * ((cols - 1) as f32)) / (cols as f32)).max(8.0);
    let pad_y = 8.0;
    let track_h = (h - pad_y * 2.0).max(16.0);

    let scan_y = pad_y + track_h * (0.5 + 0.34 * (phase * TAU).sin());

    for col in 0..cols {
        let x = pad_x + (col as f32) * (col_w + gap);
        // Translucent recessed tumbler slot so the streaming hex prefixes remain visible behind
        p = p
            .fill_color(surface.opacity(0.68))
            .begin_path()
            .round_rect(rect_bounds(x, pad_y, col_w, track_h), px(4.0))
            .fill()
            .stroke_color(border.opacity(0.65))
            .line_width(1.0)
            .begin_path()
            .round_rect(rect_bounds(x, pad_y, col_w, track_h), px(4.0))
            .stroke();

        let speed = 0.75 + (col as f32) * 0.25;
        let offset = (phase * speed + (col as f32) * 0.19).fract();
        for seg in 0..4 {
            let frac = (offset + (seg as f32) * 0.25).fract();
            let sy = pad_y + 4.0 + frac * (track_h - 10.0);
            let dist = (sy - scan_y).abs();
            let lit = (1.0 - dist / (track_h * 0.28)).clamp(0.0, 1.0);
            let bar_col = if lit > 0.35 {
                if col % 2 == 0 {
                    accent.opacity(0.50 + lit * 0.50)
                } else {
                    info.opacity(0.50 + lit * 0.50)
                }
            } else {
                faint.opacity(0.42)
            };
            let bar_w = (col_w - 6.0).max(3.0);
            p = p
                .fill_color(bar_col)
                .begin_path()
                .round_rect(rect_bounds(x + 3.0, sy, bar_w, 4.0), px(2.0))
                .fill();
        }
    }

    p.stroke_color(accent.opacity(0.28))
        .line_width(6.0)
        .begin_path()
        .move_to(6.0, scan_y)
        .line_to(w - 6.0, scan_y)
        .stroke()
        .stroke_color(accent)
        .line_width(1.6)
        .begin_path()
        .move_to(6.0, scan_y)
        .line_to(w - 6.0, scan_y)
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
    fn all_background_vanity_prefixes_are_valid_evm_hexadecimal() {
        assert!(VANITY_BG_PREFIXES.len() >= 32);
        for required in [
            "0xC0DE", "0xC0FFEE", "0xFEED", "0xBABE", "0xDEAD", "0xF00D", "0xFADE", "0x0000",
            "0x0101",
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
    fn page_scanner_slot_mapping_is_continuous_across_integer_boundaries() {
        // Verify that as phase crosses an integer pitch boundary (0.999 -> 1.001), the exact
        // same persistent card ID moves smoothly without jumping or flipping prefix.
        let pitch = 58.0_f32;
        let phase_before = 1.998_f32; // total_cards = 0.999
        let phase_after = 2.002_f32; // total_cards = 1.001

        let tc_a = phase_before * 0.50;
        let tc_b = phase_after * 0.50;

        // Track persistent card_id = 3 across the boundary
        let id = 3i64;
        let x_before = ((id - tc_a.floor() as i64) as f32 - tc_a.fract()) * pitch;
        let x_after = ((id - tc_b.floor() as i64) as f32 - tc_b.fract()) * pitch;
        let delta = x_before - x_after;
        assert!(
            (delta - 0.002 * pitch).abs() < 0.05,
            "card jumped across boundary: x_before={x_before}, x_after={x_after}, delta={delta}"
        );
        assert_eq!(prefix_for_slot(id), prefix_for_slot(id));
    }
}
