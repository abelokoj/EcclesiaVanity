//! Tactile Native Shell desktop workbench for Ecclesia Vanity with Privacy Shield controls,
//! HD derivation presets, multi-pair & multi-regex filters, sectioned secret copying, per-run
//! grouping, and live search animations.

use std::time::Duration;

use ecclesia_vanity_core::RegexEngine;
use nsh_base::{
    ResizeHandleState, SelectEntry, SelectGroup, SelectItem, input, resize_handle, select, tooltip,
};
use nsh_core::{
    Bounds, Cursor,
    element::{BoxShadow, Scroll, ScrollEvent, desktop, percentage, rgb},
    geometry::{Axis, Point, Points, point},
    prelude::*,
};

use crate::{
    app_icon::AppIconStyle,
    format::{
        format_count, format_difficulty, format_elapsed, format_eta, format_rate,
        format_secret_preview,
    },
    hd_presets::{CUSTOM_HD_PRESET_ID, HD_PATH_PRESETS, find_preset},
    os_hardening, privacy_shield,
    secret_split::{ALLOWED_SPLIT_PARTS, split_parts_short_label, split_secret},
    settings::{
        ANIM_SPEED_STEP_PERCENT, DEFAULT_ANIM_SPEED_PERCENT, DEFAULT_FONT_SCALE_PERCENT,
        DEFAULT_SIDEBAR_WIDTH, DEFAULT_UI_SCALE_PERCENT, FONT_SCALE_STEP_PERCENT,
        MAX_ANIM_SPEED_PERCENT, MAX_CLIPBOARD_CLEAR_SECS, MAX_FONT_SCALE_PERCENT,
        MAX_SIDEBAR_WIDTH, MAX_UI_SCALE_PERCENT, MIN_ANIM_SPEED_PERCENT, MIN_CLIPBOARD_CLEAR_SECS,
        MIN_FONT_SCALE_PERCENT, MIN_SIDEBAR_WIDTH, MIN_UI_SCALE_PERCENT, UI_SCALE_STEP_PERCENT,
    },
    state::{
        AppController, GpuTargetChoice, ResultsTab, RunStorageMode, ScrollSlot, SettingsTab,
        WalletModeKind, parse_scale_percent_input,
    },
    system_fonts::{SYSTEM_DEFAULT_FONT_ID, address_font_css_stack, display_font_label},
    updater::{self, UpdateChannel, UpdatePhase},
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
    theme::{
        AppTheme, Finish, Finished, HeaderStyle, Tone, colors, cs, effective_text_percent,
        font_scale, fs, radius, rgb_a, s, ui_scale,
    },
};

/// Fixed 2.0 cm (76pt at 96 DPI) dedicated empty window-drag buffer placed immediately to the
/// left of the native OS window controls (`-`, `[]`, `x`) across all four header designs.
const FIXED_DRAG_BUFFER_PT: f32 = 76.0;

/// Returns the live measured width of the enclosing window or pane, falling back cleanly to the
/// desktop window state or environment viewport before the first layout pass completes.
fn effective_viewport_w(measured_w: Signal<f32>) -> f32 {
    let m = measured_w.get();
    if m > 0.0 {
        m
    } else {
        let st_w = desktop::window_state()
            .map(|st| st.bounds.size.width.0)
            .unwrap_or(0.0);
        if st_w > 0.0 {
            st_w
        } else {
            let env_w = window().width.0;
            if env_w > 0.0 { env_w } else { 1280.0 }
        }
    }
}

/// Combined horizontal scale multiplier reflecting both overall UI scale and font scale.
fn effective_layout_scale() -> f32 {
    let ui = ui_scale();
    ui.max(ui * font_scale())
}

/// Computes the rendered configuration sidebar width for the current window width without
/// overwriting the user's persisted `sidebar_width` preference when temporarily shrunk.
fn clamped_sidebar_w(win_w: f32, collapsed: bool, saved_w: u16, is_split_header: bool) -> f32 {
    if collapsed {
        return s(52.0);
    }
    let raw = s(f32::from(saved_w));
    let max_frac = if is_split_header && win_w <= 800.0 {
        0.34
    } else if is_split_header && win_w <= 920.0 {
        0.38
    } else {
        0.42
    };
    let cap = (win_w * max_frac).max(s(240.0));
    raw.min(cap)
}

/// Renders the complete desktop workbench: native merged titlebar (Design A, B, C, or D),
/// resizable configuration sidebar, results workspace, and dedicated Settings drawer.
///
/// Keying the body on `(ctrl.theme, ctrl.header_style, ctrl.ui_scale_percent,
/// ctrl.font_scale_percent)` repaints every surface, header layout, scale ratio, typography size,
/// gradient, border, button, and canvas instantaneously while preserving all reactive search runs,
/// filters, scroll positions, Settings drawer state, and vault data inside [`AppController`].
pub(crate) fn workbench(ctrl: AppController) -> impl IntoElement {
    let theme_sig = ctrl.theme;
    let header_sig = ctrl.header_style;
    let ui_scale_sig = ctrl.ui_scale_percent;
    let font_scale_sig = ctrl.font_scale_percent;
    view().flex_1().flex_col().child(each(
        move || {
            vec![(
                theme_sig.get(),
                header_sig.get(),
                ui_scale_sig.get(),
                font_scale_sig.get(),
            )]
        },
        |key| *key,
        move |_, _| workbench_body(ctrl.clone()),
    ))
}

fn workbench_body(ctrl: AppController) -> impl IntoElement {
    let style = ctrl.header_style.get_untracked();
    let win_w_sig = signal(0.0_f32);
    let track_win_w = move |b: &Bounds<Points>| {
        let w = b.size.width.0;
        if w > 0.0 && (w - win_w_sig.get_untracked()).abs() >= 1.0 {
            win_w_sig.set(w);
        }
    };

    match style {
        HeaderStyle::FullHeightSplit => {
            // Design B: sidebar reaches window top edge; workspace owns the top-right merged bar
            // (with tabs + actions + 2cm drag buffer + native window controls). When the right
            // pane narrows, tabs smoothly dock into the results toolbar and secondary utilities
            // compact to crisp icon buttons so nothing ever collides with `-`, `[]`, `x`.
            let collapsed_sig = ctrl.sidebar_collapsed;
            let saved_w_sig = ctrl.sidebar_width;
            let tabs_in_split_bar = computed(move || {
                let win_w = effective_viewport_w(win_w_sig);
                let collapsed = collapsed_sig.get();
                let sb_w = clamped_sidebar_w(win_w, collapsed, saved_w_sig.get(), true);
                let tb_right = desktop::title_bar().right.0;
                let right_avail =
                    (win_w - sb_w - 1.0 - s(14.0) - tb_right - FIXED_DRAG_BUFFER_PT).max(0.0);
                let k = effective_layout_scale();
                let extra_left = if collapsed { 156.0 * k } else { 0.0 };
                right_avail >= extra_left + 625.0 * k
            });
            let compact_split_actions = computed(move || {
                let win_w = effective_viewport_w(win_w_sig);
                let collapsed = collapsed_sig.get();
                let sb_w = clamped_sidebar_w(win_w, collapsed, saved_w_sig.get(), true);
                let tb_right = desktop::title_bar().right.0;
                let right_avail =
                    (win_w - sb_w - 1.0 - s(14.0) - tb_right - FIXED_DRAG_BUFFER_PT).max(0.0);
                let k = effective_layout_scale();
                let extra_left = if collapsed { 156.0 * k } else { 0.0 };
                if tabs_in_split_bar.get() {
                    right_avail < extra_left + 865.0 * k
                } else {
                    right_avail < extra_left + 515.0 * k
                }
            });
            let show_tabs_in_workspace = computed(move || !tabs_in_split_bar.get());

            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_row()
                .bg(colors::background())
                .on_layout(track_win_w)
                .child(config_sidebar(ctrl.clone(), true, win_w_sig))
                .child(sidebar_resize_divider(ctrl.clone(), win_w_sig))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .flex_col()
                        .child(split_workspace_titlebar(
                            ctrl.clone(),
                            tabs_in_split_bar,
                            compact_split_actions,
                        ))
                        .child(body_with_settings_overlay(
                            ctrl.clone(),
                            view()
                                .flex_1()
                                .min_h(px(0.0))
                                .flex_col()
                                .child(telemetry_strip_band(ctrl.clone()))
                                .child(results_workspace(ctrl, show_tabs_in_workspace)),
                        )),
                )
        }
        HeaderStyle::UnifiedStudio | HeaderStyle::TwoLineBrand | HeaderStyle::SlimCaptionBrand => {
            // Designs A, C, and Slim-Caption D: full-width merged titlebar on top, Settings drawer
            // mounted below it so switching A/B/C/D updates the live header right in view.
            let show_tabs_always = computed(|| true);
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_col()
                .bg(colors::background())
                .on_layout(track_win_w)
                .child(merged_titlebar(ctrl.clone(), style, win_w_sig))
                .child(body_with_settings_overlay(
                    ctrl.clone(),
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex_col()
                        .child(telemetry_strip_band(ctrl.clone()))
                        .child(
                            view()
                                .flex_1()
                                .min_h(px(0.0))
                                .flex_row()
                                .child(config_sidebar(ctrl.clone(), false, win_w_sig))
                                .child(sidebar_resize_divider(ctrl.clone(), win_w_sig))
                                .child(results_workspace(ctrl, show_tabs_always)),
                        ),
                ))
        }
    }
}

/// Wraps the workspace body below the merged titlebar so the docked Settings slide-over panel
/// never covers or dims the live titlebar while previewing Header Styles A, B, C, and D.
/// When Settings is undocked on desktop, it renders in its own standalone OS window instead.
fn body_with_settings_overlay(ctrl: AppController, body: impl IntoElement) -> impl IntoElement {
    let open = ctrl.settings_open;
    let undocked = ctrl.settings_undocked;
    let desktop_os = os().is_desktop();
    view()
        .flex_1()
        .min_h(px(0.0))
        .relative()
        .flex_col()
        .child(body)
        .child(when(
            move || open.get() && (!undocked.get() || !desktop_os),
            move || settings_drawer_overlay(ctrl.clone()),
        ))
}

/// Root reactive view for the standalone popped-out Settings window (when undocked on desktop).
///
/// Keyed on `(theme, ui_scale_percent, font_scale_percent)` so switching themes or display scales
/// repaints both the standalone Settings window and the main workbench simultaneously while
/// keeping `header_style` switches flicker-free inside Settings and preserving every scroll offset.
pub(crate) fn settings_window_view(ctrl: AppController) -> impl IntoElement {
    let theme_sig = ctrl.theme;
    let ui_scale_sig = ctrl.ui_scale_percent;
    let font_scale_sig = ctrl.font_scale_percent;
    view()
        .flex_1()
        .flex_col()
        .bg(colors::background())
        .child(each(
            move || vec![(theme_sig.get(), ui_scale_sig.get(), font_scale_sig.get())],
            |key| *key,
            move |_, _| settings_layout_shell(ctrl.clone(), true),
        ))
}

/// Guaranteed 2.0 cm (76pt) empty drag handle immediately to the left of `-`, `[]`, `x`.
fn fixed_drag_buffer() -> impl IntoElement {
    view()
        .w(px(FIXED_DRAG_BUFFER_PT))
        .flex_shrink_0()
        .h_full()
        .window_drag(true)
}

/// Vertical [`Scroll`] container that continuously records its scroll offset into root-owned
/// [`AppController`] state and restores it immediately on mount so switching themes or header
/// layouts never jumps the user back to the top.
fn preserved_scroll(ctrl: AppController, slot: ScrollSlot) -> Scroll {
    let initial_y = ctrl.scroll_offset_y(slot);
    let c_scroll = ctrl.clone();
    let c_end = ctrl;
    let mut s = scroll()
        .flex_1()
        .min_h(px(0.0))
        .event_throttle(0.0)
        .fading_edge_length(|| nsh_core::FadingEdge::both(px(16.0)))
        .on_scroll(move |ev: &ScrollEvent| {
            c_scroll.set_scroll_offset_y(slot, ev.offset.y.0);
        })
        .on_scroll_end(move |pt: &Point<Points>| {
            c_end.set_scroll_offset_y(slot, pt.y.0);
        });
    if initial_y > 0.0 {
        s = s.content_offset(point(px(0.0), px(initial_y)));
    }
    s
}

