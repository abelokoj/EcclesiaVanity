//! Spring-animated tactile controls inspired by Native Shell's gallery (`Press`, `Toggle`, `Segmented`).

use nsh_core::{
    Bounds, Cursor, Points,
    element::{JsObject, PropEnum},
    prelude::*,
};

use super::theme::{Finish, Finished, colors, cs, fs, inset_shadow, motion, rgb_a, s};

/// Accessibility role for [`Press`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum PressRole {
    /// Standard button.
    #[default]
    Button,
    /// Selectable tab.
    Tab,
    /// Toggle switch.
    Switch,
}

impl PressRole {
    fn into_a11y(self) -> AccessibilityRole {
        match self {
            Self::Button => AccessibilityRole::Button,
            Self::Tab => AccessibilityRole::Tab,
            Self::Switch => AccessibilityRole::Switch,
        }
    }
}

/// Props for [`Press`].
#[derive(Debug, Clone, Copy, PartialEq, Props)]
pub struct PressProps {
    /// Pressed scale factor.
    #[prop(default = 0.97)]
    pub scale: Prop<f32>,
    /// Disables presses and dims the control.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Accessibility role.
    #[prop(default)]
    pub role: Prop<PressRole>,
    /// Accessibility label.
    pub label: Prop<Option<SharedString>>,
    /// Child content.
    pub children: Children,
}

/// Events emitted by [`Press`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum PressEvent {
    /// Triggered on release inside the target bounds.
    Press,
}

/// Pressable wrapper that springs cleanly down on press and back up on release.
#[component]
pub fn Press(props: PressProps, cx: Scope<PressEvent>) -> impl IntoElement {
    let scale = animated_value(1.0);
    view()
        .bind_scale(&scale)
        .cursor(move || {
            if props.disabled.get() {
                Cursor::Default
            } else {
                Cursor::Pointer
            }
        })
        .opacity(move || if props.disabled.get() { 0.45_f32 } else { 1.0 })
        .disabled(props.disabled)
        .role(props.role.get_untracked().into_a11y())
        .focus_visible(|st| {
            st.outline(px(2.0))
                .outline_color(colors::accent())
                .outline_offset(px(2.0))
        })
        .when(props.label.with_untracked(Option::is_some), |v| {
            v.label(move || props.label.get().unwrap_or_default())
        })
        .on_press_down(move || {
            scale.spring(props.scale.get_untracked(), motion::PRESS);
        })
        .on_press_up(move || {
            scale.spring(1.0, motion::PRESS);
        })
        .on_press(move || cx.emit(PressEvent::Press))
        .child(props.children)
}

/// Props for [`Toggle`].
#[derive(Debug, Clone, Copy, PartialEq, Props)]
pub struct ToggleProps {
    /// Whether the toggle is on.
    #[prop(default)]
    pub value: Prop<bool>,
    /// Whether interaction is disabled.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Accessibility label.
    pub label: Prop<Option<SharedString>>,
}

/// Events emitted by [`Toggle`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ToggleEvent {
    /// Emits the requested next boolean value.
    Change(bool),
}

fn knob_pos(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

/// Tactile 46x26 spring-animated toggle switch with a specular glass knob.
#[component]
pub fn Toggle(props: ToggleProps, cx: Scope<ToggleEvent>) -> impl IntoElement {
    let on = animated_value(knob_pos(props.value.get_untracked()));
    let shown = stored(props.value.get_untracked());
    effect(move || {
        let value = props.value.get();
        if shown.replace(value) != value {
            on.spring(knob_pos(value), motion::SETTLE);
        }
    });
    let (knob_light, _) = Finish::Knob.shadows();
    let track_w = s(46.0);
    let track_h = s(26.0);
    let track_pad = s(2.5);
    let knob_sz = s(19.0);
    let knob_travel = s(19.0);
    view()
        .w(px(track_w))
        .h(px(track_h))
        .rounded(px(track_h / 2.0))
        .p(px(track_pad))
        .border_1()
        .border_color(colors::border())
        .finish_shadow(Finish::Track)
        .cursor(move || {
            if props.disabled.get() {
                Cursor::Default
            } else {
                Cursor::Pointer
            }
        })
        .focus_visible(|st| {
            st.outline(px(2.0))
                .outline_color(colors::accent())
                .outline_offset(px(2.0))
        })
        .opacity(move || if props.disabled.get() { 0.45_f32 } else { 1.0 })
        .disabled(props.disabled)
        .role(AccessibilityRole::Switch)
        .label(move || props.label.get().unwrap_or_default())
        .accessibility_state(move || AccessibilityState {
            checked: Some(if props.value.get() {
                nsh_core::Checked::True
            } else {
                nsh_core::Checked::False
            }),
            disabled: props.disabled.get(),
            ..AccessibilityState::default()
        })
        .hit_slop(EdgeInsets::all(px(6.0)))
        .on_press(move || {
            if props.disabled.get_untracked() {
                return;
            }
            let next = !props.value.get_untracked();
            on.spring(knob_pos(next), motion::SETTLE);
            cx.emit(ToggleEvent::Change(next));
        })
        .child(
            view()
                .absolute()
                .inset_0()
                .rounded(px((track_h / 2.0 - 1.0).max(0.0)))
                .pointer_events(PointerEvents::None)
                .bind_background(
                    &on.interpolate_colors(&[0.0, 1.0], &[colors::track(), colors::accent_fill()]),
                ),
        )
        .child(
            view()
                .size(px(knob_sz))
                .rounded(px(knob_sz / 2.0))
                .bg(move || {
                    if props.value.get() {
                        colors::on_accent()
                    } else {
                        colors::knob()
                    }
                })
                .bg_linear_to_b()
                .gradient_from(rgb_a(0xffffff, 0.3))
                .gradient_to(rgb_a(0xffffff, 0.0))
                .gradient_to_position(percentage(0.6))
                .adaptive_shadow(
                    knob_light.iter().copied(),
                    [
                        inset_shadow(1.0, 0.0, rgb_a(0xffffff, 0.2)),
                        BoxShadow {
                            offset_x: px(0.0),
                            offset_y: px(1.0),
                            blur: px(3.0),
                            spread: px(0.0),
                            color: rgb_a(0x000000, 0.4).to_packed(),
                            inset: false,
                        },
                    ],
                )
                .bind_translate_x(&on.interpolate(&[0.0, 1.0], &[0.0, knob_travel])),
        )
}

/// Option item inside [`Segmented`].
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct Segment {
    /// Segment label text.
    pub label: SharedString,
    /// Optional quiet count displayed beside the label.
    pub count: Option<u32>,
}

impl Segment {
    /// Creates a new segment with `label`.
    #[must_use]
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            count: None,
        }
    }

    /// Attaches a quiet tabular count badge.
    #[must_use]
    pub fn count(mut self, count: u32) -> Self {
        self.count = Some(count);
        self
    }
}

