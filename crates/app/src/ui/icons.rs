//! Crisp 20x20 vector stroke glyphs rendered natively on NSH's canvas engine.

use std::f32::consts::TAU;

use nsh_core::{
    canvas::{LineCap, LineJoin},
    element::{JsObject, PropEnum},
    geometry::{Bounds, point, size},
    prelude::*,
};

/// Named icon glyph for Ecclesia Vanity controls and card headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum IconName {
    /// Security privacy shield (active).
    #[default]
    Shield,
    /// Privacy shield crossed out (capture allowed).
    ShieldOff,
    /// Cryptographic key.
    Key,
    /// GPU / compute processor chip.
    Cpu,
    /// Magnifier / vanity filter.
    Search,
    /// Filled play triangle.
    Play,
    /// Filled stop square.
    Stop,
    /// Visible eye (reveal secrets).
    Eye,
    /// Crossed eye (hide secrets).
    EyeOff,
    /// Overlapping clipboard sheets.
    Copy,
    /// Download / export arrow.
    Download,
    /// Vault / stacked database cylinder.
    Vault,
    /// Padlock (privacy lock).
    Lock,
    /// Sun rays (light appearance).
    Sun,
    /// Crescent moon (dark appearance).
    Moon,
    /// Refresh arrows.
    Refresh,
    /// Trash bin.
    Trash,
    /// Check mark.
    Check,
    /// Folder / file picker.
    Folder,
    /// Plus sign for adding dynamic filter rows or widening sidebar.
    Plus,
    /// Minus sign for narrowing sidebar width.
    Minus,
    /// Cross sign for removing dynamic filter rows.
    X,
    /// Downward chevron for dropdown triggers.
    ChevronDown,
    /// Leftward chevron for collapsing the left sidebar.
    ChevronLeft,
    /// Rightward chevron for expanding the left sidebar.
    ChevronRight,
    /// Left sidebar panel glyph.
    PanelLeft,
    /// Right docked panel glyph (dock Settings back inside main window).
    PanelRight,
    /// Standalone pop-out window glyph (undock Settings into its own window).
    PopOut,
    /// Leftward arrow glyph (Quiet-style Settings back/close action).
    ArrowLeft,
    /// Circled info glyph for the About Settings page.
    Info,
    /// Settings gear glyph.
    Settings,
}

nsh_core::static_reactive!(IconName: IconName);

fn rect_bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Points> {
    Bounds {
        origin: point(px(x), px(y)),
        size: size(px(w), px(h)),
    }
}

fn stroke_poly(p: Painter, pts: &[f32]) -> Painter {
    let mut p = p.begin_path().move_to(pts[0], pts[1]);
    for xy in pts[2..].chunks(2) {
        p = p.line_to(xy[0], xy[1]);
    }
    p.stroke()
}

fn round_box(p: Painter, x: f32, y: f32, w: f32, h: f32, r: f32) -> Painter {
    p.begin_path()
        .round_rect(rect_bounds(x, y, w, h), px(r))
        .stroke()
}

fn ring(p: Painter, cx: f32, cy: f32, r: f32, fill: bool) -> Painter {
    let p = p.begin_path().arc(cx, cy, r, 0.0, TAU);
    if fill { p.fill() } else { p.stroke() }
}

