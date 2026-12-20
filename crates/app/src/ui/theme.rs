//! Tactile Graphite & Paper design system inspired by Native Shell's gallery styling.
//!
//! Uses adaptive light/dark colors (`AdaptiveColor`), subtle top-to-bottom lighting gradients,
//! specular 1px inner highlights, lifted drop shadows (`Finish`), and spring motion presets.

use nsh_core::{
    animation::{Curve, EaseMode},
    element::{
        AdaptiveColor, BoxShadow, Easing, Rgba, Spring, StyleRefinement, Styled, Timing,
        percentage, rgb, rgba,
    },
    geometry::px,
};

/// `#rrggbb` at opacity `alpha`.
pub(crate) const fn rgb_a(hex: u32, alpha: f32) -> Rgba {
    rgba(hex << 8 | (alpha * 255.0 + 0.5) as u32)
}

/// Adaptive color pair `(light, dark)`.
const fn tone(light: Rgba, dark: Rgba) -> AdaptiveColor {
    AdaptiveColor {
        light: light.to_hsla(),
        dark: dark.to_hsla(),
    }
}

/// Semantic adaptive color roles (switch light/dark natively with zero view rebuild).
pub(crate) mod colors {
    use super::{AdaptiveColor, rgb, tone};

    /// Base canvas behind elevated cards.
    pub(crate) const BACKGROUND: AdaptiveColor = tone(rgb(0xf4f4f2), rgb(0x101113));
    /// Elevated card surface.
    pub(crate) const SURFACE: AdaptiveColor = tone(rgb(0xffffff), rgb(0x18191c));
    /// Recessed inset surface inside a card.
    pub(crate) const INSET: AdaptiveColor = tone(rgb(0xf0f0ec), rgb(0x0c0d0f));
    /// Tactile control surface (buttons, inputs, tiles).
    pub(crate) const RAISED: AdaptiveColor = tone(rgb(0xfbfbf9), rgb(0x24262a));
    /// Card and control borders.
    pub(crate) const BORDER: AdaptiveColor = tone(rgb(0xd8d8d1), rgb(0x2c2e33));
    /// Hairline dividers inside insets.
    pub(crate) const LINE: AdaptiveColor = tone(rgb(0xe2e2dc), rgb(0x24262a));
    /// Primary foreground text.
    pub(crate) const TEXT: AdaptiveColor = tone(rgb(0x16171a), rgb(0xeceef1));
    /// Secondary muted text.
    pub(crate) const MUTED: AdaptiveColor = tone(rgb(0x5f636a), rgb(0x8d9198));
    /// Quiet annotations and tabular hints.
    pub(crate) const FAINT: AdaptiveColor = tone(rgb(0x9a9ea4), rgb(0x5a5e65));
    /// Citrus accent foreground (highlights, icons, addresses).
    pub(crate) const ACCENT: AdaptiveColor = tone(rgb(0x4a840a), rgb(0xc8f26d));
    /// Citrus accent button fill.
    pub(crate) const ACCENT_FILL: AdaptiveColor = tone(rgb(0xc8f26d), rgb(0xc8f26d));
    /// High-contrast ink over `ACCENT_FILL`.
    pub(crate) const ON_ACCENT: AdaptiveColor = tone(rgb(0x13160c), rgb(0x13160c));
    /// High-contrast neutral primary action surface.
    pub(crate) const LIGHT: AdaptiveColor = tone(rgb(0x16171a), rgb(0xeef0f2));
    /// Foreground over `LIGHT`.
    pub(crate) const ON_LIGHT: AdaptiveColor = tone(rgb(0xffffff), rgb(0x111214));
    /// Toggle track when off.
    pub(crate) const TRACK: AdaptiveColor = tone(rgb(0xe2e2dd), rgb(0x24262a));
    /// Toggle knob when off.
    pub(crate) const KNOB: AdaptiveColor = tone(rgb(0xffffff), rgb(0x8d9198));
    /// Code / hex foreground inside recessed wells.
    pub(crate) const CODE: AdaptiveColor = tone(rgb(0x2a2d33), rgb(0xd9dde3));
    /// Informational blue.
    pub(crate) const INFO: AdaptiveColor = tone(rgb(0x3d63d1), rgb(0x7ea8ff));
    /// Amber warning.
    pub(crate) const WARN: AdaptiveColor = tone(rgb(0xb26a00), rgb(0xffb547));
    /// Destructive crimson.
    pub(crate) const DANGER: AdaptiveColor = tone(rgb(0xd43a4a), rgb(0xff6170));
    /// Active/positive emerald.
    pub(crate) const UP: AdaptiveColor = tone(rgb(0x138a5a), rgb(0x45d49a));
}