/// Builds a consistent, Day/Night-adaptive tooltip bubble for hover hints.
fn styled_tooltip(
    title: impl IntoReactive<SharedString>,
    body: impl IntoReactive<SharedString>,
    footer: Option<String>,
) -> nsh_base::TooltipElement {
    let mut inner = view()
        .max_w(px(s(300.0)))
        .flex_col()
        .gap(px(s(3.0)))
        .child(
            text(title)
                .text_size(px(fs(12.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::text()),
        )
        .child(
            text(body)
                .text_size(px(fs(11.5)))
                .text_color(colors::muted()),
        );

    if let Some(foot) = footer {
        inner = inner.child(
            text(foot)
                .text_size(px(fs(11.0)))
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
        .rounded(px(s(8.0)))
        .px(px(s(10.0)))
        .py(px(s(7.0)))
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
    let btn_sz = cs(30.0);
    press()
        .disabled(disabled_prop)
        .label(Prop::from(acc_label.into_reactive().map(Some)))
        .on_press(on_press)
        .child(
            view()
                .w(px(btn_sz))
                .h(px(btn_sz))
                .rounded(px(s(radius::CONTROL)))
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
                .child(
                    icon()
                        .name(glyph_prop)
                        .size(s(14.5))
                        .tint(fg.map(Tint::from)),
                ),
        )
}

/// Renders the shared right-side action cluster inside merged titlebars (`Lock`, `Light/Dark`,
/// `Settings`, `Start/Stop Search`, and optionally `Shield ON/OFF`).
///
/// When `compact_utils` is true (narrow viewports or high UI scale), secondary utility buttons
/// collapse cleanly into 30x30px tactile icon buttons with full hover tooltips and identical
/// accessibility labels while `Start Search` / `Stop Search` remains a prominent full CTA.
fn header_action_cluster(
    ctrl: AppController,
    include_shield_button: impl IntoReactive<bool>,
    compact_utils: impl IntoReactive<bool>,
) -> impl IntoElement {
    let include_shield = include_shield_button.into_reactive();
    let compact = compact_utils.into_reactive();
    let compact_gap = compact.clone();
    let inc_shield_full = include_shield.clone();
    let compact_shield_full = compact.clone();
    let inc_shield_icon = include_shield;
    let compact_shield_icon = compact.clone();
    let compact_lock_full = compact.clone();
    let compact_lock_icon = compact.clone();
    let compact_theme_full = compact.clone();
    let compact_theme_icon = compact.clone();
    let compact_settings_full = compact.clone();
    let compact_settings_icon = compact;

    let c_shield_full = ctrl.clone();
    let c_shield_icon = ctrl.clone();
    let c_lock_full = ctrl.clone();
    let c_lock_icon = ctrl.clone();
    let c_theme_full = ctrl.clone();
    let c_theme_icon = ctrl.clone();
    let c_settings_full = ctrl.clone();
    let c_settings_icon = ctrl.clone();
    let c_update_pill = ctrl.clone();
    let update_phase_hdr = ctrl.update_phase;
    let c_action_variant = ctrl.clone();
    let c_action_icon = ctrl.clone();
    let c_action_lbl = ctrl.clone();
    let c_action_click = ctrl;

    view()
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(move || px(if compact_gap.get() { s(4.0) } else { s(6.0) }))
        .window_drag(false)
        .child(when(
            move || inc_shield_full.get() && !compact_shield_full.get(),
            move || {
                let c_lbl = c_shield_full.clone();
                let c_ic = c_shield_full.clone();
                let c_dis = c_shield_full.clone();
                let c_tog = c_shield_full.clone();
                Button::new(
                    move || {
                        if !c_lbl.shield_supported.get() {
                            "Shield N/A"
                        } else if c_lbl.prevent_screen_capture.get() {
                            if c_lbl.shield_best_effort.get() {
                                "Shield Best-Effort"
                            } else {
                                "Shield ON"
                            }
                        } else {
                            "Shield OFF"
                        }
                    },
                    move || c_tog.toggle_privacy_shield(),
                )
                .compact()
                .icon(move || {
                    if c_ic.shield_supported.get() && c_ic.prevent_screen_capture.get() {
                        IconName::Shield
                    } else {
                        IconName::ShieldOff
                    }
                })
                .disabled(move || !c_dis.shield_supported.get())
                .variant(ButtonVariant::Secondary)
            },
        ))
        .child(when(
            move || inc_shield_icon.get() && compact_shield_icon.get(),
            move || {
                let c_tt = c_shield_icon.clone();
                let c_ic = c_shield_icon.clone();
                let c_tint = c_shield_icon.clone();
                let c_hl = c_shield_icon.clone();
                let c_dis = c_shield_icon.clone();
                let c_lbl = c_shield_icon.clone();
                let c_tog = c_shield_icon.clone();
                view()
                    .tooltip(styled_tooltip(
                        move || {
                            if !c_tt.shield_supported.get() {
                                "Privacy Shield N/A"
                            } else if c_tt.prevent_screen_capture.get() {
                                if c_tt.shield_best_effort.get() {
                                    "Privacy Shield (Best-Effort)"
                                } else {
                                    "Privacy Shield ON"
                                }
                            } else {
                                "Privacy Shield OFF"
                            }
                        },
                        "Toggle OS window screen-capture protection",
                        None,
                    ))
                    .child(compact_icon_button(
                        move || {
                            if c_ic.shield_supported.get() && c_ic.prevent_screen_capture.get() {
                                IconName::Shield
                            } else {
                                IconName::ShieldOff
                            }
                        },
                        move || {
                            if c_tint.shield_supported.get()
                                && c_tint.prevent_screen_capture.get()
                                && !c_tint.shield_best_effort.get()
                            {
                                colors::up()
                            } else {
                                colors::warn()
                            }
                        },
                        move || c_hl.shield_supported.get() && c_hl.prevent_screen_capture.get(),
                        move || !c_dis.shield_supported.get(),
                        move || {
                            if !c_lbl.shield_supported.get() {
                                "Shield N/A"
                            } else if c_lbl.prevent_screen_capture.get() {
                                if c_lbl.shield_best_effort.get() {
                                    "Shield Best-Effort"
                                } else {
                                    "Shield ON"
                                }
                            } else {
                                "Shield OFF"
                            }
                        },
                        move || c_tog.toggle_privacy_shield(),
                    ))
            },
        ))
        .child(when(
            move || !compact_lock_full.get(),
            move || {
                let c = c_lock_full.clone();
                Button::new("Lock", move || c.lock_privacy())
                    .compact()
                    .icon(IconName::Lock)
                    .variant(ButtonVariant::Secondary)
            },
        ))
        .child(when(
            move || compact_lock_icon.get(),
            move || {
                let c = c_lock_icon.clone();
                view()
                    .tooltip(styled_tooltip(
                        "Privacy Lock (Ctrl+L)",
                        "Mask all secrets, wipe clipboard, and lock encrypted vault",
                        None,
                    ))
                    .child(compact_icon_button(
                        IconName::Lock,
                        colors::text(),
                        false,
                        false,
                        "Lock",
                        move || c.lock_privacy(),
                    ))
            },
        ))
        .child(when(
            move || !compact_theme_full.get(),
            move || {
                let c_lbl = c_theme_full.clone();
                let c_ic = c_theme_full.clone();
                let c_btn = c_theme_full.clone();
                Button::new(
                    move || {
                        if c_lbl.dark_mode.get() {
                            "Light"
                        } else {
                            "Dark"
                        }
                    },
                    move || c_btn.toggle_appearance(),
                )
                .compact()
                .icon(move || {
                    if c_ic.dark_mode.get() {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    }
                })
                .variant(ButtonVariant::Secondary)
            },
        ))
        .child(when(
            move || compact_theme_icon.get(),
            move || {
                let c_tt = c_theme_icon.clone();
                let c_ic = c_theme_icon.clone();
                let c_lbl = c_theme_icon.clone();
                let c_btn = c_theme_icon.clone();
                view()
                    .tooltip(styled_tooltip(
                        move || {
                            if c_tt.dark_mode.get() {
                                "Switch to Light Theme"
                            } else {
                                "Switch to Dark Theme"
                            }
                        },
                        "Toggle between your active Light and Dark themes",
                        None,
                    ))
                    .child(compact_icon_button(
                        move || {
                            if c_ic.dark_mode.get() {
                                IconName::Sun
                            } else {
                                IconName::Moon
                            }
                        },
                        colors::text(),
                        false,
                        false,
                        move || {
                            if c_lbl.dark_mode.get() {
                                "Light"
                            } else {
                                "Dark"
                            }
                        },
                        move || c_btn.toggle_appearance(),
                    ))
            },
        ))
        .child(when(
            move || update_phase_hdr.get().available_info().is_some(),
            move || {
                let c = c_update_pill.clone();
                let phase = update_phase_hdr;
                Button::new(
                    move || {
                        phase
                            .get()
                            .available_info()
                            .map(|info| format!("Update v{}", info.version))
                            .unwrap_or_else(|| "Update".to_owned())
                    },
                    move || c.open_updates_settings(),
                )
                .compact()
                .icon(IconName::Download)
                .variant(ButtonVariant::Primary)
            },
        ))
        .child(when(
            move || !compact_settings_full.get(),
            move || {
                let c = c_settings_full.clone();
                let open_sig = c_settings_full.settings_open;
                Button::new("Settings", move || c.toggle_settings())
                    .compact()
                    .icon(IconName::Settings)
                    .variant(move || {
                        if open_sig.get() {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        }
                    })
            },
        ))
        .child(when(
            move || compact_settings_icon.get(),
            move || {
                let c = c_settings_icon.clone();
                let open_sig = c_settings_icon.settings_open;
                view()
                    .tooltip(styled_tooltip(
                        "Settings (Ctrl+,)",
                        "Open Layouts, Themes, Scale, Animations, Privacy & Hardware",
                        None,
                    ))
                    .child(compact_icon_button(
                        IconName::Settings,
                        move || {
                            if open_sig.get() {
                                colors::accent()
                            } else {
                                colors::text()
                            }
                        },
                        move || open_sig.get(),
                        false,
                        "Settings",
                        move || c.toggle_settings(),
                    ))
            },
        ))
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
            .compact()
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
        )
}

/// Clickable centered status pill used by Design C (Two-Line Brand) and Design D (Slim-Caption C).
fn centered_status_pill(ctrl: AppController) -> impl IntoElement {
    let shield_sig = ctrl.prevent_screen_capture;
    let shield_sup = ctrl.shield_supported;
    let shield_be = ctrl.shield_best_effort;
    let use_gpu = ctrl.use_gpu;
    let devices = ctrl.gpu_devices;
    let c_shield = ctrl.clone();
    let c_hw = ctrl;

    view()
        .h(px(cs(30.0)))
        .px(px(s(10.0)))
        .rounded(px(999.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(colors::border())
        .bg(colors::inset())
        .flex_row()
        .items_center()
        .gap(px(s(8.0)))
        .window_drag(false)
        .child(
            press()
                .disabled(move || !shield_sup.get())
                .label(move || {
                    Some(SharedString::from(if !shield_sup.get() {
                        "Shield N/A"
                    } else if shield_sig.get() {
                        if shield_be.get() {
                            "Shield Best-Effort"
                        } else {
                            "Shield ON"
                        }
                    } else {
                        "Shield OFF"
                    }))
                })
                .on_press(move || c_shield.toggle_privacy_shield())
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(s(6.0)))
                        .child(view().w(px(s(7.5))).h(px(s(7.5))).rounded(px(s(4.0))).bg(
                            move || {
                                if shield_sup.get() && shield_sig.get() && !shield_be.get() {
                                    colors::up()
                                } else {
                                    colors::warn()
                                }
                            },
                        ))
                        .child(
                            text(move || {
                                if !shield_sup.get() {
                                    "Shield N/A"
                                } else if shield_sig.get() {
                                    if shield_be.get() {
                                        "Shield Best-Effort"
                                    } else {
                                        "Shield ON"
                                    }
                                } else {
                                    "Shield OFF"
                                }
                            })
                            .number_of_lines(1)
                            .text_size(px(fs(11.5)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors::text()),
                        ),
                ),
        )
        .child(view().w(px(1.0)).h(px(s(14.0))).bg(colors::line()))
        .child(
            press()
                .label(Some(SharedString::from("Open hardware settings")))
                .on_press(move || c_hw.open_settings(SettingsTab::Hardware))
                .child(
                    text(move || {
                        if use_gpu.get() && !devices.get().is_empty() {
                            "OpenCL Ready"
                        } else if use_gpu.get() {
                            "No OpenCL GPU"
                        } else {
                            "CPU Ready"
                        }
                    })
                    .number_of_lines(1)
                    .text_size(px(fs(11.5)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors::muted()),
                ),
        )
}

/// Merged full-width native titlebar for Design A (`48px`), Design C (`56px`), and Design D
/// (`56px` content paired with exact slim `32px` top-right OS window buttons).
///
/// Progressively hides secondary inline pills and compacts secondary utility buttons to icons on
/// narrow windows or high display scales so nothing ever collides with `-`, `[]`, `x`.
fn merged_titlebar(
    ctrl: AppController,
    style: HeaderStyle,
    win_w_sig: Signal<f32>,
) -> impl IntoElement {
    let c_brand_icon = ctrl.clone();
    let c_badge = ctrl.clone();
    let c_hw = ctrl.clone();
    let is_compact = style == HeaderStyle::UnifiedStudio;
    let icon_sz = s(if is_compact { 28.0 } else { 34.0 });
    let icon_rad = s(if is_compact { 7.0 } else { 8.0 });

    let bar_avail = computed(move || {
        let tb = desktop::title_bar();
        let win_w = effective_viewport_w(win_w_sig);
        (win_w - tb.left.0 - s(14.0) - tb.right.0 - FIXED_DRAG_BUFFER_PT).max(0.0)
    });
    let show_gpu_pill = computed(move || {
        let k = effective_layout_scale();
        bar_avail.get() >= 915.0 * k
    });
    let show_center_pill = computed(move || {
        let k = effective_layout_scale();
        !is_compact && bar_avail.get() >= 855.0 * k
    });
    let include_shield_in_cluster = computed(move || is_compact || !show_center_pill.get());
    let compact_actions = computed(move || {
        let k = effective_layout_scale();
        if is_compact {
            bar_avail.get() < 670.0 * k
        } else {
            !show_center_pill.get() && bar_avail.get() < 750.0 * k
        }
    });

    let brand_group = if is_compact {
        // Design A: single-row brand + optional inline GPU/CPU pill.
        view()
            .flex_shrink(1.0)
            .min_w(px(0.0))
            .overflow_hidden()
            .flex_row()
            .items_center()
            .gap(px(s(9.0)))
            .window_drag(false)
            .child(
                view()
                    .w(px(icon_sz))
                    .h(px(icon_sz))
                    .flex_shrink_0()
                    .rounded(px(icon_rad))
                    .border_curve(BorderCurve::Continuous)
                    .overflow_hidden()
                    .child(
                        image(move || {
                            c_brand_icon
                                .app_icon
                                .get()
                                .data_uri(c_brand_icon.effective_icon_dark())
                        })
                        .w(px(icon_sz))
                        .h(px(icon_sz))
                        .object_fit(ResizeMode::Contain),
                    ),
            )
            .child(
                text("Ecclesia Vanity")
                    .number_of_lines(1)
                    .text_size(px(fs(14.5)))
                    .font_weight(FontWeight::BOLD)
                    .text_color(colors::text()),
            )
            .child(when(
                move || show_gpu_pill.get(),
                move || {
                    let c_hw_in = c_hw.clone();
                    let c_badge_in = c_badge.clone();
                    press()
                        .label(Some(SharedString::from("Open compute hardware settings")))
                        .on_press(move || c_hw_in.open_settings(SettingsTab::Hardware))
                        .child(
                            view()
                                .h(px(cs(24.0)))
                                .max_w(px(s(235.0)))
                                .px(px(s(8.0)))
                                .rounded(px(999.0))
                                .border_curve(BorderCurve::Continuous)
                                .border_1()
                                .border_color(colors::line())
                                .bg(colors::inset())
                                .flex_row()
                                .items_center()
                                .gap(px(s(5.0)))
                                .child(
                                    icon()
                                        .name(IconName::Cpu)
                                        .size(s(12.0))
                                        .tint(Tint::from(colors::accent())),
                                )
                                .child(
                                    text(move || c_badge_in.engine_badge())
                                        .number_of_lines(1)
                                        .text_size(px(fs(11.0)))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors::muted()),
                                ),
                        )
                },
            ))
    } else {
        // Designs C & D: 56px two-line brand + truncated GPU readout.
        view()
            .flex_shrink(1.0)
            .min_w(px(0.0))
            .overflow_hidden()
            .flex_row()
            .items_center()
            .gap(px(s(10.0)))
            .window_drag(false)
            .child(
                view()
                    .w(px(icon_sz))
                    .h(px(icon_sz))
                    .flex_shrink_0()
                    .rounded(px(icon_rad))
                    .border_curve(BorderCurve::Continuous)
                    .overflow_hidden()
                    .child(
                        image(move || {
                            c_brand_icon
                                .app_icon
                                .get()
                                .data_uri(c_brand_icon.effective_icon_dark())
                        })
                        .w(px(icon_sz))
                        .h(px(icon_sz))
                        .object_fit(ResizeMode::Contain),
                    ),
            )
            .child(
                view()
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .max_w(px(s(220.0)))
                    .flex_col()
                    .gap(px(s(1.0)))
                    .child(
                        text("Ecclesia Vanity")
                            .number_of_lines(1)
                            .text_size(px(fs(15.5)))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors::text()),
                    )
                    .child(
                        text(move || c_badge.engine_badge())
                            .number_of_lines(1)
                            .text_size(px(fs(11.5)))
                            .text_color(colors::muted()),
                    ),
            )
    };

    let c_pill = ctrl.clone();
    let mut bar = view()
        .h(px(style.scaled_bar_height()))
        .flex_shrink_0()
        .overflow_hidden()
        .flex_row()
        .items_center()
        .pl(move || Length::from(px(desktop::title_bar().left.0 + s(14.0))))
        .pr(move || Length::from(desktop::title_bar().right))
        .border_b_1()
        .border_b_color(colors::border())
        .bg(colors::surface())
        .finish_fill(Finish::Card)
        .window_drag(true)
        .child(brand_group)
        .child(view().flex_1().min_w(px(8.0)).h_full().window_drag(true));

    if !is_compact {
        bar = bar
            .child(when(
                move || show_center_pill.get(),
                move || centered_status_pill(c_pill.clone()),
            ))
            .child(when(
                move || show_center_pill.get(),
                || view().flex_1().min_w(px(8.0)).h_full().window_drag(true),
            ));
    }

    bar.child(header_action_cluster(
        ctrl,
        include_shield_in_cluster,
        compact_actions,
    ))
    .child(fixed_drag_buffer())
}

/// Workspace-side merged top bar for Design B (`FullHeightSplit`, `50px` tall): holds `Live Matches
/// | SQLite Vault | Inspector` tabs (when width permits; otherwise smoothly docked in the workspace
/// toolbar), flexible drag space, compact actions, fixed 2 cm drag buffer, and right clearance for
/// `-`, `[]`, `x`.
fn split_workspace_titlebar(
    ctrl: AppController,
    tabs_in_bar: Memo<bool>,
    compact_actions: Memo<bool>,
) -> impl IntoElement {
    let tab = ctrl.active_tab;
    let vault_total = ctrl.vault_total;
    let collapsed = ctrl.sidebar_collapsed;
    let c_brand_icon = ctrl.clone();
    let c_count = ctrl.clone();
    let c_tab = ctrl.clone();

    view()
        .h(px(HeaderStyle::FullHeightSplit.scaled_bar_height()))
        .flex_shrink_0()
        .overflow_hidden()
        .flex_row()
        .items_center()
        .pl(px(s(14.0)))
        .pr(move || Length::from(desktop::title_bar().right))
        .border_b_1()
        .border_b_color(colors::border())
        .bg(colors::surface())
        .finish_fill(Finish::Card)
        .window_drag(true)
        .child(
            view()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .overflow_hidden()
                .flex_row()
                .items_center()
                .gap(px(s(10.0)))
                .window_drag(false)
                .child(when(
                    move || collapsed.get(),
                    move || {
                        let c_ic = c_brand_icon.clone();
                        view()
                            .flex_shrink_0()
                            .flex_row()
                            .items_center()
                            .gap(px(s(7.0)))
                            .child(
                                image(move || {
                                    c_ic.app_icon.get().data_uri(c_ic.effective_icon_dark())
                                })
                                .w(px(s(24.0)))
                                .h(px(s(24.0)))
                                .rounded(px(s(6.0)))
                                .object_fit(ResizeMode::Contain),
                            )
                            .child(
                                text("Ecclesia Vanity")
                                    .number_of_lines(1)
                                    .text_size(px(fs(13.5)))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(colors::text()),
                            )
                    },
                ))
                .child(when(
                    move || tabs_in_bar.get(),
                    move || {
                        let c_cnt = c_count.clone();
                        let c_t = c_tab.clone();
                        view().w(px(cs(348.0))).max_w(percentage(1.0)).child(
                            segmented()
                                .options(move || {
                                    vec![
                                        Segment::new("Live Matches")
                                            .count(c_cnt.live_match_count() as u32),
                                        Segment::new("SQLite Vault")
                                            .count(vault_total.get() as u32),
                                        Segment::new("Inspector"),
                                    ]
                                })
                                .selected(move || match tab.get() {
                                    ResultsTab::LiveMatches => 0u32,
                                    ResultsTab::Vault => 1u32,
                                    ResultsTab::Inspector => 2u32,
                                })
                                .on_change(move |&idx: &u32| match idx {
                                    1 => {
                                        tab.set(ResultsTab::Vault);
                                        c_t.refresh_vault();
                                    }
                                    2 => {
                                        tab.set(ResultsTab::Inspector);
                                    }
                                    _ => {
                                        tab.set(ResultsTab::LiveMatches);
                                    }
                                }),
                        )
                    },
                )),
        )
        .child(view().flex_1().min_w(px(8.0)).h_full().window_drag(true))
        .child(header_action_cluster(ctrl, true, compact_actions))
        .child(fixed_drag_buffer())
}

/// Recessed tabular telemetry strip (`RATE`, `CHECKED`, `MATCHED`, `ELAPSED`, `EST. ETA`) plus
/// optional bounded progress meter.
fn telemetry_strip_band(ctrl: AppController) -> impl IntoElement {
    let c_rate = ctrl.clone();
    let c_checked = ctrl.clone();
    let c_matched = ctrl.clone();
    let c_elapsed = ctrl.clone();
    let c_eta = ctrl.clone();
    let c_meter = ctrl.clone();
    let c_meter_vis = ctrl;

    view()
        .px_3()
        .py(px(7.0))
        .border_b_1()
        .border_b_color(colors::border())
        .bg(colors::surface())
        .child(
            Inset::new()
                .padding(7.0)
                .gap(5.0)
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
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

/// Cursor-draggable vertical border `(5)` separating the configuration sidebar from the results
/// workspace. Uses NSH's native [`resize_handle`] with `col-resize` cursor and live persistence.
fn sidebar_resize_divider(ctrl: AppController, win_w_sig: Signal<f32>) -> impl IntoElement {
    let collapsed = ctrl.sidebar_collapsed;
    let width_sig = ctrl.sidebar_width;
    let handle_state = signal(ResizeHandleState::Idle);
    let drag_start_w = stored(0u16);
    let c_move = ctrl.clone();
    let c_end = ctrl;

    view()
        .w(px(1.0))
        .flex_shrink_0()
        .relative()
        .bg(move || match handle_state.get() {
            ResizeHandleState::Idle => colors::border(),
            ResizeHandleState::Hovered
            | ResizeHandleState::Pressed
            | ResizeHandleState::Dragging => colors::accent(),
        })
        .child(when(
            move || !collapsed.get(),
            move || {
                let c_m = c_move.clone();
                let c_e = c_end.clone();
                resize_handle()
                    .axis(Axis::Horizontal)
                    .accessibility_label(Some(SharedString::from("Resize configuration sidebar")))
                    .on_state_change(move |st: &ResizeHandleState| handle_state.set(*st))
                    .on_drag_start(move || {
                        drag_start_w.replace(width_sig.get_untracked());
                    })
                    .on_drag_move(move |offset: &Points| {
                        let scale = ui_scale().max(0.5);
                        let win_cap = ((effective_viewport_w(win_w_sig) - s(360.0)) / scale)
                            .clamp(f32::from(MIN_SIDEBAR_WIDTH), f32::from(MAX_SIDEBAR_WIDTH));
                        let base = f32::from(drag_start_w.get());
                        let next = (base + offset.0 / scale)
                            .round()
                            .clamp(f32::from(MIN_SIDEBAR_WIDTH), win_cap)
                            as u16;
                        c_m.set_sidebar_width(next, false);
                    })
                    .on_drag_end(move |offset: &Points| {
                        let scale = ui_scale().max(0.5);
                        let win_cap = ((effective_viewport_w(win_w_sig) - s(360.0)) / scale)
                            .clamp(f32::from(MIN_SIDEBAR_WIDTH), f32::from(MAX_SIDEBAR_WIDTH));
                        let base = f32::from(drag_start_w.get());
                        let next = (base + offset.0 / scale)
                            .round()
                            .clamp(f32::from(MIN_SIDEBAR_WIDTH), win_cap)
                            as u16;
                        c_e.set_sidebar_width(next, true);
                    })
                    .child(
                        view()
                            .w(move || match handle_state.get() {
                                ResizeHandleState::Idle => px(1.0),
                                ResizeHandleState::Hovered => px(2.0),
                                ResizeHandleState::Pressed | ResizeHandleState::Dragging => px(3.0),
                            })
                            .h_full()
                            .bg(move || match handle_state.get() {
                                ResizeHandleState::Idle => colors::border(),
                                _ => colors::accent(),
                            }),
                    )
            },
        ))
}

fn config_sidebar(
    ctrl: AppController,
    include_brand_top: bool,
    win_w_sig: Signal<f32>,
) -> impl IntoElement {
    let collapsed = ctrl.sidebar_collapsed;
    let width = ctrl.sidebar_width;
    let c_expanded = ctrl.clone();
    let c_collapsed = ctrl;

    view()
        .w(move || {
            let win_w = effective_viewport_w(win_w_sig);
            px(clamped_sidebar_w(
                win_w,
                collapsed.get(),
                width.get(),
                include_brand_top,
            ))
        })
        .flex_shrink_0()
        .min_h(px(0.0))
        .flex_col()
        .bg(colors::background())
        .child(when(
            move || collapsed.get(),
            move || {
                let c_exp = c_collapsed.clone();
                let c_mode = c_collapsed.clone();
                let c_filter = c_collapsed.clone();
                let c_saved = c_collapsed.clone();
                let c_set_layout = c_collapsed.clone();
                let c_set_priv = c_collapsed.clone();
                let c_set_hw = c_collapsed.clone();

                let mut rail = view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .bg(colors::surface());

                if include_brand_top {
                    rail = rail.child(
                        view()
                            .w_full()
                            .h(px(HeaderStyle::FullHeightSplit.scaled_bar_height()))
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .border_b_1()
                            .border_b_color(colors::border())
                            .finish_fill(Finish::Card)
                            .window_drag(true)
                            .child(
                                view()
                                    .window_drag(false)
                                    .tooltip(styled_tooltip(
                                        "Expand Sidebar",
                                        "Restore the left configuration sidebar",
                                        None,
                                    ))
                                    .child(compact_icon_button(
                                        IconName::PanelLeft,
                                        colors::accent(),
                                        true,
                                        false,
                                        "Expand sidebar",
                                        move || c_exp.set_sidebar_collapsed(false),
                                    )),
                            ),
                    );
                } else {
                    rail = rail.child(
                        view()
                            .pt_3()
                            .pb_2()
                            .tooltip(styled_tooltip(
                                "Expand Sidebar",
                                "Restore the left configuration sidebar",
                                None,
                            ))
                            .child(compact_icon_button(
                                IconName::PanelLeft,
                                colors::accent(),
                                true,
                                false,
                                "Expand sidebar",
                                move || c_exp.set_sidebar_collapsed(false),
                            )),
                    );
                }

                rail.child(
                    view()
                        .flex_1()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .py_2()
                        .child(view().w(px(28.0)).h(px(1.0)).bg(colors::line()))
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "1. Wallet Mode & Derivation",
                                    "Click to expand sidebar and edit wallet mode",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::Key,
                                    colors::accent(),
                                    false,
                                    false,
                                    "Open 1. Wallet Mode & Derivation",
                                    move || c_mode.set_sidebar_collapsed(false),
                                )),
                        )
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "2. Vanity Filter & Target",
                                    "Click to expand sidebar and edit vanity filters",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::Search,
                                    colors::info(),
                                    false,
                                    false,
                                    "Open 2. Vanity Filter & Target",
                                    move || c_filter.set_sidebar_collapsed(false),
                                )),
                        )
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "3. Saved Runs",
                                    "Click to expand sidebar and save or reuse run presets",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::Folder,
                                    colors::up(),
                                    false,
                                    false,
                                    "Open 3. Saved Runs",
                                    move || c_saved.set_sidebar_collapsed(false),
                                )),
                        )
                        .child(view().w(px(28.0)).h(px(1.0)).bg(colors::line()))
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "Settings: Layout & Theme",
                                    "Open dedicated Settings drawer for header styles, themes, and icons",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::Settings,
                                    colors::text(),
                                    false,
                                    false,
                                    "Open Layout Settings",
                                    move || c_set_layout.open_settings(SettingsTab::LayoutAndTheme),
                                )),
                        )
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "Settings: Privacy",
                                    "Open Privacy Shield, clipboard timer, and split-copy settings",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::Shield,
                                    colors::accent(),
                                    false,
                                    false,
                                    "Open Privacy Settings",
                                    move || c_set_priv.open_settings(SettingsTab::Privacy),
                                )),
                        )
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "Settings: Hardware",
                                    "Open OpenCL GPU and CPU worker settings",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::Cpu,
                                    colors::up(),
                                    false,
                                    false,
                                    "Open Hardware Settings",
                                    move || c_set_hw.open_settings(SettingsTab::Hardware),
                                )),
                        ),
                )
            },
        ))
        .child(when(
            move || !collapsed.get(),
            move || {
                let c_toggle = c_expanded.clone();
                let c_body = c_expanded.clone();
                let c_open_settings = c_expanded.clone();
                let c_brand_icon = c_expanded.clone();
                let c_badge = c_expanded.clone();

                let top_header = if include_brand_top {
                    // Design B: 50px full-height sidebar top bar with [PanelLeft] at (4) + Brand.
                    view()
                        .h(px(HeaderStyle::FullHeightSplit.scaled_bar_height()))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .gap(px(s(8.0)))
                        .pl(move || Length::from(px(desktop::title_bar().left.0 + s(10.0))))
                        .pr_3()
                        .border_b_1()
                        .border_b_color(colors::border())
                        .bg(colors::surface())
                        .finish_fill(Finish::Card)
                        .window_drag(true)
                        .child(
                            view()
                                .window_drag(false)
                                .tooltip(styled_tooltip(
                                    "Hide Left Sidebar",
                                    "Collapse the sidebar into a slim 52px icon rail",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::PanelLeft,
                                    colors::text(),
                                    false,
                                    false,
                                    "Toggle sidebar",
                                    move || c_toggle.toggle_sidebar_collapsed(),
                                )),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(s(8.0)))
                                .window_drag(true)
                                .child(
                                    view()
                                        .w(px(s(28.0)))
                                        .h(px(s(28.0)))
                                        .flex_shrink_0()
                                        .rounded(px(s(7.0)))
                                        .border_curve(BorderCurve::Continuous)
                                        .overflow_hidden()
                                        .child(
                                            image(move || {
                                                c_brand_icon
                                                    .app_icon
                                                    .get()
                                                    .data_uri(c_brand_icon.effective_icon_dark())
                                            })
                                            .w(px(s(28.0)))
                                            .h(px(s(28.0)))
                                            .object_fit(ResizeMode::Contain),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_col()
                                        .gap(px(s(1.0)))
                                        .child(
                                            text("Ecclesia Vanity")
                                                .number_of_lines(1)
                                                .text_size(px(fs(13.5)))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(colors::text()),
                                        )
                                        .child(
                                            text(move || c_badge.engine_badge())
                                                .number_of_lines(1)
                                                .text_size(px(fs(10.5)))
                                                .text_color(colors::muted()),
                                        ),
                                ),
                        )
                } else {
                    // Designs A, C, and D: [PanelLeft] moved to (4) left of "Configuration",
                    // with area (6) completely cleared (drag vertical border (5) to resize).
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
                                    view()
                                        .tooltip(styled_tooltip(
                                            "Hide Left Sidebar",
                                            "Collapse the sidebar into a slim 52px icon rail",
                                            None,
                                        ))
                                        .child(compact_icon_button(
                                            IconName::PanelLeft,
                                            colors::text(),
                                            false,
                                            false,
                                            "Toggle sidebar",
                                            move || c_toggle.toggle_sidebar_collapsed(),
                                        )),
                                )
                                .child(
                                    text("Configuration")
                                        .text_size(px(fs(12.5)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::text()),
                                ),
                        )
                };

                view()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex_col()
                    .child(top_header)
                    .child(
                        preserved_scroll(c_body.clone(), ScrollSlot::Sidebar).child(
                            view()
                                .flex_col()
                                .gap_3()
                                .p_3()
                                .child(mode_card(c_body.clone()))
                                .child(vanity_card(c_body.clone()))
                                .child(saved_runs_card(c_body))
                                    .child(
                                        // Clean shortcut to the dedicated Settings area for
                                        // infrequent layout, theme, privacy & hardware options.
                                        press()
                                            .label(Some(SharedString::from(
                                                "Open dedicated Settings",
                                            )))
                                            .on_press(move || {
                                                c_open_settings
                                                    .open_settings(SettingsTab::LayoutAndTheme);
                                            })
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_2()
                                                    .px_3()
                                                    .py(px(s(9.0)))
                                                    .rounded(px(s(radius::CONTROL)))
                                                    .border_curve(BorderCurve::Continuous)
                                                    .border_1()
                                                    .border_color(colors::line())
                                                    .bg(colors::surface())
                                                    .child(
                                                        view()
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .flex_row()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                icon()
                                                                    .name(IconName::Settings)
                                                                    .size(s(14.0))
                                                                    .tint(Tint::from(
                                                                        colors::accent(),
                                                                    )),
                                                            )
                                                            .child(
                                                                text(
                                                                    "Layouts, Themes, Scale, Privacy & Hardware",
                                                                )
                                                                .flex_1()
                                                                .text_size(px(fs(11.5)))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(colors::muted()),
                                                            ),
                                                    )
                                                    .child(
                                                        icon()
                                                            .name(IconName::ChevronRight)
                                                            .size(s(14.0))
                                                            .tint(Tint::from(colors::faint())),
                                                    ),
                                            ),
                                    ),
                            ),
                    )
            },
        ))
}

