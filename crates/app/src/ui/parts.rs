//! Tactile gallery-style UI builders (`IconTile`, `Card`, `Inset`, `Row`, `Badge`, `Stat`, `Button`, `Meter`).

use nsh_base::input;
use nsh_core::{
    element::{AnyElement, StyleRefinement},
    prelude::*,
};

use super::{
    controls::press,
    icons::{IconName, Tint, icon},
    theme::{Finish, Finished, Tone, colors, cs, fs, radius, s},
};

type Label = Reactive<SharedString>;

macro_rules! styled_root {
    ($($name:ident),*) => {$(
        impl Styled for $name {
            fn style(&mut self) -> &mut StyleRefinement {
                Styled::style(&mut self.root)
            }
        }

        impl FluentBuilder for $name {}
    )*};
}

macro_rules! content {
    ($($name:ident),*) => {$(
        impl $name {
            pub(crate) fn child(mut self, child: impl IntoElement) -> Self {
                self.content.push(child.into_element());
                self
            }

            #[allow(dead_code)]
            pub(crate) fn children(
                mut self,
                children: impl IntoIterator<Item = impl IntoElement>,
            ) -> Self {
                self.content.extend(children.into_iter().map(IntoElement::into_element));
                self
            }
        }
    )*};
}

fn apply_root<E: Styled>(mut element: E, mut root: View) -> E {
    let styles = std::mem::take(Styled::style(&mut root));
    *Styled::style(&mut element) = styles;
    element
}

/// Tactile rounded icon tile with raised finish.
pub(crate) struct IconTile {
    name: Reactive<IconName>,
    size: f32,
    tint: Reactive<AdaptiveColor>,
    root: View,
}

impl IconTile {
    pub(crate) fn new(name: impl IntoReactive<IconName>) -> Self {
        Self {
            name: name.into_reactive(),
            size: 34.0,
            tint: Reactive::Static(colors::accent()),
            root: view(),
        }
    }

    pub(crate) fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn tint(mut self, tint: impl IntoReactive<AdaptiveColor>) -> Self {
        self.tint = tint.into_reactive();
        self
    }
}

impl IntoElement for IconTile {
    fn into_element(self) -> AnyElement {
        let sz = s(self.size);
        self.root
            .size(px(sz))
            .flex_shrink_0()
            .rounded(px(sz * 0.3))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(colors::border())
            .bg(colors::raised())
            .finish(Finish::Raised)
            .items_center()
            .justify_center()
            .child(
                icon()
                    .name(self.name)
                    .size(sz * 0.52)
                    .tint(self.tint.map(Tint::from)),
            )
            .into_element()
    }
}

/// Elevated gallery card with optional icon tile, title, subtitle, right accessory, and recessed [`Inset`].
pub(crate) struct Card {
    icon: Option<IconName>,
    icon_tint: AdaptiveColor,
    title: Option<Label>,
    subtitle: Option<Label>,
    right: Option<AnyElement>,
    flush: bool,
    content: Vec<AnyElement>,
    root: View,
}

impl Card {
    pub(crate) fn new() -> Self {
        Self {
            icon: None,
            icon_tint: colors::accent(),
            title: None,
            subtitle: None,
            right: None,
            flush: false,
            content: Vec::new(),
            root: view(),
        }
    }

    pub(crate) fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(crate) fn icon_tint(mut self, tint: AdaptiveColor) -> Self {
        self.icon_tint = tint;
        self
    }

    pub(crate) fn title(mut self, title: impl IntoReactive<SharedString>) -> Self {
        self.title = Some(title.into_reactive());
        self
    }

    pub(crate) fn subtitle(mut self, subtitle: impl IntoReactive<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into_reactive());
        self
    }

    pub(crate) fn right(mut self, right: impl IntoElement) -> Self {
        self.right = Some(right.into_element());
        self
    }

    pub(crate) fn flush(mut self) -> Self {
        self.flush = true;
        self
    }
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