/// Translucent tinted fills for badges and status banners.
pub(crate) mod tints {
    use super::{AdaptiveColor, rgb_a, tone};

    pub(crate) const ACCENT: AdaptiveColor = tone(rgb_a(0x7caa14, 0.14), rgb_a(0xc8f26d, 0.14));
    pub(crate) const INFO: AdaptiveColor = tone(rgb_a(0x3d63d1, 0.10), rgb_a(0x7ea8ff, 0.16));
    pub(crate) const WARN: AdaptiveColor = tone(rgb_a(0xb26a00, 0.11), rgb_a(0xffb547, 0.16));
    pub(crate) const DANGER: AdaptiveColor = tone(rgb_a(0xd43a4a, 0.10), rgb_a(0xff6170, 0.16));
    pub(crate) const UP: AdaptiveColor = tone(rgb_a(0x138a5a, 0.10), rgb_a(0x45d49a, 0.16));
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
    pub(crate) const fn color(self) -> AdaptiveColor {
        match self {
            Self::Neutral => colors::MUTED,
            Self::Accent => colors::ACCENT,
            Self::Info => colors::INFO,
            Self::Warn => colors::WARN,
            Self::Danger => colors::DANGER,
            Self::Up => colors::UP,
        }
    }

    pub(crate) const fn tint(self) -> AdaptiveColor {
        match self {
            Self::Neutral => colors::RAISED,
            Self::Accent => tints::ACCENT,
            Self::Info => tints::INFO,
            Self::Warn => tints::WARN,
            Self::Danger => tints::DANGER,
            Self::Up => tints::UP,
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

struct Look {
    fill: Option<AdaptiveColor>,
    stops: &'static [(AdaptiveColor, f32)],
    light: &'static [BoxShadow],
    dark: &'static [BoxShadow],
    border: Option<AdaptiveColor>,
}

const fn stop(light: Rgba, dark: Rgba, at: f32) -> (AdaptiveColor, f32) {
    (tone(light, dark), at)
}

const CARD: Look = Look {
    fill: None,
    stops: &[
        stop(rgb(0xffffff), rgb(0x1b1c20), 0.0),
        stop(rgb(0xfdfdfc), rgb(0x191a1d), 1.0),
    ],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
        drop_shadow(1.0, 1.0, rgb_a(INK, 0.04)),
        lift_shadow(12.0, 28.0, -16.0, rgb_a(INK, 0.16)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.04)),
        lift_shadow(14.0, 32.0, -18.0, rgb_a(BLACK, 0.65)),
    ],
    border: None,
};

const INSET: Look = Look {
    fill: None,
    stops: &[],
    light: &[inner_shadow(1.0, 2.0, 0.0, rgb_a(INK, 0.07))],
    dark: &[inner_shadow(1.0, 3.0, 0.0, rgb_a(BLACK, 0.55))],
    border: None,
};

const RAISED: Look = Look {
    fill: None,
    stops: &[
        stop(rgb(0xffffff), rgb(0x2b2d32), 0.0),
        stop(rgb(0xf6f6f2), rgb(0x24262a), 1.0),
    ],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
        drop_shadow(1.0, 1.0, rgb_a(INK, 0.06)),
        lift_shadow(5.0, 12.0, -6.0, rgb_a(INK, 0.18)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.07)),
        drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
        lift_shadow(6.0, 14.0, -7.0, rgb_a(BLACK, 0.7)),
    ],
    border: None,
};

const LIGHT: Look = Look {
    fill: None,
    stops: &[
        stop(rgb(0x2e3035), rgb(0xfbfbfc), 0.0),
        stop(rgb(0x1b1c20), rgb(0xe3e5e8), 1.0),
    ],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.16)),
        drop_shadow(1.0, 1.0, rgb_a(INK, 0.2)),
        lift_shadow(7.0, 14.0, -7.0, rgb_a(INK, 0.5)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
        drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
        lift_shadow(8.0, 18.0, -8.0, rgb_a(BLACK, 0.75)),
    ],
    border: None,
};

