//! Tactile Native Shell desktop workbench for Ecclesia Vanity with Privacy Shield controls,
//! HD derivation presets, multi-pair & multi-regex filters, sectioned secret copying, per-run
//! grouping, and live search animations.

use std::time::Duration;

use ecclesia_vanity_core::RegexEngine;
use nsh_base::{SelectEntry, SelectItem, input, select, tooltip};
use nsh_core::{element::rgb, prelude::*};

use crate::{
    app_icon::AppIconStyle,
    format::{
        format_count, format_difficulty, format_elapsed, format_eta, format_rate,
        format_secret_preview,
    },
    hd_presets::{CUSTOM_HD_PRESET_ID, HD_PATH_PRESETS, find_preset},
    privacy_shield,
    secret_split::{ALLOWED_SPLIT_PARTS, split_parts_short_label, split_secret},
    settings::{
        MAX_CLIPBOARD_CLEAR_SECS, MAX_SIDEBAR_WIDTH, MIN_CLIPBOARD_CLEAR_SECS, MIN_SIDEBAR_WIDTH,
    },
    state::{AppController, GpuTargetChoice, ResultsTab},
};

use super::{
    controls::{Segment, press, segmented, toggle},
    icons::{IconName, Tint, icon},
    parts::{
        Badge, Button, ButtonVariant, Card, IconTile, Inset, Meter, Row, Stat, field_label,
        styled_input,
    },
    search_anim::{
        ANIM_COLOR_PRESETS, AnimColorSlot, SearchAnimStyle, search_animation_canvas,
        search_animation_preview,
    },
    theme::{AppTheme, Finish, Finished, Tone, colors, radius},
};

/// Renders the complete desktop workbench: elevated header + split configuration & vault workspace.
///
/// Keying the body on `ctrl.theme` repaints every surface, gradient, border, button, and canvas
/// instantaneously when switching across the six built-in Dark/Light themes while preserving all
/// reactive search runs, filters, and vault state inside [`AppController`].
pub(crate) fn workbench(ctrl: AppController) -> impl IntoElement {
    let theme_sig = ctrl.theme;
    view().flex_1().flex_col().child(each(
        move || vec![theme_sig.get()],
        |t| *t,
        move |_, _| workbench_body(ctrl.clone()),
    ))
}

fn workbench_body(ctrl: AppController) -> impl IntoElement {
    view()
        .flex_1()
        .flex_col()
        .bg(colors::background())
        .child(header_bar(ctrl.clone()))
        .child(
            view()
                .flex_1()
                .flex_row()
                .min_h(px(0.0))
                .child(config_sidebar(ctrl.clone()))
                .child(results_workspace(ctrl)),
        )
}

/// Builds a consistent, Day/Night-adaptive tooltip bubble for hover hints.
fn styled_tooltip(
    title: impl IntoReactive<SharedString>,
    body: impl IntoReactive<SharedString>,
    footer: Option<String>,
) -> nsh_base::TooltipElement {
    let mut inner = view()
        .max_w(px(300.0))
        .flex_col()
        .gap(px(3.0))
        .child(
            text(title)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::text()),
        )
        .child(text(body).text_size(px(11.5)).text_color(colors::muted()));

    if let Some(foot) = footer {
        inner = inner.child(
            text(foot)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors::accent()),
        );
    }

    tooltip()
        .delay(180.0)
        .placement(Placement::Top)
        .bg(colors::raised())
        .border_1()
        .border_color(colors::border())
        .rounded(px(8.0))
        .px(px(10.0))
        .py(px(7.0))
        .child(inner)
}

/// Compact tactile icon-only press button with accessibility label and optional hover tooltip.
fn compact_icon_button<F>(
    glyph: impl IntoReactive<IconName>,
    tint: impl IntoReactive<AdaptiveColor>,
    highlighted: impl IntoReactive<bool>,
    disabled: impl IntoReactive<bool>,
    acc_label: impl IntoReactive<SharedString>,
    on_press: F,
) -> impl IntoElement
where
    F: Fn() + 'static,
{
    let hl = highlighted.into_reactive();
    let fg = tint.into_reactive();
    let glyph_prop = Prop::from(glyph.into_reactive());
    let disabled_prop = Prop::from(disabled.into_reactive());
    press()
        .disabled(disabled_prop)
        .label(Prop::from(acc_label.into_reactive().map(Some)))
        .on_press(on_press)
        .child(
            view()
                .w(px(30.0))
                .h(px(30.0))
                .rounded(px(radius::CONTROL))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(hl.clone().map(|on| {
                    if on {
                        colors::accent()
                    } else {
                        colors::border()
                    }
                }))
                .bg(hl.map(|on| {
                    if on {
                        colors::raised()
                    } else {
                        colors::surface()
                    }
                }))
                .finish(Finish::Raised)
                .items_center()
                .justify_center()
                .child(icon().name(glyph_prop).size(14.5).tint(fg.map(Tint::from))),
        )
}

fn header_bar(ctrl: AppController) -> impl IntoElement {
    let c_badge = ctrl.clone();
    let c_rate = ctrl.clone();
    let c_checked = ctrl.clone();
    let c_matched = ctrl.clone();
    let c_elapsed = ctrl.clone();
    let c_eta = ctrl.clone();
    let c_meter = ctrl.clone();
    let c_meter_vis = ctrl.clone();
    let c_shield_toggle = ctrl.clone();
    let c_shield_lbl = ctrl.clone();
    let c_brand_icon = ctrl.clone();
    let c_lock = ctrl.clone();
    let c_theme_btn = ctrl.clone();
    let c_theme_lbl = ctrl.clone();
    let c_theme_icon = ctrl.clone();
    let c_action_variant = ctrl.clone();
    let c_action_icon = ctrl.clone();
    let c_action_lbl = ctrl.clone();
    let c_action_click = ctrl.clone();
    let sidebar_collapsed = ctrl.sidebar_collapsed;
    let c_sidebar_toggle = ctrl.clone();

    view()
        .flex_col()
        .gap_2()
        .px_4()
        .py_3()
        .border_b_1()
        .border_b_color(colors::border())
        .bg(colors::surface())
        .finish_fill(Finish::Card)
        .child(
            // Row 1: Sidebar toggle, Brand mark, instant Privacy Shield pill, theme toggle, and Start/Stop CTA.
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    move || {
                                        if sidebar_collapsed.get() {
                                            "Expand Left Sidebar"
                                        } else {
                                            "Collapse Left Sidebar"
                                        }
                                    },
                                    "Toggle the left configuration sidebar between full and slim rail mode",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::PanelLeft,
                                    move || {
                                        if sidebar_collapsed.get() {
                                            colors::accent()
                                        } else {
                                            colors::text()
                                        }
                                    },
                                    move || sidebar_collapsed.get(),
                                    false,
                                    "Toggle sidebar",
                                    move || c_sidebar_toggle.toggle_sidebar_collapsed(),
                                )),
                        )
                        .child(
                            view()
                                .w(px(40.0))
                                .h(px(40.0))
                                .items_center()
                                .justify_center()
                                .rounded(px(9.0))
                                .border_curve(BorderCurve::Continuous)
                                .overflow_hidden()
                                .child(
                                    image(move || {
                                        c_brand_icon
                                            .app_icon
                                            .get()
                                            .data_uri(c_brand_icon.dark_mode.get())
                                    })
                                    .w(px(40.0))
                                    .h(px(40.0))
                                    .object_fit(ResizeMode::Contain),
                                ),
                        )
                        .child(
                            view()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    text("Ecclesia Vanity")
                                        .text_size(px(17.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(colors::text()),
                                )
                                .child(
                                    text(move || c_badge.engine_badge())
                                        .text_size(px(12.0))
                                        .text_color(colors::muted()),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new(
                                move || {
                                    if c_shield_lbl.prevent_screen_capture.get() {
                                        "Shield ON"
                                    } else {
                                        "Shield OFF"
                                    }
                                },
                                move || c_shield_toggle.toggle_privacy_shield(),
                            )
                            .compact()
                            .icon(move || {
                                if c_shield_lbl.prevent_screen_capture.get() {
                                    IconName::Shield
                                } else {
                                    IconName::ShieldOff
                                }
                            })
                            .variant(ButtonVariant::Secondary),
                        )
                        .child(
                            Button::new("Lock", move || c_lock.lock_privacy())
                                .compact()
                                .icon(IconName::Lock)
                                .variant(ButtonVariant::Secondary),
                        )
                        .child(
                            Button::new(
                                move || {
                                    if c_theme_lbl.dark_mode.get() {
                                        "Light"
                                    } else {
                                        "Dark"
                                    }
                                },
                                move || c_theme_btn.toggle_appearance(),
                            )
                            .compact()
                            .icon(move || {
                                if c_theme_icon.dark_mode.get() {
                                    IconName::Sun
                                } else {
                                    IconName::Moon
                                }
                            })
                            .variant(ButtonVariant::Secondary),
                        )
                        .child(
                            Button::new(
                                move || {
                                    if c_action_lbl.running.get() {
                                        "Stop Search"
                                    } else {
                                        "Start Search"
                                    }
                                },
                                move || {
                                    if c_action_click.running.get_untracked() {
                                        c_action_click.stop_search();
                                    } else {
                                        c_action_click.start_search();
                                    }
                                },
                            )
                            .icon(move || {
                                if c_action_icon.running.get() {
                                    IconName::Stop
                                } else {
                                    IconName::Play
                                }
                            })
                            .variant(move || {
                                if c_action_variant.running.get() {
                                    ButtonVariant::Danger
                                } else {
                                    ButtonVariant::Accent
                                }
                            }),
                        ),
                ),
        )
        .child(
            // Row 2: Recessed tabular telemetry bar + optional bounded progress meter.
            Inset::new()
                .padding(8.0)
                .gap(6.0)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            Stat::new("RATE", move || format_rate(c_rate.rate_per_sec.get()))
                                .tone(Tone::Accent),
                        )
                        .child(Stat::new("CHECKED", move || {
                            format_count(c_checked.checked.get())
                        }))
                        .child(
                            Stat::new("MATCHED", move || {
                                let m = c_matched.matched.get();
                                match c_matched.active_limit.get() {
                                    Some(lim) => format!("{m} / {lim}"),
                                    None => m.to_string(),
                                }
                            })
                            .tone(Tone::Up),
                        )
                        .child(Stat::new("ELAPSED", move || {
                            format_elapsed(Duration::from_millis(c_elapsed.elapsed_ms.get()))
                        }))
                        .child(Stat::new("EST. ETA", move || {
                            let rate = c_eta.rate_per_sec.get();
                            let remaining = match c_eta.active_limit.get() {
                                Some(lim) => lim.saturating_sub(c_eta.matched.get()).max(1),
                                None => 1,
                            };
                            let eta = c_eta
                                .compiled_difficulty()
                                .ok()
                                .and_then(|d| d.eta_seconds(rate, remaining));
                            format_eta(eta)
                        })),
                )
                .child(when(
                    move || c_meter_vis.active_limit.get().is_some_and(|l| l > 0),
                    move || {
                        let c = c_meter.clone();
                        Meter::new(move || {
                            let lim = c.active_limit.get().unwrap_or(1).max(1) as f32;
                            (c.matched.get() as f32 / lim).clamp(0.0, 1.0)
                        })
                        .tone(Tone::Accent)
                    },
                )),
        )
}

