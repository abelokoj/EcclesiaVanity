//! Native 2D Canvas search animations (v2) rendered at 30 fps while vanity grinding is active.
//!
//! Every animation shares an OpenSwap-inspired layered atmosphere:
//! - A subtle radial spotlight glow beneath the active scanning zone.
//! - A continuous parallax stream of authentic, valid hexadecimal EVM vanity prefixes (`0xC0DE`,
//!   `0xC0FFEE`, `0xFEED`, `0xBABE`, `0xDEAD`, `0xBADE`, `0xF00D`, `0xFADE`, `0x0000`, `0x0101`,
//!   ...) passing through the background as though being actively scanned.
//! - Smooth left/right edge fade vignettes so cards and hex prefixes enter and exit seamlessly.
//!
//! Four Day/Night-adaptive foreground styles:
//! 1. [`SearchAnimStyle::PageScanner`]: Continuous conveyor of wallet cards packed with real EVM
//!    hex prefixes gliding seamlessly beneath a hovering magnifying lens.
//! 2. [`SearchAnimStyle::RadarSweep`]: Concentric cryptographic sonar scope with rotating sweep
//!    beam and pinging candidate address blips.
//! 3. [`SearchAnimStyle::OrbitalPrism`]: 3D-projected rotating Ethereum octahedron framed by
//!    counter-rotating tilted orbital rings and hash sparks.
//! 4. [`SearchAnimStyle::HexTumbler`]: Cascading vertical hex-reel columns tumbling live EVM
//!    vanity hex prefixes through a glowing horizontal lock-on scanline.

use std::f32::consts::{PI, TAU};