/// Reusable HD derivation path preset dropdown with hover wallet-compatibility tooltips and
/// conditional custom BIP-32/BIP-44 path input, shared between wallet creation and Offline Inspector.
fn hd_path_dropdown_selector<F>(
    preset_sig: Signal<String>,
    path_sig: Signal<String>,
    disabled: impl IntoReactive<bool>,
    accessibility_label: &'static str,
    custom_input_label: &'static str,
    on_select: F,
) -> impl IntoElement
where
    F: Fn(&str) + 'static,
{
    let disabled_prop = disabled.into_reactive();
    let disabled_for_select = disabled_prop.clone();
    let disabled_for_custom = disabled_prop;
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

    view()
        .flex_col()
        .gap_2()
        .child(
            select()
                .items(preset_items)
                .value(move || Some(SharedString::from(preset_sig.get())))
                .disabled(disabled_for_select)
                .accessibility_label(accessibility_label)
                .popup_class("bg-popover border border-border rounded-xl shadow-lg p-1")
                .item_class("rounded-lg px-2 py-1.5 focus:bg-secondary selected:bg-muted")
                .trigger(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .min_h(px(cs(36.0)))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(colors::border())
                        .bg(colors::surface())
                        .tooltip(styled_tooltip(
                            move || {
                                find_preset(&preset_sig.get())
                                    .map(|p| p.title)
                                    .unwrap_or("Custom HD Path")
                            },
                            move || {
                                find_preset(&preset_sig.get())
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
                                        let id = preset_sig.get();
                                        find_preset(&id)
                                            .map(|p| p.title.to_owned())
                                            .unwrap_or_else(|| "Custom HD Path".to_owned())
                                    })
                                    .number_of_lines(1)
                                    .text_size(px(fs(12.5)))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors::text()),
                                )
                                .child(
                                    text(move || path_sig.get())
                                        .number_of_lines(1)
                                        .app_class("font-mono")
                                        .text_size(px(fs(11.0)))
                                        .text_color(colors::accent()),
                                ),
                        )
                        .child(
                            icon()
                                .name(IconName::ChevronDown)
                                .size(s(15.0))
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
                                        .text_size(px(fs(12.5)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::text()),
                                )
                                .child(when(
                                    move || !path_str.is_empty(),
                                    move || {
                                        text(path_str.to_owned())
                                            .app_class("font-mono")
                                            .text_size(px(fs(11.0)))
                                            .text_color(colors::accent())
                                    },
                                )),
                        )
                        .child(
                            text(wallets.to_owned())
                                .text_size(px(fs(11.0)))
                                .text_color(colors::muted()),
                        )
                })
                .on_change(move |v: &Option<SharedString>| {
                    if let Some(selected) = v {
                        on_select(selected.as_ref());
                    }
                }),
        )
        .child(
            text(move || {
                let id = preset_sig.get();
                match find_preset(&id) {
                    Some(p) => format!("Wallets: {}", p.wallets),
                    None => "Custom BIP-32 / BIP-44 derivation path".to_owned(),
                }
            })
            .text_size(px(fs(11.0)))
            .text_color(colors::faint()),
        )
        .child(when(
            move || preset_sig.get() == CUSTOM_HD_PRESET_ID,
            move || {
                let dis = disabled_for_custom.clone();
                view()
                    .flex_col()
                    .gap_1()
                    .child(field_label("Custom BIP-32 / BIP-44 Path"))
                    .child(
                        input()
                            .value(move || path_sig.get())
                            .on_change(move |v: &str| path_sig.set(v.to_owned()))
                            .disabled(dis)
                            .auto_correct(false)
                            .placeholder("m/44'/60'/0'/0/0")
                            .label(custom_input_label)
                            .h(px(cs(34.0)))
                            .px(px(10.0))
                            .border_1()
                            .border_color(colors::border())
                            .rounded(px(s(radius::CONTROL)))
                            .border_curve(BorderCurve::Continuous)
                            .bg(colors::surface())
                            .app_class("font-mono")
                            .text_size(px(fs(12.5)))
                            .text_color(colors::text()),
                    )
            },
        ))
}

fn mode_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let wmode_sig = ctrl.wallet_mode;
    let bits_sig = ctrl.bits_256;
    let hd_preset = ctrl.hd_preset;
    let hd_path = ctrl.hd_path;
    let c_mode = ctrl.clone();
    let c_hd_sel = ctrl.clone();
    let c_pick = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_pass_count = ctrl.clone();
    let file_name = ctrl.file_passphrase_name;

    Card::new()
        .icon(IconName::Key)
        .title("1. Wallet Mode & Derivation")
        .subtitle("BIP-39 seeds, direct secp256k1 keys, or PQ-upgradable CREATE2 salts")
        .child(
            segmented()
                .options(vec![
                    Segment::new("BIP-39 Mnemonic"),
                    Segment::new("Private Key"),
                    Segment::new("CREATE2 Salt"),
                ])
                .selected(move || u32::from(wmode_sig.get().to_u8()))
                .disabled(move || running.get())
                .on_change(move |&idx: &u32| {
                    c_mode.set_wallet_mode(WalletModeKind::from_u8(idx as u8));
                }),
        )
        .child(when(
            move || wmode_sig.get() == WalletModeKind::Create2,
            {
                let dep_sig = ctrl.create2_deployer;
                let init_sig = ctrl.create2_init_code_hash;
                move || {
                    view()
                        .flex_col()
                        .gap_2()
                        .child(field_label("Deployer / Factory Address (20-byte hex)"))
                        .child(styled_input(
                            dep_sig,
                            "0x4e59b44847b379578588920ca78fbf26c0b4956c",
                            running,
                        ))
                        .child(field_label("Contract Init Code Hash (keccak256, 32-byte hex)"))
                        .child(styled_input(
                            init_sig,
                            "0x0000... (64 hex chars)",
                            running,
                        ))
                        .child(
                            text("EIP-1014 deterministic salt grinding: smart accounts keep this vanity address even after upgrading signers to post-quantum NIST ML-DSA / SLH-DSA.")
                                .text_size(px(fs(10.8)))
                                .text_color(colors::faint()),
                        )
                }
            },
        ))
        .child(when(
            move || wmode_sig.get() == WalletModeKind::Mnemonic,
            move || {
                let c_hd = c_hd_sel.clone();
                let c_pick_inner = c_pick.clone();
                let c_clear_inner = c_clear.clone();
                let c_count_inner = c_pass_count.clone();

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
                    .child(hd_path_dropdown_selector(
                        hd_preset,
                        hd_path,
                        move || running.get(),
                        "HD Derivation Path",
                        "Custom HD derivation path",
                        move |selected| c_hd.select_hd_preset(selected),
                    ))
                    .child(field_label("BIP-39 Passphrases (comma-separated, NFKD)"))
                    .child({
                        let pass_sig = ctrl.passphrases_text;
                        let pass_vis = ctrl.passphrase_input_visible;
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                view().flex_1().min_w(px(0.0)).child(
                                    input()
                                        .value(move || pass_sig.get())
                                        .on_change(move |v: &str| pass_sig.set(v.to_owned()))
                                        .disabled(move || running.get())
                                        .masked(move || !pass_vis.get())
                                        .auto_correct(false)
                                        .placeholder("Optional: alpha, beta, gamma")
                                        .label("BIP-39 passphrases")
                                        .h(px(cs(34.0)))
                                        .px(px(10.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(13.0)))
                                        .text_color(colors::text()),
                                ),
                            )
                            .child(compact_icon_button(
                                move || {
                                    if pass_vis.get() {
                                        IconName::EyeOff
                                    } else {
                                        IconName::Eye
                                    }
                                },
                                move || {
                                    if pass_vis.get() {
                                        colors::accent()
                                    } else {
                                        colors::text()
                                    }
                                },
                                move || pass_vis.get(),
                                false,
                                move || {
                                    if pass_vis.get() {
                                        "Hide passphrases"
                                    } else {
                                        "Show passphrases"
                                    }
                                },
                                move || pass_vis.set(!pass_vis.get_untracked()),
                            ))
                    })
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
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
                        .text_size(px(fs(11.5)))
                        .text_color(colors::faint()),
                    )
            },
        ))
}

fn vanity_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let pair_rows = ctrl.pair_rows;
    let strict = ctrl.strict_contains;
    let case_hex = ctrl.case_sensitive_hex;
    let regex_rows = ctrl.regex_rows;
    let regex_all = ctrl.regex_all;
    let regex_engine = ctrl.regex_engine;
    let regex_cs = ctrl.regex_case_sensitive;
    let storage_mode = ctrl.run_storage_mode;
    let vault_enc = ctrl.vault_encrypted;

    let c_add_pair = ctrl.clone();
    let c_edit_pair = ctrl.clone();
    let c_rm_pair = ctrl.clone();
    let c_add_regex = ctrl.clone();
    let c_edit_regex = ctrl.clone();
    let c_rm_regex = ctrl.clone();
    let c_engine = ctrl.clone();
    let c_storage = ctrl.clone();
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
                .flex_wrap()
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
                            .text_size(px(fs(10.5)))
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
                                            .h(px(cs(34.0)))
                                            .px(px(10.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(s(radius::CONTROL)))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(fs(13.0)))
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
                                            .h(px(cs(34.0)))
                                            .px(px(10.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(s(radius::CONTROL)))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(fs(13.0)))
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
            .text_size(px(fs(10.8)))
            .text_color(colors::faint()),
        )
        .child(field_label("Contains (comma-separated hex)"))
        .child(styled_input(ctrl.contains, "cafe, babe", running))
        .child(
            Row::new(true)
                .child(
                    text("Match all contains substrings (strict)")
                        .flex_1()
                        .text_size(px(fs(12.5)))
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
            Row::new(false)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            text("Case-sensitive EIP-55 prefix / suffix / contains")
                                .text_size(px(fs(12.0)))
                                .text_color(colors::text()),
                        )
                        .child(
                            text("Matches exact mixed-case EIP-55 checksum letters (2^alpha harder)")
                                .text_size(px(fs(10.5)))
                                .text_color(colors::faint()),
                        ),
                )
                .child(
                    toggle()
                        .value(move || case_hex.get())
                        .disabled(move || running.get())
                        .label(Some(SharedString::from("Case-sensitive EIP-55 hex")))
                        .on_change(move |&v: &bool| case_hex.set(v)),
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
                        .flex_wrap()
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
                        .text_size(px(fs(10.8)))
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
                                        .h(px(cs(34.0)))
                                        .px(px(10.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(13.0)))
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
                                .text_size(px(fs(12.0)))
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
                                    .text_size(px(fs(12.0)))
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
                .flex_col()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_end()
                        .gap_2()
                        .child(
                            view()
                                .w(px(s(110.0)))
                                .min_w(px(90.0))
                                .flex_col()
                                .gap_1()
                                .child(field_label("Match Limit (0=inf)"))
                                .child(styled_input(ctrl.limit_text, "5", running)),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(s(210.0)))
                                .max_w(percentage(1.0))
                                .flex_col()
                                .gap_1()
                                .child(field_label("Run Storage Policy"))
                                .child(
                                    segmented()
                                        .options(vec![
                                            Segment::new("Vault"),
                                            Segment::new("Memory-Only"),
                                            Segment::new("Dry-Run"),
                                        ])
                                        .selected(move || u32::from(storage_mode.get().to_u8()))
                                        .disabled(move || running.get())
                                        .on_change(move |&idx: &u32| {
                                            c_storage.set_run_storage_mode(
                                                RunStorageMode::from_u8(idx as u8),
                                            );
                                        }),
                                ),
                        ),
                )
                .child(
                    text(move || match storage_mode.get() {
                        RunStorageMode::SaveToVault => {
                            if vault_enc.get() {
                                "Vault: persists verified matches to Argon2id + AES-256-GCM encrypted SQLite WAL."
                            } else {
                                "Vault: unencrypted SQLite on disk - enable encryption in Settings -> Privacy or use Memory-Only."
                            }
                        }
                        RunStorageMode::MemoryOnly => {
                            "Memory-Only: displays verified matches in RAM without writing a single byte to disk (default until vault is encrypted)."
                        }
                        RunStorageMode::DryRun => {
                            "Dry-Run: pure throughput benchmark without retaining or saving matches."
                        }
                    })
                    .text_size(px(fs(10.6)))
                    .text_color(move || {
                        if storage_mode.get() == RunStorageMode::SaveToVault && !vault_enc.get() {
                            colors::warn()
                        } else {
                            colors::faint()
                        }
                    }),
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

fn saved_runs_card(ctrl: AppController) -> impl IntoElement {
    let last_run = ctrl.last_run_config;
    let saved_runs = ctrl.saved_runs;
    let name_sig = ctrl.save_run_name;
    let include_pass = ctrl.save_run_include_passphrases;
    let running = ctrl.running;
    let c_save = ctrl.clone();
    let c_load = ctrl.clone();
    let c_del = ctrl;

    Card::new()
        .icon(IconName::Folder)
        .icon_tint(colors::up())
        .title("3. Saved Runs")
        .subtitle("Save your last run under a name for one-click reuse")
        .right(Badge::new(move || format!("{} saved", saved_runs.get().len())).tone(Tone::Up))
        .child(
            view()
                .px(px(9.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(colors::line())
                .bg(colors::surface())
                .flex_col()
                .gap(px(2.0))
                .child(field_label("Last Run Snapshot"))
                .child(
                    text(move || match last_run.get() {
                        Some(cfg) => cfg.summary(),
                        None => "Start a search to capture your last run".to_owned(),
                    })
                    .app_class("font-mono")
                    .text_size(px(fs(11.0)))
                    .text_color(move || {
                        if last_run.get().is_some() {
                            colors::text()
                        } else {
                            colors::faint()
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
                    view().flex_1().min_w(px(140.0)).max_w(percentage(1.0)).child(
                        input()
                            .value(move || name_sig.get())
                            .on_change(move |v: &str| name_sig.set(v.to_owned()))
                            .placeholder("Name for last run (e.g. 0xdead 24w)")
                            .label("Preset name for last run")
                            .h(px(cs(34.0)))
                            .px(px(10.0))
                            .border_1()
                            .border_color(colors::border())
                            .rounded(px(s(radius::CONTROL)))
                            .border_curve(BorderCurve::Continuous)
                            .bg(colors::surface())
                            .text_size(px(fs(12.5)))
                            .text_color(colors::text()),
                    ),
                )
                .child(
                    Button::new("Save Last Run", move || c_save.save_last_run_preset())
                        .compact()
                        .icon(IconName::Download)
                        .variant(ButtonVariant::Secondary)
                        .disabled(move || {
                            last_run.get().is_none() || name_sig.get().trim().is_empty()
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
                        .gap(px(1.0))
                        .tooltip(styled_tooltip(
                            "Include BIP-39 Passphrases",
                            "Off by default so passphrases are never written to settings.json; turn on if you want passphrases saved inside this preset",
                            None,
                        ))
                        .child(
                            text("Include passphrases when saving")
                                .text_size(px(fs(11.5)))
                                .text_color(colors::text()),
                        )
                        .child(
                            text("Off by default; enabling stores passphrases in plaintext in settings.json")
                                .text_size(px(fs(10.5)))
                                .text_color(colors::faint()),
                        ),
                )
                .child(
                    toggle()
                        .value(move || include_pass.get())
                        .label(Some(SharedString::from("Include passphrases when saving")))
                        .on_change(move |&v: &bool| include_pass.set(v)),
                ),
        )
        .child(when(
            move || !saved_runs.get().is_empty(),
            move || {
                let c_load_inner = c_load.clone();
                let c_del_inner = c_del.clone();
                view()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_t_color(colors::line())
                    .flex_col()
                    .gap(px(6.0))
                    .child(field_label("Saved Presets (click Load to reuse)"))
                    .child(view().flex_col().gap(px(6.0)).child(each(
                        move || saved_runs.get(),
                        |preset| preset.id,
                        move |preset_sig, _| {
                            let initial = preset_sig.get_untracked();
                            let id = initial.id;
                            let c_l = c_load_inner.clone();
                            let c_d = c_del_inner.clone();

                            view()
                                .px(px(9.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(colors::border())
                                .bg(colors::surface())
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(110.0))
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            text(move || preset_sig.get().name)
                                                .number_of_lines(1)
                                                .text_size(px(fs(12.0)))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(colors::text()),
                                        )
                                        .child(
                                            text(move || preset_sig.get().config.summary())
                                                .number_of_lines(1)
                                                .app_class("font-mono")
                                                .text_size(px(fs(10.5)))
                                                .text_color(colors::muted()),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            press()
                                                .disabled(move || running.get())
                                                .label(move || {
                                                    Some(SharedString::from(format!(
                                                        "Load preset {}",
                                                        preset_sig.get().name
                                                    )))
                                                })
                                                .on_press(move || c_l.load_saved_run(id))
                                                .child(
                                                    view()
                                                        .h(px(cs(26.0)))
                                                        .px(px(8.0))
                                                        .rounded(px(7.0))
                                                        .border_curve(BorderCurve::Continuous)
                                                        .border_1()
                                                        .border_color(colors::border())
                                                        .bg(colors::raised())
                                                        .finish(Finish::Raised)
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(4.0))
                                                        .child(
                                                            icon()
                                                                .name(IconName::Play)
                                                                .size(s(11.0))
                                                                .tint(Tint::from(colors::accent())),
                                                        )
                                                        .child(
                                                            text("Load")
                                                                .text_size(px(fs(11.0)))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(colors::text()),
                                                        ),
                                                ),
                                        )
                                        .child(compact_icon_button(
                                            IconName::X,
                                            colors::muted(),
                                            false,
                                            false,
                                            move || format!("Delete preset {}", preset_sig.get().name),
                                            move || c_d.delete_saved_run(id),
                                        )),
                                )
                        },
                    )))
            },
        ))
}

/// Two-step destructive Reset Encrypted Vault block shared between `Settings -> Privacy` and the
/// `Encrypted SQLite Vault Locked` prompt so users can wipe old saved items and start fresh even
/// without the previous master password.
fn reset_vault_controls(ctrl: AppController) -> impl IntoElement {
    let confirm_reset = ctrl.confirm_reset_vault;
    let c_req = ctrl.clone();
    let c_ok = ctrl.clone();
    let c_no = ctrl;

    view()
        .pt(px(6.0))
        .border_t_1()
        .border_t_color(colors::line())
        .flex_col()
        .gap(px(5.0))
        .child(
            text("Resetting permanently deletes all saved wallets and removes vault encryption so you can start fresh (no old password required).")
                .text_size(px(fs(10.8)))
                .text_color(colors::muted()),
        )
        .child(when(
            move || !confirm_reset.get(),
            move || {
                let c = c_req.clone();
                Button::new("Reset Encrypted Vault", move || c.request_reset_vault())
                    .compact()
                    .icon(IconName::Trash)
                    .variant(ButtonVariant::Ghost)
            },
        ))
        .child(when(
            move || confirm_reset.get(),
            move || {
                let c_confirm = c_ok.clone();
                let c_cancel = c_no.clone();
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Button::new("Confirm Reset Vault", move || {
                            c_confirm.confirm_reset_vault_now();
                        })
                        .compact()
                        .icon(IconName::Trash)
                        .variant(ButtonVariant::Danger),
                    )
                    .child(
                        Button::new("Cancel", move || {
                            c_cancel.cancel_reset_vault();
                        })
                        .compact()
                        .variant(ButtonVariant::Ghost),
                    )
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
        .min_w(px(s(108.0)))
        .flex_col()
        .items_center()
        .gap(px(5.0))
        .px(px(6.0))
        .py(px(7.0))
        .rounded(px(s(radius::CONTROL)))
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
        .cursor(Cursor::Pointer)
        .hover(|st| st.bg(colors::raised()))
        .focus_visible(|st| {
            st.outline(px(2.0))
                .outline_color(colors::accent())
                .outline_offset(px(2.0))
        })
        .role(AccessibilityRole::Button)
        .accessibility_state(move || AccessibilityState {
            selected: active_theme_sig.get() == theme,
            ..AccessibilityState::default()
        })
        .label(theme.label())
        .tooltip(styled_tooltip(theme.label(), theme.summary(), None))
        .on_press(move || ctrl.set_theme(theme))
        .child(
            // Mini theme palette swatch showing background, card surface, and signature accent
            view()
                .w_full()
                .h(px(24.0))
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
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(s(4.0)))
                .child(when(
                    move || active_theme_sig.get() == theme,
                    move || {
                        icon()
                            .name(IconName::Check)
                            .size(s(11.0))
                            .tint(Tint::from(colors::accent()))
                    },
                ))
                .child(
                    text(theme.label())
                        .number_of_lines(1)
                        .text_size(px(fs(11.0)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || {
                            if active_theme_sig.get() == theme {
                                colors::text()
                            } else {
                                colors::muted()
                            }
                        }),
                ),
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
                                .text_size(px(fs(11.5)))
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
                        .h(px(cs(24.0)))
                        .px(px(6.0))
                        .border_1()
                        .border_color(colors::border())
                        .rounded(px(6.0))
                        .border_curve(BorderCurve::Continuous)
                        .bg(colors::inset())
                        .app_class("font-mono")
                        .text_size(px(fs(11.0)))
                        .text_color(colors::text()),
                ),
        )
        .child(swatches)
}

/// Interactive schematic preview tile for one of the four live-switchable header styles.
fn header_style_tile(ctrl: AppController, style: HeaderStyle) -> impl IntoElement {
    let active_sig = ctrl.header_style;
    let is_split = style == HeaderStyle::FullHeightSplit;
    let is_slim_cap = style == HeaderStyle::SlimCaptionBrand;
    let is_two_line = matches!(
        style,
        HeaderStyle::TwoLineBrand | HeaderStyle::SlimCaptionBrand
    );
    let cap_badge = format!(
        "{}px bar | {}px -[]x",
        style.bar_height() as u32,
        style.caption_height() as u32
    );

    // Mini wireframe diagram depicting the exact bar architecture, 2cm drag space, and caption
    // button height so the user can tell all four designs apart at a glance.
    let top_strip = if is_split {
        view()
            .w_full()
            .h(px(16.0))
            .flex_row()
            .border_b_1()
            .border_b_color(colors::border())
            .child(
                view()
                    .w(px(54.0))
                    .h_full()
                    .px(px(4.0))
                    .border_r_1()
                    .border_r_color(colors::border())
                    .bg(colors::raised())
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        view()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(2.0))
                            .bg(colors::accent()),
                    )
                    .child(
                        view()
                            .flex_1()
                            .h(px(4.0))
                            .rounded(px(2.0))
                            .bg(colors::muted()),
                    ),
            )
            .child(
                view()
                    .flex_1()
                    .h_full()
                    .px(px(4.0))
                    .bg(colors::surface())
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        view()
                            .w(px(28.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(colors::border()),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(
                                view()
                                    .w(px(14.0))
                                    .h(px(6.0))
                                    .rounded(px(2.0))
                                    .bg(colors::accent()),
                            )
                            .child(
                                view()
                                    .w(px(12.0))
                                    .h(px(4.0))
                                    .rounded(px(1.0))
                                    .bg(colors::line()),
                            )
                            .child(
                                view()
                                    .w(px(16.0))
                                    .h(px(10.0))
                                    .rounded(px(2.0))
                                    .bg(colors::muted()),
                            ),
                    ),
            )
    } else {
        let strip_h = if is_two_line { 20.0 } else { 15.0 };
        let cap_h = if is_slim_cap { 10.0 } else { strip_h - 4.0 };
        view()
            .w_full()
            .h(px(strip_h))
            .px(px(4.0))
            .border_b_1()
            .border_b_color(colors::border())
            .bg(colors::raised())
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        view()
                            .w(px(7.0))
                            .h(px(7.0))
                            .rounded(px(2.0))
                            .bg(colors::accent()),
                    )
                    .child(
                        view()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                view()
                                    .w(px(30.0))
                                    .h(px(3.5))
                                    .rounded(px(1.5))
                                    .bg(colors::text()),
                            )
                            .when(is_two_line, |v| {
                                v.child(
                                    view()
                                        .w(px(22.0))
                                        .h(px(2.5))
                                        .rounded(px(1.0))
                                        .bg(colors::muted()),
                                )
                            }),
                    ),
            )
            .when(is_two_line, |v| {
                v.child(
                    view()
                        .w(px(28.0))
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(colors::border()),
                )
            })
            .child(
                view()
                    .h_full()
                    .flex_row()
                    .items_start()
                    .gap(px(3.0))
                    .child(
                        view().h_full().items_center().justify_center().child(
                            view()
                                .w(px(14.0))
                                .h(px(6.0))
                                .rounded(px(2.0))
                                .bg(colors::accent()),
                        ),
                    )
                    .child(
                        view().h_full().items_center().justify_center().child(
                            view()
                                .w(px(14.0))
                                .h(px(4.0))
                                .rounded(px(1.0))
                                .bg(colors::line()),
                        ),
                    )
                    .child(
                        view()
                            .w(px(18.0))
                            .h(px(cap_h))
                            .mt(if is_slim_cap { px(0.0) } else { px(2.0) })
                            .rounded(px(2.0))
                            .bg(if is_slim_cap {
                                colors::accent()
                            } else {
                                colors::muted()
                            }),
                    ),
            )
    };

    view()
        .flex_1()
        .min_w(px(s(200.0)))
        .flex_col()
        .gap(px(5.0))
        .p(px(8.0))
        .rounded(px(s(radius::CONTROL)))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if active_sig.get() == style {
                colors::accent()
            } else {
                colors::border()
            }
        })
        .bg(move || {
            if active_sig.get() == style {
                colors::raised()
            } else {
                colors::surface()
            }
        })
        .cursor(Cursor::Pointer)
        .hover(|st| st.bg(colors::raised()))
        .focus_visible(|st| {
            st.outline(px(2.0))
                .outline_color(colors::accent())
                .outline_offset(px(2.0))
        })
        .role(AccessibilityRole::Button)
        .accessibility_state(move || AccessibilityState {
            selected: active_sig.get() == style,
            ..AccessibilityState::default()
        })
        .label(style.label())
        .tooltip(styled_tooltip(style.label(), style.summary(), None))
        .on_press(move || ctrl.set_header_style(style))
        .child(
            // Mini app window preview box
            view()
                .w_full()
                .h(px(42.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(colors::line())
                .bg(colors::inset())
                .overflow_hidden()
                .flex_col()
                .child(top_strip)
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .child(
                            view()
                                .w(px(54.0))
                                .h_full()
                                .border_r_1()
                                .border_r_color(colors::line())
                                .bg(colors::surface()),
                        )
                        .child(view().flex_1().h_full().bg(colors::inset())),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(
                    text(style.label())
                        .flex_1()
                        .number_of_lines(1)
                        .text_size(px(fs(11.5)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || {
                            if active_sig.get() == style {
                                colors::text()
                            } else {
                                colors::muted()
                            }
                        }),
                )
                .child(when(
                    move || active_sig.get() == style,
                    move || {
                        icon()
                            .name(IconName::Check)
                            .size(s(12.0))
                            .tint(Tint::from(colors::accent()))
                    },
                )),
        )
        .child(
            text(cap_badge)
                .app_class("font-mono")
                .text_size(px(fs(10.0)))
                .text_color(colors::accent()),
        )
        .child(
            text(style.summary())
                .text_size(px(fs(10.5)))
                .text_color(colors::faint()),
        )
}

/// Quiet-patterned grouped settings card (`s1dashu/quiet-md` `src/design/rows.rs`): optional
/// muted section caption above a single rounded surface card whose rows are separated by crisp
/// 1px hairlines.
fn quiet_group(
    caption: Option<&'static str>,
    caption_right: Option<AnyElement>,
    rows: Vec<AnyElement>,
) -> impl IntoElement {
    let count = rows.len();
    let frame_light = [BoxShadow {
        offset_x: px(0.0),
        offset_y: px(1.0),
        blur: px(2.0),
        spread: px(0.0),
        color: rgb_a(0x0f172a, 0.05).to_packed(),
        inset: false,
    }];
    let frame_dark = [BoxShadow {
        offset_x: px(0.0),
        offset_y: px(1.0),
        blur: px(3.0),
        spread: px(0.0),
        color: rgb_a(0x000000, 0.28).to_packed(),
        inset: false,
    }];
    let mut card = view()
        .w_full()
        .flex_col()
        .bg(colors::surface())
        .rounded(px(s(12.0)))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(colors::border())
        .adaptive_shadow(frame_light, frame_dark)
        .overflow_hidden();

    for (idx, row_el) in rows.into_iter().enumerate() {
        card = card.child(row_el);
        if idx + 1 < count {
            card = card.child(view().w_full().h(px(1.0)).bg(colors::line()));
        }
    }

    let mut wrapper = view().w_full().flex_col().gap(px(s(8.0)));
    if caption.is_some() || caption_right.is_some() {
        let mut head = view()
            .w_full()
            .px(px(s(4.0)))
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2();
        if let Some(title) = caption {
            head = head.child(
                text(title)
                    .text_size(px(fs(12.5)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors::muted()),
            );
        }
        if let Some(right) = caption_right {
            head = head.child(right);
        }
        wrapper = wrapper.child(head);
    }
    wrapper.child(card)
}

/// Quiet-patterned horizontal settings row (`Item`): title + optional calm description on the left,
/// control pinned cleanly on the right.
fn quiet_row(
    title: impl IntoReactive<SharedString>,
    description: Option<AnyElement>,
    control: impl IntoElement,
) -> AnyElement {
    let mut left = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(s(3.0)))
        .child(
            text(title)
                .text_size(px(fs(13.0)))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors::text()),
        );
    if let Some(desc) = description {
        left = left.child(desc);
    }

    view()
        .w_full()
        .px(px(s(16.0)))
        .py(px(s(13.0)))
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(s(14.0)))
        .child(left)
        .child(
            view()
                .flex_shrink_0()
                .max_w(percentage(1.0))
                .flex_row()
                .items_center()
                .gap(px(s(8.0)))
                .child(control),
        )
        .into_element()
}

/// Quiet-patterned stacked settings row for visual grids, inputs, and rich controls that need full
/// card width beneath their title, description, and optional right-aligned badge/actions.
fn quiet_stacked_row(
    title: impl IntoReactive<SharedString>,
    description: Option<AnyElement>,
    right_extra: Option<AnyElement>,
    body: impl IntoElement,
) -> AnyElement {
    let mut left = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(s(3.0)))
        .child(
            text(title)
                .text_size(px(fs(13.0)))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors::text()),
        );
    if let Some(desc) = description {
        left = left.child(desc);
    }

    let mut head = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(s(10.0)))
        .child(left);
    if let Some(right) = right_extra {
        head = head.child(view().flex_shrink_0().max_w(percentage(1.0)).child(right));
    }

    view()
        .w_full()
        .px(px(s(16.0)))
        .py(px(s(13.0)))
        .flex_col()
        .gap(px(s(10.0)))
        .child(head)
        .child(body)
        .into_element()
}

