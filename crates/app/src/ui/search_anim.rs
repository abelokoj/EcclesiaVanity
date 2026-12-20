//! Native 2D Canvas search animations rendered at 30 fps while vanity grinding is active.
//!
//! Includes four distinct, Day/Night-adaptive animations:
//! 1. [`SearchAnimStyle::PageScanner`]: Streaming wallet pages gliding beneath a centered
//!    magnifying lens that illuminates matching cards in accent color as they pass under the glass.
//! 2. [`SearchAnimStyle::RadarSweep`]: Concentric cryptographic sonar scope with rotating sweep
//!    wedge and pinging candidate address blips.
//! 3. [`SearchAnimStyle::OrbitalPrism`]: 3D-projected rotating Ethereum octahedron framed by
//!    counter-rotating tilted orbital rings and hash particles.
//! 4. [`SearchAnimStyle::HexTumbler`]: Six high-speed hex-reel tumbler columns (`0`-`F`) scanned
//!    by a glowing horizontal lock-on beam.

use std::f32::consts::{PI, TAU};

use nsh_core::{
    canvas::{LineCap, LineJoin},
    geometry::{Bounds, point, size},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use super::theme::colors;

/// Selectable live search animation displayed while GPU/CPU vanity search is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchAnimStyle {
    /// Streaming wallet cards passing under a gliding magnifying glass (default).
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
            Self::PageScanner => "Streaming wallet pages illuminated beneath a magnifying lens",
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

fn draw_search_animation(style: SearchAnimStyle, phase: f32, w: f32, h: f32) -> Painter {
    match style {
        SearchAnimStyle::PageScanner => draw_page_scanner(phase, w, h),
        SearchAnimStyle::RadarSweep => draw_radar_sweep(phase, w, h),
        SearchAnimStyle::OrbitalPrism => draw_orbital_prism(phase, w, h),
        SearchAnimStyle::HexTumbler => draw_hex_tumbler(phase, w, h),
    }
}

/// Page Scanner: wallet cards glide continuously right-to-left while a hovering magnifying
/// glass highlights every card passing inside its circular lens field.
fn draw_page_scanner(phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let surface = color(colors::SURFACE);
    let border = color(colors::BORDER);
    let muted = color(colors::MUTED);
    let faint = color(colors::FAINT);
    let text_col = color(colors::TEXT);

    let mut p = Painter::new()
        .line_cap(LineCap::Round)
        .line_join(LineJoin::Round);

    // Subtle track rails behind scrolling cards
    let cy = h * 0.50;
    p = p
        .stroke_color(border.opacity(0.45))
        .line_width(1.0)
        .begin_path()
        .move_to(6.0, cy - h * 0.34)
        .line_to(w - 6.0, cy - h * 0.34)
        .move_to(6.0, cy + h * 0.34)
        .line_to(w - 6.0, cy + h * 0.34)
        .stroke();

    // Streaming wallet page cards
    let card_w = (w * 0.25).clamp(24.0, 44.0);
    let card_h = (h * 0.56).clamp(32.0, 56.0);
    let pitch = card_w + 10.0;
    let total_span = pitch * 5.0;
    let scroll = (phase * 0.45).fract() * pitch;

    // Gentle orbital hover of the magnifying glass near the center
    let lens_cx = w * 0.50 + (phase * TAU * 0.5).sin() * (w * 0.06);
    let lens_cy = cy - 2.0 + (phase * TAU).cos() * (h * 0.05);
    let lens_r = (h * 0.30).clamp(15.0, 26.0);

    for i in 0..6 {
        let base_x = (i as f32) * pitch - scroll + (w - total_span) * 0.5;
        if base_x + card_w < 2.0 || base_x > w - 2.0 {
            continue;
        }
        let card_y = cy - card_h * 0.5;
        let card_cx = base_x + card_w * 0.5;
        let dist = ((card_cx - lens_cx).powi(2) + (cy - lens_cy).powi(2)).sqrt();
        let focus = (1.0 - dist / (lens_r * 1.45)).clamp(0.0, 1.0);
        let is_hit_card = i % 2 == 1;

        let card_fill = if focus > 0.25 {
            surface
        } else {
            surface.opacity(0.75)
        };
        let card_stroke = if focus > 0.35 {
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
            .stroke_color(card_stroke.opacity(0.45 + focus * 0.55))
            .line_width(1.1 + focus * 0.8)
            .begin_path()
            .round_rect(rect_bounds(base_x, card_y, card_w, card_h), px(5.0))
            .stroke();

        // Header dot & 3 hex lines inside each card; illuminate inside the lens!
        let bar_col = if focus > 0.3 {
            if is_hit_card {
                accent.opacity(0.45 + focus * 0.55)
            } else {
                info.opacity(0.4 + focus * 0.55)
            }
        } else {
            faint.opacity(0.55)
        };
        let pad_x = 5.0;
        let inner_w = (card_w - pad_x * 2.0).max(6.0);
        p = p
            .fill_color(bar_col)
            .begin_path()
            .arc(base_x + pad_x + 3.0, card_y + 8.0, 2.5, 0.0, TAU)
            .fill()
            .stroke_color(bar_col)
            .line_width(2.0)
            .begin_path()
            .move_to(base_x + pad_x + 8.0, card_y + 8.0)
            .line_to(base_x + pad_x + inner_w, card_y + 8.0)
            .move_to(base_x + pad_x, card_y + card_h * 0.44)
            .line_to(base_x + pad_x + inner_w * 0.85, card_y + card_h * 0.44)
            .move_to(base_x + pad_x, card_y + card_h * 0.64)
            .line_to(base_x + pad_x + inner_w * 0.68, card_y + card_h * 0.64)
            .move_to(base_x + pad_x, card_y + card_h * 0.82)
            .line_to(base_x + pad_x + inner_w * 0.92, card_y + card_h * 0.82)
            .stroke();
    }

    // Magnifying glass handle (angled 42 deg down-right)
    let angle = 0.74_f32;
    let h_start_x = lens_cx + angle.cos() * (lens_r + 1.0);
    let h_start_y = lens_cy + angle.sin() * (lens_r + 1.0);
    let h_end_x = lens_cx + angle.cos() * (lens_r + lens_r * 0.72);
    let h_end_y = lens_cy + angle.sin() * (lens_r + lens_r * 0.72);

    p = p
        .stroke_color(text_col.opacity(0.9))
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
        .fill_color(accent.opacity(0.14))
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

/// 2. Radar Sweep: concentric sonar scope with rotating beam and candidate hash blips.
fn draw_radar_sweep(phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let border = color(colors::BORDER);
    let faint = color(colors::FAINT);

    let cx = w * 0.5;
    let cy = h * 0.5;
    let max_r = (w.min(h) * 0.44).max(12.0);
    let sweep = (phase * TAU) % TAU;

    let mut p = Painter::new().line_cap(LineCap::Round);

    // Subtle concentric range rings + crosshairs
    for frac in [0.35_f32, 0.68, 1.0] {
        p = p
            .stroke_color(border.opacity(0.65))
            .line_width(1.0)
            .begin_path()
            .arc(cx, cy, max_r * frac, 0.0, TAU)
            .stroke();
    }
    p = p
        .stroke_color(faint.opacity(0.35))
        .line_width(0.9)
        .begin_path()
        .move_to(cx - max_r, cy)
        .line_to(cx + max_r, cy)
        .move_to(cx, cy - max_r)
        .line_to(cx, cy + max_r)
        .stroke();

    // Expanding sonar pulse ring
    let pulse_r = max_r * ((phase * 0.75).fract());
    let pulse_alpha = (1.0 - (phase * 0.75).fract()) * 0.45;
    p = p
        .stroke_color(accent.opacity(pulse_alpha))
        .line_width(1.5)
        .begin_path()
        .arc(cx, cy, pulse_r.max(2.0), 0.0, TAU)
        .stroke();

    // Rotating luminous sweep trail (6 layered radial spokes forming a smooth wedge)
    for k in 0..8 {
        let lag = (k as f32) * 0.11;
        let ang = sweep - lag;
        let alpha = (1.0 - (k as f32) / 8.0).powf(1.8) * 0.42;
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
    p = p
        .fill_color(accent)
        .begin_path()
        .arc(cx, cy, 3.0, 0.0, TAU)
        .fill();

    p
}

/// 3. Orbital Prism: 3D-projected rotating Ethereum octahedron inside tilted orbital rings.
fn draw_orbital_prism(phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let text_col = color(colors::TEXT);

    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.40).max(12.0);
    let spin = phase * TAU;

    let mut p = Painter::new()
        .line_cap(LineCap::Round)
        .line_join(LineJoin::Round);

    // Two counter-rotating tilted orbital rings drawn as smooth 36-segment polylines
    for (tilt, speed, col) in [(0.42_f32, 1.0_f32, info), (-0.42_f32, -1.35_f32, accent)] {
        let rx = r * 1.15;
        let ry = r * 0.38;
        let ct = tilt.cos();
        let st = tilt.sin();

        let mut path = p
            .stroke_color(col.opacity(0.36))
            .line_width(1.3)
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

    // Left shaded face & right lit face
    p = p
        .fill_color(accent.opacity(0.24))
        .begin_path()
        .move_to(cx, top_y)
        .line_to(left_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(ridge_x, mid_y)
        .close_path()
        .fill()
        .fill_color(accent.opacity(0.45))
        .begin_path()
        .move_to(cx, top_y)
        .line_to(right_x, mid_y)
        .line_to(cx, bot_y)
        .line_to(ridge_x, mid_y)
        .close_path()
        .fill();

    // Crisp diamond edges + inner center spine
    p = p
        .stroke_color(text_col.opacity(0.88))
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
        .stroke();

    p
}

/// 4. Hex Tumbler: six cascading hex columns swept by a glowing horizontal lock-on scanline.
fn draw_hex_tumbler(phase: f32, w: f32, h: f32) -> Painter {
    let accent = color(colors::ACCENT);
    let info = color(colors::INFO);
    let surface = color(colors::SURFACE);
    let border = color(colors::BORDER);
    let faint = color(colors::FAINT);

    let cols = 6usize;
    let pad_x = 8.0;
    let gap = 5.0;
    let col_w = ((w - pad_x * 2.0 - gap * ((cols - 1) as f32)) / (cols as f32)).max(8.0);
    let pad_y = 7.0;
    let track_h = (h - pad_y * 2.0).max(16.0);

    let mut p = Painter::new().line_cap(LineCap::Round);
    let scan_y = pad_y + track_h * (0.5 + 0.34 * (phase * TAU).sin());

    for col in 0..cols {
        let x = pad_x + (col as f32) * (col_w + gap);
        // Recessed slot background
        p = p
            .fill_color(surface.opacity(0.85))
            .begin_path()
            .round_rect(rect_bounds(x, pad_y, col_w, track_h), px(4.0))
            .fill()
            .stroke_color(border.opacity(0.65))
            .line_width(1.0)
            .begin_path()
            .round_rect(rect_bounds(x, pad_y, col_w, track_h), px(4.0))
            .stroke();

        // Cascading nibble segments inside each tumbler reel
        let speed = 0.8 + (col as f32) * 0.27;
        let offset = (phase * speed + (col as f32) * 0.19).fract();
        for seg in 0..4 {
            let frac = (offset + (seg as f32) * 0.25).fract();
            let sy = pad_y + 4.0 + frac * (track_h - 10.0);
            let dist = (sy - scan_y).abs();
            let lit = (1.0 - dist / (track_h * 0.28)).clamp(0.0, 1.0);
            let bar_col = if lit > 0.35 {
                if col % 2 == 0 {
                    accent.opacity(0.45 + lit * 0.55)
                } else {
                    info.opacity(0.45 + lit * 0.55)
                }
            } else {
                faint.opacity(0.45)
            };
            let bar_w = (col_w - 6.0).max(3.0);
            p = p
                .fill_color(bar_col)
                .begin_path()
                .round_rect(rect_bounds(x + 3.0, sy, bar_w, 4.0), px(2.0))
                .fill();
        }
    }

    // Sweeping luminous horizontal lock-on scanline
    p = p
        .stroke_color(accent.opacity(0.28))
        .line_width(6.0)
        .begin_path()
        .move_to(4.0, scan_y)
        .line_to(w - 4.0, scan_y)
        .stroke()
        .stroke_color(accent)
        .line_width(1.6)
        .begin_path()
        .move_to(4.0, scan_y)
        .line_to(w - 4.0, scan_y)
        .stroke();

    p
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
}