use nsh_core::{
    canvas::{CanvasGradient, CanvasTextAlign, CanvasTextBaseline, LineCap, LineJoin},
    geometry::{Bounds, point, size},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use super::theme::colors;

/// Curated 48-entry catalog of catchy, 100% valid hexadecimal (`0-9`, `A-F`) EVM vanity address
/// beginnings rendered across the background stream, Page Scanner cards, and Hex Tumbler reels.
pub const VANITY_BG_PREFIXES: [&str; 48] = [
    "0xC0DE", "0xC0FFEE", "0xFEED", "0xBABE", "0xDEAD", "0xBADE", "0xF00D", "0xFADE", "0x0000",
    "0x0101", "0xBEEF", "0xCAFE", "0xFACE", "0xACED", "0xBEAD", "0xDEED", "0xC001", "0xABBA",
    "0xDADA", "0xF001", "0xD00D", "0x1DEA", "0xDEC0DE", "0xDEFACE", "0xFACADE", "0xACCEDE",
    "0xC0DED", "0xFADED", "0xBEADED", "0xABE1", "0x1337", "0x7777", "0x8888", "0xFFFF", "0xAAAA",
    "0xCCCC", "0x0ACE", "0xB10C", "0xD1CE", "0x1CED", "0xA1DE", "0xCE11", "0xCA11", "0xFA11",
    "0xB01D", "0xD011", "0x0DD0", "0x0007",
];

/// Selectable live search animation displayed while GPU/CPU vanity search is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchAnimStyle {
    /// Continuous wallet card conveyor filled with live EVM hex codes beneath a glass lens (default).
    #[default]
    PageScanner,
    /// Concentric cryptographic sonar radar sweep with live candidate blips.
    RadarSweep,
    /// Rotating 3D Ethereum octahedron core with tilted counter-rotating orbital rings.
    OrbitalPrism,
    /// Cascading vertical hex-reel columns tumbling live EVM vanity hex prefixes through a scanline.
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
                "Continuous hex-code wallet cards illuminated beneath a magnifying lens"
            }
            Self::RadarSweep => "Concentric sonar sweep beam pinging candidate address blips",
            Self::OrbitalPrism => "3D rotating Ethereum octahedron inside tilted orbital rings",
            Self::HexTumbler => {
                "Cascading EVM hex-prefix reels swept by a glowing lock-on scanline"
            }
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
/// hex prefixes (`0xC0DE`, `0xC0FFEE`, `0xFEED`, `0xBABE`, `0xDEAD`, `0xBADE`, `0x0000`, ...)
/// behind every search animation so candidates appear continuously scanned in the background.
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

    let compact = h < 66.0;
    let font_spec = if compact {
        "600 8px monospace"
    } else {
        "600 9.5px monospace"
    };
    let token_pitch = if compact { 44.0_f32 } else { 54.0_f32 };

    // Keep Page Scanner & Hex Tumbler backdrops softer so foreground hex codes pop cleanly
    let base_alpha = match style {
        SearchAnimStyle::PageScanner => 0.20_f32,
        SearchAnimStyle::HexTumbler => 0.22_f32,
        SearchAnimStyle::RadarSweep | SearchAnimStyle::OrbitalPrism => 0.34_f32,
    };

    let lanes: [(f32, f32, i64); 3] = [(0.14, 0.55, 0), (0.50, 0.75, 17), (0.86, 0.65, 31)];

    p = p
        .font(font_spec)
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    let visible_tokens = ((w / token_pitch).ceil() as i64) + 3;

    for (lane_idx, (y_frac, speed, salt)) in lanes.into_iter().enumerate() {
        if (style == SearchAnimStyle::PageScanner || style == SearchAnimStyle::HexTumbler)
            && lane_idx == 1
        {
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

            let center_dist = ((x + token_pitch * 0.45) - cx).abs() / (w * 0.52).max(1.0);
            let boost = (1.0 - center_dist).clamp(0.0, 1.0);
            let is_special = stream_id.rem_euclid(5) == 0;

            let col = if is_special && boost > 0.35 {
                accent.opacity(base_alpha + boost * 0.32)
            } else if stream_id.rem_euclid(7) == 0 && boost > 0.30 {
                info.opacity(base_alpha + boost * 0.26)
            } else {
                faint.opacity(base_alpha * 0.72 + boost * 0.14)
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

/// Page Scanner (v2): continuous persistent-ID conveyor of wallet cards packed with 3 rows of
/// real EVM vanity hex codes (`0xC0DE`, `0xF00D`, `0xDEAD`, `0xBADE`, `0xC0FFEE`, ...) gliding
/// seamlessly right-to-left beneath a hovering magnifying lens.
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
        .stroke_color(border.opacity(0.36))
        .line_width(1.0)
        .begin_path()
        .move_to(4.0, cy - h * 0.36)
        .line_to(w - 4.0, cy - h * 0.36)
        .move_to(4.0, cy + h * 0.36)
        .line_to(w - 4.0, cy + h * 0.36)
        .stroke();

    // Roomier cards so all 3 lines of real EVM hex codes stay razor-sharp and readable
    let card_w = (w * 0.30).clamp(44.0, 74.0);
    let card_h = (h * 0.62).clamp(36.0, 58.0);
    let pitch = card_w + 10.0;

    let total_cards = phase * 1.25;
    let base_id = total_cards.floor() as i64;
    let frac = total_cards.fract();
    let visible_slots = ((w / pitch).ceil() as i64) + 2;

    // Energetic seamless orbital hover of the magnifying glass matching the brisker scan speed
    let lens_cx = w * 0.50 + (phase * TAU).sin() * (w * 0.05);
    let lens_cy = cy - 1.5 + (phase * TAU).cos() * (h * 0.045);
    let lens_r = (h * 0.33).clamp(16.0, 29.0);

    let card_font = if compact {
        "700 7.5px monospace"
    } else {
        "700 9px monospace"
    };
    p = p
        .font(card_font)
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle);

    let row_y_fracs: [f32; 3] = [0.24, 0.52, 0.80];

    for slot in -1..=visible_slots {
        let base_x = (slot as f32 - frac) * pitch;
        if base_x + card_w < -6.0 || base_x > w + 6.0 {
            continue;
        }
        let card_id = base_id + slot;
        let card_y = cy - card_h * 0.5;
        let card_cx = base_x + card_w * 0.5;

        let edge_fade = ((card_cx / (w * 0.14)).min((w - card_cx) / (w * 0.14))).clamp(0.15, 1.0);
        let dist = ((card_cx - lens_cx).powi(2) + (cy - lens_cy).powi(2)).sqrt();
        let focus = (1.0 - dist / (lens_r * 1.50)).clamp(0.0, 1.0);
        let is_hit_card = card_id.rem_euclid(2) == 0;

        let card_fill = surface.opacity((0.80 + focus * 0.18) * edge_fade);
        let card_stroke = if focus > 0.25 {
            if is_hit_card { accent } else { info }
        } else {
            border
        };

        // Card shell
        p = p
            .fill_color(card_fill)
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(5.5))
            .fill()
            .stroke_color(card_stroke.opacity((0.45 + focus * 0.55) * edge_fade))
            .line_width(1.1 + focus * 0.85)
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(5.5))
            .stroke();

        let pad_x = 5.5;
        let inner_w = (card_w - pad_x * 2.0).max(10.0);

        // Three lines of authentic EVM vanity hex prefixes per card (replacing all plain bars)
        for (row_idx, y_frac) in row_y_fracs.into_iter().enumerate() {
            let row_y = card_y + card_h * y_frac;
            let hex_code = prefix_for_slot(card_id * 3 + row_idx as i64);

            // Illuminate the row closest to the magnifying lens center most brightly
            let row_dist = ((card_cx - lens_cx).powi(2) + (row_y - lens_cy).powi(2)).sqrt();
            let row_focus = (1.0 - row_dist / (lens_r * 1.38)).clamp(0.0, 1.0);

            let row_col = if row_focus > 0.34 {
                if row_idx == 1 || is_hit_card {
                    accent.opacity((0.62 + row_focus * 0.38) * edge_fade)
                } else {
                    info.opacity((0.58 + row_focus * 0.42) * edge_fade)
                }
            } else if focus > 0.20 {
                text_col.opacity((0.55 + focus * 0.30) * edge_fade)
            } else if row_idx == 0 {
                muted.opacity(0.76 * edge_fade)
            } else {
                faint.opacity(0.62 * edge_fade)
            };

            p = p.fill_color(row_col).fill_text_max_width(
                hex_code,
                base_x + pad_x,
                row_y,
                px(inner_w),
            );
        }
    }

    // Magnifying glass handle (angled 42 deg down-right)
    let angle = 0.74_f32;
    let h_start_x = lens_cx + angle.cos() * (lens_r + 1.0);
    let h_start_y = lens_cy + angle.sin() * (lens_r + 1.0);
    let h_end_x = lens_cx + angle.cos() * (lens_r + lens_r * 0.70);
    let h_end_y = lens_cy + angle.sin() * (lens_r + lens_r * 0.70);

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
        .fill_color(accent.opacity(0.11))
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

    let pulse_frac = (phase * 0.5).fract();
    let pulse_r = max_r * pulse_frac;
    let pulse_alpha = (1.0 - pulse_frac) * 0.48;
    p = p
        .stroke_color(accent.opacity(pulse_alpha))
        .line_width(1.5)
        .begin_path()
        .arc(cx, cy, pulse_r.max(2.0), 0.0, TAU)
        .stroke();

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

    p = p
        .stroke_color(accent)
        .line_width(2.0)
        .begin_path()
        .move_to(cx, cy)
        .line_to(cx + sweep.cos() * max_r, cy + sweep.sin() * max_r)
        .stroke();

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