impl IntoElement for Card {
    fn into_element(self) -> AnyElement {
        let icon_tint = self.icon_tint;
        let header = self.title.map(|title| {
            view()
                .flex_row()
                .items_center()
                .gap(px(s(8.0)))
                .px(px(s(10.0)))
                .pt(px(s(9.0)))
                .pb(px(s(9.0)))
                .children(
                    self.icon
                        .map(|ic| IconTile::new(ic).size(30.0).tint(icon_tint)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(s(1.0)))
                        .child(
                            text(title)
                                .text_size(px(fs(14.5)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::text()),
                        )
                        .children(self.subtitle.map(|subtitle| {
                            text(subtitle)
                                .text_size(px(fs(12.0)))
                                .text_color(colors::muted())
                        })),
                )
                .children(self.right.map(|el| view().flex_shrink_0().child(el)))
        });

        let surface = self
            .root
            .bg(colors::surface())
            .rounded(px(s(radius::CARD)))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(colors::border())
            .p(px(s(5.0)))
            .finish(Finish::Card)
            .children(header);

        if self.flush {
            surface.children(self.content)
        } else {
            surface.child(Inset::new().children(self.content))
        }
        .into_element()
    }
}

/// Recessed well inside a [`Card`].
pub(crate) struct Inset {
    gap: f32,
    padding: f32,
    content: Vec<AnyElement>,
    root: View,
}

impl Inset {
    pub(crate) fn new() -> Self {
        Self {
            gap: 10.0,
            padding: 12.0,
            content: Vec::new(),
            root: view(),
        }
    }

    pub(crate) fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub(crate) fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }
}

impl Default for Inset {
    fn default() -> Self {
        Self::new()
    }
}

impl IntoElement for Inset {
    fn into_element(self) -> AnyElement {
        self.root
            .bg(colors::inset())
            .rounded(px(s(radius::INSET)))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(colors::line())
            .finish(Finish::Inset)
            .p(px(s(self.padding)))
            .gap(px(s(self.gap)))
            .children(self.content)
            .into_element()
    }
}

/// Hairline-separated row inside an [`Inset`].
pub(crate) struct Row {
    first: bool,
    content: Vec<AnyElement>,
    root: View,
}

impl Row {
    pub(crate) fn new(first: bool) -> Self {
        Self {
            first,
            content: Vec::new(),
            root: view(),
        }
    }
}

impl IntoElement for Row {
    fn into_element(self) -> AnyElement {
        self.root
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(s(12.0)))
            .when(!self.first, |v| {
                v.pt(px(s(8.0))).border_t_1().border_t_color(colors::line())
            })
            .children(self.content)
            .into_element()
    }
}

/// Tinted capsule badge with subtle chip rim.
pub(crate) struct Badge {
    label: Label,
    tone: Reactive<Tone>,
    icon: Option<Reactive<IconName>>,
}

impl Badge {
    pub(crate) fn new(label: impl IntoReactive<SharedString>) -> Self {
        Self {
            label: label.into_reactive(),
            tone: Reactive::Static(Tone::Neutral),
            icon: None,
        }
    }

    pub(crate) fn tone(mut self, tone: impl IntoReactive<Tone>) -> Self {
        self.tone = tone.into_reactive();
        self
    }

    pub(crate) fn icon(mut self, icon: impl IntoReactive<IconName>) -> Self {
        self.icon = Some(icon.into_reactive());
        self
    }
}

impl IntoElement for Badge {
    fn into_element(self) -> AnyElement {
        let tone = self.tone;
        let fg = tone.clone().map(|t| {
            if t == Tone::Neutral {
                colors::text()
            } else {
                t.color()
            }
        });
        let rim = fg.clone().map(|c| c.opacity(0.16));
        let badge_h = cs(24.0);
        view()
            .flex_row()
            .items_center()
            .gap(px(s(5.0)))
            .px(px(s(9.0)))
            .h(px(badge_h))
            .rounded(px(badge_h / 2.0))
            .border_1()
            .border_color(rim)
            .bg(tone.map(Tone::tint))
            .finish_shadow(Finish::Chip)
            .children(self.icon.map(|ic| {
                icon()
                    .name(ic)
                    .size(s(13.0))
                    .tint(fg.clone().map(Tint::from))
            }))
            .child(
                text(self.label)
                    .text_size(px(fs(11.5)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg),
            )
            .into_element()
    }
}

/// Tabular figure stat block for live telemetry headers.
pub(crate) struct Stat {
    label: Label,
    value: Label,
    tone: Reactive<Option<Tone>>,
}

impl Stat {
    pub(crate) fn new(
        label: impl IntoReactive<SharedString>,
        value: impl IntoReactive<SharedString>,
    ) -> Self {
        Self {
            label: label.into_reactive(),
            value: value.into_reactive(),
            tone: Reactive::Static(None),
        }
    }