impl IconName {
    fn draw(self, c: Painter) -> Painter {
        match self {
            Self::Shield => {
                let c = stroke_poly(
                    c,
                    &[
                        10.0, 2.5, 16.5, 5.0, 16.5, 10.5, 13.5, 15.2, 10.0, 17.5, 6.5, 15.2, 3.5,
                        10.5, 3.5, 5.0, 10.0, 2.5,
                    ],
                );
                stroke_poly(c, &[7.3, 10.2, 9.3, 12.2, 13.2, 8.2])
            }
            Self::ShieldOff => {
                let c = stroke_poly(
                    c,
                    &[
                        10.0, 2.5, 16.5, 5.0, 16.5, 10.5, 13.5, 15.2, 10.0, 17.5, 6.5, 15.2, 3.5,
                        10.5, 3.5, 5.0, 10.0, 2.5,
                    ],
                );
                stroke_poly(c, &[4.0, 16.0, 16.0, 4.0])
            }
            Self::Key => {
                let c = ring(c, 7.0, 10.0, 3.4, false);
                let c = stroke_poly(c, &[10.4, 10.0, 17.5, 10.0]);
                let c = stroke_poly(c, &[14.5, 10.0, 14.5, 13.0]);
                stroke_poly(c, &[17.0, 10.0, 17.0, 12.5])
            }
            Self::Cpu => {
                let c = round_box(c, 5.5, 5.5, 9.0, 9.0, 2.0);
                let c = round_box(c, 8.2, 8.2, 3.6, 3.6, 0.8);
                let c = stroke_poly(c, &[8.0, 2.5, 8.0, 5.5]);
                let c = stroke_poly(c, &[12.0, 2.5, 12.0, 5.5]);
                let c = stroke_poly(c, &[8.0, 14.5, 8.0, 17.5]);
                let c = stroke_poly(c, &[12.0, 14.5, 12.0, 17.5]);
                let c = stroke_poly(c, &[2.5, 8.0, 5.5, 8.0]);
                let c = stroke_poly(c, &[2.5, 12.0, 5.5, 12.0]);
                let c = stroke_poly(c, &[14.5, 8.0, 17.5, 8.0]);
                stroke_poly(c, &[14.5, 12.0, 17.5, 12.0])
            }
            Self::Search => {
                let c = ring(c, 9.0, 9.0, 5.2, false);
                stroke_poly(c, &[12.8, 12.8, 17.0, 17.0])
            }
            Self::Play => c
                .begin_path()
                .move_to(6.0, 4.5)
                .line_to(16.0, 10.0)
                .line_to(6.0, 15.5)
                .close_path()
                .fill(),
            Self::Stop => c
                .begin_path()
                .round_rect(rect_bounds(5.0, 5.0, 10.0, 10.0), px(2.0))
                .fill(),
            Self::Eye => {
                let c = stroke_poly(c, &[2.5, 10.0, 6.0, 6.2, 10.0, 5.2, 14.0, 6.2, 17.5, 10.0]);
                let c = stroke_poly(
                    c,
                    &[2.5, 10.0, 6.0, 13.8, 10.0, 14.8, 14.0, 13.8, 17.5, 10.0],
                );
                ring(c, 10.0, 10.0, 2.2, false)
            }
            Self::EyeOff => {
                let c = stroke_poly(c, &[2.5, 10.0, 6.0, 6.2, 10.0, 5.2, 14.0, 6.2, 17.5, 10.0]);
                let c = stroke_poly(
                    c,
                    &[2.5, 10.0, 6.0, 13.8, 10.0, 14.8, 14.0, 13.8, 17.5, 10.0],
                );
                stroke_poly(c, &[3.5, 16.5, 16.5, 3.5])
            }
            Self::Copy => {
                let c = round_box(c, 7.0, 7.0, 9.5, 10.0, 2.0);
                stroke_poly(c, &[12.5, 7.0, 12.5, 4.0, 4.0, 4.0, 4.0, 13.5, 7.0, 13.5])
            }
            Self::Download => {
                let c = stroke_poly(c, &[10.0, 3.5, 10.0, 13.0]);
                let c = stroke_poly(c, &[6.5, 9.8, 10.0, 13.2, 13.5, 9.8]);
                stroke_poly(c, &[4.0, 16.2, 16.0, 16.2])
            }
            Self::Vault => {
                let c = round_box(c, 3.5, 3.5, 13.0, 13.0, 2.8);
                let c = ring(c, 10.0, 10.0, 2.8, false);
                stroke_poly(c, &[10.0, 10.0, 12.2, 8.2])
            }
            Self::Lock => {
                let c = round_box(c, 4.5, 9.0, 11.0, 8.0, 2.2);
                let c = stroke_poly(
                    c,
                    &[
                        7.0, 9.0, 7.0, 6.2, 8.0, 4.5, 10.0, 4.0, 12.0, 4.5, 13.0, 6.2, 13.0, 9.0,
                    ],
                );
                ring(c, 10.0, 13.0, 1.1, true)
            }
            Self::Sun => {
                let c = ring(c, 10.0, 10.0, 3.2, false);
                let c = stroke_poly(c, &[10.0, 2.8, 10.0, 4.8]);
                let c = stroke_poly(c, &[10.0, 15.2, 10.0, 17.2]);
                let c = stroke_poly(c, &[2.8, 10.0, 4.8, 10.0]);
                let c = stroke_poly(c, &[15.2, 10.0, 17.2, 10.0]);
                let c = stroke_poly(c, &[4.9, 4.9, 6.3, 6.3]);
                let c = stroke_poly(c, &[13.7, 13.7, 15.1, 15.1]);
                let c = stroke_poly(c, &[15.1, 4.9, 13.7, 6.3]);
                stroke_poly(c, &[6.3, 13.7, 4.9, 15.1])
            }
            Self::Moon => stroke_poly(
                c,
                &[
                    13.5, 4.2, 10.0, 4.5, 6.8, 6.8, 5.5, 10.5, 6.8, 14.2, 10.2, 16.0, 14.2, 15.4,
                    16.0, 13.5, 12.2, 13.0, 10.2, 10.5, 10.8, 7.0, 13.5, 4.2,
                ],
            ),
            Self::Refresh => {
                let c = stroke_poly(c, &[16.0, 6.5, 13.5, 4.5, 9.5, 4.2, 6.0, 6.2, 4.5, 10.0]);
                let c = stroke_poly(c, &[16.0, 3.8, 16.0, 6.8, 13.0, 6.8]);
                let c = stroke_poly(
                    c,
                    &[4.0, 13.5, 6.5, 15.5, 10.5, 15.8, 14.0, 13.8, 15.5, 10.0],
                );
                stroke_poly(c, &[4.0, 16.2, 4.0, 13.2, 7.0, 13.2])
            }
            Self::Trash => {
                let c = stroke_poly(c, &[4.0, 6.0, 16.0, 6.0]);
                let c = stroke_poly(c, &[7.8, 6.0, 8.3, 3.8, 11.7, 3.8, 12.2, 6.0]);
                let c = stroke_poly(c, &[5.8, 6.0, 6.5, 16.5, 13.5, 16.5, 14.2, 6.0]);
                let c = stroke_poly(c, &[8.6, 9.0, 8.6, 13.8]);
                stroke_poly(c, &[11.4, 9.0, 11.4, 13.8])
            }
            Self::Check => stroke_poly(c, &[4.5, 10.5, 8.3, 14.3, 15.8, 6.2]),
            Self::Folder => stroke_poly(
                c,
                &[
                    3.2, 5.5, 8.2, 5.5, 9.8, 7.3, 16.8, 7.3, 16.8, 15.5, 3.2, 15.5, 3.2, 5.5,
                ],
            ),
            Self::Plus => {
                let c = stroke_poly(c, &[10.0, 4.5, 10.0, 15.5]);
                stroke_poly(c, &[4.5, 10.0, 15.5, 10.0])
            }
            Self::Minus => stroke_poly(c, &[4.5, 10.0, 15.5, 10.0]),
            Self::X => {
                let c = stroke_poly(c, &[5.5, 5.5, 14.5, 14.5]);
                stroke_poly(c, &[14.5, 5.5, 5.5, 14.5])
            }
            Self::ChevronDown => stroke_poly(c, &[5.5, 8.0, 10.0, 12.8, 14.5, 8.0]),
            Self::ChevronLeft => stroke_poly(c, &[12.5, 5.0, 7.2, 10.0, 12.5, 15.0]),
            Self::ChevronRight => stroke_poly(c, &[7.5, 5.0, 12.8, 10.0, 7.5, 15.0]),
            Self::PanelLeft => {
                let c = round_box(c, 3.0, 3.5, 14.0, 13.0, 2.2);
                stroke_poly(c, &[8.0, 3.5, 8.0, 16.5])
            }
            Self::PanelRight => {
                let c = round_box(c, 3.0, 3.5, 14.0, 13.0, 2.2);
                stroke_poly(c, &[12.0, 3.5, 12.0, 16.5])
            }
            Self::PopOut => {
                let c = stroke_poly(c, &[9.0, 4.5, 4.5, 4.5, 4.5, 15.5, 15.5, 15.5, 15.5, 11.0]);
                let c = stroke_poly(c, &[11.5, 4.5, 15.5, 4.5, 15.5, 8.5]);
                stroke_poly(c, &[9.8, 10.2, 15.5, 4.5])
            }
            Self::ArrowLeft => {
                let c = stroke_poly(c, &[16.0, 10.0, 4.5, 10.0]);
                stroke_poly(c, &[9.2, 5.2, 4.5, 10.0, 9.2, 14.8])
            }
            Self::Info => {
                let c = ring(c, 10.0, 10.0, 7.0, false);
                let c = stroke_poly(c, &[10.0, 9.4, 10.0, 13.8]);
                ring(c, 10.0, 6.6, 0.85, true)
            }
            Self::Settings => {
                let c = ring(c, 10.0, 10.0, 2.7, false);
                let c = ring(c, 10.0, 10.0, 5.5, false);
                let c = stroke_poly(c, &[10.0, 2.3, 10.0, 4.3]);
                let c = stroke_poly(c, &[10.0, 15.7, 10.0, 17.7]);
                let c = stroke_poly(c, &[2.3, 10.0, 4.3, 10.0]);
                let c = stroke_poly(c, &[15.7, 10.0, 17.7, 10.0]);
                let c = stroke_poly(c, &[4.6, 4.6, 6.0, 6.0]);
                let c = stroke_poly(c, &[14.0, 14.0, 15.4, 15.4]);
                let c = stroke_poly(c, &[15.4, 4.6, 14.0, 6.0]);
                stroke_poly(c, &[6.0, 14.0, 4.6, 15.4])
            }
        }
    }
}