const ACCENT: Look = Look {
    fill: None,
    stops: &[
        stop(rgb(0xd6f78a), rgb(0xd6f78a), 0.0),
        stop(rgb(0xc1ea5c), rgb(0xc1ea5c), 1.0),
    ],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.6)),
        drop_shadow(1.0, 1.0, rgb_a(0x506e0a, 0.2)),
        lift_shadow(7.0, 14.0, -7.0, rgb_a(0x6e9614, 0.45)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.55)),
        drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
        lift_shadow(8.0, 20.0, -9.0, rgb_a(0xc8f26d, 0.35)),
    ],
    border: None,
};

const DANGER: Look = Look {
    fill: None,
    stops: &[
        stop(rgb(0xe04858), rgb(0xff6b79), 0.0),
        stop(rgb(0xc93040), rgb(0xe04958), 1.0),
    ],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.25)),
        drop_shadow(1.0, 1.0, rgb_a(INK, 0.2)),
        lift_shadow(7.0, 14.0, -7.0, rgb_a(0xd43a4a, 0.45)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.2)),
        drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
        lift_shadow(8.0, 18.0, -8.0, rgb_a(0xff6170, 0.35)),
    ],
    border: None,
};

const TRACK: Look = Look {
    fill: None,
    stops: &[],
    light: &[inner_shadow(1.0, 2.0, 0.0, rgb_a(INK, 0.08))],
    dark: &[inner_shadow(1.0, 2.0, 0.0, rgb_a(BLACK, 0.5))],
    border: None,
};

const KNOB: Look = Look {
    fill: None,
    stops: &[],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
        drop_shadow(1.0, 4.0, rgb_a(INK, 0.28)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.35)),
        drop_shadow(2.0, 6.0, rgb_a(BLACK, 0.45)),
    ],
    border: None,
};

const PILL: Look = Look {
    fill: Some(tone(rgb(0xffffff), rgb(0x2b2d32))),
    stops: &[
        stop(rgb(0xffffff), rgb(0x2f3136), 0.0),
        stop(rgb(0xf6f6f2), rgb(0x2a2c30), 1.0),
    ],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb(WHITE)),
        drop_shadow(1.0, 1.0, rgb_a(INK, 0.06)),
        lift_shadow(5.0, 12.0, -6.0, rgb_a(INK, 0.18)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.08)),
        drop_shadow(1.0, 1.0, rgb_a(BLACK, 0.4)),
        lift_shadow(6.0, 14.0, -7.0, rgb_a(BLACK, 0.7)),
    ],
    border: Some(tone(rgb_a(INK, 0.14), rgb_a(WHITE, 0.08))),
};

const CHIP: Look = Look {
    fill: None,
    stops: &[],
    light: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.65)),
        inner_shadow(-1.0, 0.0, 0.0, rgb_a(INK, 0.04)),
    ],
    dark: &[
        inner_shadow(1.0, 0.0, 0.0, rgb_a(WHITE, 0.07)),
        inner_shadow(-1.0, 0.0, 0.0, rgb_a(BLACK, 0.18)),
    ],
    border: None,
};

impl Finish {
    fn look(self) -> &'static Look {
        match self {
            Self::Card => &CARD,
            Self::Inset => &INSET,
            Self::Raised => &RAISED,
            Self::Light => &LIGHT,
            Self::Accent => &ACCENT,
            Self::Danger => &DANGER,
            Self::Track => &TRACK,
            Self::Knob => &KNOB,
            Self::Pill => &PILL,
            Self::Chip => &CHIP,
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
        match look.stops {
            [(from, from_at), rest @ ..] if !rest.is_empty() => {
                this = this
                    .bg_linear_to_b()
                    .gradient_from(*from)
                    .gradient_from_position(percentage(*from_at));
                let (to, to_at) = rest[rest.len() - 1];
                this.gradient_to(to).gradient_to_position(percentage(to_at))
            }
            _ => this,
        }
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