    pub(crate) fn tone(mut self, tone: impl IntoReactive<Tone>) -> Self {
        self.tone = tone.into_reactive().map(Some);
        self
    }
}

impl IntoElement for Stat {
    fn into_element(self) -> AnyElement {
        view()
            .flex_1()
            .min_w(px(s(92.0)))
            .flex_col()
            .gap(px(s(2.0)))
            .px(px(s(10.0)))
            .py(px(s(6.0)))
            .rounded(px(s(radius::CONTROL)))
            .bg(colors::surface())
            .border_1()
            .border_color(colors::line())
            .child(
                text(self.label)
                    .number_of_lines(1)
                    .text_size(px(fs(10.5)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors::faint()),
            )
            .child(
                text(self.value)
                    .number_of_lines(1)
                    .text_size(px(fs(14.5)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.tone.map(|t| t.map_or(colors::text(), Tone::color)))
                    .tabular_nums(),
            )
            .into_element()
    }
}

/// Visual style variant for tactile [`Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ButtonVariant {
    /// High-contrast light/dark primary button.
    #[default]
    Primary,
    /// Raised neutral button.
    Secondary,
    /// Signature citrus highlight button.
    Accent,
    /// Crimson destructive action button.
    Danger,
    /// Transparent border-only button.
    Ghost,
}

nsh_core::static_reactive!(ButtonVariant: ButtonVariant);

#[derive(Debug, Clone, Copy, PartialEq)]
struct ButtonLook {
    bg: AdaptiveColor,
    fg: AdaptiveColor,
    finish: Option<Finish>,
    rim: bool,
}

impl ButtonLook {
    fn of(variant: ButtonVariant) -> Self {
        match variant {
            ButtonVariant::Primary => Self {
                bg: colors::light(),
                fg: colors::on_light(),
                finish: Some(Finish::Light),
                rim: false,
            },
            ButtonVariant::Accent => Self {
                bg: colors::accent_fill(),
                fg: colors::on_accent(),
                finish: Some(Finish::Accent),
                rim: false,
            },
            ButtonVariant::Danger => Self {
                bg: colors::danger(),
                fg: AdaptiveColor::from(rgb(0xffffff)),
                finish: Some(Finish::Danger),
                rim: false,
            },
            ButtonVariant::Secondary => Self {
                bg: colors::raised(),
                fg: colors::text(),
                finish: Some(Finish::Raised),
                rim: true,
            },
            ButtonVariant::Ghost => Self {
                bg: AdaptiveColor::TRANSPARENT,
                fg: colors::text(),
                finish: None,
                rim: true,
            },
        }
    }
}

/// Tactile spring-animated button with optional leading vector glyph.
pub(crate) struct Button {
    label: Label,
    variant: Reactive<ButtonVariant>,
    icon: Option<Reactive<IconName>>,
    compact: bool,
    disabled: Prop<bool>,
    on_press: Listener<()>,
    root: View,
}

impl Button {
    pub(crate) fn new<M>(
        label: impl IntoReactive<SharedString>,
        on_press: impl IntoListener<(), M>,
    ) -> Self {
        Self {
            label: label.into_reactive(),
            variant: Reactive::Static(ButtonVariant::Secondary),
            icon: None,
            compact: false,
            disabled: false.into(),
            on_press: on_press.into_listener(),
            root: view(),
        }
    }

    pub(crate) fn variant(mut self, variant: impl IntoReactive<ButtonVariant>) -> Self {
        self.variant = variant.into_reactive();
        self
    }

    pub(crate) fn icon(mut self, icon: impl IntoReactive<IconName>) -> Self {
        self.icon = Some(icon.into_reactive());
        self
    }