fn config_sidebar(ctrl: AppController) -> impl IntoElement {
    let collapsed = ctrl.sidebar_collapsed;
    let width = ctrl.sidebar_width;
    let c_expanded = ctrl.clone();
    let c_collapsed = ctrl;

    view()
        .w(move || {
            if collapsed.get() {
                px(52.0)
            } else {
                px(f32::from(width.get()))
            }
        })
        .flex_shrink_0()
        .flex_col()
        .border_r_1()
        .border_r_color(colors::border())
        .bg(colors::background())
        .child(when(
            move || collapsed.get(),
            move || {
                let c_exp = c_collapsed.clone();
                let rail_sections: [(IconName, &'static str, AdaptiveColor); 5] = [
                    (IconName::Key, "1. Wallet Mode & Derivation", colors::accent()),
                    (IconName::Search, "2. Vanity Filter & Target", colors::info()),
                    (IconName::Cpu, "3. Compute Hardware", colors::up()),
                    (IconName::Shield, "4. Privacy & Capture Shield", colors::accent()),
                    (IconName::Moon, "5. Appearance & App Icon", colors::info()),
                ];

                let mut rail = view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .py_3()
                    .bg(colors::surface())
                    .child(
                        view()
                            .tooltip(styled_tooltip(
                                "Expand Sidebar",
                                "Restore the full configuration sidebar",
                                None,
                            ))
                            .child(compact_icon_button(
                                IconName::ChevronRight,
                                colors::accent(),
                                true,
                                false,
                                "Expand sidebar",
                                move || c_exp.set_sidebar_collapsed(false),
                            )),
                    )
                    .child(view().w(px(28.0)).h(px(1.0)).bg(colors::line()));

                for (ic, label, tint) in rail_sections {
                    let c_open = c_collapsed.clone();
                    rail = rail.child(
                        view()
                            .tooltip(styled_tooltip(
                                label,
                                "Click to expand sidebar and edit this section",
                                None,
                            ))
                            .child(compact_icon_button(
                                ic,
                                tint,
                                false,
                                false,
                                format!("Open {label}"),
                                move || c_open.set_sidebar_collapsed(false),
                            )),
                    );
                }

                rail
            },
        ))
        .child(when(
            move || !collapsed.get(),
            move || {
                let c_shrink = c_expanded.clone();
                let c_widen = c_expanded.clone();
                let c_collapse = c_expanded.clone();
                let c_body = c_expanded.clone();

                view()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex_col()
                    .child(
                        // Sidebar width & collapse control bar
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_b_color(colors::line())
                            .bg(colors::surface())
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        text("Configuration")
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors::text()),
                                    )
                                    .child(
                                        text(move || format!("{}px", width.get()))
                                            .app_class("font-mono")
                                            .text_size(px(10.5))
                                            .text_color(colors::faint())
                                            .tabular_nums(),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        view()
                                            .tooltip(styled_tooltip(
                                                "Shrink Sidebar",
                                                "Narrow the left sidebar to give more room to results",
                                                None,
                                            ))
                                            .child(compact_icon_button(
                                                IconName::Minus,
                                                colors::text(),
                                                false,
                                                move || width.get() <= MIN_SIDEBAR_WIDTH,
                                                "Shrink sidebar",
                                                move || c_shrink.shrink_sidebar(),
                                            )),
                                    )
                                    .child(
                                        view()
                                            .tooltip(styled_tooltip(
                                                "Widen Sidebar",
                                                "Expand the left sidebar width for longer filters and paths",
                                                None,
                                            ))
                                            .child(compact_icon_button(
                                                IconName::Plus,
                                                colors::text(),
                                                false,
                                                move || width.get() >= MAX_SIDEBAR_WIDTH,
                                                "Widen sidebar",
                                                move || c_widen.widen_sidebar(),
                                            )),
                                    )
                                    .child(
                                        view()
                                            .tooltip(styled_tooltip(
                                                "Collapse Sidebar",
                                                "Collapse the sidebar into a slim 52px icon rail",
                                                None,
                                            ))
                                            .child(compact_icon_button(
                                                IconName::ChevronLeft,
                                                colors::muted(),
                                                false,
                                                false,
                                                "Collapse sidebar",
                                                move || c_collapse.set_sidebar_collapsed(true),
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        scroll()
                            .flex_1()
                            .fading_edge_length(|| nsh_core::FadingEdge::both(px(16.0)))
                            .child(
                                view()
                                    .flex_col()
                                    .gap_3()
                                    .p_3()
                                    .child(mode_card(c_body.clone()))
                                    .child(vanity_card(c_body.clone()))
                                    .child(engine_card(c_body.clone()))
                                    .child(privacy_card(c_body.clone()))
                                    .child(appearance_card(c_body)),
                            ),
                    )
            },
        ))
}

fn mode_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let mode_sig = ctrl.mode_is_mnemonic;
    let bits_sig = ctrl.bits_256;
    let hd_preset = ctrl.hd_preset;
    let hd_path = ctrl.hd_path;
    let c_hd_sel = ctrl.clone();
    let c_pick = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_pass_count = ctrl.clone();
    let file_name = ctrl.file_passphrase_name;

    let preset_items: Vec<SelectItem> = HD_PATH_PRESETS
        .iter()
        .map(|p| {
            let title = if p.path.is_empty() {
                p.title.to_owned()
            } else {
                format!("{} ({})", p.title, p.path)
            };
            SelectItem::new(p.id, title)
        })
        .collect();

    Card::new()
        .icon(IconName::Key)
        .title("1. Wallet Mode & Derivation")
        .subtitle("BIP-39 seed phrases or direct secp256k1 keys")
        .child(
            segmented()
                .options(vec![
                    Segment::new("BIP-39 Mnemonic"),
                    Segment::new("Private Key Only"),
                ])
                .selected(move || u32::from(!mode_sig.get()))
                .disabled(move || running.get())
                .on_change(move |&idx: &u32| mode_sig.set(idx == 0)),
        )
        .child(when(
            move || mode_sig.get(),
            move || {
                let c_hd = c_hd_sel.clone();
                let c_pick_inner = c_pick.clone();
                let c_clear_inner = c_clear.clone();
                let c_count_inner = c_pass_count.clone();
                let items_vec = preset_items.clone();

                view()
                    .flex_col()
                    .gap_2()
                    .child(field_label("Seed Length"))
                    .child(
                        segmented()
                            .options(vec![
                                Segment::new("12 Words (128-bit)"),
                                Segment::new("24 Words (256-bit)"),
                            ])
                            .selected(move || u32::from(bits_sig.get()))
                            .disabled(move || running.get())
                            .on_change(move |&idx: &u32| bits_sig.set(idx == 1)),
                    )
                    .child(field_label(
                        "HD Derivation Path (hover options for wallet compatibility)",
                    ))
                    .child(
                        select()
                            .items(items_vec)
                            .value(move || Some(SharedString::from(hd_preset.get())))
                            .disabled(move || running.get())
                            .accessibility_label("HD Derivation Path")
                            .popup_class("bg-popover border border-border rounded-xl shadow-lg p-1")
                            .item_class(
                                "rounded-lg px-2 py-1.5 focus:bg-secondary selected:bg-muted",
                            )
                            .trigger(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .min_h(px(36.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(radius::CONTROL))
                                    .border_curve(BorderCurve::Continuous)
                                    .border_1()
                                    .border_color(colors::border())
                                    .bg(colors::surface())
                                    .tooltip(styled_tooltip(
                                        move || {
                                            find_preset(&hd_preset.get())
                                                .map(|p| p.title)
                                                .unwrap_or("Custom HD Path")
                                        },
                                        move || {
                                            find_preset(&hd_preset.get())
                                                .map(|p| p.description)
                                                .unwrap_or("User-specified BIP-32/BIP-44 path")
                                        },
                                        None,
                                    ))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                text(move || {
                                                    let id = hd_preset.get();
                                                    find_preset(&id)
                                                        .map(|p| p.title.to_owned())
                                                        .unwrap_or_else(|| {
                                                            "Custom HD Path".to_owned()
                                                        })
                                                })
                                                .number_of_lines(1)
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(colors::text()),
                                            )
                                            .child(
                                                text(move || hd_path.get())
                                                    .number_of_lines(1)
                                                    .app_class("font-mono")
                                                    .text_size(px(11.0))
                                                    .text_color(colors::accent()),
                                            ),
                                    )
                                    .child(
                                        icon()
                                            .name(IconName::ChevronDown)
                                            .size(15.0)
                                            .tint(Tint::from(colors::muted())),
                                    ),
                            )
                            .render_item(|entry: &SelectEntry| {
                                let preset = find_preset(entry.value.as_ref());
                                let title = preset.map(|p| p.title).unwrap_or(entry.title.as_ref());
                                let path_str = preset.map(|p| p.path).unwrap_or("");
                                let wallets = preset.map(|p| p.wallets).unwrap_or("");
                                let desc = preset.map(|p| p.description).unwrap_or("");

                                view()
                                    .w_full()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .tooltip(styled_tooltip(
                                        title.to_owned(),
                                        desc.to_owned(),
                                        Some(format!("Popular wallets: {wallets}")),
                                    ))
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                text(title.to_owned())
                                                    .text_size(px(12.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(colors::text()),
                                            )
                                            .child(when(
                                                move || !path_str.is_empty(),
                                                move || {
                                                    text(path_str.to_owned())
                                                        .app_class("font-mono")
                                                        .text_size(px(11.0))
                                                        .text_color(colors::accent())
                                                },
                                            )),
                                    )
                                    .child(
                                        text(wallets.to_owned())
                                            .text_size(px(11.0))
                                            .text_color(colors::muted()),
                                    )
                            })
                            .on_change(move |v: &Option<SharedString>| {
                                if let Some(selected) = v {
                                    c_hd.select_hd_preset(selected.as_ref());
                                }
                            }),
                    )
                    .child(
                        text(move || {
                            let id = hd_preset.get();
                            match find_preset(&id) {
                                Some(p) => format!("Wallets: {}", p.wallets),
                                None => "Custom BIP-32 / BIP-44 derivation path".to_owned(),
                            }
                        })
                        .text_size(px(11.0))
                        .text_color(colors::faint()),
                    )
                    .child(when(
                        move || hd_preset.get() == CUSTOM_HD_PRESET_ID,
                        move || {
                            view()
                                .flex_col()
                                .gap_1()
                                .child(field_label("Custom BIP-32 / BIP-44 Path"))
                                .child(styled_input(hd_path, "m/44'/60'/0'/0/0", running))
                        },
                    ))
                    .child(field_label("BIP-39 Passphrases (comma-separated, NFKD)"))
                    .child(styled_input(
                        ctrl.passphrases_text,
                        "Optional: alpha, beta, gamma",
                        running,
                    ))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                Button::new("Load Passphrase File...", move || {
                                    c_pick_inner.pick_passphrase_file();
                                })
                                .compact()
                                .icon(IconName::Folder)
                                .disabled(move || running.get()),
                            )
                            .child(when(
                                move || file_name.get().is_some(),
                                move || {
                                    let c_clr = c_clear_inner.clone();
                                    Button::new("Clear File", move || c_clr.clear_passphrase_file())
                                        .compact()
                                        .variant(ButtonVariant::Ghost)
                                        .disabled(move || running.get())
                                },
                            )),
                    )
                    .child(
                        text(move || {
                            let list = c_count_inner.effective_passphrases();
                            let suffix = file_name
                                .get()
                                .map(|n| format!(" (file: {n})"))
                                .unwrap_or_default();
                            if list.is_empty() {
                                "Active passphrases: none (empty passphrase)".to_owned()
                            } else {
                                format!("Active passphrases: {}{suffix}", list.len())
                            }
                        })
                        .text_size(px(11.5))
                        .text_color(colors::faint()),
                    )
            },
        ))
}