/// Props for [`Segmented`].
#[derive(Debug, Clone, Copy, PartialEq, Props)]
pub struct SegmentedProps {
    /// Available segment options.
    pub options: Prop<Vec<Segment>>,
    /// Currently selected zero-based index.
    #[prop(default)]
    pub selected: Prop<u32>,
    /// Disables interaction.
    #[prop(default)]
    pub disabled: Prop<bool>,
}

/// Events emitted by [`Segmented`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum SegmentedEvent {
    /// Selected segment index changed.
    Change(u32),
}

/// Equal-width pill selector whose glass indicator springs smoothly across options.
#[component]
pub fn Segmented(props: SegmentedProps, cx: Scope<SegmentedEvent>) -> impl IntoElement {
    let width = signal(0.0_f32);
    let pad = s(3.0);
    let count = computed(move || props.options.with(Vec::len).max(1));
    let seg_width = computed(move || (width.get() - pad * 2.0) / count.get() as f32);
    let x = animated_value(0.0);
    let placed = stored(false);
    effect(move || {
        let index = (props.selected.get() as usize).min(count.get() - 1);
        let to = index as f32 * seg_width.get();
        if width.get() <= 0.0 {
            return;
        }
        if placed.replace(true) {
            x.spring(to, motion::SETTLE);
        } else {
            x.set(to);
        }
    });
    let height = cs(34.0);
    let label_fs = fs(11.5);
    let count_fs = fs(10.8);
    let seg_gap = s(4.0);
    let seg_px = s(10.0);
    let (track_light, track_dark) = Finish::Track.shadows();
    let segments = dynamic(move || {
        props
            .options
            .get()
            .into_iter()
            .enumerate()
            .map(|(i, option)| {
                let i = i as u32;
                let selected = computed(move || props.selected.get() == i);
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .px(px(seg_px))
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(seg_gap))
                    .cursor(move || {
                        if props.disabled.get() {
                            Cursor::Default
                        } else {
                            Cursor::Pointer
                        }
                    })
                    .focus_visible(|st| {
                        st.outline(px(2.0))
                            .outline_color(colors::accent())
                            .outline_offset(px(1.0))
                    })
                    .role(AccessibilityRole::Tab)
                    .disabled(props.disabled)
                    .accessibility_state(move || AccessibilityState {
                        selected: selected.get(),
                        disabled: props.disabled.get(),
                        ..AccessibilityState::default()
                    })
                    .on_press(move || {
                        if !props.disabled.get_untracked() {
                            cx.emit(SegmentedEvent::Change(i));
                        }
                    })
                    .child(
                        text(option.label)
                            .min_w(px(0.0))
                            .number_of_lines(1)
                            .text_size(px(label_fs))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || {
                                if selected.get() {
                                    colors::text()
                                } else {
                                    colors::muted()
                                }
                            }),
                    )
                    .children(option.count.map(|c| {
                        text(c.to_string())
                            .flex_shrink_0()
                            .text_size(px(count_fs))
                            .text_color(colors::faint())
                            .tabular_nums()
                    }))
            })
            .collect::<Vec<_>>()
    });
    view()
        .h(px(height))
        .flex_row()
        .p(px(pad))
        .rounded(px(height / 2.0))
        .bg(colors::inset())
        .adaptive_shadow(track_light.iter().copied(), track_dark.iter().copied())
        .border_1()
        .border_color(colors::border())
        .opacity(move || if props.disabled.get() { 0.5_f32 } else { 1.0 })
        .role(AccessibilityRole::Tablist)
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .child(
            view()
                .absolute()
                .top(px(pad))
                .left(px(pad))
                .bottom(px(pad))
                .w(move || px(seg_width.get().max(0.0)))
                .rounded(px(((height - pad * 2.0) / 2.0).max(0.0)))
                .finish(Finish::Pill)
                .border_1()
                .pointer_events(PointerEvents::None)
                .bind_translate_x(&x),
        )
        .child(segments)
}