/// Quiet-style muted description text element for [`quiet_row`] and [`quiet_stacked_row`].
fn quiet_desc(copy: impl IntoReactive<SharedString>) -> Option<AnyElement> {
    Some(
        text(copy)
            .text_size(px(fs(11.5)))
            .text_color(colors::muted())
            .into_element(),
    )
}

/// Sidebar navigation icon mapping for Quiet-style Settings pages.
const fn settings_tab_icon(tab: SettingsTab) -> IconName {
    match tab {
        SettingsTab::LayoutAndTheme => IconName::PanelLeft,
        SettingsTab::Animations => IconName::Search,
        SettingsTab::Privacy => IconName::Shield,
        SettingsTab::Hardware => IconName::Cpu,
        SettingsTab::About => IconName::Info,
    }
}

/// Tactile Dock / Undock button that switches Settings seamlessly between a standalone desktop
/// window and an in-window docked panel.
fn settings_dock_toggle_button(ctrl: AppController, is_undocked: bool) -> impl IntoElement {
    let c = ctrl;
    if is_undocked {
        view()
            .tooltip(styled_tooltip(
                "Dock Settings",
                "Attach Settings inside the main Ecclesia Vanity window",
                None,
            ))
            .child(
                Button::new("Dock", move || c.set_settings_undocked(false))
                    .compact()
                    .icon(IconName::PanelRight)
                    .variant(ButtonVariant::Secondary),
            )
    } else {
        view()
            .tooltip(styled_tooltip(
                "Undock Settings",
                "Pop Settings out into its own standalone desktop window",
                None,
            ))
            .child(
                Button::new("Undock", move || c.set_settings_undocked(true))
                    .compact()
                    .icon(IconName::PopOut)
                    .variant(ButtonVariant::Secondary),
            )
    }
}

/// Quiet-style Settings sidebar pill row (`ROW_H = 32pt`, `ROW_R = 9pt`) with left active accent
/// bar, hover wash, keyboard focus ring, and semantic `selected` accessibility state.
fn quiet_settings_nav_row(ctrl: AppController, tab: SettingsTab) -> impl IntoElement {
    let active_tab = ctrl.settings_tab;
    let icon_glyph = settings_tab_icon(tab);

    press()
        .role(super::controls::PressRole::Tab)
        .label(Some(SharedString::from(tab.label())))
        .on_press(move || active_tab.set(tab))
        .child(
            view()
                .w_full()
                .h(px(cs(32.0)))
                .pl(px(s(5.0)))
                .pr(px(s(8.0)))
                .rounded(px(s(9.0)))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || {
                    if active_tab.get() == tab {
                        colors::border()
                    } else {
                        colors::background()
                    }
                })
                .bg(move || {
                    if active_tab.get() == tab {
                        colors::raised()
                    } else {
                        colors::background()
                    }
                })
                .hover(|st| st.bg(colors::surface()))
                .accessibility_state(move || AccessibilityState {
                    selected: active_tab.get() == tab,
                    ..AccessibilityState::default()
                })
                .flex_row()
                .items_center()
                .gap(px(s(7.0)))
                .child(
                    view()
                        .w(px(s(3.0)))
                        .h(px(s(15.0)))
                        .rounded(px(s(2.0)))
                        .flex_shrink_0()
                        .bg(move || {
                            if active_tab.get() == tab {
                                colors::accent()
                            } else {
                                colors::background()
                            }
                        }),
                )
                .child(
                    view()
                        .w(px(s(20.0)))
                        .h(px(s(20.0)))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .child(icon().name(icon_glyph).size(s(15.5)).tint(move || {
                            Tint::from(if active_tab.get() == tab {
                                colors::accent()
                            } else {
                                colors::muted()
                            })
                        })),
                )
                .child(
                    text(tab.label())
                        .flex_1()
                        .number_of_lines(1)
                        .text_size(px(fs(12.8)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || {
                            if active_tab.get() == tab {
                                colors::text()
                            } else {
                                colors::muted()
                            }
                        }),
                ),
        )
}

/// Quiet-patterned `Layout & Theme` page: Window & Titlebar, Theme & App Icon (4 Dark + 4 Light),
/// and Display & Font Scale + Address Display Font.
fn settings_layout_and_theme_page(ctrl: AppController) -> impl IntoElement {
    let header_sig = ctrl.header_style;
    let width_sig = ctrl.sidebar_width;
    let undocked_sig = ctrl.settings_undocked;
    let c_reset_w = ctrl.clone();
    let c_dock_seg = ctrl.clone();

    let theme_sig = ctrl.theme;
    let icon_sig = ctrl.app_icon;
    let icon_follow_sig = ctrl.app_icon_follow_theme;
    let icon_dark_sig = ctrl.app_icon_dark_variant;
    let c_icon_follow = ctrl.clone();
    let c_icon_variant = ctrl.clone();

    let ui_pct = ctrl.ui_scale_percent;
    let ui_text = ctrl.ui_scale_text;
    let font_pct = ctrl.font_scale_percent;
    let font_text = ctrl.font_scale_text;
    let c_ui_dec = ctrl.clone();
    let c_ui_inc = ctrl.clone();
    let c_ui_sub = ctrl.clone();
    let c_ui_apply = ctrl.clone();
    let c_ui_preset = ctrl.clone();
    let c_font_dec = ctrl.clone();
    let c_font_inc = ctrl.clone();
    let c_font_sub = ctrl.clone();
    let c_font_apply = ctrl.clone();
    let c_font_preset = ctrl.clone();
    let c_reset_all = ctrl.clone();

    let addr_font_sig = ctrl.address_font;
    let sys_fonts_sig = ctrl.system_fonts;
    let c_addr_font_sel = ctrl.clone();
    let c_addr_font_refresh = ctrl.clone();
    let c_addr_font_reset = ctrl.clone();
    let c_addr_font_trig = ctrl.clone();
    let c_addr_font_prev = ctrl.clone();
    let c_addr_font_confusable = ctrl.clone();

    // Group 1: Window & Titlebar
    let mut window_rows = vec![
        quiet_stacked_row(
            "Header & Titlebar Style",
            quiet_desc(
                "Switch live between all 4 merged titlebar designs (each includes a fixed 2 cm drag zone left of -, [], x).",
            ),
            Some(
                Badge::new(move || header_sig.get().badge())
                    .tone(Tone::Accent)
                    .into_element(),
            ),
            view()
                .flex_col()
                .gap_2()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(header_style_tile(ctrl.clone(), HeaderStyle::UnifiedStudio))
                        .child(header_style_tile(
                            ctrl.clone(),
                            HeaderStyle::FullHeightSplit,
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(header_style_tile(ctrl.clone(), HeaderStyle::TwoLineBrand))
                        .child(header_style_tile(
                            ctrl.clone(),
                            HeaderStyle::SlimCaptionBrand,
                        )),
                ),
        ),
        quiet_row(
            move || format!("Sidebar Width ({}px)", width_sig.get()),
            quiet_desc(
                "Drag the vertical border between configuration sidebar and results to resize smoothly.",
            ),
            Button::new(format!("Reset ({DEFAULT_SIDEBAR_WIDTH}px)"), move || {
                c_reset_w.reset_sidebar_width();
            })
            .compact()
            .variant(ButtonVariant::Secondary)
            .disabled(move || width_sig.get() == DEFAULT_SIDEBAR_WIDTH),
        ),
    ];

    if os().is_desktop() {
        window_rows.push(quiet_row(
            "Settings Window Placement",
            quiet_desc(
                "Pop Settings out into its own standalone desktop window or dock it inside the main window.",
            ),
            segmented()
                .options(vec![Segment::new("Standalone"), Segment::new("Docked")])
                .selected(move || u32::from(!undocked_sig.get()))
                .on_change(move |&idx: &u32| {
                    c_dock_seg.set_settings_undocked(idx == 0);
                }),
        ));
    }

    // Group 2: Theme & App Icon (4 Dark + 4 Light themes + Start Menu / Taskbar icon picker)
    let mut dark_theme_row = view().flex_row().flex_wrap().gap_2();
    for theme in AppTheme::ALL_DARK {
        dark_theme_row = dark_theme_row.child(theme_tile(ctrl.clone(), theme));
    }
    let mut light_theme_row = view().flex_row().flex_wrap().gap_2();
    for theme in AppTheme::ALL_LIGHT {
        light_theme_row = light_theme_row.child(theme_tile(ctrl.clone(), theme));
    }

    let mut icon_row_top = view().flex_row().flex_wrap().gap_2();
    let mut icon_row_bot = view().flex_row().flex_wrap().gap_2();
    for (idx, style) in AppIconStyle::ALL.into_iter().enumerate() {
        let c_pick = ctrl.clone();
        let c_img = ctrl.clone();
        let tile = view()
            .flex_1()
            .min_w(px(s(108.0)))
            .flex_col()
            .items_center()
            .gap(px(s(5.0)))
            .px(px(s(4.0)))
            .py(px(s(7.0)))
            .rounded(px(s(radius::CONTROL)))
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
            .cursor(Cursor::Pointer)
            .hover(|st| st.bg(colors::raised()))
            .focus_visible(|st| {
                st.outline(px(2.0))
                    .outline_color(colors::accent())
                    .outline_offset(px(2.0))
            })
            .role(AccessibilityRole::Button)
            .accessibility_state(move || AccessibilityState {
                selected: icon_sig.get() == style,
                ..AccessibilityState::default()
            })
            .label(style.label())
            .on_press(move || c_pick.set_app_icon(style))
            .child(
                image(move || style.data_uri(c_img.effective_icon_dark()))
                    .w(px(s(42.0)))
                    .h(px(s(42.0)))
                    .rounded(px(s(9.0)))
                    .object_fit(ResizeMode::Contain),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(s(3.0)))
                    .child(when(
                        move || icon_sig.get() == style,
                        move || {
                            icon()
                                .name(IconName::Check)
                                .size(s(10.5))
                                .tint(Tint::from(colors::accent()))
                        },
                    ))
                    .child(
                        text(style.short_label())
                            .text_size(px(fs(10.5)))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || {
                                if icon_sig.get() == style {
                                    colors::text()
                                } else {
                                    colors::muted()
                                }
                            }),
                    ),
            );
        if idx < 4 {
            icon_row_top = icon_row_top.child(tile);
        } else {
            icon_row_bot = icon_row_bot.child(tile);
        }
    }

    let theme_rows = vec![
        quiet_stacked_row(
            "Color Theme",
            quiet_desc(
                "8 curated themes: 4 Dark and 4 Light (including Quiet Dark and Quiet Light).",
            ),
            Some(
                Badge::new(move || theme_sig.get().label())
                    .tone(Tone::Accent)
                    .into_element(),
            ),
            view()
                .flex_col()
                .gap(px(s(8.0)))
                .child(field_label("Dark Themes (4)"))
                .child(dark_theme_row)
                .child(field_label("Light Themes (4)"))
                .child(light_theme_row),
        ),
        quiet_row(
            "Switch app icon with Light / Dark mode",
            quiet_desc(move || {
                if icon_follow_sig.get() {
                    "App icon automatically switches between Dark and Light artwork with your theme."
                } else {
                    "Off: app icon stays fixed when switching themes (pick Dark or Light artwork below)."
                }
            }),
            toggle()
                .value(move || icon_follow_sig.get())
                .label(Some(SharedString::from(
                    "Switch app icon with Light / Dark mode",
                )))
                .on_change(move |&enabled: &bool| {
                    c_icon_follow.set_app_icon_follow_theme(enabled);
                }),
        ),
        quiet_stacked_row(
            "App Icon Style",
            quiet_desc("Updates running windows, Start Menu, and Pinned Taskbar shortcuts live."),
            Some(
                when(
                    move || !icon_follow_sig.get(),
                    move || {
                        let c_var = c_icon_variant.clone();
                        segmented()
                            .options(vec![Segment::new("Dark Icon"), Segment::new("Light Icon")])
                            .selected(move || u32::from(!icon_dark_sig.get()))
                            .on_change(move |&idx: &u32| {
                                c_var.set_app_icon_dark_variant(idx == 0);
                            })
                    },
                )
                .into_element(),
            ),
            view()
                .flex_col()
                .gap_2()
                .child(icon_row_top)
                .child(icon_row_bot),
        ),
    ];

    // Group 3: Display & Font Scale + Address Display Font
    let mut ui_presets = view().flex_row().flex_wrap().items_center().gap(px(s(4.0)));
    for pct in [80u16, 90, 100, 110, 125, 150] {
        let c_p = c_ui_preset.clone();
        ui_presets = ui_presets.child(
            press()
                .label(Some(SharedString::from(format!("Set UI scale {pct}%"))))
                .on_press(move || c_p.set_ui_scale_percent(pct))
                .child(
                    view()
                        .h(px(cs(26.0)))
                        .px(px(s(8.0)))
                        .rounded(px(s(6.0)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || {
                            if ui_pct.get() == pct {
                                colors::accent()
                            } else {
                                colors::border()
                            }
                        })
                        .bg(move || {
                            if ui_pct.get() == pct {
                                colors::raised()
                            } else {
                                colors::surface()
                            }
                        })
                        .items_center()
                        .justify_center()
                        .child(
                            text(format!("{pct}%"))
                                .app_class("font-mono")
                                .text_size(px(fs(11.0)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if ui_pct.get() == pct {
                                        colors::accent()
                                    } else {
                                        colors::muted()
                                    }
                                }),
                        ),
                ),
        );
    }

    let mut font_presets = view().flex_row().flex_wrap().items_center().gap(px(s(4.0)));
    for pct in [85u16, 100, 115, 125, 150] {
        let c_p = c_font_preset.clone();
        font_presets = font_presets.child(
            press()
                .label(Some(SharedString::from(format!("Set font scale {pct}%"))))
                .on_press(move || c_p.set_font_scale_percent(pct))
                .child(
                    view()
                        .h(px(cs(26.0)))
                        .px(px(s(8.0)))
                        .rounded(px(s(6.0)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || {
                            if font_pct.get() == pct {
                                colors::accent()
                            } else {
                                colors::border()
                            }
                        })
                        .bg(move || {
                            if font_pct.get() == pct {
                                colors::raised()
                            } else {
                                colors::surface()
                            }
                        })
                        .items_center()
                        .justify_center()
                        .child(
                            text(format!("{pct}%"))
                                .app_class("font-mono")
                                .text_size(px(fs(11.0)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if font_pct.get() == pct {
                                        colors::accent()
                                    } else {
                                        colors::muted()
                                    }
                                }),
                        ),
                ),
        );
    }

    let display_rows = vec![
        quiet_stacked_row(
            move || format!("Overall App UI Scale ({}%)", ui_pct.get()),
            quiet_desc(
                "Scales controls, layout chrome, spacing, icons, and fonts proportionally (70%-200%).",
            ),
            None,
            view()
                .flex_col()
                .gap(px(s(6.0)))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(s(6.0)))
                        .child(compact_icon_button(
                            IconName::Minus,
                            colors::text(),
                            false,
                            move || ui_pct.get() <= MIN_UI_SCALE_PERCENT,
                            "Decrease UI scale",
                            move || c_ui_dec.step_ui_scale(-(UI_SCALE_STEP_PERCENT as i16)),
                        ))
                        .child(
                            input()
                                .value(move || ui_text.get())
                                .on_change(move |v: &str| ui_text.set(v.to_owned()))
                                .on_submit(move |v: &str| c_ui_sub.apply_ui_scale_raw(v))
                                .placeholder("100")
                                .label("Overall UI scale percent")
                                .w(px(s(76.0)))
                                .h(px(cs(30.0)))
                                .px(px(s(8.0)))
                                .border_1()
                                .border_color(colors::border())
                                .rounded(px(s(radius::CONTROL)))
                                .border_curve(BorderCurve::Continuous)
                                .bg(colors::surface())
                                .app_class("font-mono")
                                .text_size(px(fs(12.5)))
                                .text_color(colors::text()),
                        )
                        .child(
                            text("%")
                                .app_class("font-mono")
                                .text_size(px(fs(12.0)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::muted()),
                        )
                        .child(
                            Button::new("Apply UI", move || c_ui_apply.apply_ui_scale_text())
                                .compact()
                                .variant(ButtonVariant::Secondary),
                        )
                        .child(compact_icon_button(
                            IconName::Plus,
                            colors::text(),
                            false,
                            move || ui_pct.get() >= MAX_UI_SCALE_PERCENT,
                            "Increase UI scale",
                            move || c_ui_inc.step_ui_scale(UI_SCALE_STEP_PERCENT as i16),
                        )),
                )
                .child(ui_presets)
                .child(when(
                    move || {
                        let raw = ui_text.get();
                        match parse_scale_percent_input(&raw) {
                            Some(n) => !(MIN_UI_SCALE_PERCENT..=MAX_UI_SCALE_PERCENT).contains(&n),
                            None => true,
                        }
                    },
                    move || {
                        text(format!(
                            "Enter {MIN_UI_SCALE_PERCENT}-{MAX_UI_SCALE_PERCENT}% and press Enter or Apply UI"
                        ))
                        .text_size(px(fs(10.5)))
                        .text_color(colors::warn())
                    },
                )),
        ),
        quiet_stacked_row(
            move || format!("Overall App Font Scale ({}%)", font_pct.get()),
            quiet_desc(
                "Adjusts all text sizes independently on top of the overall UI scale (70%-200%).",
            ),
            None,
            view()
                .flex_col()
                .gap(px(s(6.0)))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(s(6.0)))
                        .child(compact_icon_button(
                            IconName::Minus,
                            colors::text(),
                            false,
                            move || font_pct.get() <= MIN_FONT_SCALE_PERCENT,
                            "Decrease font scale",
                            move || c_font_dec.step_font_scale(-(FONT_SCALE_STEP_PERCENT as i16)),
                        ))
                        .child(
                            input()
                                .value(move || font_text.get())
                                .on_change(move |v: &str| font_text.set(v.to_owned()))
                                .on_submit(move |v: &str| c_font_sub.apply_font_scale_raw(v))
                                .placeholder("100")
                                .label("Overall font scale percent")
                                .w(px(s(76.0)))
                                .h(px(cs(30.0)))
                                .px(px(s(8.0)))
                                .border_1()
                                .border_color(colors::border())
                                .rounded(px(s(radius::CONTROL)))
                                .border_curve(BorderCurve::Continuous)
                                .bg(colors::surface())
                                .app_class("font-mono")
                                .text_size(px(fs(12.5)))
                                .text_color(colors::text()),
                        )
                        .child(
                            text("%")
                                .app_class("font-mono")
                                .text_size(px(fs(12.0)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::muted()),
                        )
                        .child(
                            Button::new("Apply Font", move || c_font_apply.apply_font_scale_text())
                                .compact()
                                .variant(ButtonVariant::Secondary),
                        )
                        .child(compact_icon_button(
                            IconName::Plus,
                            colors::text(),
                            false,
                            move || font_pct.get() >= MAX_FONT_SCALE_PERCENT,
                            "Increase font scale",
                            move || c_font_inc.step_font_scale(FONT_SCALE_STEP_PERCENT as i16),
                        )),
                )
                .child(font_presets)
                .child(when(
                    move || {
                        let raw = font_text.get();
                        match parse_scale_percent_input(&raw) {
                            Some(n) => {
                                !(MIN_FONT_SCALE_PERCENT..=MAX_FONT_SCALE_PERCENT).contains(&n)
                            }
                            None => true,
                        }
                    },
                    move || {
                        text(format!(
                            "Enter {MIN_FONT_SCALE_PERCENT}-{MAX_FONT_SCALE_PERCENT}% and press Enter or Apply Font"
                        ))
                        .text_size(px(fs(10.5)))
                        .text_color(colors::warn())
                    },
                )),
        ),
        quiet_row(
            "Effective Text Size",
            quiet_desc(move || {
                let u = ui_pct.get();
                let f = font_pct.get();
                format!(
                    "Active composition: {}% ({u}% UI x {f}% Font).",
                    effective_text_percent(u, f)
                )
            }),
            Button::new("Reset Scales (100%)", move || {
                c_reset_all.reset_display_scales();
            })
            .compact()
            .variant(ButtonVariant::Secondary)
            .disabled(move || {
                ui_pct.get() == DEFAULT_UI_SCALE_PERCENT
                    && font_pct.get() == DEFAULT_FONT_SCALE_PERCENT
            }),
        ),
        quiet_stacked_row(
            "Address Display Font",
            quiet_desc(move || {
                let list = sys_fonts_sig.get();
                let mono = list.iter().filter(|f| f.monospaced).count();
                format!(
                    "Pick any installed system font for wallet addresses ({} detected, {} monospace).",
                    list.len(),
                    mono
                )
            }),
            Some(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(s(4.0)))
                    .child(
                        Button::new("Refresh", move || {
                            c_addr_font_refresh.refresh_system_fonts();
                        })
                        .compact()
                        .icon(IconName::Refresh)
                        .variant(ButtonVariant::Ghost),
                    )
                    .child(
                        Button::new("Reset Font", move || {
                            c_addr_font_reset.reset_address_font();
                        })
                        .compact()
                        .variant(ButtonVariant::Ghost)
                        .disabled(move || addr_font_sig.get().is_empty()),
                    )
                    .into_element(),
            ),
            view()
                .flex_col()
                .gap(px(s(8.0)))
                .child(
                    select()
                        .items(move || {
                            let fonts = sys_fonts_sig.get();
                            let active = addr_font_sig.get();
                            let mut items = Vec::with_capacity(fonts.len() + 2);
                            items.push(
                                SelectItem::new(
                                    SYSTEM_DEFAULT_FONT_ID,
                                    "System Default (Monospace)",
                                )
                                .group("Default"),
                            );
                            if !active.is_empty()
                                && !fonts
                                    .iter()
                                    .any(|f| f.family.eq_ignore_ascii_case(&active))
                            {
                                items.push(
                                    SelectItem::new(
                                        active.clone(),
                                        format!("{active} (Saved - fallback active)"),
                                    )
                                    .group("Default"),
                                );
                            }
                            for entry in fonts {
                                let group = if entry.monospaced {
                                    "Monospace (Recommended)"
                                } else {
                                    "All System Fonts"
                                };
                                items.push(
                                    SelectItem::new(entry.family.clone(), entry.family)
                                        .group(group),
                                );
                            }
                            items
                        })
                        .value(move || Some(SharedString::from(addr_font_sig.get())))
                        .searchable(true)
                        .search_placeholder("Search installed system fonts...")
                        .search_accessibility_label("Search system fonts")
                        .accessibility_label("Address Display Font")
                        .popup_class(
                            "bg-popover border border-border rounded-xl shadow-lg p-1.5 max-h-[340px]",
                        )
                        .search_class(
                            "h-8 px-2.5 mb-1.5 rounded-lg border border-border bg-background text-foreground text-xs",
                        )
                        .group_class(
                            "px-2 pt-2 pb-1 text-[10.5px] font-semibold text-muted-foreground",
                        )
                        .item_class(
                            "rounded-lg px-2 py-1.5 focus:bg-secondary selected:bg-muted",
                        )
                        .trigger(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .min_h(px(cs(36.0)))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(s(radius::CONTROL)))
                                .border_curve(BorderCurve::Continuous)
                                .border_1()
                                .border_color(colors::border())
                                .bg(colors::surface())
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            text(move || {
                                                display_font_label(&addr_font_sig.get())
                                            })
                                            .number_of_lines(1)
                                            .text_size(px(fs(12.5)))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors::text()),
                                        )
                                        .child(
                                            text("0x0000C0DE...EcaEda94")
                                                .number_of_lines(1)
                                                .font_family(move || {
                                                    c_addr_font_trig.address_font_css()
                                                })
                                                .tabular_nums()
                                                .text_size(px(fs(11.0)))
                                                .text_color(colors::accent()),
                                        ),
                                )
                                .child(
                                    icon()
                                        .name(IconName::ChevronDown)
                                        .size(s(15.0))
                                        .tint(Tint::from(colors::muted())),
                                ),
                        )
                        .render_group(|group: &SelectGroup| {
                            text(group.title.clone())
                                .text_size(px(fs(10.5)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::faint())
                        })
                        .render_item(|entry: &SelectEntry| {
                            let stack = address_font_css_stack(entry.value.as_ref());
                            let title = entry.title.clone();
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    text(title)
                                        .flex_1()
                                        .number_of_lines(1)
                                        .font_family(stack.clone())
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                )
                                .child(
                                    text("0xC0DE")
                                        .flex_shrink_0()
                                        .font_family(stack)
                                        .tabular_nums()
                                        .text_size(px(fs(11.0)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::accent()),
                                )
                        })
                        .empty(
                            text("No matching system fonts found")
                                .px_2()
                                .py_3()
                                .text_size(px(fs(11.5)))
                                .text_color(colors::muted()),
                        )
                        .on_change(move |v: &Option<SharedString>| {
                            let next = v.as_deref().unwrap_or(SYSTEM_DEFAULT_FONT_ID);
                            c_addr_font_sel.set_address_font(next);
                        }),
                )
                .child(
                    Inset::new()
                        .padding(9.0)
                        .gap(3.0)
                        .child(
                            text("0x0000C0DE9858EfFD232B4033E47d90003D41EC34")
                                .font_family(move || c_addr_font_prev.address_font_css())
                                .tabular_nums()
                                .text_size(px(fs(13.0)))
                                .font_weight(FontWeight::BOLD)
                                .text_color(colors::accent()),
                        )
                        .child(
                            text("Legibility check: 0O 1lI 8B 5S 6b 9g aA fF")
                                .font_family(move || c_addr_font_confusable.address_font_css())
                                .tabular_nums()
                                .text_size(px(fs(11.0)))
                                .text_color(colors::muted()),
                        ),
                ),
        ),
    ];

    view()
        .w_full()
        .flex_col()
        .gap(px(s(22.0)))
        .child(quiet_group(Some("Window & Titlebar"), None, window_rows))
        .child(quiet_group(Some("Theme & App Icon"), None, theme_rows))
        .child(quiet_group(
            Some("Display & Font Scale"),
            Some(
                Badge::new(move || {
                    let u = ui_pct.get();
                    let f = font_pct.get();
                    format!("UI {u}% | Text {}%", effective_text_percent(u, f))
                })
                .tone(Tone::Accent)
                .into_element(),
            ),
            display_rows,
        ))
}