fn vanity_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let pair_rows = ctrl.pair_rows;
    let strict = ctrl.strict_contains;
    let regex_rows = ctrl.regex_rows;
    let regex_all = ctrl.regex_all;
    let regex_engine = ctrl.regex_engine;
    let regex_cs = ctrl.regex_case_sensitive;
    let dry_run = ctrl.dry_run;

    let c_add_pair = ctrl.clone();
    let c_edit_pair = ctrl.clone();
    let c_rm_pair = ctrl.clone();
    let c_add_regex = ctrl.clone();
    let c_edit_regex = ctrl.clone();
    let c_rm_regex = ctrl.clone();
    let c_engine = ctrl.clone();
    let c_diff = ctrl.clone();
    let c_diff_tone = ctrl.clone();

    Card::new()
        .icon(IconName::Search)
        .icon_tint(colors::info())
        .title("2. Vanity Filter & Target")
        .subtitle("Multi-pair hex rules, contains, and multi-engine regex")
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(field_label("Prefix / Suffix Pairs (comma-separated)"))
                .child(
                    Button::new("Add Pair", move || c_add_pair.add_pair_row())
                        .compact()
                        .icon(IconName::Plus)
                        .variant(ButtonVariant::Ghost)
                        .disabled(move || running.get()),
                ),
        )
        .child(view().flex_col().gap_2().child(each(
            move || pair_rows.get(),
            |row| row.id,
            move |row_sig, idx_sig| {
                let row_id = row_sig.get_untracked().id;
                let c_pfx = c_edit_pair.clone();
                let c_sfx = c_edit_pair.clone();
                let c_rm = c_rm_pair.clone();

                view()
                    .flex_col()
                    .gap_1()
                    .child(when(
                        move || pair_rows.get().len() > 1,
                        move || {
                            text(move || {
                                let num = idx_sig.get() + 1;
                                if num == 1 {
                                    "Pair #1".to_owned()
                                } else {
                                    format!("OR Pair #{num}")
                                }
                            })
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors::accent())
                        },
                    ))
                    .child(
                        view()
                            .flex_row()
                            .items_end()
                            .gap_2()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(field_label("Prefix"))
                                    .child(
                                        input()
                                            .value(move || row_sig.get().prefix)
                                            .on_change(move |v: &str| {
                                                c_pfx.set_pair_prefix(row_id, v.to_owned());
                                            })
                                            .disabled(move || running.get())
                                            .placeholder("0x000, 0xdead")
                                            .h(px(34.0))
                                            .px(px(10.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(radius::CONTROL))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(13.0))
                                            .text_color(colors::text()),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(field_label("Suffix"))
                                    .child(
                                        input()
                                            .value(move || row_sig.get().suffix)
                                            .on_change(move |v: &str| {
                                                c_sfx.set_pair_suffix(row_id, v.to_owned());
                                            })
                                            .disabled(move || running.get())
                                            .placeholder("cafe, beef")
                                            .h(px(34.0))
                                            .px(px(10.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(radius::CONTROL))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(13.0))
                                            .text_color(colors::text()),
                                    ),
                            )
                            .child(when(
                                move || pair_rows.get().len() > 1,
                                move || {
                                    let c = c_rm.clone();
                                    compact_icon_button(
                                        IconName::X,
                                        colors::muted(),
                                        false,
                                        move || running.get(),
                                        "Remove pair rule",
                                        move || c.remove_pair_row(row_id),
                                    )
                                },
                            )),
                    )
            },
        )))
        .child(
            text(
                "Within a row: any prefix matches any suffix. Extra rows match independently (OR).",
            )
            .text_size(px(10.8))
            .text_color(colors::faint()),
        )
        .child(field_label("Contains (comma-separated hex)"))
        .child(styled_input(ctrl.contains, "cafe, babe", running))
        .child(
            Row::new(true)
                .child(
                    text("Match all contains substrings (strict)")
                        .flex_1()
                        .text_size(px(12.5))
                        .text_color(colors::text()),
                )
                .child(
                    toggle()
                        .value(move || strict.get())
                        .disabled(move || running.get())
                        .label(Some(SharedString::from("Match all contains substrings")))
                        .on_change(move |&v: &bool| strict.set(v)),
                ),
        )
        .child(
            view()
                .pt(px(6.0))
                .border_t_1()
                .border_t_color(colors::line())
                .flex_col()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(field_label("Regex Filters & Engine"))
                        .child(
                            Button::new("Add Regex", move || c_add_regex.add_regex_row())
                                .compact()
                                .icon(IconName::Plus)
                                .variant(ButtonVariant::Ghost)
                                .disabled(move || running.get()),
                        ),
                )
                .child(
                    segmented()
                        .options(
                            RegexEngine::ALL
                                .into_iter()
                                .map(|eng| Segment::new(eng.short_label()))
                                .collect::<Vec<_>>(),
                        )
                        .selected(move || match regex_engine.get() {
                            RegexEngine::RustDfa => 0u32,
                            RegexEngine::PcreBackref => 1u32,
                            RegexEngine::Oniguruma => 2u32,
                        })
                        .disabled(move || running.get())
                        .on_change(move |&idx: &u32| {
                            let next = RegexEngine::ALL
                                .get(idx as usize)
                                .copied()
                                .unwrap_or(RegexEngine::RustDfa);
                            c_engine.set_regex_engine(next);
                        }),
                )
                .child(
                    text(move || regex_engine.get().detail())
                        .text_size(px(10.8))
                        .text_color(colors::faint()),
                )
                .child(view().flex_col().gap_2().child(each(
                    move || regex_rows.get(),
                    |row| row.id,
                    move |row_sig, _| {
                        let row_id = row_sig.get_untracked().id;
                        let c_re = c_edit_regex.clone();
                        let c_rm = c_rm_regex.clone();

                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                view().flex_1().min_w(px(0.0)).child(
                                    input()
                                        .value(move || row_sig.get().pattern)
                                        .on_change(move |v: &str| {
                                            c_re.set_regex_pattern(row_id, v.to_owned());
                                        })
                                        .disabled(move || running.get())
                                        .placeholder("^0x00.*cafe$ or ^0x([0-9a-f]{4}).*\\1$")
                                        .h(px(34.0))
                                        .px(px(10.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(radius::CONTROL))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(13.0))
                                        .text_color(colors::text()),
                                ),
                            )
                            .child(when(
                                move || regex_rows.get().len() > 1,
                                move || {
                                    let c = c_rm.clone();
                                    compact_icon_button(
                                        IconName::X,
                                        colors::muted(),
                                        false,
                                        move || running.get(),
                                        "Remove regex pattern",
                                        move || c.remove_regex_row(row_id),
                                    )
                                },
                            ))
                    },
                )))
                .child(
                    Row::new(true)
                        .child(
                            text("Case-sensitive EIP-55 checksum regex")
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(colors::text()),
                        )
                        .child(
                            toggle()
                                .value(move || regex_cs.get())
                                .disabled(move || running.get())
                                .label(Some(SharedString::from("Case-sensitive EIP-55 regex")))
                                .on_change(move |&v: &bool| regex_cs.set(v)),
                        ),
                )
                .child(when(
                    move || regex_rows.get().len() > 1,
                    move || {
                        Row::new(false)
                            .child(
                                text("Match ALL regex patterns (AND)")
                                    .flex_1()
                                    .text_size(px(12.0))
                                    .text_color(colors::text()),
                            )
                            .child(
                                toggle()
                                    .value(move || regex_all.get())
                                    .disabled(move || running.get())
                                    .label(Some(SharedString::from("Match all regex patterns")))
                                    .on_change(move |&v: &bool| regex_all.set(v)),
                            )
                    },
                )),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .w(px(116.0))
                        .flex_col()
                        .gap_1()
                        .child(field_label("Match Limit (0=inf)"))
                        .child(styled_input(ctrl.limit_text, "5", running)),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pt(px(16.0))
                        .gap_2()
                        .child(
                            text("Dry-run benchmark")
                                .text_size(px(12.5))
                                .text_color(colors::text()),
                        )
                        .child(
                            toggle()
                                .value(move || dry_run.get())
                                .disabled(move || running.get())
                                .label(Some(SharedString::from("Dry-run benchmark")))
                                .on_change(move |&v: &bool| dry_run.set(v)),
                        ),
                ),
        )
        .child(
            Badge::new(move || match c_diff.compiled_difficulty() {
                Ok(diff) => {
                    let bound = if diff.is_lower_bound { ">=" } else { "~" };
                    if diff.active_pairs > 1 {
                        format!(
                            "{bound}{} attempts/match ({} nibbles, {} pairs)",
                            format_difficulty(diff.expected_attempts),
                            diff.fixed_nibbles,
                            diff.active_pairs,
                        )
                    } else {
                        format!(
                            "{bound}{} attempts/match ({} fixed nibbles)",
                            format_difficulty(diff.expected_attempts),
                            diff.fixed_nibbles,
                        )
                    }
                }
                Err(msg) => msg,
            })
            .tone(move || {
                if c_diff_tone.compiled_difficulty().is_err() {
                    Tone::Danger
                } else {
                    Tone::Accent
                }
            }),
        )
}