/// Hex Tumbler (v2): cascading vertical hex-reel columns tumbling live EVM vanity hex prefixes
/// (`0xF00D`, `0xDEAD`, `0xBADE`, `0xC0FFEE`, `0xC0DE`, ...) smoothly through a glowing horizontal
/// lock-on scanline (replacing all plain placeholder bars with real hex codes).
fn draw_hex_tumbler(mut p: Painter, phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let surface = color(colors::SURFACE);
    let border = color(colors::BORDER);
    let muted = color(colors::MUTED);
    let faint = color(colors::FAINT);

    // 3 columns in compact thumbnails, 4 columns in wider banner viewports so every hex prefix
    // renders at full crisp legibility without crowding.
    let cols = if w >= 210.0 { 4usize } else { 3usize };
    let pad_x = 12.0;
    let gap = 6.0;
    let col_w = ((w - pad_x * 2.0 - gap * ((cols - 1) as f32)) / (cols as f32)).max(28.0);
    let pad_y = 7.0;
    let track_h = (h - pad_y * 2.0).max(20.0);

    let compact = h < 66.0;
    let reel_font = if compact {
        "700 7.5px monospace"
    } else {
        "700 9px monospace"
    };
    let row_pitch = if compact { 14.5_f32 } else { 18.0_f32 };
    let scan_y = pad_y + track_h * (0.5 + 0.30 * (phase * TAU * 0.5).sin());

    p = p
        .font(reel_font)
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle);

    let visible_rows = ((track_h / row_pitch).ceil() as i64) + 2;

    for col in 0..cols {
        let x = pad_x + (col as f32) * (col_w + gap);
        let col_cx = x + col_w * 0.5;
        let slot_bounds = rect_bounds(x, pad_y, col_w, track_h);

        // Recessed translucent reel window
        p = p
            .fill_color(surface.opacity(0.76))
            .begin_path()
            .round_rect(slot_bounds, px(5.0))
            .fill()
            .stroke_color(border.opacity(0.68))
            .line_width(1.0)
            .begin_path()
            .round_rect(slot_bounds, px(5.0))
            .stroke();

        // Clip tumbling EVM hex prefixes cleanly inside each vertical reel window
        p = p
            .save()
            .begin_path()
            .round_rect(slot_bounds, px(5.0))
            .clip();

        // Continuous persistent-ID vertical scroll (staggered speed per reel)
        let speed = 0.75 + (col as f32) * 0.25;
        let total_rows = phase * speed;
        let base_row = total_rows.floor() as i64;
        let frac = total_rows.fract();
        let col_salt = (col as i64) * 11;

        for r in -1..=visible_rows {
            // Smooth downward cascade: increasing `frac` moves every token downward continuously
            let y = pad_y + (r as f32 + frac) * row_pitch;
            if y < pad_y - row_pitch || y > pad_y + track_h + row_pitch {
                continue;
            }
            let row_id = base_row - r;
            let code = prefix_for_slot(row_id + col_salt);
            let dist = (y - scan_y).abs();
            let lit = (1.0 - dist / (row_pitch * 1.15)).clamp(0.0, 1.0);

            // Soft glow pill right behind the hex code crossing the lock-on scanline
            if lit > 0.45 {
                let hi_col = if col % 2 == 0 { accent } else { info };
                p = p
                    .fill_color(hi_col.opacity((lit - 0.45) * 0.30))
                    .begin_path()
                    .round_rect(
                        rect_bounds(x + 2.5, y - row_pitch * 0.42, col_w - 5.0, row_pitch * 0.84),
                        px(3.0),
                    )
                    .fill();
            }

            let txt_col = if lit > 0.35 {
                if col % 2 == 0 {
                    accent.opacity(0.60 + lit * 0.40)
                } else {
                    info.opacity(0.60 + lit * 0.40)
                }
            } else if lit > 0.08 {
                muted.opacity(0.65)
            } else {
                faint.opacity(0.55)
            };

            p = p.fill_color(txt_col).fill_text_max_width(
                code,
                col_cx,
                y,
                px((col_w - 6.0).max(12.0)),
            );
        }

        p = p.restore();
    }

    // Glowing horizontal lock-on scanline sweeping across all reels
    p.stroke_color(accent.opacity(0.24))
        .line_width(7.0)
        .begin_path()
        .move_to(6.0, scan_y)
        .line_to(w - 6.0, scan_y)
        .stroke()
        .stroke_color(accent.opacity(0.92))
        .line_width(1.5)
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
    fn page_scanner_slot_mapping_is_continuous_across_integer_boundaries() {
        let pitch = 58.0_f32;
        let phase_before = 0.799_f32; // total_cards = 0.99875
        let phase_after = 0.801_f32; // total_cards = 1.00125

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