/// Quiet-patterned `Animations` settings page.
fn settings_animations_page(ctrl: AppController) -> impl IntoElement {
    let anim_sig = ctrl.search_anim;
    let anim_colors = ctrl.search_anim_colors;
    let anim_speed_pct = ctrl.search_anim_speed_percent;
    let anim_speed_text = ctrl.search_anim_speed_text;
    let auto_cycle_sig = ctrl.auto_cycle_search_anim;
    let anim_phase = ctrl.anim_phase;
    let previewing = ctrl.anim_previewing;
    let c_preview = ctrl.clone();
    let c_speed_dec = ctrl.clone();
    let c_speed_inc = ctrl.clone();
    let c_speed_sub = ctrl.clone();
    let c_speed_apply = ctrl.clone();
    let c_speed_reset = ctrl.clone();
    let c_speed_preset = ctrl.clone();
    let c_cycle_toggle = ctrl.clone();
    let c_reset_colors = ctrl.clone();

    let mut speed_presets = view().flex_row().flex_wrap().items_center().gap(px(s(4.0)));
    for pct in [75u16, 100, 150, 200, 225, 300] {
        let c_p = c_speed_preset.clone();
        speed_presets = speed_presets.child(
            press()
                .label(Some(SharedString::from(format!(
                    "Set animation speed {pct}%"
                ))))
                .on_press(move || c_p.set_search_anim_speed_percent(pct))
                .child(
                    view()
                        .h(px(cs(26.0)))
                        .px(px(s(8.0)))
                        .rounded(px(s(6.0)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || {
                            if anim_speed_pct.get() == pct {
                                colors::accent()
                            } else {
                                colors::border()
                            }
                        })
                        .bg(move || {
                            if anim_speed_pct.get() == pct {
                                colors::raised()
                            } else {
                                colors::surface()
                            }
                        })
                        .items_center()
                        .justify_center()
                        .child(
                            text(format!("{pct}%"))
                                .app_class("font-mono")
                                .text_size(px(fs(11.0)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if anim_speed_pct.get() == pct {
                                        colors::accent()
                                    } else {
                                        colors::muted()
                                    }
                                }),
                        ),
                ),
        );
    }

    let mut anim_top = view().flex_row().flex_wrap().gap_2();
    let mut anim_bot = view().flex_row().flex_wrap().gap_2();

    for (idx, style) in SearchAnimStyle::ALL.into_iter().enumerate() {
        let c_anim = ctrl.clone();
        let card = view()
            .flex_1()
            .min_w(px(s(200.0)))
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .px(px(6.0))
            .py(px(7.0))
            .rounded(px(s(radius::CONTROL)))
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
                    .h(px(74.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .bg(colors::inset())
                    .overflow_hidden()
                    .child(search_animation_preview(
                        style,
                        anim_colors,
                        anim_phase,
                        180.0,
                        72.0,
                    )),
            )
            .child(
                text(style.label())
                    .text_size(px(fs(11.5)))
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

    view()
        .w_full()
        .flex_col()
        .gap(px(s(22.0)))
        .child(quiet_group(
            Some("Search Visual"),
            None,
            vec![
                quiet_stacked_row(
                    "Live Search Animations",
                    quiet_desc("Select the 2D canvas animation shown while grinding vanity keys."),
                    Some(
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
                        .variant(ButtonVariant::Secondary)
                        .into_element(),
                    ),
                    view().flex_col().gap_2().child(anim_top).child(anim_bot),
                ),
                quiet_stacked_row(
                    move || {
                        let pct = anim_speed_pct.get();
                        format!("Animation Speed ({pct}% / {:.2}x)", f32::from(pct) / 100.0)
                    },
                    quiet_desc(
                        "Controls live search animation playback speed (50%-300%). Default is 150% (1.50x); updates immediately while previewing or searching.",
                    ),
                    Some(
                        Button::new(
                            format!("Reset ({DEFAULT_ANIM_SPEED_PERCENT}%)"),
                            move || c_speed_reset.reset_search_anim_speed(),
                        )
                        .compact()
                        .variant(ButtonVariant::Ghost)
                        .disabled(move || anim_speed_pct.get() == DEFAULT_ANIM_SPEED_PERCENT)
                        .into_element(),
                    ),
                    view()
                        .flex_col()
                        .gap(px(s(6.0)))
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(s(6.0)))
                                .child(compact_icon_button(
                                    IconName::Minus,
                                    colors::text(),
                                    false,
                                    move || anim_speed_pct.get() <= MIN_ANIM_SPEED_PERCENT,
                                    "Decrease animation speed",
                                    move || {
                                        c_speed_dec
                                            .step_search_anim_speed(-(ANIM_SPEED_STEP_PERCENT as i16))
                                    },
                                ))
                                .child(
                                    input()
                                        .value(move || anim_speed_text.get())
                                        .on_change(move |v: &str| anim_speed_text.set(v.to_owned()))
                                        .on_submit(move |v: &str| {
                                            c_speed_sub.apply_search_anim_speed_raw(v)
                                        })
                                        .placeholder("150")
                                        .label("Animation speed percent")
                                        .w(px(s(76.0)))
                                        .h(px(cs(30.0)))
                                        .px(px(s(8.0)))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .app_class("font-mono")
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                )
                                .child(
                                    text("%")
                                        .app_class("font-mono")
                                        .text_size(px(fs(12.0)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::muted()),
                                )
                                .child(
                                    Button::new("Apply Speed", move || {
                                        c_speed_apply.apply_search_anim_speed_text()
                                    })
                                    .compact()
                                    .variant(ButtonVariant::Secondary),
                                )
                                .child(compact_icon_button(
                                    IconName::Plus,
                                    colors::text(),
                                    false,
                                    move || anim_speed_pct.get() >= MAX_ANIM_SPEED_PERCENT,
                                    "Increase animation speed",
                                    move || {
                                        c_speed_inc
                                            .step_search_anim_speed(ANIM_SPEED_STEP_PERCENT as i16)
                                    },
                                )),
                        )
                        .child(speed_presets)
                        .child(when(
                            move || {
                                let raw = anim_speed_text.get();
                                match parse_scale_percent_input(&raw) {
                                    Some(n) => !(MIN_ANIM_SPEED_PERCENT..=MAX_ANIM_SPEED_PERCENT)
                                        .contains(&n),
                                    None => true,
                                }
                            },
                            move || {
                                text(format!(
                                    "Enter {MIN_ANIM_SPEED_PERCENT}-{MAX_ANIM_SPEED_PERCENT}% and press Enter or Apply Speed"
                                ))
                                .text_size(px(fs(10.5)))
                                .text_color(colors::warn())
                            },
                        )),
                ),
                quiet_row(
                    "Auto-cycle animation each run",
                    quiet_desc("Automatically rotates to the next search visual when a new run starts."),
                    toggle()
                        .value(move || auto_cycle_sig.get())
                        .label(Some(SharedString::from("Auto-cycle animation each run")))
                        .on_change(move |&v: &bool| {
                            c_cycle_toggle.set_auto_cycle_search_anim(v);
                        }),
                ),
            ],
        ))
        .child(quiet_group(
            Some("Scan Zone Colors"),
            None,
            vec![quiet_stacked_row(
                "Animation Scan Colors (Before / Current / After)",
                quiet_desc(
                    "Customize colors for candidates entering, inside, and leaving the active scan zone.",
                ),
                Some(
                    Button::new("Reset", move || {
                        c_reset_colors.reset_anim_colors();
                    })
                    .compact()
                    .variant(ButtonVariant::Ghost)
                    .into_element(),
                ),
                view()
                    .flex_col()
                    .gap(px(s(8.0)))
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
            )],
        ))
}

/// Quiet-patterned `Privacy` settings page.
fn settings_privacy_page(ctrl: AppController) -> impl IntoElement {
    let shield_sig = ctrl.prevent_screen_capture;
    let shield_sup = ctrl.shield_supported;
    let shield_be = ctrl.shield_best_effort;
    let shield_mode = ctrl.shield_mode_label;
    let auto_clip = ctrl.auto_clear_clipboard;
    let clip_secs = ctrl.clipboard_clear_secs;
    let clip_secs_text = ctrl.clipboard_clear_secs_text;
    let clip_countdown = ctrl.clipboard_countdown;
    let auto_mask = ctrl.auto_mask_on_blur;
    let split_parts = ctrl.split_copy_parts;
    let vault_enc = ctrl.vault_encrypted;
    let vault_unl = ctrl.vault_unlocked;
    let vault_pw = ctrl.vault_pass_input;
    let vault_pw2 = ctrl.vault_pass_confirm;
    let extra_ent = ctrl.extra_entropy_text;

    let c_shield = ctrl.clone();
    let c_clip_toggle = ctrl.clone();
    let c_clip_secs = ctrl.clone();
    let c_clip_preset = ctrl.clone();
    let c_clip_now = ctrl.clone();
    let c_mask_toggle = ctrl.clone();
    let c_split = ctrl.clone();
    let c_enc = ctrl.clone();
    let c_unl = ctrl.clone();
    let c_lock_v = ctrl.clone();
    let c_reset_v = ctrl.clone();
    let c_clr_ent = ctrl;

    let clipboard_delay_body = when(
        move || auto_clip.get(),
        move || {
            let c_in = c_clip_secs.clone();
            let mut preset_row = view().flex_row().flex_wrap().items_center().gap(px(4.0));
            for secs in [15u64, 30, 60, 120] {
                let c_p = c_clip_preset.clone();
                preset_row = preset_row.child(
                    press()
                        .label(Some(SharedString::from(format!(
                            "Set clipboard timer {secs}s"
                        ))))
                        .on_press(move || c_p.set_clipboard_clear_secs(secs))
                        .child(
                            view()
                                .h(px(cs(26.0)))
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
                                        .text_size(px(fs(11.0)))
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
                .gap(px(5.0))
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
                                        .h(px(cs(28.0)))
                                        .px(px(8.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(6.0))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(12.0)))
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
                                !(MIN_CLIPBOARD_CLEAR_SECS..=MAX_CLIPBOARD_CLEAR_SECS).contains(&n)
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
                        .text_size(px(fs(10.5)))
                        .text_color(colors::danger())
                    },
                ))
        },
    );

    view()
        .w_full()
        .flex_col()
        .gap(px(s(22.0)))
        .child(quiet_group(
            Some("Privacy & Capture Shield"),
            Some(
                Badge::new(move || shield_mode.get())
                    .tone(move || {
                        if shield_sup.get() && shield_sig.get() && !shield_be.get() {
                            Tone::Up
                        } else {
                            Tone::Warn
                        }
                    })
                    .into_element(),
            ),
            vec![
                quiet_row(
                    "Prevent Screenshots & Capture",
                    quiet_desc(privacy_shield::platform_support_note()),
                    toggle()
                        .value(move || shield_sig.get())
                        .disabled(move || !shield_sup.get())
                        .label(Some(SharedString::from("Prevent Screenshots")))
                        .on_change(move |&enabled: &bool| {
                            c_shield.set_privacy_shield(enabled);
                        }),
                ),
                quiet_row(
                    "Auto-Mask on Window Unfocus",
                    quiet_desc("Hides globally and individually revealed secrets when focus leaves the app."),
                    toggle()
                        .value(move || auto_mask.get())
                        .label(Some(SharedString::from("Auto-Mask on Window Unfocus")))
                        .on_change(move |&enabled: &bool| {
                            c_mask_toggle.set_auto_mask_on_blur(enabled);
                        }),
                ),
            ],
        ))
        .child(quiet_group(
            Some("Clipboard & Secret Copy"),
            None,
            vec![
                quiet_stacked_row(
                    move || format!("Auto-Clear Clipboard ({}s)", clip_secs.get()),
                    quiet_desc(move || match clip_countdown.get() {
                        Some(secs) => format!("Wiping copied secret in {secs}s"),
                        None => {
                            "Clears copied seeds and private keys automatically after a configurable delay."
                                .to_owned()
                        }
                    }),
                    Some(
                        toggle()
                            .value(move || auto_clip.get())
                            .label(Some(SharedString::from("Auto-Clear Clipboard")))
                            .on_change(move |&enabled: &bool| {
                                c_clip_toggle.set_auto_clear_clipboard(enabled);
                            })
                            .into_element(),
                    ),
                    view()
                        .flex_col()
                        .gap(px(s(6.0)))
                        .child(clipboard_delay_body)
                        .child(when(
                            move || clip_countdown.get().is_some(),
                            move || {
                                let c = c_clip_now.clone();
                                Button::new("Clear Clipboard Now", move || {
                                    c.clear_clipboard_now()
                                })
                                .compact()
                                .icon(IconName::Trash)
                                .variant(ButtonVariant::Secondary)
                            },
                        )),
                ),
                quiet_stacked_row(
                    "Sectioned Secret Copy (Global Default)",
                    quiet_desc(
                        "Split seeds/keys into P1..PN so you can copy parts out of order (override per item).",
                    ),
                    None,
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
            ],
        ))
        .child(quiet_group(
            Some("Encrypted Vault"),
            None,
            vec![quiet_stacked_row(
                "Encrypted Vault at Rest (Argon2id + AES-256-GCM)",
                quiet_desc(
                    "Post-quantum-aligned 256-bit AEAD encryption for SQLite secrets with WAL scrub.",
                ),
                Some(
                    Badge::new(move || {
                        if !vault_enc.get() {
                            "Plaintext"
                        } else if vault_unl.get() {
                            "Unlocked"
                        } else {
                            "Locked"
                        }
                    })
                    .tone(move || {
                        if !vault_enc.get() {
                            Tone::Neutral
                        } else if vault_unl.get() {
                            Tone::Up
                        } else {
                            Tone::Warn
                        }
                    })
                    .into_element(),
                ),
                view()
                    .flex_col()
                    .gap(px(s(8.0)))
                    .child(when(
                        move || !vault_enc.get(),
                        move || {
                            let c_enable = c_enc.clone();
                            view()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    input()
                                        .value(move || vault_pw.get())
                                        .on_change(move |v: &str| vault_pw.set(v.to_owned()))
                                        .masked(true)
                                        .auto_correct(false)
                                        .placeholder("New vault master password (>= 8 chars)")
                                        .label("New vault master password")
                                        .h(px(cs(34.0)))
                                        .px(px(10.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                )
                                .child(
                                    input()
                                        .value(move || vault_pw2.get())
                                        .on_change(move |v: &str| vault_pw2.set(v.to_owned()))
                                        .masked(true)
                                        .auto_correct(false)
                                        .placeholder("Confirm vault master password")
                                        .label("Confirm vault master password")
                                        .h(px(cs(34.0)))
                                        .px(px(10.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                )
                                .child(
                                    Button::new("Encrypt Vault (AES-256-GCM)", move || {
                                        c_enable.enable_vault_encryption();
                                    })
                                    .compact()
                                    .icon(IconName::Lock)
                                    .variant(ButtonVariant::Accent)
                                    .disabled({
                                        let is_running = c_enc.running;
                                        move || is_running.get()
                                    }),
                                )
                                .child(when(
                                    {
                                        let is_running = c_enc.running;
                                        move || is_running.get()
                                    },
                                    || {
                                        text("Stop the active search before encrypting the vault.")
                                            .text_size(px(fs(11.0)))
                                            .text_color(colors::warn())
                                    },
                                ))
                        },
                    ))
                    .child(when(
                        move || vault_enc.get() && !vault_unl.get(),
                        move || {
                            let c_u = c_unl.clone();
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    view().flex_1().min_w(px(160.0)).max_w(percentage(1.0)).child(
                                        input()
                                            .value(move || vault_pw.get())
                                            .on_change(move |v: &str| vault_pw.set(v.to_owned()))
                                            .masked(true)
                                            .auto_correct(false)
                                            .placeholder("Enter vault master password")
                                            .label("Unlock vault password")
                                            .h(px(cs(34.0)))
                                            .px(px(10.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(s(radius::CONTROL)))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(fs(12.5)))
                                            .text_color(colors::text()),
                                    ),
                                )
                                .child(
                                    Button::new("Unlock Vault", move || c_u.unlock_vault())
                                        .compact()
                                        .icon(IconName::Key)
                                        .variant(ButtonVariant::Accent),
                                )
                        },
                    ))
                    .child(when(
                        move || vault_enc.get() && vault_unl.get(),
                        move || {
                            let c_l = c_lock_v.clone();
                            Button::new("Lock Vault Now", move || c_l.lock_vault())
                                .compact()
                                .icon(IconName::Lock)
                                .variant(ButtonVariant::Secondary)
                        },
                    ))
                    .child(when(
                        move || vault_enc.get(),
                        move || reset_vault_controls(c_reset_v.clone()),
                    )),
            )],
        ))
        .child(quiet_group(
            Some("Entropy & OS Hardening"),
            None,
            vec![
                quiet_stacked_row(
                    "Extra User Entropy (HKDF-SHA512, RAM-Only)",
                    quiet_desc(
                        "Mixed with OS CSPRNG via HKDF-SHA512 (never weakens OS RNG, never saved to disk, wiped on Lock).",
                    ),
                    Some(
                        when(
                            move || !extra_ent.get().is_empty(),
                            move || {
                                let c = c_clr_ent.clone();
                                Button::new("Clear", move || c.clear_extra_entropy())
                                    .compact()
                                    .variant(ButtonVariant::Ghost)
                            },
                        )
                        .into_element(),
                    ),
                    input()
                        .value(move || extra_ent.get())
                        .on_change(move |v: &str| extra_ent.set(v.to_owned()))
                        .masked(true)
                        .auto_correct(false)
                        .placeholder("Optional dice rolls, hex, or hardware noise...")
                        .label("Extra user entropy")
                        .h(px(cs(34.0)))
                        .px(px(10.0))
                        .border_1()
                        .border_color(colors::border())
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .bg(colors::surface())
                        .text_size(px(fs(12.5)))
                        .text_color(colors::text()),
                ),
                quiet_stacked_row(
                    "Active OS & Forensic Hardening",
                    None,
                    None,
                    view()
                        .flex_col()
                        .gap(px(s(4.0)))
                        .child(
                            text(os_hardening::clipboard_hardening_note())
                                .text_size(px(fs(11.2)))
                                .text_color(colors::muted()),
                        )
                        .child(
                            text(os_hardening::memory_hardening_note())
                                .text_size(px(fs(11.2)))
                                .text_color(colors::muted()),
                        ),
                ),
            ],
        ))
}

/// Quiet-patterned `Hardware` settings page.
fn settings_hardware_page(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let use_gpu = ctrl.use_gpu;
    let devices = ctrl.gpu_devices;
    let target = ctrl.gpu_target;
    let duty_sig = ctrl.gpu_duty_percent;
    let c_refresh = ctrl.clone();
    let c_duty = ctrl.clone();

    view()
        .w_full()
        .flex_col()
        .gap(px(s(22.0)))
        .child(quiet_group(
            Some("Compute Hardware"),
            Some(
                Button::new("Refresh", move || c_refresh.refresh_gpus())
                    .compact()
                    .icon(IconName::Refresh)
                    .variant(ButtonVariant::Ghost)
                    .disabled(move || running.get())
                    .into_element(),
            ),
            vec![
                quiet_row(
                    "Compute Engine",
                    quiet_desc("Zero-SDK dynamic OpenCL GPU acceleration or multi-core CPU fallback."),
                    view()
                        .min_w(px(s(220.0)))
                        .max_w(percentage(1.0))
                        .child(
                            segmented()
                                .options(vec![
                                    Segment::new("OpenCL GPU"),
                                    Segment::new("Multi-Core CPU"),
                                ])
                                .selected(move || u32::from(!use_gpu.get()))
                                .disabled(move || running.get())
                                .on_change(move |&idx: &u32| use_gpu.set(idx == 0)),
                        ),
                ),
                quiet_stacked_row(
                    move || {
                        if use_gpu.get() {
                            "GPU Device Target & Thermal Duty"
                        } else {
                            "CPU Worker Threads"
                        }
                    },
                    quiet_desc(move || {
                        if use_gpu.get() {
                            "Target one GPU or all detected OpenCL GPUs, and set laptop cooling pauses between batches."
                        } else {
                            "Set thread count (0 uses all logical CPU cores)."
                        }
                    }),
                    None,
                    view()
                        .flex_col()
                        .gap(px(s(10.0)))
                        .child(when(
                            move || use_gpu.get(),
                            move || {
                                let c_duty_inner = c_duty.clone();
                                view()
                                    .flex_col()
                                    .gap(px(s(8.0)))
                                    .child(
                                        segmented()
                                            .options(move || {
                                                vec![
                                                    Segment::new("Auto (Primary)"),
                                                    Segment::new("All GPUs")
                                                        .count(devices.get().len() as u32),
                                                ]
                                            })
                                            .selected(move || {
                                                u32::from(target.get() == GpuTargetChoice::All)
                                            })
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
                                                .rounded(px(s(radius::CONTROL)))
                                                .border_curve(BorderCurve::Continuous)
                                                .border_1()
                                                .border_color(move || {
                                                    if target.get() == GpuTargetChoice::Single(idx)
                                                    {
                                                        colors::accent()
                                                    } else {
                                                        colors::border()
                                                    }
                                                })
                                                .bg(move || {
                                                    if target.get() == GpuTargetChoice::Single(idx)
                                                    {
                                                        colors::raised()
                                                    } else {
                                                        colors::surface()
                                                    }
                                                })
                                                .opacity(move || {
                                                    if running.get() { 0.5_f32 } else { 1.0 }
                                                })
                                                .role(AccessibilityRole::Button)
                                                .on_press(move || {
                                                    if !running.get_untracked() {
                                                        target.set(GpuTargetChoice::Single(idx));
                                                    }
                                                })
                                                .child(
                                                    text(summary)
                                                        .text_size(px(fs(11.5)))
                                                        .text_color(colors::text()),
                                                )
                                        },
                                    ))
                                    .child(field_label("GPU Thermal Duty Limit (Laptop Cooling)"))
                                    .child(
                                        segmented()
                                            .options(vec![
                                                Segment::new("100% Full"),
                                                Segment::new("75% Cool"),
                                                Segment::new("50% Quiet"),
                                            ])
                                            .selected(move || match duty_sig.get() {
                                                0..=62 => 2u32,
                                                63..=87 => 1u32,
                                                _ => 0u32,
                                            })
                                            .disabled(move || running.get())
                                            .on_change(move |&idx: &u32| {
                                                let pct = match idx {
                                                    1 => 75u8,
                                                    2 => 50u8,
                                                    _ => 100u8,
                                                };
                                                c_duty_inner.set_gpu_duty_percent(pct);
                                            }),
                                    )
                                    .child(
                                        text("Inserts responsive cool-down pauses between OpenCL batches while keeping Force-Stop instant.")
                                            .text_size(px(fs(10.8)))
                                            .text_color(colors::faint()),
                                    )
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
                        )),
                ),
            ],
        ))
}

/// Quiet-patterned `About` settings page (`s1dashu/quiet-md` `about_page`): centered large app
/// icon, version readout, tagline, signed Software Updates controls, and metadata rows.
fn settings_about_page(ctrl: AppController, is_undocked: bool) -> impl IntoElement {
    let c_icon = ctrl.clone();
    let c_copy_repo = ctrl.clone();
    let c_check = ctrl.clone();
    let c_channel = ctrl.clone();
    let c_auto = ctrl.clone();
    let c_body = ctrl.clone();
    let vault_enc = ctrl.vault_encrypted;
    let phase_sig = ctrl.update_phase;
    let channel_sig = ctrl.update_channel;
    let auto_check_sig = ctrl.auto_check_updates;
    let c_dock = ctrl;
    let repo_url = format!("https://github.com/{}", updater::active_release_repo());
    let repo_display = format!("github.com/{}", updater::active_release_repo());

    let phase_key = |p: &UpdatePhase| -> u8 {
        match p {
            UpdatePhase::Idle => 0,
            UpdatePhase::OfflineBuild => 1,
            UpdatePhase::Checking { .. } => 2,
            UpdatePhase::UpToDate { .. } => 3,
            UpdatePhase::Available(_) => 4,
            UpdatePhase::Downloading { .. } => 5,
            UpdatePhase::ReadyToInstall { .. } => 6,
            UpdatePhase::StagedForQuit { .. } => 7,
            UpdatePhase::Installing { .. } => 8,
            UpdatePhase::Error { .. } => 9,
        }
    };

    let update_action: Option<AnyElement> = if updater::UPDATER_COMPILED {
        Some(
            Button::new(
                move || match phase_sig.get() {
                    UpdatePhase::Checking { .. } => "Checking...",
                    UpdatePhase::Downloading { .. } => "Downloading...",
                    UpdatePhase::Installing { .. } => "Installing...",
                    _ => "Check for Updates",
                },
                move || c_check.check_for_updates(false),
            )
            .compact()
            .icon(IconName::Refresh)
            .disabled(move || phase_sig.get().is_busy())
            .variant(ButtonVariant::Secondary)
            .into_element(),
        )
    } else {
        Some(Badge::new("Offline Build").tone(Tone::Info).into_element())
    };

    let update_dynamic_body = each(
        move || vec![phase_key(&phase_sig.get())],
        |k| *k,
        move |key_sig, _| {
            let key = key_sig.get_untracked();
            let c = c_body.clone();
            match key {
                4 => {
                    // Available(info)
                    let info = match phase_sig.get_untracked() {
                        UpdatePhase::Available(i) => i,
                        _ => return view().into_element(),
                    };
                    let notes_preview = info.notes.as_deref().map(|raw| {
                        let clean = raw.trim();
                        if clean.chars().count() > 360 {
                            let truncated: String = clean.chars().take(360).collect();
                            format!("{truncated}...")
                        } else {
                            clean.to_owned()
                        }
                    });
                    let size_note = info
                        .size
                        .map(|sz| format!("Archive size: {}", updater::format_bytes(sz)))
                        .unwrap_or_else(|| "Signed release download".to_owned());
                    let ver_skip = info.version.clone();
                    let url_copy = info.url.clone();
                    let c_dl = c.clone();
                    let c_open = c.clone();
                    let c_copy = c.clone();
                    let c_skip = c;

                    let mut actions = view().flex_row().flex_wrap().items_center().gap(px(s(6.0)));
                    if info.can_install {
                        actions = actions.child(
                            Button::new("Download Update", move || {
                                c_dl.download_available_update()
                            })
                            .compact()
                            .icon(IconName::Download)
                            .variant(ButtonVariant::Primary),
                        );
                    } else {
                        actions = actions.child(
                            Button::new("Open Release Page", move || {
                                c_open.open_update_download_url()
                            })
                            .compact()
                            .icon(IconName::Download)
                            .variant(ButtonVariant::Primary),
                        );
                    }
                    actions = actions
                        .child(
                            Button::new("Copy Download URL", move || {
                                c_copy.copy_text("update URL", url_copy.clone(), false);
                            })
                            .compact()
                            .icon(IconName::Copy)
                            .variant(ButtonVariant::Secondary),
                        )
                        .child(
                            Button::new("Skip Version", move || {
                                c_skip.skip_update_version(ver_skip.clone());
                            })
                            .compact()
                            .variant(ButtonVariant::Ghost),
                        );

                    let mut card = view()
                        .w_full()
                        .flex_col()
                        .gap(px(s(8.0)))
                        .p(px(s(10.0)))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(colors::accent())
                        .bg(colors::raised())
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(s(6.0)))
                                .child(
                                    text(format!(
                                        "Ecclesia Vanity v{} ({} channel)",
                                        info.version,
                                        info.channel.label()
                                    ))
                                    .text_size(px(fs(12.5)))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors::text()),
                                )
                                .child(Badge::new("Ed25519 Signed").tone(Tone::Up)),
                        )
                        .child(
                            text(size_note)
                                .app_class("font-mono")
                                .text_size(px(fs(11.0)))
                                .text_color(colors::muted()),
                        );

                    if let Some(notes) = notes_preview
                        && !notes.is_empty()
                    {
                        card = card.child(
                            text(notes)
                                .text_size(px(fs(11.5)))
                                .text_color(colors::text()),
                        );
                    }
                    if let Some(reason) = info.cannot_install_reason {
                        card = card.child(
                            text(reason)
                                .text_size(px(fs(11.0)))
                                .text_color(colors::warn()),
                        );
                    }
                    card.child(actions).into_element()
                }
                5 => {
                    // Downloading { info, received, total }
                    let c_cancel = c;
                    let progress_sig = phase_sig;
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(s(8.0)))
                        .p(px(s(10.0)))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(colors::border())
                        .bg(colors::surface())
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(s(6.0)))
                                .child(
                                    text(move || match progress_sig.get() {
                                        UpdatePhase::Downloading {
                                            info,
                                            received,
                                            total: Some(tot),
                                        } if tot > 0 => {
                                            let pct = ((received as f64 / tot as f64) * 100.0)
                                                .clamp(0.0, 100.0);
                                            format!(
                                                "Downloading v{}: {} / {} ({pct:.0}%)",
                                                info.version,
                                                updater::format_bytes(received),
                                                updater::format_bytes(tot)
                                            )
                                        }
                                        UpdatePhase::Downloading { info, received, .. } => {
                                            format!(
                                                "Downloading v{}: {}",
                                                info.version,
                                                updater::format_bytes(received)
                                            )
                                        }
                                        _ => "Downloading update...".to_owned(),
                                    })
                                    .app_class("font-mono")
                                    .text_size(px(fs(11.5)))
                                    .text_color(colors::text()),
                                )
                                .child(
                                    Button::new("Cancel Download", move || {
                                        c_cancel.cancel_update_download();
                                    })
                                    .compact()
                                    .variant(ButtonVariant::Ghost),
                                ),
                        )
                        .child(Meter::new(move || match progress_sig.get() {
                            UpdatePhase::Downloading {
                                received,
                                total: Some(tot),
                                ..
                            } if tot > 0 => (received as f32 / tot as f32).clamp(0.02, 1.0),
                            _ => 0.15,
                        }))
                        .into_element()
                }
                6 => {
                    // ReadyToInstall
                    let version = match phase_sig.get_untracked() {
                        UpdatePhase::ReadyToInstall { info, .. } => info.version,
                        _ => String::new(),
                    };
                    let c_now = c.clone();
                    let c_quit = c;
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(s(8.0)))
                        .p(px(s(10.0)))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(colors::accent())
                        .bg(colors::raised())
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(s(6.0)))
                                .child(
                                    text(format!("Update v{version} verified and ready"))
                                        .text_size(px(fs(12.5)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::text()),
                                )
                                .child(Badge::new("SHA-256 Verified").tone(Tone::Up)),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(s(6.0)))
                                .child(
                                    Button::new("Install & Relaunch", move || {
                                        c_now.install_update_and_relaunch();
                                    })
                                    .compact()
                                    .icon(IconName::Check)
                                    .variant(ButtonVariant::Primary),
                                )
                                .child(
                                    Button::new("Install on Quit", move || {
                                        c_quit.stage_update_on_quit();
                                    })
                                    .compact()
                                    .variant(ButtonVariant::Secondary),
                                ),
                        )
                        .into_element()
                }
                7 => {
                    // StagedForQuit
                    let version = match phase_sig.get_untracked() {
                        UpdatePhase::StagedForQuit { info } => info.version,
                        _ => String::new(),
                    };
                    let c_now = c;
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(s(8.0)))
                        .p(px(s(10.0)))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(colors::accent())
                        .bg(colors::raised())
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(s(6.0)))
                                .child(
                                    text(format!(
                                        "Update v{version} staged - applies automatically when you quit"
                                    ))
                                    .text_size(px(fs(12.0)))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors::text()),
                                )
                                .child(Badge::new("Staged").tone(Tone::Info)),
                        )
                        .child(
                            Button::new("Restart Now", move || {
                                c_now.install_update_and_relaunch();
                            })
                            .compact()
                            .icon(IconName::Refresh)
                            .variant(ButtonVariant::Primary),
                        )
                        .into_element()
                }
                9 => {
                    // Error
                    let message = match phase_sig.get_untracked() {
                        UpdatePhase::Error { message } => message,
                        _ => "Update error".to_owned(),
                    };
                    let c_retry = c;
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(s(6.0)))
                        .p(px(s(10.0)))
                        .rounded(px(s(radius::CONTROL)))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(colors::danger())
                        .bg(colors::surface())
                        .child(
                            text(message)
                                .text_size(px(fs(11.5)))
                                .text_color(colors::danger()),
                        )
                        .child(
                            view().flex_row().child(
                                Button::new("Retry Check", move || {
                                    c_retry.check_for_updates(false);
                                })
                                .compact()
                                .icon(IconName::Refresh)
                                .variant(ButtonVariant::Secondary),
                            ),
                        )
                        .into_element()
                }
                _ => view().into_element(),
            }
        },
    );

    let mut update_rows = vec![quiet_stacked_row(
        "Signed Release Updates",
        quiet_desc(move || {
            match phase_sig.get() {
            UpdatePhase::OfflineBuild => {
                "Compiled with --no-default-features (strict zero-network air-gapped build)."
                    .to_owned()
            }
            UpdatePhase::Idle => {
                "Manual checks only by default (zero background network calls). Manifests require an Ed25519 signature."
                    .to_owned()
            }
            UpdatePhase::Checking { channel } => format!(
                "Checking {} ({} channel) and verifying Ed25519 signature...",
                updater::active_release_repo(),
                channel.label()
            ),
            UpdatePhase::UpToDate {
                channel,
                checked_at,
            } => format!(
                "Up to date on v{} ({} channel verified at {checked_at}).",
                ecclesia_vanity_core::APP_VERSION,
                channel.label()
            ),
            UpdatePhase::Available(info) => format!(
                "Verified update v{} is available from the {} channel.",
                info.version,
                info.channel.label()
            ),
            UpdatePhase::Downloading { info, .. } => format!(
                "Downloading and SHA-256 verifying v{}...",
                info.version
            ),
            UpdatePhase::ReadyToInstall { info, .. } => format!(
                "Update v{} passed Ed25519 and SHA-256 verification.",
                info.version
            ),
            UpdatePhase::StagedForQuit { info } => format!(
                "Update v{} is staged to swap in automatically on exit.",
                info.version
            ),
            UpdatePhase::Installing { version } => {
                format!("Applying verified update v{version}...")
            }
            UpdatePhase::Error { .. } => {
                "Last update check did not complete; installed app was not modified.".to_owned()
            }
        }
        }),
        update_action,
        update_dynamic_body,
    )];

    if updater::UPDATER_COMPILED {
        update_rows.push(quiet_row(
            "Update Channel",
            quiet_desc(move || channel_sig.get().summary().to_owned()),
            view().w(px(s(164.0))).child(
                segmented()
                    .options(vec![Segment::new("Stable"), Segment::new("Beta")])
                    .selected(move || u32::from(channel_sig.get() == UpdateChannel::Beta))
                    .on_change(move |&idx: &u32| {
                        c_channel.set_update_channel(if idx == 1 {
                            UpdateChannel::Beta
                        } else {
                            UpdateChannel::Stable
                        });
                    }),
            ),
        ));
        update_rows.push(quiet_row(
            "Check for updates on startup",
            quiet_desc(
                "Off by default for strict zero-network operation. Never downloads automatically without your confirmation.",
            ),
            toggle()
                .value(move || auto_check_sig.get())
                .label(Some(SharedString::from("Check for updates on startup")))
                .on_change(move |&v: &bool| c_auto.set_auto_check_updates(v)),
        ));
    }

    let mut rows = vec![
        quiet_row(
            "Project Page",
            quiet_desc(repo_display),
            Button::new("Copy URL", move || {
                c_copy_repo.copy_text("project URL", repo_url.clone(), false);
            })
            .compact()
            .icon(IconName::Copy)
            .variant(ButtonVariant::Secondary),
        ),
        quiet_row(
            "Vault Cryptography",
            quiet_desc(
                "Argon2id (64 MiB, t=3, p=4) + AES-256-GCM AEAD (~128-bit post-quantum security).",
            ),
            Badge::new(move || {
                if vault_enc.get() {
                    "Encrypted"
                } else {
                    "Ready"
                }
            })
            .tone(move || {
                if vault_enc.get() {
                    Tone::Up
                } else {
                    Tone::Info
                }
            }),
        ),
    ];

    if os().is_desktop() {
        rows.push(quiet_row(
            "Settings Presentation",
            quiet_desc(if is_undocked {
                "Currently popped out in a standalone OS window."
            } else {
                "Currently docked as a side panel inside the main window."
            }),
            settings_dock_toggle_button(c_dock, is_undocked),
        ));
    }

    view()
        .w_full()
        .flex_col()
        .gap(px(s(22.0)))
        .child(
            view()
                .w_full()
                .pt(px(s(14.0)))
                .pb(px(s(4.0)))
                .flex_col()
                .items_center()
                .gap(px(s(8.0)))
                .child(
                    view()
                        .w(px(s(76.0)))
                        .h(px(s(76.0)))
                        .rounded(px(s(18.0)))
                        .border_curve(BorderCurve::Continuous)
                        .overflow_hidden()
                        .child(
                            image(move || {
                                c_icon
                                    .app_icon
                                    .get()
                                    .data_uri(c_icon.effective_icon_dark())
                            })
                            .w(px(s(76.0)))
                            .h(px(s(76.0)))
                            .object_fit(ResizeMode::Contain),
                        ),
                )
                .child(
                    text("Ecclesia Vanity")
                        .text_size(px(fs(20.0)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::text()),
                )
                .child(
                    text(format!("Version {}", ecclesia_vanity_core::FULL_VERSION))
                        .app_class("font-mono")
                        .text_size(px(fs(12.0)))
                        .text_color(colors::muted()),
                )
                .child(
                    text("Offline-first, GPU-accelerated Ethereum vanity address and CREATE2 salt generator.")
                        .text_size(px(fs(12.5)))
                        .text_color(colors::muted()),
                ),
        )
        .child(quiet_group(Some("Software Updates"), None, update_rows))
        .child(quiet_group(Some("Application"), None, rows))
}