    pub(crate) fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub(crate) fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = Prop::from(disabled.into_reactive());
        self
    }
}

fn button_surface(surface: View, look: &Reactive<ButtonLook>) -> View {
    match look {
        Reactive::Static(look) => surface
            .bg(look.bg)
            .when_some(look.finish, |v, f| v.finish(f))
            .when(look.rim, |v| v.border_1().border_color(colors::border())),
        Reactive::Bound(_) => {
            let is_finish = |f: Finish| look.clone().map(move |l| l.finish == Some(f));
            surface
                .bg(look.clone().map(|l| l.bg))
                .style_when(is_finish(Finish::Light), |v| v.finish(Finish::Light))
                .style_when(is_finish(Finish::Accent), |v| v.finish(Finish::Accent))
                .style_when(is_finish(Finish::Danger), |v| v.finish(Finish::Danger))
                .style_when(is_finish(Finish::Raised), |v| v.finish(Finish::Raised))
                .style_when(look.clone().map(|l| l.rim), |v| {
                    v.border_1().border_color(colors::border())
                })
        }
    }
}

impl IntoElement for Button {
    fn into_element(self) -> AnyElement {
        let look = match self.variant {
            Reactive::Static(v) => Reactive::Static(ButtonLook::of(v)),
            Reactive::Bound(v) => computed(move || ButtonLook::of(v())).into_reactive(),
        };
        let fg = look.clone().map(|l| l.fg);
        let height = cs(if self.compact { 30.0 } else { 36.0 });
        let hpad = s(if self.compact { 10.0 } else { 14.0 });
        let font_sz = fs(if self.compact { 12.0 } else { 13.0 });
        let icon_sz = s(if self.compact { 13.5 } else { 15.0 });

        press()
            .disabled(self.disabled)
            .label(Prop::from(self.label.clone().map(Some)))
            .on_press(self.on_press)
            .map(|p| apply_root(p, self.root))
            .child(
                button_surface(
                    view()
                        .h(px(height))
                        .px(px(hpad))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(s(6.0))),
                    &look,
                )
                .children(self.icon.map(|ic| {
                    icon()
                        .name(ic)
                        .size(icon_sz)
                        .tint(fg.clone().map(Tint::from))
                }))
                .child(
                    text(self.label)
                        .number_of_lines(1)
                        .text_size(px(font_sz))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg),
                ),
            )
            .into_element()
    }
}

/// Slim horizontal progress meter for bounded match targets.
pub(crate) struct Meter {
    value: Reactive<f32>,
    tone: Reactive<Tone>,
}

impl Meter {
    pub(crate) fn new(value: impl IntoReactive<f32>) -> Self {
        Self {
            value: value.into_reactive(),
            tone: Reactive::Static(Tone::Accent),
        }
    }

    pub(crate) fn tone(mut self, tone: impl IntoReactive<Tone>) -> Self {
        self.tone = tone.into_reactive();
        self
    }
}

impl IntoElement for Meter {
    fn into_element(self) -> AnyElement {
        let mh = s(5.0).max(2.0);
        view()
            .h(px(mh))
            .rounded(px(mh / 2.0))
            .bg(colors::track())
            .child(
                view()
                    .w(self
                        .value
                        .map(|v| Length::from(relative(v.clamp(0.0, 1.0)))))
                    .h(px(mh))
                    .rounded(px(mh / 2.0))
                    .bg(self.tone.map(Tone::color)),
            )
            .into_element()
    }
}

/// Clean field caption label inside cards.
pub(crate) fn field_label(label: &'static str) -> impl IntoElement {
    text(label)
        .text_size(px(fs(11.5)))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors::muted())
}

/// Tactile inset text field matching gallery surface styling.
pub(crate) fn styled_input(
    value: Signal<String>,
    placeholder: &'static str,
    disabled: Signal<bool>,
) -> impl IntoElement {
    input()
        .value(move || value.get())
        .on_change(move |v: &str| value.set(v.to_owned()))
        .disabled(move || disabled.get())
        .placeholder(placeholder)
        .h(px(cs(34.0)))
        .px(px(s(10.0)))
        .border_1()
        .border_color(colors::border())
        .rounded(px(s(radius::CONTROL)))
        .border_curve(BorderCurve::Continuous)
        .bg(colors::surface())
        .text_size(px(fs(13.0)))
        .text_color(colors::text())
}

styled_root!(IconTile, Card, Inset, Row, Button);
content!(Card, Inset, Row);