fn engine_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let use_gpu = ctrl.use_gpu;
    let devices = ctrl.gpu_devices;
    let target = ctrl.gpu_target;
    let c_refresh = ctrl.clone();

    Card::new()
        .icon(IconName::Cpu)
        .icon_tint(colors::up())
        .title("3. Compute Hardware")
        .subtitle("Zero-SDK dynamic OpenCL GPU or multi-core CPU")
        .right(
            Button::new("Refresh", move || c_refresh.refresh_gpus())
                .compact()
                .icon(IconName::Refresh)
                .variant(ButtonVariant::Ghost)
                .disabled(move || running.get()),
        )
        .child(
            segmented()
                .options(vec![
                    Segment::new("OpenCL GPU"),
                    Segment::new("Multi-Core CPU"),
                ])
                .selected(move || u32::from(!use_gpu.get()))
                .disabled(move || running.get())
                .on_change(move |&idx: &u32| use_gpu.set(idx == 0)),
        )
        .child(when(
            move || use_gpu.get(),
            move || {
                view()
                    .flex_col()
                    .gap_2()
                    .child(
                        segmented()
                            .options(move || {
                                vec![
                                    Segment::new("Auto (Primary)"),
                                    Segment::new("All GPUs").count(devices.get().len() as u32),
                                ]
                            })
                            .selected(move || u32::from(target.get() == GpuTargetChoice::All))
                            .disabled(move || running.get())
                            .on_change(move |&idx: &u32| {
                                target.set(if idx == 1 {
                                    GpuTargetChoice::All
                                } else {
                                    GpuTargetChoice::Auto
                                });
                            }),
                    )
                    .child(each(
                        move || devices.get(),
                        |dev| dev.index,
                        move |dev, _| {
                            let d = dev.get_untracked();
                            let idx = d.index;
                            let summary = d.summary_line();
                            view()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(radius::CONTROL))
                                .border_curve(BorderCurve::Continuous)
                                .border_1()
                                .border_color(move || {
                                    if target.get() == GpuTargetChoice::Single(idx) {
                                        colors::accent()
                                    } else {
                                        colors::border()
                                    }
                                })
                                .bg(move || {
                                    if target.get() == GpuTargetChoice::Single(idx) {
                                        colors::raised()
                                    } else {
                                        colors::surface()
                                    }
                                })
                                .opacity(move || if running.get() { 0.5_f32 } else { 1.0 })
                                .role(AccessibilityRole::Button)
                                .on_press(move || {
                                    if !running.get_untracked() {
                                        target.set(GpuTargetChoice::Single(idx));
                                    }
                                })
                                .child(text(summary).text_size(px(11.5)).text_color(colors::text()))
                        },
                    ))
                    .child(field_label("GPU Batch Override (blank = auto)"))
                    .child(styled_input(ctrl.gpu_batch_text, "Auto", running))
            },
        ))
        .child(when(
            move || !use_gpu.get(),
            move || {
                view()
                    .flex_col()
                    .gap_1()
                    .child(field_label("CPU Worker Threads (0 = all logical cores)"))
                    .child(styled_input(ctrl.cpu_threads_text, "0", running))
            },
        ))
}

fn privacy_card(ctrl: AppController) -> impl IntoElement {
    let shield_sig = ctrl.prevent_screen_capture;
    let shield_mode = ctrl.shield_mode_label;
    let auto_clip = ctrl.auto_clear_clipboard;
    let clip_secs = ctrl.clipboard_clear_secs;
    let clip_secs_text = ctrl.clipboard_clear_secs_text;
    let clip_countdown = ctrl.clipboard_countdown;
    let auto_mask = ctrl.auto_mask_on_blur;
    let split_parts = ctrl.split_copy_parts;

    let c_shield = ctrl.clone();
    let c_clip_toggle = ctrl.clone();
    let c_clip_secs = ctrl.clone();
    let c_clip_preset = ctrl.clone();
    let c_clip_now = ctrl.clone();
    let c_mask_toggle = ctrl.clone();
    let c_split = ctrl.clone();

    Card::new()
        .icon(IconName::Shield)
        .icon_tint(colors::accent())
        .title("4. Privacy & Capture Shield")
        .subtitle("OS-level anti-screenshot and anti-clipboard-monitor defense")
        .right(Badge::new(move || shield_mode.get()).tone(move || {
            if shield_sig.get() {
                Tone::Up
            } else {
                Tone::Warn
            }
        }))
        .child(
            Row::new(true)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text("Prevent Screenshots & Capture")
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors::text()),
                        )
                        .child(
                            text(privacy_shield::platform_support_note())
                                .text_size(px(11.0))
                                .text_color(colors::muted()),
                        ),
                )
                .child(
                    toggle()
                        .value(move || shield_sig.get())
                        .label(Some(SharedString::from("Prevent Screenshots")))
                        .on_change(move |&enabled: &bool| {
                            c_shield.set_privacy_shield(enabled);
                        }),
                ),
        )
        .child(
            Row::new(false)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text(move || format!("Auto-Clear Clipboard ({}s)", clip_secs.get()))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors::text()),
                        )
                        .child(
                            text(move || match clip_countdown.get() {
                                Some(secs) => format!("Wiping copied secret in {secs}s"),
                                None => {
                                    "Clears copied seeds and private keys automatically".to_owned()
                                }
                            })
                            .text_size(px(11.0))
                            .text_color(colors::muted()),
                        ),
                )
                .child(
                    toggle()
                        .value(move || auto_clip.get())
                        .label(Some(SharedString::from("Auto-Clear Clipboard")))
                        .on_change(move |&enabled: &bool| {
                            c_clip_toggle.set_auto_clear_clipboard(enabled);
                        }),
                ),
        )
        .child(when(
            move || auto_clip.get(),
            move || {
                let c_in = c_clip_secs.clone();
                let mut preset_row = view().flex_row().items_center().gap(px(4.0));
                for secs in [15u64, 30, 60, 120] {
                    let c_p = c_clip_preset.clone();
                    preset_row = preset_row.child(
                        press()
                            .label(Some(SharedString::from(format!("Set clipboard timer {secs}s"))))
                            .on_press(move || c_p.set_clipboard_clear_secs(secs))
                            .child(
                                view()
                                    .h(px(26.0))
                                    .px(px(7.0))
                                    .rounded(px(6.0))
                                    .border_curve(BorderCurve::Continuous)
                                    .border_1()
                                    .border_color(move || {
                                        if clip_secs.get() == secs {
                                            colors::accent()
                                        } else {
                                            colors::border()
                                        }
                                    })
                                    .bg(move || {
                                        if clip_secs.get() == secs {
                                            colors::raised()
                                        } else {
                                            colors::surface()
                                        }
                                    })
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        text(format!("{secs}s"))
                                            .app_class("font-mono")
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || {
                                                if clip_secs.get() == secs {
                                                    colors::accent()
                                                } else {
                                                    colors::muted()
                                                }
                                            }),
                                    ),
                            ),
                    );
                }

                view()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(field_label("Delay (sec)"))
                                    .child(
                                        input()
                                            .value(move || clip_secs_text.get())
                                            .on_change(move |v: &str| {
                                                c_in.set_clipboard_clear_secs_text(v.to_owned());
                                            })
                                            .placeholder("30")
                                            .w(px(68.0))
                                            .h(px(28.0))
                                            .px(px(8.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(6.0))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(12.0))
                                            .text_color(colors::text()),
                                    ),
                            )
                            .child(preset_row),
                    )
                    .child(when(
                        move || {
                            let raw = clip_secs_text.get();
                            let trimmed = raw.trim();
                            trimmed
                                .parse::<u64>()
                                .map(|n| {
                                    !(MIN_CLIPBOARD_CLEAR_SECS..=MAX_CLIPBOARD_CLEAR_SECS)
                                        .contains(&n)
                                })
                                .unwrap_or(true)
                        },
                        move || {
                            text(move || {
                                format!(
                                    "Enter {MIN_CLIPBOARD_CLEAR_SECS}-{MAX_CLIPBOARD_CLEAR_SECS} seconds (currently {}s)",
                                    clip_secs.get()
                                )
                            })
                            .text_size(px(10.5))
                            .text_color(colors::danger())
                        },
                    ))
            },
        ))
        .child(
            Row::new(false)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text("Auto-Mask on Window Unfocus")
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors::text()),
                        )
                        .child(
                            text("Hides globally and individually revealed secrets on blur")
                                .text_size(px(11.0))
                                .text_color(colors::muted()),
                        ),
                )
                .child(
                    toggle()
                        .value(move || auto_mask.get())
                        .label(Some(SharedString::from("Auto-Mask on Window Unfocus")))
                        .on_change(move |&enabled: &bool| {
                            c_mask_toggle.set_auto_mask_on_blur(enabled);
                        }),
                ),
        )
        .child(
            view()
                .pt(px(8.0))
                .border_t_1()
                .border_t_color(colors::line())
                .flex_col()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text("Sectioned Secret Copy (Global Default)")
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors::text()),
                        )
                        .child(
                            text("Split seeds/keys into P1..PN so you can copy parts out of order (override per item)")
                                .text_size(px(11.0))
                                .text_color(colors::muted()),
                        ),
                )
                .child(
                    segmented()
                        .options(vec![
                            Segment::new("Full"),
                            Segment::new("3"),
                            Segment::new("4"),
                            Segment::new("5"),
                            Segment::new("6"),
                        ])
                        .selected(move || {
                            let cur = split_parts.get();
                            ALLOWED_SPLIT_PARTS
                                .iter()
                                .position(|&p| p == cur)
                                .unwrap_or(2) as u32
                        })
                        .on_change(move |&idx: &u32| {
                            let parts = ALLOWED_SPLIT_PARTS
                                .get(idx as usize)
                                .copied()
                                .unwrap_or(4);
                            c_split.set_global_split_parts(parts);
                        }),
                ),
        )
        .child(when(
            move || clip_countdown.get().is_some(),
            move || {
                let c = c_clip_now.clone();
                Button::new("Clear Clipboard Now", move || c.clear_clipboard_now())
                    .compact()
                    .icon(IconName::Trash)
                    .variant(ButtonVariant::Secondary)
            },
        ))
}