/// Adaptive light/dark tint color prop for [`Icon`].
#[derive(Debug, Clone, Copy, Default, PartialEq, JsObject)]
pub struct Tint {
    /// Color in light appearance.
    pub light: Hsla,
    /// Color in dark appearance.
    pub dark: Hsla,
}

impl From<AdaptiveColor> for Tint {
    fn from(c: AdaptiveColor) -> Self {
        Self {
            light: c.light,
            dark: c.dark,
        }
    }
}

/// Props for [`Icon`].
#[derive(Debug, Clone, Copy, PartialEq, Props)]
pub struct IconProps {
    /// Glyph variant.
    pub name: Prop<IconName>,
    /// Width and height in points.
    #[prop(default = 18.0)]
    pub size: Prop<f32>,
    /// Adaptive stroke/fill tint.
    pub tint: Prop<Tint>,
}

/// Vector stroke icon component rendered directly onto an NSH canvas.
#[component]
pub fn Icon(props: IconProps) -> impl IntoElement {
    view()
        .size(move || px(props.size.get()))
        .pointer_events(PointerEvents::None)
        .child(
            canvas(move || {
                let tint = props.tint.get();
                let tint = color(AdaptiveColor::new(tint.light, tint.dark));
                let scale = props.size.get() / 20.0;
                let painter = Painter::new()
                    .scale(scale, scale)
                    .stroke_color(tint)
                    .fill_color(tint)
                    .line_width(1.65)
                    .line_cap(LineCap::Round)
                    .line_join(LineJoin::Round);
                props.name.get().draw(painter)
            })
            .size_full(),
        )
}