/// Shared Quiet-patterned two-pane Settings shell used identically by both the standalone
/// popped-out Settings window (`is_undocked = true`) and the in-window docked panel
/// (`is_undocked = false`). Automatically switches from the two-pane left navigation rail to a
/// compact top-pill navigation header on non-desktop platforms or narrow viewports (`< 680pt`).
fn settings_layout_shell(ctrl: AppController, is_undocked: bool) -> impl IntoElement {
    let tab_sig = ctrl.settings_tab;
    let desktop_os = os().is_desktop();
    let shell_w_sig = signal(0.0_f32);
    let compact_nav = computed(move || !desktop_os || effective_viewport_w(shell_w_sig) < s(680.0));

    let track_shell_w = move |b: &Bounds<Points>| {
        let w = b.size.width.0;
        if w > 0.0 && (w - shell_w_sig.get_untracked()).abs() >= 1.0 {
            shell_w_sig.set(w);
        }
    };

    let build_content_pane = move |ctrl_in: AppController, compact_mode: bool| {
        let c_dock_hdr = ctrl_in.clone();
        let c_body = ctrl_in;

        let mut pane = view()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .h_full()
            .flex_col()
            .bg(colors::background());

        if is_undocked && !compact_mode {
            // Quiet's minimal draggable top bar over the content pane; reserves space for native OS
            // caption controls (`-`, `[]`, `x`) plus the dedicated 2 cm drag buffer.
            pane = pane.child(
                view()
                    .h(px(36.0))
                    .flex_shrink_0()
                    .w_full()
                    .pr(move || px(desktop::current_window().title_bar().right.0))
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .window_drag(true)
                    .child(fixed_drag_buffer()),
            );
        }

        pane.child(view().flex_1().min_h(px(0.0)).flex_col().child(each(
            move || vec![tab_sig.get()],
            |tab| *tab,
            move |active_tab_sig, _| {
                let active_tab = active_tab_sig.get_untracked();
                let slot = ScrollSlot::for_settings_tab(active_tab);
                let page_body: AnyElement = match active_tab {
                    SettingsTab::LayoutAndTheme => {
                        settings_layout_and_theme_page(c_body.clone()).into_element()
                    }
                    SettingsTab::Animations => {
                        settings_animations_page(c_body.clone()).into_element()
                    }
                    SettingsTab::Privacy => settings_privacy_page(c_body.clone()).into_element(),
                    SettingsTab::Hardware => settings_hardware_page(c_body.clone()).into_element(),
                    SettingsTab::About => {
                        settings_about_page(c_body.clone(), is_undocked).into_element()
                    }
                };

                let mut page_header = view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap(px(s(12.0)))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .px(px(s(4.0)))
                            .flex_col()
                            .gap(px(s(3.0)))
                            .child(
                                text(active_tab.label())
                                    .text_size(px(fs(21.0)))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors::text()),
                            )
                            .child(
                                text(active_tab.subtitle())
                                    .text_size(px(fs(12.0)))
                                    .text_color(colors::muted()),
                            ),
                    );
                if desktop_os {
                    page_header = page_header.child(
                        view()
                            .flex_shrink_0()
                            .pt(px(s(2.0)))
                            .child(settings_dock_toggle_button(c_dock_hdr.clone(), is_undocked)),
                    );
                }

                let h_pad = if compact_mode {
                    s(14.0)
                } else if is_undocked {
                    s(28.0)
                } else {
                    s(20.0)
                };
                let t_pad = if is_undocked && !compact_mode {
                    s(8.0)
                } else {
                    s(16.0)
                };
                let centered = view()
                    .w_full()
                    .items_center()
                    .px(px(h_pad))
                    .pt(px(t_pad))
                    .pb(px(s(56.0)))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(s(640.0)))
                            .flex_col()
                            .gap(px(s(22.0)))
                            .child(page_header)
                            .child(page_body),
                    );

                preserved_scroll(c_body.clone(), slot).child(centered)
            },
        )))
    };

    let c_compact = ctrl.clone();
    let c_wide = ctrl;

    view()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .h_full()
        .flex_col()
        .bg(colors::background())
        .on_layout(track_shell_w)
        .child(when(
            move || compact_nav.get(),
            move || {
                let c_close_mobile = c_compact.clone();
                let mut mobile_pills = view().flex_row().items_center().gap(px(s(6.0)));
                for tab in SettingsTab::ALL {
                    let icon_glyph = settings_tab_icon(tab);
                    mobile_pills = mobile_pills.child(
                        press()
                            .role(super::controls::PressRole::Tab)
                            .label(Some(SharedString::from(tab.label())))
                            .on_press(move || tab_sig.set(tab))
                            .child(
                                view()
                                    .h(px(cs(38.0)))
                                    .px(px(s(11.0)))
                                    .rounded(px(s(10.0)))
                                    .border_curve(BorderCurve::Continuous)
                                    .border_1()
                                    .border_color(move || {
                                        if tab_sig.get() == tab {
                                            colors::accent()
                                        } else {
                                            colors::border()
                                        }
                                    })
                                    .bg(move || {
                                        if tab_sig.get() == tab {
                                            colors::raised()
                                        } else {
                                            colors::surface()
                                        }
                                    })
                                    .accessibility_state(move || AccessibilityState {
                                        selected: tab_sig.get() == tab,
                                        ..AccessibilityState::default()
                                    })
                                    .flex_row()
                                    .items_center()
                                    .gap(px(s(6.0)))
                                    .child(icon().name(icon_glyph).size(s(14.0)).tint(move || {
                                        Tint::from(if tab_sig.get() == tab {
                                            colors::accent()
                                        } else {
                                            colors::muted()
                                        })
                                    }))
                                    .child(
                                        text(tab.label())
                                            .number_of_lines(1)
                                            .text_size(px(fs(12.0)))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || {
                                                if tab_sig.get() == tab {
                                                    colors::text()
                                                } else {
                                                    colors::muted()
                                                }
                                            }),
                                    ),
                            ),
                    );
                }

                let top_row = if is_undocked {
                    view()
                        .h(px(36.0))
                        .pl(move || px(desktop::current_window().title_bar().left.0.max(12.0)))
                        .pr(move || px(desktop::current_window().title_bar().right.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .window_drag(true)
                        .child(
                            view()
                                .window_drag(false)
                                .flex_row()
                                .items_center()
                                .gap(px(s(10.0)))
                                .child(compact_icon_button(
                                    IconName::ArrowLeft,
                                    colors::text(),
                                    false,
                                    false,
                                    "Close settings",
                                    move || c_close_mobile.close_settings(),
                                ))
                                .child(
                                    text("Settings")
                                        .text_size(px(fs(15.0)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::text()),
                                ),
                        )
                        .child(fixed_drag_buffer())
                } else {
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(s(10.0)))
                                .child(compact_icon_button(
                                    IconName::ArrowLeft,
                                    colors::text(),
                                    false,
                                    false,
                                    "Close settings",
                                    move || c_close_mobile.close_settings(),
                                ))
                                .child(
                                    text("Settings")
                                        .text_size(px(fs(16.0)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors::text()),
                                ),
                        )
                        .child(Badge::new(ecclesia_vanity_core::FULL_VERSION).tone(Tone::Info))
                };

                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .h_full()
                    .flex_col()
                    .bg(colors::background())
                    .child(
                        view()
                            .flex_shrink_0()
                            .px(px(if is_undocked { 0.0 } else { s(14.0) }))
                            .py(px(if is_undocked { 0.0 } else { s(10.0) }))
                            .border_b_1()
                            .border_b_color(colors::border())
                            .bg(colors::surface())
                            .flex_col()
                            .gap(px(s(8.0)))
                            .child(top_row)
                            .child(
                                view()
                                    .px(px(if is_undocked { s(12.0) } else { 0.0 }))
                                    .pb(px(if is_undocked { s(8.0) } else { 0.0 }))
                                    .child(scroll().horizontal().child(mobile_pills)),
                            ),
                    )
                    .child(build_content_pane(c_compact.clone(), true))
            },
        ))
        .child(when(
            move || !compact_nav.get(),
            move || {
                let c_close = c_wide.clone();
                let sidebar_w = if is_undocked { s(212.0) } else { s(188.0) };

                let mut nav_list = view().w_full().flex_col().gap(px(s(2.0)));
                for tab in SettingsTab::ALL {
                    nav_list = nav_list.child(quiet_settings_nav_row(c_wide.clone(), tab));
                }

                let sidebar_top_bar = if is_undocked {
                    view()
                        .h(px(38.0))
                        .pl(move || px(desktop::current_window().title_bar().left.0.max(12.0)))
                        .pr(px(12.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .window_drag(true)
                        .child(
                            view()
                                .window_drag(false)
                                .tooltip(styled_tooltip(
                                    "Back / Close",
                                    "Close the Settings window (Esc)",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::ArrowLeft,
                                    colors::text(),
                                    false,
                                    false,
                                    "Close settings",
                                    move || c_close.close_settings(),
                                )),
                        )
                } else {
                    view()
                        .h(px(cs(44.0)))
                        .px(px(s(12.0)))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            view()
                                .tooltip(styled_tooltip(
                                    "Back / Close",
                                    "Close Settings (Esc)",
                                    None,
                                ))
                                .child(compact_icon_button(
                                    IconName::ArrowLeft,
                                    colors::text(),
                                    false,
                                    false,
                                    "Close settings",
                                    move || c_close.close_settings(),
                                )),
                        )
                };

                let sidebar = view()
                    .w(px(sidebar_w))
                    .flex_shrink_0()
                    .h_full()
                    .flex_col()
                    .bg(colors::background())
                    .border_r_1()
                    .border_r_color(colors::border())
                    .child(sidebar_top_bar)
                    .child(
                        view()
                            .flex_1()
                            .min_h(px(0.0))
                            .px(px(s(12.0)))
                            .pt(px(s(4.0)))
                            .flex_col()
                            .gap(px(s(2.0)))
                            .child(
                                view()
                                    .h(px(cs(30.0)))
                                    .px(px(s(8.0)))
                                    .flex_row()
                                    .items_center()
                                    .child(
                                        text("Settings")
                                            .text_size(px(fs(12.5)))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors::muted()),
                                    ),
                            )
                            .child(nav_list),
                    )
                    .child(
                        view()
                            .px(px(s(14.0)))
                            .py(px(s(10.0)))
                            .border_t_1()
                            .border_t_color(colors::line())
                            .flex_col()
                            .gap(px(s(2.0)))
                            .child(
                                text(ecclesia_vanity_core::FULL_VERSION)
                                    .app_class("font-mono")
                                    .text_size(px(fs(10.5)))
                                    .text_color(colors::faint()),
                            )
                            .child(
                                text(if is_undocked {
                                    "Standalone window"
                                } else {
                                    "Docked panel"
                                })
                                .text_size(px(fs(10.5)))
                                .text_color(colors::faint()),
                            ),
                    );

                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .h_full()
                    .flex_row()
                    .bg(colors::background())
                    .child(sidebar)
                    .child(build_content_pane(c_wide.clone(), false))
            },
        ))
}