fn theme_tile(ctrl: AppController, theme: AppTheme) -> impl IntoElement {
    let active_theme_sig = ctrl.theme;
    let (bg_hex, surface_hex, accent_hex) = theme.preview_swatches();
    let tile_bg = AdaptiveColor::from(rgb(bg_hex));
    let tile_surface = AdaptiveColor::from(rgb(surface_hex));
    let tile_accent = AdaptiveColor::from(rgb(accent_hex));

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .items_center()
        .gap(px(5.0))
        .px(px(6.0))
        .py(px(7.0))
        .rounded(px(radius::CONTROL))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if active_theme_sig.get() == theme {
                colors::accent()
            } else {
                colors::border()
            }
        })
        .bg(move || {
            if active_theme_sig.get() == theme {
                colors::raised()
            } else {
                colors::surface()
            }
        })
        .role(AccessibilityRole::Button)
        .label(theme.label())
        .tooltip(styled_tooltip(theme.label(), theme.summary(), None))
        .on_press(move || ctrl.set_theme(theme))
        .child(
            // Mini theme palette swatch showing background, card surface, and signature accent
            view()
                .w_full()
                .h(px(22.0))
                .px(px(6.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(colors::line())
                .bg(tile_bg)
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .child(
                    view()
                        .w(px(14.0))
                        .h(px(10.0))
                        .rounded(px(3.0))
                        .bg(tile_surface)
                        .border_1()
                        .border_color(colors::border()),
                )
                .child(
                    view()
                        .w(px(10.0))
                        .h(px(10.0))
                        .rounded(px(5.0))
                        .bg(tile_accent),
                ),
        )
        .child(
            text(theme.label())
                .number_of_lines(1)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if active_theme_sig.get() == theme {
                        colors::text()
                    } else {
                        colors::muted()
                    }
                }),
        )
}

fn anim_color_slot_row(
    ctrl: AppController,
    slot: AnimColorSlot,
    title: &'static str,
    hint: &'static str,
    text_sig: Signal<String>,
) -> impl IntoElement {
    let palette_sig = ctrl.search_anim_colors;
    let c_text = ctrl.clone();

    let mut swatches = view().flex_row().flex_wrap().items_center().gap(px(4.0));
    for preset in ANIM_COLOR_PRESETS {
        let c_pick = ctrl.clone();
        let preset_id = preset.id;
        let preset_label = preset.label;
        let swatch_col = preset.adaptive();
        let selected = computed(move || {
            let pal = palette_sig.get();
            let active = match slot {
                AnimColorSlot::Before => pal.before,
                AnimColorSlot::Current => pal.current,
                AnimColorSlot::After => pal.after,
            };
            active == preset_id
        });

        swatches = swatches.child(
            view()
                .tooltip(styled_tooltip(
                    format!("{title}: {preset_label}"),
                    hint,
                    None,
                ))
                .child(
                    press()
                        .label(Some(SharedString::from(format!(
                            "{title} color {preset_label}"
                        ))))
                        .on_press(move || c_pick.set_anim_color(slot, preset_id))
                        .child(
                            view()
                                .w(px(18.0))
                                .h(px(18.0))
                                .rounded(px(9.0))
                                .border_1()
                                .border_color(move || {
                                    if selected.get() {
                                        colors::text()
                                    } else {
                                        colors::border()
                                    }
                                })
                                .bg(move || {
                                    if selected.get() {
                                        colors::raised()
                                    } else {
                                        colors::surface()
                                    }
                                })
                                .items_center()
                                .justify_center()
                                .child(
                                    view()
                                        .w(px(12.0))
                                        .h(px(12.0))
                                        .rounded(px(6.0))
                                        .bg(swatch_col),
                                ),
                        ),
                ),
        );
    }

    view()
        .flex_col()
        .gap(px(4.0))
        .p(px(7.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(colors::line())
        .bg(colors::surface())
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .tooltip(styled_tooltip(title, hint, None))
                        .child(view().w(px(10.0)).h(px(10.0)).rounded(px(5.0)).bg(move || {
                            let pal = palette_sig.get();
                            match slot {
                                AnimColorSlot::Before => pal.before_adaptive(),
                                AnimColorSlot::Current => pal.current_adaptive(),
                                AnimColorSlot::After => pal.after_adaptive(),
                            }
                        }))
                        .child(
                            text(title)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::text()),
                        ),
                )
                .child(
                    input()
                        .value(move || text_sig.get())
                        .on_change(move |v: &str| c_text.set_anim_color_text(slot, v.to_owned()))
                        .placeholder("#RRGGBB")
                        .w(px(78.0))
                        .h(px(24.0))
                        .px(px(6.0))
                        .border_1()
                        .border_color(colors::border())
                        .rounded(px(6.0))
                        .border_curve(BorderCurve::Continuous)
                        .bg(colors::inset())
                        .app_class("font-mono")
                        .text_size(px(11.0))
                        .text_color(colors::text()),
                ),
        )
        .child(swatches)
}

fn appearance_card(ctrl: AppController) -> impl IntoElement {
    let dark_sig = ctrl.dark_mode;
    let theme_sig = ctrl.theme;
    let icon_sig = ctrl.app_icon;
    let anim_sig = ctrl.search_anim;
    let anim_colors = ctrl.search_anim_colors;
    let auto_cycle_sig = ctrl.auto_cycle_search_anim;
    let anim_phase = ctrl.anim_phase;
    let previewing = ctrl.anim_previewing;
    let c_preview = ctrl.clone();
    let c_cycle_toggle = ctrl.clone();
    let c_reset_colors = ctrl.clone();

    let mut dark_theme_row = view().flex_row().gap_2();
    for theme in AppTheme::ALL_DARK {
        dark_theme_row = dark_theme_row.child(theme_tile(ctrl.clone(), theme));
    }

    let mut light_theme_row = view().flex_row().gap_2();
    for theme in AppTheme::ALL_LIGHT {
        light_theme_row = light_theme_row.child(theme_tile(ctrl.clone(), theme));
    }

    let mut row_top = view().flex_row().gap_2();
    let mut row_bot = view().flex_row().gap_2();

    for (idx, style) in AppIconStyle::ALL.into_iter().enumerate() {
        let c_pick = ctrl.clone();
        let tile = view()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .px(px(4.0))
            .py(px(7.0))
            .rounded(px(radius::CONTROL))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || {
                if icon_sig.get() == style {
                    colors::accent()
                } else {
                    colors::border()
                }
            })
            .bg(move || {
                if icon_sig.get() == style {
                    colors::raised()
                } else {
                    colors::surface()
                }
            })
            .role(AccessibilityRole::Button)
            .label(style.label())
            .on_press(move || c_pick.set_app_icon(style))
            .child(
                image(move || style.data_uri(dark_sig.get()))
                    .w(px(42.0))
                    .h(px(42.0))
                    .rounded(px(9.0))
                    .object_fit(ResizeMode::Contain),
            )
            .child(
                text(style.short_label())
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if icon_sig.get() == style {
                            colors::text()
                        } else {
                            colors::muted()
                        }
                    }),
            );

        if idx < 4 {
            row_top = row_top.child(tile);
        } else {
            row_bot = row_bot.child(tile);
        }
    }

    let mut anim_top = view().flex_row().gap_2();
    let mut anim_bot = view().flex_row().gap_2();

    for (idx, style) in SearchAnimStyle::ALL.into_iter().enumerate() {
        let c_anim = ctrl.clone();
        let card = view()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .px(px(6.0))
            .py(px(7.0))
            .rounded(px(radius::CONTROL))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || {
                if anim_sig.get() == style {
                    colors::accent()
                } else {
                    colors::border()
                }
            })
            .bg(move || {
                if anim_sig.get() == style {
                    colors::raised()
                } else {
                    colors::surface()
                }
            })
            .role(AccessibilityRole::Button)
            .label(style.label())
            .tooltip(styled_tooltip(style.label(), style.summary(), None))
            .on_press(move || c_anim.set_search_anim(style))
            .child(
                view()
                    .w_full()
                    .h(px(70.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .bg(colors::inset())
                    .overflow_hidden()
                    .child(search_animation_preview(
                        style,
                        anim_colors,
                        anim_phase,
                        150.0,
                        68.0,
                    )),
            )
            .child(
                text(style.label())
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if anim_sig.get() == style {
                            colors::text()
                        } else {
                            colors::muted()
                        }
                    }),
            );

        if idx < 2 {
            anim_top = anim_top.child(card);
        } else {
            anim_bot = anim_bot.child(card);
        }
    }

    Card::new()
        .icon(IconName::Moon)
        .icon_tint(colors::info())
        .title("5. Appearance & App Icon")
        .subtitle("6 Themes (3 Dark, 3 Light), app icon, and custom animation colors")
        .right(Badge::new(move || theme_sig.get().label()).tone(Tone::Accent))
        .child(field_label("Dark Themes (3)"))
        .child(dark_theme_row)
        .child(field_label("Light Themes (3)"))
        .child(light_theme_row)
        .child(
            view()
                .pt(px(6.0))
                .border_t_1()
                .border_t_color(colors::line())
                .flex_col()
                .gap_2()
                .child(field_label(
                    "App Icon Style (updates Start Menu & Pinned Taskbar)",
                ))
                .child(view().flex_col().gap_2().child(row_top).child(row_bot)),
        )
        .child(
            view()
                .pt(px(8.0))
                .border_t_1()
                .border_t_color(colors::line())
                .flex_col()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(field_label("Search Animation Style"))
                        .child(
                            Button::new(
                                move || {
                                    if previewing.get() {
                                        "Stop Preview"
                                    } else {
                                        "Preview Motion"
                                    }
                                },
                                move || c_preview.toggle_anim_preview(),
                            )
                            .compact()
                            .icon(move || {
                                if previewing.get() {
                                    IconName::Stop
                                } else {
                                    IconName::Play
                                }
                            })
                            .variant(ButtonVariant::Ghost),
                        ),
                )
                .child(view().flex_col().gap_2().child(anim_top).child(anim_bot))
                .child(
                    Row::new(true)
                        .child(
                            text("Auto-cycle animation each run")
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(colors::text()),
                        )
                        .child(
                            toggle()
                                .value(move || auto_cycle_sig.get())
                                .label(Some(SharedString::from("Auto-cycle animation each run")))
                                .on_change(move |&v: &bool| {
                                    c_cycle_toggle.set_auto_cycle_search_anim(v);
                                }),
                        ),
                )
                .child(
                    view()
                        .pt(px(6.0))
                        .border_t_1()
                        .border_t_color(colors::line())
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(field_label(
                                    "Animation Scan Colors (Before / Current / After)",
                                ))
                                .child(
                                    Button::new("Reset", move || {
                                        c_reset_colors.reset_anim_colors();
                                    })
                                    .compact()
                                    .variant(ButtonVariant::Ghost),
                                ),
                        )
                        .child(anim_color_slot_row(
                            ctrl.clone(),
                            AnimColorSlot::Before,
                            "Before",
                            "Incoming candidates approaching the active search area",
                            ctrl.anim_before_text,
                        ))
                        .child(anim_color_slot_row(
                            ctrl.clone(),
                            AnimColorSlot::Current,
                            "Current",
                            "Candidates currently inside the active search zone",
                            ctrl.anim_current_text,
                        ))
                        .child(anim_color_slot_row(
                            ctrl.clone(),
                            AnimColorSlot::After,
                            "After",
                            "Candidates that have exited the active search area",
                            ctrl.anim_after_text,
                        )),
                ),
        )
}

fn active_search_banner(ctrl: AppController) -> impl IntoElement {
    let anim_style = ctrl.search_anim;
    let anim_colors = ctrl.search_anim_colors;
    let anim_phase = ctrl.anim_phase;
    let rate = ctrl.rate_per_sec;
    let checked = ctrl.checked;
    let matched = ctrl.matched;
    let active_limit = ctrl.active_limit;
    let c_cycle = ctrl.clone();

    Card::new().flush().child(
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .p(px(10.0))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        view()
                            .w(px(326.0))
                            .h(px(108.0))
                            .rounded(px(radius::INSET))
                            .border_curve(BorderCurve::Continuous)
                            .border_1()
                            .border_color(colors::border())
                            .bg(colors::inset())
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(search_animation_canvas(
                                anim_style,
                                anim_colors,
                                anim_phase,
                                320.0,
                                104.0,
                            )),
                    )
                    .child(
                        view()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Badge::new("Searching Live")
                                            .tone(Tone::Accent)
                                            .icon(IconName::Search),
                                    )
                                    .child(
                                        text(move || anim_style.get().label())
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors::text()),
                                    ),
                            )
                            .child(
                                text(move || {
                                    let m = matched.get();
                                    let lim = match active_limit.get() {
                                        Some(l) => format!("{m} / {l}"),
                                        None => m.to_string(),
                                    };
                                    format!(
                                        "{}  |  {} checked  |  {} matched",
                                        format_rate(rate.get()),
                                        format_count(checked.get()),
                                        lim
                                    )
                                })
                                .text_size(px(12.0))
                                .text_color(colors::muted())
                                .tabular_nums(),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                view().w(px(7.0)).h(px(7.0)).rounded(px(3.5)).bg(
                                                    move || anim_colors.get().before_adaptive(),
                                                ),
                                            )
                                            .child(
                                                text("Before")
                                                    .text_size(px(10.5))
                                                    .text_color(colors::faint()),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                view().w(px(7.0)).h(px(7.0)).rounded(px(3.5)).bg(
                                                    move || anim_colors.get().current_adaptive(),
                                                ),
                                            )
                                            .child(
                                                text("Current")
                                                    .text_size(px(10.5))
                                                    .text_color(colors::faint()),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                view()
                                                    .w(px(7.0))
                                                    .h(px(7.0))
                                                    .rounded(px(3.5))
                                                    .bg(move || anim_colors.get().after_adaptive()),
                                            )
                                            .child(
                                                text("After")
                                                    .text_size(px(10.5))
                                                    .text_color(colors::faint()),
                                            ),
                                    ),
                            ),
                    ),
            )
            .child(
                Button::new("Next Animation", move || c_cycle.cycle_search_anim())
                    .compact()
                    .icon(IconName::Refresh)
                    .variant(ButtonVariant::Secondary),
            ),
    )
}