/// Docked right-side Quiet-patterned Settings panel mounted below the merged titlebar when the
/// user chooses Docked mode (or on non-desktop platforms). Clicking Undock immediately pops the
/// panel out into its own standalone desktop window.
fn settings_drawer_overlay(ctrl: AppController) -> impl IntoElement {
    let c_scrim = ctrl.clone();

    let scrim_bg = AdaptiveColor {
        light: rgb_a(0x0f172a, 0.20).to_hsla(),
        dark: rgb_a(0x020617, 0.50).to_hsla(),
    };

    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .flex_row()
        .child(
            // Translucent click-outside backdrop
            view()
                .flex_1()
                .h_full()
                .bg(scrim_bg)
                .on_press(move || c_scrim.close_settings()),
        )
        .child(
            // Docked Quiet two-pane Settings panel
            view()
                .w(px(s(780.0)))
                .max_w(percentage(0.95))
                .h_full()
                .flex_col()
                .border_l_1()
                .border_l_color(colors::border())
                .bg(colors::background())
                .child(settings_layout_shell(ctrl, false)),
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
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .p(px(10.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .max_w(percentage(1.0))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        view()
                            .w(px(326.0))
                            .max_w(percentage(1.0))
                            .h(px(108.0))
                            .rounded(px(s(radius::INSET)))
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
                            .flex_1()
                            .min_w(px(180.0))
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
                                            .text_size(px(fs(13.0)))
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
                                .text_size(px(fs(12.0)))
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
                                                    .text_size(px(fs(10.5)))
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
                                                    .text_size(px(fs(10.5)))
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
                                                    .text_size(px(fs(10.5)))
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

fn results_workspace(ctrl: AppController, show_tabs: Memo<bool>) -> impl IntoElement {
    let tab = ctrl.active_tab;
    let reveal = ctrl.reveal_secrets;
    let running = ctrl.running;
    let live_runs = ctrl.live_runs;
    let vault_total = ctrl.vault_total;
    let vault_rows = ctrl.vault_rows;
    let vault_search = ctrl.vault_search;
    let vault_enc = ctrl.vault_encrypted;
    let vault_unl = ctrl.vault_unlocked;
    let vault_pw = ctrl.vault_pass_input;
    let export_pw = ctrl.export_pass_input;
    let confirm_clear = ctrl.confirm_clear_vault;
    let confirm_clear_live = ctrl.confirm_clear_live;
    let confirm_close_unsaved = ctrl.confirm_close_unsaved;
    let pending_plaintext_restore = ctrl.pending_plaintext_restore_path;
    let vault_corrupted_warn = ctrl.vault_corrupted_warning;
    let status = ctrl.status_message;
    let error = ctrl.error_message;
    let clip_countdown = ctrl.clipboard_countdown;
    let shield_sig = ctrl.prevent_screen_capture;
    let shield_sup = ctrl.shield_supported;
    let shield_be = ctrl.shield_best_effort;

    let c_count = ctrl.clone();
    let c_tab = ctrl.clone();
    let c_reveal = ctrl.clone();
    let c_save_live = ctrl.clone();
    let c_unsaved_chk = ctrl.clone();
    let c_csv = ctrl.clone();
    let c_json = ctrl.clone();
    let c_backup = ctrl.clone();
    let c_restore = ctrl.clone();
    let c_clear_req = ctrl.clone();
    let c_clear_ok = ctrl.clone();
    let c_clear_cancel = ctrl.clone();
    let c_close_save = ctrl.clone();
    let c_close_discard = ctrl.clone();
    let c_close_stay = ctrl.clone();
    let c_close_cnt = ctrl.clone();
    let c_pt_ok = ctrl.clone();
    let c_pt_cancel = ctrl.clone();
    let c_shred_req = ctrl.clone();
    let c_shred_ok = ctrl.clone();
    let c_shred_cancel = ctrl.clone();
    let c_unlock_inline = ctrl.clone();
    let c_banner = ctrl.clone();
    let c_live_row = ctrl.clone();
    let c_vault_row = ctrl.clone();
    let c_inspector = ctrl.clone();

    let left_toolbar = view()
        .min_w(px(0.0))
        .max_w(percentage(1.0))
        .flex_row()
        .items_center()
        .child(when(
            move || show_tabs.get(),
            move || {
                let c_cnt = c_count.clone();
                let c_t = c_tab.clone();
                view().w(px(cs(372.0))).max_w(percentage(1.0)).child(
                    segmented()
                        .options(move || {
                            vec![
                                Segment::new("Live Matches").count(c_cnt.live_match_count() as u32),
                                Segment::new("SQLite Vault").count(vault_total.get() as u32),
                                Segment::new("Inspector"),
                            ]
                        })
                        .selected(move || match tab.get() {
                            ResultsTab::LiveMatches => 0u32,
                            ResultsTab::Vault => 1u32,
                            ResultsTab::Inspector => 2u32,
                        })
                        .on_change(move |&idx: &u32| match idx {
                            1 => {
                                tab.set(ResultsTab::Vault);
                                c_t.refresh_vault();
                            }
                            2 => {
                                tab.set(ResultsTab::Inspector);
                            }
                            _ => {
                                tab.set(ResultsTab::LiveMatches);
                            }
                        }),
                )
            },
        ))
        .child(when(
            move || !show_tabs.get(),
            move || {
                view().flex_row().items_center().gap_2().child(
                    text(move || match tab.get() {
                        ResultsTab::LiveMatches => "Live Matches",
                        ResultsTab::Vault => "SQLite Vault",
                        ResultsTab::Inspector => "Offline Inspector",
                    })
                    .text_size(px(fs(13.0)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors::text()),
                )
            },
        ));

    view()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .flex_col()
        .bg(colors::background())
        .child(
            // Tactile Toolbar
            view()
                .flex_col()
                .gap_2()
                .px_4()
                .py(px(9.0))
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
                        .child(left_toolbar)
                        .child(
                            view()
                                .min_w(px(0.0))
                                .max_w(percentage(1.0))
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
                                .child(when(
                                    move || {
                                        tab.get() == ResultsTab::LiveMatches
                                            && c_unsaved_chk.unsaved_live_match_count_tracked() > 0
                                    },
                                    move || {
                                        let c = c_save_live.clone();
                                        Button::new("Save Live to Vault", move || {
                                            let _ = c.save_live_matches_to_vault();
                                        })
                                        .compact()
                                        .icon(IconName::Vault)
                                        .variant(ButtonVariant::Accent)
                                    },
                                ))
                                .child(
                                    Button::new(
                                        move || {
                                            if tab.get() == ResultsTab::LiveMatches {
                                                "Backup Live"
                                            } else {
                                                "Encrypted Backup"
                                            }
                                        },
                                        move || {
                                            if tab.get_untracked() == ResultsTab::LiveMatches {
                                                c_backup.export_live_encrypted_backup();
                                            } else {
                                                c_backup.export_encrypted_backup();
                                            }
                                        },
                                    )
                                    .compact()
                                    .icon(IconName::Lock)
                                    .variant(ButtonVariant::Secondary),
                                )
                                .child(
                                    Button::new("Restore Backup", move || {
                                        c_restore.restore_encrypted_backup();
                                    })
                                    .compact()
                                    .icon(IconName::Folder)
                                    .variant(ButtonVariant::Secondary),
                                )
                                .child(
                                    Button::new(
                                        move || {
                                            if tab.get() == ResultsTab::LiveMatches {
                                                "Export Live CSV"
                                            } else {
                                                "Export CSV"
                                            }
                                        },
                                        move || {
                                            if tab.get_untracked() == ResultsTab::LiveMatches {
                                                c_csv.export_live_matches(false);
                                            } else {
                                                c_csv.export_vault(false);
                                            }
                                        },
                                    )
                                    .compact()
                                    .icon(IconName::Download),
                                )
                                .child(
                                    Button::new(
                                        move || {
                                            if tab.get() == ResultsTab::LiveMatches {
                                                "Export Live JSON"
                                            } else {
                                                "Export JSON"
                                            }
                                        },
                                        move || {
                                            if tab.get_untracked() == ResultsTab::LiveMatches {
                                                c_json.export_live_matches(true);
                                            } else {
                                                c_json.export_vault(true);
                                            }
                                        },
                                    )
                                    .compact()
                                    .icon(IconName::Download),
                                )
                                .child(when(
                                    move || {
                                        tab.get() == ResultsTab::LiveMatches
                                            && !confirm_clear_live.get()
                                    },
                                    move || {
                                        let c = c_clear_req.clone();
                                        Button::new("Clear Live", move || {
                                            c.request_clear_live_matches();
                                        })
                                        .compact()
                                        .icon(IconName::Trash)
                                        .variant(ButtonVariant::Ghost)
                                    },
                                ))
                                .child(when(
                                    move || {
                                        tab.get() == ResultsTab::LiveMatches
                                            && confirm_clear_live.get()
                                    },
                                    move || {
                                        let c_ok = c_clear_ok.clone();
                                        let c_no = c_clear_cancel.clone();
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                Button::new("Confirm Discard Live", move || {
                                                    c_ok.clear_live_matches();
                                                })
                                                .compact()
                                                .icon(IconName::Trash)
                                                .variant(ButtonVariant::Danger),
                                            )
                                            .child(
                                                Button::new("Cancel", move || {
                                                    c_no.cancel_clear_live();
                                                })
                                                .compact()
                                                .variant(ButtonVariant::Ghost),
                                            )
                                    },
                                ))
                                .child(when(
                                    move || tab.get() == ResultsTab::Vault && !confirm_clear.get(),
                                    move || {
                                        let c = c_shred_req.clone();
                                        Button::new("Clear Vault", move || c.request_clear_vault())
                                            .compact()
                                            .icon(IconName::Trash)
                                            .variant(ButtonVariant::Ghost)
                                            .disabled(move || vault_total.get() == 0)
                                    },
                                ))
                                .child(when(
                                    move || tab.get() == ResultsTab::Vault && confirm_clear.get(),
                                    move || {
                                        let c_ok = c_shred_ok.clone();
                                        let c_no = c_shred_cancel.clone();
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                Button::new("Confirm Shred Vault", move || {
                                                    c_ok.confirm_clear_vault_now();
                                                })
                                                .compact()
                                                .icon(IconName::Trash)
                                                .variant(ButtonVariant::Danger),
                                            )
                                            .child(
                                                Button::new("Cancel", move || {
                                                    c_no.cancel_clear_vault();
                                                })
                                                .compact()
                                                .variant(ButtonVariant::Ghost),
                                            )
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
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(move || status.get())
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(fs(12.0)))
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
                            .text_size(px(fs(12.0)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors::danger())
                    },
                ))
                .child(when(
                    move || vault_corrupted_warn.get().is_some(),
                    move || {
                        text(move || vault_corrupted_warn.get().unwrap_or_default())
                            .text_size(px(fs(12.0)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors::warn())
                    },
                ))
                .child(when(
                    move || confirm_close_unsaved.get(),
                    move || {
                        let c_s = c_close_save.clone();
                        let c_d = c_close_discard.clone();
                        let c_stay = c_close_stay.clone();
                        let c_cnt = c_close_cnt.clone();
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .p(px(8.0))
                            .rounded(px(s(radius::CONTROL)))
                            .border_1()
                            .border_color(colors::danger())
                            .bg(colors::surface())
                            .child(
                                text(move || {
                                    format!(
                                        "{} unsaved Memory-Only match(es) will be permanently lost if you close now.",
                                        c_cnt.unsaved_live_match_count_tracked()
                                    )
                                })
                                .flex_1()
                                .min_w(px(180.0))
                                .text_size(px(fs(12.0)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors::danger()),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        Button::new("Save to Vault & Close", move || {
                                            if c_s.save_live_matches_to_vault().is_ok() {
                                                c_s.prepare_clean_shutdown();
                                                nsh_core::element::desktop::main_window().close();
                                            }
                                        })
                                        .compact()
                                        .icon(IconName::Vault)
                                        .variant(ButtonVariant::Accent),
                                    )
                                    .child(
                                        Button::new("Discard & Close", move || {
                                            c_d.prepare_clean_shutdown();
                                            nsh_core::element::desktop::main_window().close();
                                        })
                                        .compact()
                                        .icon(IconName::Trash)
                                        .variant(ButtonVariant::Danger),
                                    )
                                    .child(
                                        Button::new("Stay Open", move || {
                                            c_stay.cancel_close_unsaved();
                                        })
                                        .compact()
                                        .variant(ButtonVariant::Ghost),
                                    ),
                            )
                    },
                ))
                .child(when(
                    move || pending_plaintext_restore.get().is_some(),
                    move || {
                        let c_ok = c_pt_ok.clone();
                        let c_no = c_pt_cancel.clone();
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .p(px(8.0))
                            .rounded(px(s(radius::CONTROL)))
                            .border_1()
                            .border_color(colors::warn())
                            .bg(colors::surface())
                            .child(
                                text("Warning: Local vault is unencrypted. Restoring this encrypted backup will store private keys in plaintext on disk. Encrypt the vault first, or confirm plaintext restore.")
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .text_size(px(fs(12.0)))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors::warn()),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        Button::new("Confirm Plaintext Restore", move || {
                                            c_ok.confirm_plaintext_restore_now();
                                        })
                                        .compact()
                                        .variant(ButtonVariant::Danger),
                                    )
                                    .child(
                                        Button::new("Cancel", move || {
                                            c_no.cancel_plaintext_restore();
                                        })
                                        .compact()
                                        .variant(ButtonVariant::Ghost),
                                    ),
                            )
                    },
                )),
        )
        .child(when(
            move || tab.get() == ResultsTab::Vault || tab.get() == ResultsTab::LiveMatches,
            {
                let c_vault_q = ctrl.clone();
                move || {
                    let c = c_vault_q.clone();
                    view()
                        .px_4()
                        .py_2()
                        .border_b_1()
                        .border_b_color(colors::line())
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(when(
                            move || tab.get() == ResultsTab::Vault,
                            move || {
                                let c_inner = c.clone();
                                view().flex_1().min_w(px(180.0)).max_w(percentage(1.0)).child(
                                    input()
                                        .value(move || vault_search.get())
                                        .on_change(move |v: &str| {
                                            vault_search.set(v.to_owned());
                                            c_inner.refresh_vault();
                                        })
                                        .placeholder(
                                            "Filter vault by address, passphrase, or HD path...",
                                        )
                                        .h(px(cs(34.0)))
                                        .px(px(12.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                )
                            },
                        ))
                        .child(
                            view()
                                .w(px(260.0))
                                .max_w(percentage(1.0))
                                .tooltip(styled_tooltip(
                                    "Encrypted Export Password",
                                    "RAM-only password (>= 8 chars) used by Encrypted Backup (AES-256-GCM) and per-card Web3 Keystore V3 export; cleared immediately after export",
                                    None,
                                ))
                                .child(
                                    input()
                                        .value(move || export_pw.get())
                                        .on_change(move |v: &str| export_pw.set(v.to_owned()))
                                        .masked(true)
                                        .auto_correct(false)
                                        .placeholder("Export password (>= 8 chars)...")
                                        .label("Export encryption password")
                                        .h(px(cs(34.0)))
                                        .px(px(10.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                ),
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
                                move || {
                                    empty_state(
                                        IconName::Shield,
                                        "No live matches yet",
                                        move || {
                                            if shield_sup.get() && shield_sig.get() && !shield_be.get() {
                                                "Privacy Shield is active for standard Windows captures. Configure your vanity filter on the left and press Start Search."
                                            } else if shield_sup.get() && shield_sig.get() && shield_be.get() {
                                                "Privacy Shield is best-effort on macOS (ScreenCaptureKit can bypass). Keep secrets masked while sharing your screen."
                                            } else {
                                                "Configure your vanity filter on the left and press Start Search. Keep secrets masked when screen-sharing or recording."
                                            }
                                        },
                                    )
                                },
                            ))
                            .child(when(
                                move || !live_runs.get().is_empty(),
                                move || {
                                    let c_inner = c.clone();
                                    preserved_scroll(c_inner.clone(), ScrollSlot::LiveMatches)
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
                                                    .rounded(px(s(radius::CARD)))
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
                                                                    .min_w(px(0.0))
                                                                    .max_w(percentage(1.0))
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
                                                                    .min_w(px(0.0))
                                                                    .max_w(percentage(1.0))
                                                                    .flex_row()
                                                                    .flex_wrap()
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
                                                                        .text_size(px(fs(11.5)))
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
                                                                        .text_size(px(fs(11.0)))
                                                                        .text_color(colors::faint())
                                                                        .tabular_nums(),
                                                                    )
                                                                    .child({
                                                                        let c_reuse =
                                                                            c_cards.clone();
                                                                        Button::new(
                                                                            "Reuse",
                                                                            move || {
                                                                                c_reuse
                                                                                    .reuse_run_group(
                                                                                        run_id,
                                                                                    );
                                                                            },
                                                                        )
                                                                        .compact()
                                                                        .icon(IconName::Refresh)
                                                                        .variant(
                                                                            ButtonVariant::Ghost,
                                                                        )
                                                                        .disabled(move || {
                                                                            running.get()
                                                                        })
                                                                    }),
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
                                                            .text_size(px(fs(12.0)))
                                                            .text_color(colors::muted())
                                                        },
                                                    ))
                                                    .child({
                                                        let c_more_cards = c_cards.clone();
                                                        let c_all_cards = c_cards.clone();
                                                        view()
                                                            .flex_col()
                                                            .gap_2()
                                                            .child(each(
                                                                move || {
                                                                    let g = group_sig.get();
                                                                    let cap =
                                                                        g.visible_limit.max(50);
                                                                    g.entries
                                                                        .into_iter()
                                                                        .take(cap)
                                                                        .collect::<Vec<_>>()
                                                                },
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
                                                            ))
                                                            .child(when(
                                                                move || {
                                                                    let g = group_sig.get();
                                                                    g.entries.len()
                                                                        > g.visible_limit.max(50)
                                                                },
                                                                move || {
                                                                    let c_m = c_more_cards.clone();
                                                                    let c_a = c_all_cards.clone();
                                                                    view()
                                                                        .flex_row()
                                                                        .flex_wrap()
                                                                        .items_center()
                                                                        .justify_between()
                                                                        .gap_2()
                                                                        .px(px(6.0))
                                                                        .py(px(6.0))
                                                                        .child(
                                                                            text(move || {
                                                                                let g = group_sig
                                                                                    .get();
                                                                                let shown = g
                                                                                    .visible_limit
                                                                                    .max(50)
                                                                                    .min(
                                                                                        g.entries
                                                                                            .len(),
                                                                                    );
                                                                                format!(
                                                                                    "Showing {shown} of {} matches in Run #{run_id} (all {} included in Save / Export)",
                                                                                    g.entries.len(),
                                                                                    g.entries.len(),
                                                                                )
                                                                            })
                                                                            .text_size(px(fs(11.5)))
                                                                            .text_color(
                                                                                colors::muted(),
                                                                            ),
                                                                        )
                                                                        .child(
                                                                            view()
                                                                                .flex_row()
                                                                                .items_center()
                                                                                .gap(px(6.0))
                                                                                .child(
                                                                                    Button::new(
                                                                                        "Show More (+50)",
                                                                                        move || {
                                                                                            c_m.show_more_live_run(run_id);
                                                                                        },
                                                                                    )
                                                                                    .compact()
                                                                                    .variant(ButtonVariant::Secondary),
                                                                                )
                                                                                .child(
                                                                                    Button::new(
                                                                                        "Show All",
                                                                                        move || {
                                                                                            c_a.show_all_live_run(run_id);
                                                                                        },
                                                                                    )
                                                                                    .compact()
                                                                                    .variant(ButtonVariant::Ghost),
                                                                                ),
                                                                        )
                                                                },
                                                            ))
                                                    })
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
                        let c_unl = c_unlock_inline.clone();
                        view()
                            .flex_1()
                            .child(when(
                                move || vault_enc.get() && !vault_unl.get(),
                                move || {
                                    let c_u = c_unl.clone();
                                    view()
                                        .flex_1()
                                        .items_center()
                                        .justify_center()
                                        .p_6()
                                        .child(
                                            view()
                                                .w(px(420.0))
                                                .max_w(percentage(0.95))
                                                .child(
                                                    Card::new()
                                                        .icon(IconName::Lock)
                                                        .icon_tint(colors::warn())
                                                        .title("Encrypted SQLite Vault Locked")
                                                        .subtitle("Protected with Argon2id + AES-256-GCM. Enter your master password to decrypt stored wallets in RAM.")
                                                        .child(
                                                            input()
                                                                .value(move || vault_pw.get())
                                                                .on_change(move |v: &str| {
                                                                    vault_pw.set(v.to_owned());
                                                                })
                                                                .masked(true)
                                                                .auto_correct(false)
                                                                .placeholder("Vault master password")
                                                                .label("Vault unlock password")
                                                                .h(px(cs(36.0)))
                                                                .px(px(12.0))
                                                                .border_1()
                                                                .border_color(colors::border())
                                                                .rounded(px(s(radius::CONTROL)))
                                                                .border_curve(BorderCurve::Continuous)
                                                                .bg(colors::surface())
                                                                .text_size(px(fs(13.0)))
                                                                .text_color(colors::text()),
                                                        )
                                                        .child(
                                                            Button::new("Unlock Vault", move || {
                                                                c_u.unlock_vault();
                                                            })
                                                            .icon(IconName::Key)
                                                            .variant(ButtonVariant::Accent),
                                                        )
                                                        .child(reset_vault_controls(c_unl.clone())),
                                                ),
                                        )
                                },
                            ))
                            .child(when(
                                move || {
                                    (!vault_enc.get() || vault_unl.get())
                                        && vault_rows.get().is_empty()
                                },
                                || {
                                    empty_state(
                                        IconName::Vault,
                                        "SQLite vault is empty",
                                        "Memory-Only mode is active by default until you encrypt your vault or select Vault in Run Storage Policy. Use Save Live to Vault on Live Matches, or switch to Vault mode to persist runs here.",
                                    )
                                },
                            ))
                            .child(when(
                                move || {
                                    (!vault_enc.get() || vault_unl.get())
                                        && !vault_rows.get().is_empty()
                                },
                                move || {
                                    let c_inner = c.clone();
                                    let c_more = c.clone();
                                    preserved_scroll(c_inner.clone(), ScrollSlot::Vault).child(
                                        view()
                                            .flex_col()
                                            .gap_3()
                                            .child(each(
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
                                            ))
                                            .child(when(
                                                move || {
                                                    vault_search.get().trim().is_empty()
                                                        && (vault_rows.get().len() as u64)
                                                            < vault_total.get()
                                                },
                                                move || {
                                                    let c_btn = c_more.clone();
                                                    view()
                                                        .flex_row()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_2()
                                                        .px_3()
                                                        .py_2()
                                                        .rounded(px(s(radius::CONTROL)))
                                                        .border_1()
                                                        .border_color(colors::line())
                                                        .bg(colors::surface())
                                                        .child(
                                                            text(move || {
                                                                format!(
                                                                    "Showing newest {} of {} wallets",
                                                                    vault_rows.get().len(),
                                                                    vault_total.get()
                                                                )
                                                            })
                                                            .text_size(px(fs(12.0)))
                                                            .text_color(colors::muted())
                                                            .tabular_nums(),
                                                        )
                                                        .child(
                                                            Button::new("Load More (+200)", move || {
                                                                c_btn.load_more_vault();
                                                            })
                                                            .compact()
                                                            .variant(ButtonVariant::Secondary),
                                                        )
                                                },
                                            )),
                                    )
                                },
                            ))
                    },
                ))
                .child(when(
                    move || tab.get() == ResultsTab::Inspector,
                    move || inspector_panel(c_inspector.clone()),
                )),
        )
}

fn inspector_panel(ctrl: AppController) -> impl IntoElement {
    let input_sig = ctrl.inspector_input;
    let input_vis = ctrl.inspector_input_visible;
    let pass_sig = ctrl.inspector_passphrase;
    let hd_preset_sig = ctrl.inspector_hd_preset;
    let path_sig = ctrl.inspector_hd_path;
    let results_sig = ctrl.inspector_results;
    let err_sig = ctrl.inspector_error;
    let note_sig = ctrl.inspector_note;
    let c_hd = ctrl.clone();
    let c_run = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_cards = ctrl.clone();

    preserved_scroll(ctrl, ScrollSlot::Inspector).child(
        view()
            .flex_col()
            .gap_3()
            .child(
                Card::new()
                    .icon(IconName::Shield)
                    .icon_tint(colors::accent())
                    .title("Offline Wallet Inspector & Verifier")
                    .subtitle(
                        "100% air-gapped verification for BIP-39 recovery phrases (+ passphrases & HD paths) or 64-hex secp256k1 private keys. Nothing is persisted to disk.",
                    )
                    .child(field_label("BIP-39 Mnemonic (12 or 24 words) or Private Key Hex"))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                view().flex_1().min_w(px(0.0)).child(
                                    input()
                                        .value(move || input_sig.get())
                                        .on_change(move |v: &str| input_sig.set(v.to_owned()))
                                        .masked(move || !input_vis.get())
                                        .auto_correct(false)
                                        .placeholder("abandon abandon ... about   OR   0x1ab42cc4...")
                                        .label("Inspector mnemonic or private key")
                                        .h(px(cs(36.0)))
                                        .px(px(12.0))
                                        .border_1()
                                        .border_color(colors::border())
                                        .rounded(px(s(radius::CONTROL)))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(colors::surface())
                                        .app_class("font-mono")
                                        .text_size(px(fs(12.5)))
                                        .text_color(colors::text()),
                                ),
                            )
                            .child(compact_icon_button(
                                move || {
                                    if input_vis.get() {
                                        IconName::EyeOff
                                    } else {
                                        IconName::Eye
                                    }
                                },
                                move || {
                                    if input_vis.get() {
                                        colors::accent()
                                    } else {
                                        colors::text()
                                    }
                                },
                                move || input_vis.get(),
                                false,
                                move || {
                                    if input_vis.get() {
                                        "Hide inspector input"
                                    } else {
                                        "Show inspector input"
                                    }
                                },
                                move || input_vis.set(!input_vis.get_untracked()),
                            )),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_start()
                            .gap_2()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(180.0))
                                    .max_w(percentage(1.0))
                                    .flex_col()
                                    .gap_1()
                                    .child(field_label("Optional BIP-39 Passphrase (NFKD)"))
                                    .child(
                                        input()
                                            .value(move || pass_sig.get())
                                            .on_change(move |v: &str| pass_sig.set(v.to_owned()))
                                            .masked(true)
                                            .auto_correct(false)
                                            .placeholder("Optional passphrase")
                                            .label("Inspector passphrase")
                                            .h(px(cs(36.0)))
                                            .px(px(10.0))
                                            .border_1()
                                            .border_color(colors::border())
                                            .rounded(px(s(radius::CONTROL)))
                                            .border_curve(BorderCurve::Continuous)
                                            .bg(colors::surface())
                                            .text_size(px(fs(12.5)))
                                            .text_color(colors::text()),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(200.0))
                                    .max_w(percentage(1.0))
                                    .flex_col()
                                    .gap_1()
                                    .child(field_label(
                                        "Base HD Derivation Path (hover options for wallet compatibility)",
                                    ))
                                    .child(hd_path_dropdown_selector(
                                        hd_preset_sig,
                                        path_sig,
                                        false,
                                        "Inspector HD Derivation Path",
                                        "Inspector HD path",
                                        move |selected| c_hd.select_inspector_hd_preset(selected),
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("Verify Offline", move || {
                                    c_run.run_offline_inspector();
                                })
                                .compact()
                                .icon(IconName::Check)
                                .variant(ButtonVariant::Accent),
                            )
                            .child(
                                Button::new("Clear Inspector", move || c_clear.clear_inspector())
                                    .compact()
                                    .icon(IconName::Trash)
                                    .variant(ButtonVariant::Ghost),
                            ),
                    )
                    .child(when(
                        move || err_sig.get().is_some(),
                        move || {
                            Badge::new(move || err_sig.get().unwrap_or_default()).tone(Tone::Danger)
                        },
                    ))
                    .child(when(
                        move || note_sig.get().is_some(),
                        move || {
                            Badge::new(move || note_sig.get().unwrap_or_default()).tone(Tone::Up)
                        },
                    )),
            )
            .child(when(
                move || !results_sig.get().is_empty(),
                move || {
                    let c_inner = c_cards.clone();
                    view().flex_col().gap_2().child(each(
                        move || results_sig.get(),
                        |w| w.address.clone(),
                        move |w_sig, idx_sig| {
                            let w = w_sig.get_untracked();
                            let idx = idx_sig.get_untracked() + 1;
                            let key = format!("inspect:{idx}:{}", w.address);
                            wallet_card(c_inner.clone(), key, idx, true, w, None, None)
                        },
                    ))
                },
            )),
    )
}

fn empty_state(
    ic: IconName,
    title: &'static str,
    detail: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_3()
        .p_6()
        .child(IconTile::new(ic).size(52.0).tint(colors::accent()))
        .child(
            text(title)
                .text_size(px(fs(16.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::text()),
        )
        .child(
            text(detail)
                .text_size(px(fs(13.0)))
                .text_color(colors::muted()),
        )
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
    let is_create2 = wallet.is_create2();
    let mode_tag = match wallet.bits {
        256 => "24w BIP-39",
        128 => "12w BIP-39",
        2 => "CREATE2 Salt",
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
    let wallet_for_v3 = wallet.clone();
    let mnemonic_opt = wallet.mnemonic.clone();
    let privkey_str = wallet.private_key.clone();

    let key_eye_state = item_key.clone();
    let key_eye_tint = item_key.clone();
    let key_eye_hl = item_key.clone();
    let key_eye_lbl = item_key.clone();
    let key_eye_click = item_key.clone();
    let key_eye_tt = item_key.clone();
    let key_pass_vis = item_key.clone();
    let key_secret_ic = item_key.clone();
    let key_secret_txt = item_key.clone();
    let key_split_list = item_key.clone();
    let key_split_chip = item_key.clone();
    let key_override_lbl = item_key.clone();
    let key_override_hl = item_key.clone();
    let key_override_click = item_key;

    let short_addr = if checksum.len() > 14 {
        format!("{}...{}", &checksum[..8], &checksum[checksum.len() - 4..])
    } else {
        checksum.clone()
    };
    let pending_del_sig = ctrl.pending_delete_vault_id;
    let c_eye_state = ctrl.clone();
    let c_eye_tint = ctrl.clone();
    let c_eye_hl = ctrl.clone();
    let c_eye_lbl = ctrl.clone();
    let c_eye_click = ctrl.clone();
    let c_eye_tt = ctrl.clone();
    let c_pass_vis = ctrl.clone();
    let c_addr_font = ctrl.clone();
    let c_addr = ctrl.clone();
    let c_v3 = ctrl.clone();
    let c_del_req = ctrl.clone();
    let c_del_ok = ctrl.clone();
    let c_del_no = ctrl.clone();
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
                    .w(px(cs(44.0)))
                    .items_center()
                    .justify_center()
                    .px(px(s(4.0)))
                    .py(px(s(8.0)))
                    .border_r_1()
                    .border_r_color(colors::line())
                    .bg(colors::inset())
                    .rounded(px(s(radius::INSET)))
                    .child(
                        text(format!("#{display_index}"))
                            .app_class("font-mono")
                            .text_size(px(fs(12.5)))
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
                                    .min_w(px(0.0))
                                    .max_w(percentage(1.0))
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        text(checksum)
                                            .font_family(move || c_addr_font.address_font_css())
                                            .tabular_nums()
                                            .text_size(px(fs(13.5)))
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
                                        let c_pv = c_pass_vis.clone();
                                        let k_pv = key_pass_vis.clone();
                                        move || {
                                            let p_inner = p.clone();
                                            let c_inner = c_pv.clone();
                                            let k_inner = k_pv.clone();
                                            Badge::new(move || {
                                                if c_inner.is_item_revealed(&k_inner) {
                                                    p_inner.clone()
                                                } else {
                                                    "Passphrase set".to_owned()
                                                }
                                            })
                                            .tone(Tone::Accent)
                                        }
                                    }))
                                    .child(when(move || has_time, {
                                        let t = time_tag.clone();
                                        move || {
                                            text(t.clone())
                                                .text_size(px(fs(11.0)))
                                                .text_color(colors::faint())
                                                .tabular_nums()
                                        }
                                    })),
                            )
                            .child(
                                view()
                                    .min_w(px(0.0))
                                    .max_w(percentage(1.0))
                                    .flex_row()
                                    .flex_wrap()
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
                                        move || !is_create2,
                                        move || {
                                            let w_v3 = wallet_for_v3.clone();
                                            let c_k = c_v3.clone();
                                            view()
                                                .tooltip(styled_tooltip(
                                                    "Export Web3 Keystore V3",
                                                    "Standard MetaMask / Geth / Foundry V3 keystore (legacy aes-128-ctr + pbkdf2-sha256). Use Encrypted Backup for post-quantum AES-256-GCM.",
                                                    None,
                                                ))
                                                .child(
                                                    Button::new("Keystore V3", move || {
                                                        c_k.export_wallet_keystore_v3(w_v3.clone());
                                                    })
                                                    .compact()
                                                    .icon(IconName::Download)
                                                    .variant(ButtonVariant::Ghost),
                                                )
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            vault_id
                                                .is_some_and(|id| pending_del_sig.get() != Some(id))
                                        },
                                        {
                                            let c = c_del_req.clone();
                                            let sa = short_addr.clone();
                                            move || {
                                                let id = vault_id.unwrap_or_default();
                                                let c_inner = c.clone();
                                                let sa_inner = sa.clone();
                                                Button::new("Delete", move || {
                                                    c_inner
                                                        .request_delete_vault_wallet(id, &sa_inner);
                                                })
                                                .compact()
                                                .icon(IconName::Trash)
                                                .variant(ButtonVariant::Ghost)
                                            }
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            vault_id
                                                .is_some_and(|id| pending_del_sig.get() == Some(id))
                                        },
                                        {
                                            let c_ok = c_del_ok.clone();
                                            let c_no = c_del_no.clone();
                                            move || {
                                                let id = vault_id.unwrap_or_default();
                                                let c_ok_in = c_ok.clone();
                                                let c_no_in = c_no.clone();
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .child(
                                                        Button::new("Confirm Delete", move || {
                                                            c_ok_in
                                                                .confirm_delete_vault_wallet_now(
                                                                    id,
                                                                );
                                                        })
                                                        .compact()
                                                        .icon(IconName::Trash)
                                                        .variant(ButtonVariant::Danger),
                                                    )
                                                    .child(
                                                        Button::new("Cancel", move || {
                                                            c_no_in.cancel_delete_vault_wallet();
                                                        })
                                                        .compact()
                                                        .variant(ButtonVariant::Ghost),
                                                    )
                                            }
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
                                        if is_create2 {
                                            format!("CREATE2 Salt: 0x{privkey_str}")
                                        } else {
                                            let visible =
                                                c_secret_txt.is_item_revealed(&key_secret_txt);
                                            format_secret_preview(
                                                mnemonic_opt.as_deref(),
                                                &privkey_str,
                                                visible,
                                            )
                                        }
                                    })
                                    .flex_1()
                                    .app_class("font-mono")
                                    .text_size(px(fs(12.0)))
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
                                    .min_w(px(0.0))
                                    .max_w(percentage(1.0))
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(
                                        text("Copy Secret:")
                                            .text_size(px(fs(11.0)))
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
                                                        "Copies {sec_range} only (deters simple single-paste regex monitors; persistent clipboard loggers can still reassemble parts)"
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
                                                                .h(px(cs(26.0)))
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
                                                                        .text_size(px(fs(11.5)))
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
                                                    .h(px(cs(26.0)))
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
                                                        .text_size(px(fs(11.0)))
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