fn results_workspace(ctrl: AppController) -> impl IntoElement {
    let tab = ctrl.active_tab;
    let reveal = ctrl.reveal_secrets;
    let running = ctrl.running;
    let live_runs = ctrl.live_runs;
    let vault_total = ctrl.vault_total;
    let vault_rows = ctrl.vault_rows;
    let vault_search = ctrl.vault_search;
    let status = ctrl.status_message;
    let error = ctrl.error_message;
    let clip_countdown = ctrl.clipboard_countdown;

    let c_count = ctrl.clone();
    let c_tab = ctrl.clone();
    let c_reveal = ctrl.clone();
    let c_csv = ctrl.clone();
    let c_json = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_banner = ctrl.clone();
    let c_live_row = ctrl.clone();
    let c_vault_row = ctrl.clone();

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .bg(colors::background())
        .child(
            // Tactile Toolbar
            view()
                .flex_col()
                .gap_2()
                .px_4()
                .py_3()
                .border_b_1()
                .border_b_color(colors::border())
                .bg(colors::surface())
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view().w(px(300.0)).child(
                                segmented()
                                    .options(move || {
                                        vec![
                                            Segment::new("Live Matches")
                                                .count(c_count.live_match_count() as u32),
                                            Segment::new("SQLite Vault")
                                                .count(vault_total.get() as u32),
                                        ]
                                    })
                                    .selected(move || u32::from(tab.get() == ResultsTab::Vault))
                                    .on_change(move |&idx: &u32| {
                                        if idx == 1 {
                                            tab.set(ResultsTab::Vault);
                                            c_tab.refresh_vault();
                                        } else {
                                            tab.set(ResultsTab::LiveMatches);
                                        }
                                    }),
                            ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new(
                                        move || {
                                            if reveal.get() {
                                                "Hide Secrets"
                                            } else {
                                                "Reveal Secrets"
                                            }
                                        },
                                        move || c_reveal.toggle_global_reveal(),
                                    )
                                    .compact()
                                    .icon(move || {
                                        if reveal.get() {
                                            IconName::EyeOff
                                        } else {
                                            IconName::Eye
                                        }
                                    }),
                                )
                                .child(
                                    Button::new("Export CSV", move || c_csv.export_vault(false))
                                        .compact()
                                        .icon(IconName::Download),
                                )
                                .child(
                                    Button::new("Export JSON", move || c_json.export_vault(true))
                                        .compact()
                                        .icon(IconName::Download),
                                )
                                .child(when(
                                    move || tab.get() == ResultsTab::LiveMatches,
                                    move || {
                                        let c = c_clear.clone();
                                        Button::new("Clear Live", move || c.clear_live_matches())
                                            .compact()
                                            .icon(IconName::Trash)
                                            .variant(ButtonVariant::Ghost)
                                    },
                                )),
                        ),
                ),
        )
        .child(
            // Status / Clipboard / Error strip
            view()
                .flex_col()
                .gap_1()
                .px_4()
                .py_2()
                .border_b_1()
                .border_b_color(colors::line())
                .bg(colors::inset())
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(move || status.get())
                                .text_size(px(12.0))
                                .text_color(colors::muted()),
                        )
                        .child(when(
                            move || clip_countdown.get().is_some(),
                            move || {
                                Badge::new(move || {
                                    format!(
                                        "Clipboard auto-clear: {}s",
                                        clip_countdown.get().unwrap_or(0)
                                    )
                                })
                                .tone(Tone::Info)
                                .icon(IconName::Lock)
                            },
                        )),
                )
                .child(when(
                    move || error.get().is_some(),
                    move || {
                        text(move || error.get().unwrap_or_default())
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors::danger())
                    },
                )),
        )
        .child(when(
            move || tab.get() == ResultsTab::Vault,
            {
                let c_vault_q = ctrl.clone();
                move || {
                    let c = c_vault_q.clone();
                    view()
                        .px_4()
                        .py_2()
                        .border_b_1()
                        .border_b_color(colors::line())
                        .child(
                            input()
                                .value(move || vault_search.get())
                                .on_change(move |v: &str| {
                                    vault_search.set(v.to_owned());
                                    c.refresh_vault();
                                })
                                .placeholder("Filter vault by address, passphrase, or HD path...")
                                .h(px(36.0))
                                .px(px(12.0))
                                .border_1()
                                .border_color(colors::border())
                                .rounded(px(radius::CONTROL))
                                .border_curve(BorderCurve::Continuous)
                                .bg(colors::surface())
                                .text_size(px(13.0))
                                .text_color(colors::text()),
                        )
                }
            },
        ))
        .child(
            // Scrollable Results Area with soft fading edges
            view()
                .flex_1()
                .min_h(px(0.0))
                .p_4()
                .child(when(
                    move || tab.get() == ResultsTab::LiveMatches,
                    move || {
                        let c_b = c_banner.clone();
                        let c = c_live_row.clone();
                        view()
                            .flex_1()
                            .flex_col()
                            .gap_3()
                            .child(when(
                                move || running.get(),
                                move || active_search_banner(c_b.clone()),
                            ))
                            .child(when(
                                move || live_runs.get().is_empty() && !running.get(),
                                || {
                                    empty_state(
                                        IconName::Shield,
                                        "No live matches yet",
                                        "Privacy Shield protects this window from capture. Configure your vanity filter on the left and press Start Search.",
                                    )
                                },
                            ))
                            .child(when(
                                move || !live_runs.get().is_empty(),
                                move || {
                                    let c_inner = c.clone();
                                    scroll()
                                        .flex_1()
                                        .fading_edge_length(|| {
                                            nsh_core::FadingEdge::both(px(16.0))
                                        })
                                        .child(view().flex_col().gap_4().child(each(
                                            move || live_runs.get(),
                                            |group| group.run_id,
                                            move |group_sig, _| {
                                                let initial = group_sig.get_untracked();
                                                let run_id = initial.run_id;
                                                let started_at = initial.started_at.clone();
                                                let mode_sum = initial.mode_summary.clone();
                                                let filter_sum = initial.filter_summary.clone();
                                                let engine_sum = initial.engine_summary.clone();
                                                let target_lim = initial.target_limit;
                                                let c_cards = c_inner.clone();

                                                view()
                                                    .flex_col()
                                                    .gap_2()
                                                    .p(px(10.0))
                                                    .rounded(px(radius::CARD))
                                                    .border_curve(BorderCurve::Continuous)
                                                    .border_1()
                                                    .border_color(colors::line())
                                                    .bg(colors::inset())
                                                    .child(
                                                        // Distinct Per-Run Header Bar
                                                        view()
                                                            .flex_row()
                                                            .flex_wrap()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap_2()
                                                            .pb(px(6.0))
                                                            .border_b_1()
                                                            .border_b_color(colors::line())
                                                            .child(
                                                                view()
                                                                    .flex_row()
                                                                    .flex_wrap()
                                                                    .items_center()
                                                                    .gap_2()
                                                                    .child(
                                                                        Badge::new(format!(
                                                                            "Run #{run_id}"
                                                                        ))
                                                                        .tone(Tone::Accent),
                                                                    )
                                                                    .child(
                                                                        Badge::new(move || {
                                                                            if group_sig
                                                                                .get()
                                                                                .is_running
                                                                            {
                                                                                "Active"
                                                                            } else {
                                                                                "Completed"
                                                                            }
                                                                        })
                                                                        .tone(move || {
                                                                            if group_sig
                                                                                .get()
                                                                                .is_running
                                                                            {
                                                                                Tone::Up
                                                                            } else {
                                                                                Tone::Neutral
                                                                            }
                                                                        }),
                                                                    )
                                                                    .child(
                                                                        Badge::new(mode_sum)
                                                                            .tone(Tone::Info),
                                                                    )
                                                                    .child(Badge::new(filter_sum)),
                                                            )
                                                            .child(
                                                                view()
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .gap_2()
                                                                    .child(
                                                                        text(move || {
                                                                            let cnt = group_sig
                                                                                .get()
                                                                                .entries
                                                                                .len();
                                                                            match target_lim {
                                                                                Some(lim) => format!(
                                                                                    "{cnt} / {lim} matches"
                                                                                ),
                                                                                None => format!(
                                                                                    "{cnt} match(es)"
                                                                                ),
                                                                            }
                                                                        })
                                                                        .text_size(px(11.5))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(colors::text())
                                                                        .tabular_nums(),
                                                                    )
                                                                    .child(
                                                                        text(format!(
                                                                            "{engine_sum}  |  {started_at}"
                                                                        ))
                                                                        .text_size(px(11.0))
                                                                        .text_color(colors::faint())
                                                                        .tabular_nums(),
                                                                    ),
                                                            ),
                                                    )
                                                    .child(when(
                                                        move || group_sig.get().entries.is_empty(),
                                                        move || {
                                                            text(move || {
                                                                if group_sig.get().is_running {
                                                                    format!(
                                                                        "Scanning candidates for Run #{run_id}..."
                                                                    )
                                                                } else {
                                                                    format!(
                                                                        "Run #{run_id} ended with 0 matches."
                                                                    )
                                                                }
                                                            })
                                                            .px(px(6.0))
                                                            .py(px(8.0))
                                                            .text_size(px(12.0))
                                                            .text_color(colors::muted())
                                                        },
                                                    ))
                                                    .child(
                                                        view().flex_col().gap_2().child(each(
                                                            move || group_sig.get().entries,
                                                            |entry| entry.index_in_run,
                                                            move |entry_sig, _| {
                                                                let entry =
                                                                    entry_sig.get_untracked();
                                                                let key = format!(
                                                                    "live:{run_id}:{}",
                                                                    entry.index_in_run
                                                                );
                                                                wallet_card(
                                                                    c_cards.clone(),
                                                                    key,
                                                                    entry.index_in_run,
                                                                    true,
                                                                    entry.wallet,
                                                                    None,
                                                                    None,
                                                                )
                                                            },
                                                        )),
                                                    )
                                            },
                                        )))
                                },
                            ))
                    },
                ))
                .child(when(
                    move || tab.get() == ResultsTab::Vault,
                    move || {
                        let c = c_vault_row.clone();
                        view()
                            .flex_1()
                            .child(when(
                                move || vault_rows.get().is_empty(),
                                || {
                                    empty_state(
                                        IconName::Vault,
                                        "SQLite vault is empty",
                                        "Verified matches save automatically to your local SQLite WAL vault unless Dry-run benchmark is enabled.",
                                    )
                                },
                            ))
                            .child(when(
                                move || !vault_rows.get().is_empty(),
                                move || {
                                    let c_inner = c.clone();
                                    scroll()
                                        .flex_1()
                                        .fading_edge_length(|| {
                                            nsh_core::FadingEdge::both(px(16.0))
                                        })
                                        .child(view().flex_col().gap_3().child(each(
                                            move || vault_rows.get(),
                                            |row| row.id,
                                            move |row, idx_sig| {
                                                let item = row.get_untracked();
                                                let key = format!("vault:{}", item.id);
                                                let display_idx = idx_sig.get_untracked() + 1;
                                                wallet_card(
                                                    c_inner.clone(),
                                                    key,
                                                    display_idx,
                                                    false,
                                                    item.wallet,
                                                    Some(item.id),
                                                    Some(item.created_at),
                                                )
                                            },
                                        )))
                                },
                            ))
                    },
                )),
        )
}

fn empty_state(ic: IconName, title: &'static str, detail: &'static str) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .p_6()
        .child(IconTile::new(ic).size(52.0).tint(colors::accent()))
        .child(
            text(title)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::text()),
        )
        .child(text(detail).text_size(px(13.0)).text_color(colors::muted()))
}

fn wallet_card(
    ctrl: AppController,
    item_key: String,
    display_index: usize,
    accent_index: bool,
    wallet: ecclesia_vanity_core::Wallet,
    vault_id: Option<i64>,
    created_at: Option<String>,
) -> impl IntoElement {
    let checksum = wallet.checksum_address.clone();
    let mode_tag = match wallet.bits {
        256 => "24w BIP-39",
        128 => "12w BIP-39",
        _ => "Direct Key",
    };
    let path_tag = wallet.hd_path.clone().unwrap_or_default();
    let pass_tag = wallet
        .passphrase
        .as_deref()
        .map(|p| format!("pass: {p}"))
        .unwrap_or_default();
    let time_tag = created_at.unwrap_or_default();
    let has_path = !path_tag.is_empty();
    let has_pass = !pass_tag.is_empty();
    let has_time = !time_tag.is_empty();

    let addr_to_copy = checksum.clone();
    let mnemonic_opt = wallet.mnemonic.clone();
    let privkey_str = wallet.private_key.clone();

    let key_eye_state = item_key.clone();
    let key_eye_tint = item_key.clone();
    let key_eye_hl = item_key.clone();
    let key_eye_lbl = item_key.clone();
    let key_eye_click = item_key.clone();
    let key_eye_tt = item_key.clone();
    let key_secret_ic = item_key.clone();
    let key_secret_txt = item_key.clone();
    let key_split_list = item_key.clone();
    let key_split_chip = item_key.clone();
    let key_override_lbl = item_key.clone();
    let key_override_hl = item_key.clone();
    let key_override_click = item_key;

    let c_eye_state = ctrl.clone();
    let c_eye_tint = ctrl.clone();
    let c_eye_hl = ctrl.clone();
    let c_eye_lbl = ctrl.clone();
    let c_eye_click = ctrl.clone();
    let c_eye_tt = ctrl.clone();
    let c_addr = ctrl.clone();
    let c_del = ctrl.clone();
    let c_secret_ic = ctrl.clone();
    let c_secret_txt = ctrl.clone();
    let c_split_list = ctrl.clone();
    let c_split_chip = ctrl.clone();
    let c_override_lbl = ctrl.clone();
    let c_override_hl = ctrl.clone();
    let c_override_click = ctrl;

    let mnemonic_for_split = mnemonic_opt.clone();
    let privkey_for_split = privkey_str.clone();

    Card::new().flush().child(
        view()
            .flex_row()
            .items_stretch()
            .child(
                // Left Gutter Index Rail (#1..#N per run)
                view()
                    .w(px(44.0))
                    .items_center()
                    .justify_center()
                    .px(px(4.0))
                    .py(px(8.0))
                    .border_r_1()
                    .border_r_color(colors::line())
                    .bg(colors::inset())
                    .rounded(px(radius::INSET))
                    .child(
                        text(format!("#{display_index}"))
                            .app_class("font-mono")
                            .text_size(px(12.5))
                            .font_weight(FontWeight::BOLD)
                            .tabular_nums()
                            .text_color(if accent_index {
                                colors::accent()
                            } else {
                                colors::muted()
                            }),
                    ),
            )
            .child(
                // Main Card Body
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap_2()
                    .p(px(10.0))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        text(checksum)
                                            .app_class("font-mono")
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(colors::accent()),
                                    )
                                    .child(Badge::new(mode_tag).tone(Tone::Info))
                                    .child(when(move || has_path, {
                                        let p = path_tag.clone();
                                        move || Badge::new(p.clone())
                                    }))
                                    .child(when(move || has_pass, {
                                        let p = pass_tag.clone();
                                        move || Badge::new(p.clone()).tone(Tone::Accent)
                                    }))
                                    .child(when(move || has_time, {
                                        let t = time_tag.clone();
                                        move || {
                                            text(t.clone())
                                                .text_size(px(11.0))
                                                .text_color(colors::faint())
                                                .tabular_nums()
                                        }
                                    })),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        // Per-item Eye toggle button
                                        view()
                                            .tooltip(styled_tooltip(
                                                move || {
                                                    if c_eye_tt.is_item_revealed(&key_eye_tt) {
                                                        "Hide Secret"
                                                    } else {
                                                        "Reveal Secret"
                                                    }
                                                },
                                                "Toggle visibility for this individual wallet only",
                                                None,
                                            ))
                                            .child(compact_icon_button(
                                                move || {
                                                    if c_eye_state.is_item_revealed(&key_eye_state)
                                                    {
                                                        IconName::EyeOff
                                                    } else {
                                                        IconName::Eye
                                                    }
                                                },
                                                move || {
                                                    if c_eye_tint.is_item_revealed(&key_eye_tint) {
                                                        colors::accent()
                                                    } else {
                                                        colors::text()
                                                    }
                                                },
                                                move || c_eye_hl.is_item_revealed(&key_eye_hl),
                                                false,
                                                move || {
                                                    if c_eye_lbl.is_item_revealed(&key_eye_lbl) {
                                                        format!("Hide secret #{display_index}")
                                                    } else {
                                                        format!("Reveal secret #{display_index}")
                                                    }
                                                },
                                                move || {
                                                    c_eye_click
                                                        .toggle_item_reveal(key_eye_click.clone());
                                                },
                                            )),
                                    )
                                    .child(
                                        Button::new("Copy Addr", move || {
                                            c_addr.copy_text("address", addr_to_copy.clone(), false);
                                        })
                                        .compact()
                                        .icon(IconName::Copy),
                                    )
                                    .child(when(
                                        move || vault_id.is_some(),
                                        move || {
                                            let id = vault_id.unwrap_or_default();
                                            let c = c_del.clone();
                                            Button::new("Delete", move || c.delete_vault_wallet(id))
                                                .compact()
                                                .icon(IconName::Trash)
                                                .variant(ButtonVariant::Ghost)
                                        },
                                    )),
                            ),
                    )
                    .child(
                        Inset::new().padding(10.0).gap(4.0).child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    icon()
                                        .name(move || {
                                            if c_secret_ic.is_item_revealed(&key_secret_ic) {
                                                IconName::Key
                                            } else {
                                                IconName::Lock
                                            }
                                        })
                                        .size(14.0)
                                        .tint(Tint::from(colors::muted())),
                                )
                                .child(
                                    text(move || {
                                        let visible =
                                            c_secret_txt.is_item_revealed(&key_secret_txt);
                                        format_secret_preview(
                                            mnemonic_opt.as_deref(),
                                            &privkey_str,
                                            visible,
                                        )
                                    })
                                    .flex_1()
                                    .app_class("font-mono")
                                    .text_size(px(12.0))
                                    .text_color(colors::code()),
                                ),
                        ),
                    )
                    .child(
                        // Sectioned Anti-Clipboard-Monitor Copy Bar + Per-Item Parts Override
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        text("Copy Secret:")
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors::muted()),
                                    )
                                    .child(each(
                                        move || {
                                            let parts =
                                                c_split_list.effective_split_parts(&key_split_list);
                                            split_secret(
                                                mnemonic_for_split.as_deref(),
                                                &privkey_for_split,
                                                parts,
                                            )
                                        },
                                        |sec| {
                                            format!(
                                                "{}:{}:{}",
                                                sec.index, sec.label, sec.range_hint
                                            )
                                        },
                                        move |sec_sig, _| {
                                            let sec = sec_sig.get_untracked();
                                            let sec_idx = sec.index;
                                            let sec_label = sec.label.clone();
                                            let sec_range = sec.range_hint.clone();
                                            let sec_clone = sec.clone();
                                            let k_copied = key_split_chip.clone();
                                            let k_click = key_split_chip.clone();
                                            let c_copied = c_split_chip.clone();
                                            let c_click = c_split_chip.clone();
                                            let is_copied = computed(move || {
                                                c_copied.is_part_copied(&k_copied, sec_idx)
                                            });

                                            let chip_label = if sec_label == "Full" {
                                                "Copy Full Secret".to_owned()
                                            } else {
                                                sec_label.clone()
                                            };

                                            view()
                                                .tooltip(styled_tooltip(
                                                    format!("Copy {sec_label}"),
                                                    format!(
                                                        "Copies {sec_range} only so clipboard monitors never capture the complete secret at once"
                                                    ),
                                                    Some(
                                                        "Tip: copy parts out of order (e.g. P4 -> P3 -> P1 -> P2)"
                                                            .to_owned(),
                                                    ),
                                                ))
                                                .child(
                                                    press()
                                                        .label(Some(SharedString::from(format!(
                                                            "Copy {sec_label} #{display_index}"
                                                        ))))
                                                        .on_press(move || {
                                                            let total = usize::from(
                                                                c_click.effective_split_parts(
                                                                    &k_click,
                                                                ),
                                                            );
                                                            c_click.copy_secret_part(
                                                                k_click.clone(),
                                                                sec_clone.clone(),
                                                                total,
                                                            );
                                                        })
                                                        .child(
                                                            view()
                                                                .h(px(26.0))
                                                                .px(px(8.0))
                                                                .rounded(px(7.0))
                                                                .border_curve(
                                                                    BorderCurve::Continuous,
                                                                )
                                                                .border_1()
                                                                .border_color(move || {
                                                                    if is_copied.get() {
                                                                        colors::accent()
                                                                    } else {
                                                                        colors::border()
                                                                    }
                                                                })
                                                                .bg(move || {
                                                                    if is_copied.get() {
                                                                        colors::raised()
                                                                    } else {
                                                                        colors::surface()
                                                                    }
                                                                })
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(4.0))
                                                                .child(
                                                                    icon()
                                                                        .name(move || {
                                                                            if is_copied.get() {
                                                                                IconName::Check
                                                                            } else {
                                                                                IconName::Key
                                                                            }
                                                                        })
                                                                        .size(12.0)
                                                                        .tint(move || {
                                                                            Tint::from(
                                                                                if is_copied.get() {
                                                                                    colors::accent()
                                                                                } else {
                                                                                    colors::muted()
                                                                                },
                                                                            )
                                                                        }),
                                                                )
                                                                .child(
                                                                    text(chip_label)
                                                                        .app_class("font-mono")
                                                                        .text_size(px(11.5))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(move || {
                                                                            if is_copied.get() {
                                                                                colors::accent()
                                                                            } else {
                                                                                colors::text()
                                                                            }
                                                                        }),
                                                                ),
                                                        ),
                                                )
                                        },
                                    )),
                            )
                            .child(
                                // Per-item section count override toggle (overrides global setting)
                                view()
                                    .tooltip(styled_tooltip(
                                        "Per-Item Copy Split Override",
                                        "Click to cycle section count for this wallet only (Full -> 3 -> 4 -> 5 -> 6 parts)",
                                        None,
                                    ))
                                    .child(
                                        press()
                                            .label(Some(SharedString::from(format!(
                                                "Override split parts #{display_index}"
                                            ))))
                                            .on_press(move || {
                                                c_override_click.cycle_item_split_parts(
                                                    key_override_click.clone(),
                                                );
                                            })
                                            .child(
                                                view()
                                                    .h(px(26.0))
                                                    .px(px(8.0))
                                                    .rounded(px(7.0))
                                                    .border_curve(BorderCurve::Continuous)
                                                    .border_1()
                                                    .border_color(move || {
                                                        let overridden = c_override_hl
                                                            .item_split_overrides
                                                            .get()
                                                            .contains_key(&key_override_hl);
                                                        if overridden {
                                                            colors::info()
                                                        } else {
                                                            colors::line()
                                                        }
                                                    })
                                                    .bg(colors::inset())
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        text(move || {
                                                            let p = c_override_lbl
                                                                .effective_split_parts(
                                                                    &key_override_lbl,
                                                                );
                                                            format!(
                                                                "Split: {}",
                                                                split_parts_short_label(p)
                                                            )
                                                        })
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(colors::muted()),
                                                    ),
                                            ),
                                    ),
                            ),
                    ),
            ),
    )
}
