//! Tactile Native Shell desktop workbench for Ecclesia Vanity with Privacy Shield controls.

use std::time::Duration;

use nsh_base::input;
use nsh_core::prelude::*;

use crate::{
    app_icon::AppIconStyle,
    format::{
        format_count, format_difficulty, format_elapsed, format_eta, format_rate,
        format_secret_preview,
    },
    privacy_shield,
    state::{AppController, GpuTargetChoice, ResultsTab},
};

use super::{
    controls::{Segment, segmented, toggle},
    icons::{IconName, Tint, icon},
    parts::{
        Badge, Button, ButtonVariant, Card, IconTile, Inset, Meter, Row, Stat, field_label,
        styled_input,
    },
    theme::{Finish, Finished, Tone, colors, radius},
};

/// Renders the complete desktop workbench: elevated header + split configuration & vault workspace.
pub(crate) fn workbench(ctrl: AppController) -> impl IntoElement {
    view()
        .flex_1()
        .flex_col()
        .bg(colors::BACKGROUND)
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

    view()
        .flex_col()
        .gap_2()
        .px_4()
        .py_3()
        .border_b_1()
        .border_b_color(colors::BORDER)
        .bg(colors::SURFACE)
        .finish_fill(Finish::Card)
        .child(
            // Row 1: Brand mark, instant Privacy Shield pill, theme toggle, and Start/Stop CTA.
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
                                        .text_color(colors::TEXT),
                                )
                                .child(
                                    text(move || c_badge.engine_badge())
                                        .text_size(px(12.0))
                                        .text_color(colors::MUTED),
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
    view()
        .w(px(360.0))
        .border_r_1()
        .border_r_color(colors::BORDER)
        .bg(colors::BACKGROUND)
        .child(
            scroll()
                .flex_1()
                .fading_edge_length(|| nsh_core::FadingEdge::both(px(16.0)))
                .child(
                    view()
                        .flex_col()
                        .gap_3()
                        .p_3()
                        .child(mode_card(ctrl.clone()))
                        .child(vanity_card(ctrl.clone()))
                        .child(engine_card(ctrl.clone()))
                        .child(privacy_card(ctrl.clone()))
                        .child(appearance_card(ctrl)),
                ),
        )
}

fn mode_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let mode_sig = ctrl.mode_is_mnemonic;
    let bits_sig = ctrl.bits_256;
    let c_pick = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_pass_count = ctrl.clone();
    let file_name = ctrl.file_passphrase_name;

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
                    .child(field_label("HD Derivation Path"))
                    .child(styled_input(ctrl.hd_path, "m/44'/60'/0'/0/0", running))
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
                        .text_color(colors::FAINT),
                    )
            },
        ))
}

fn vanity_card(ctrl: AppController) -> impl IntoElement {
    let running = ctrl.running;
    let strict = ctrl.strict_contains;
    let dry_run = ctrl.dry_run;
    let c_diff = ctrl.clone();
    let c_diff_tone = ctrl.clone();

    Card::new()
        .icon(IconName::Search)
        .icon_tint(colors::INFO)
        .title("2. Vanity Filter & Target")
        .subtitle("Hex prefix, suffix, contains, and regex hints")
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap_1()
                        .child(field_label("Prefix"))
                        .child(styled_input(ctrl.prefix, "0x0000", running)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap_1()
                        .child(field_label("Suffix"))
                        .child(styled_input(ctrl.suffix, "dead", running)),
                ),
        )
        .child(field_label("Contains (comma-separated hex)"))
        .child(styled_input(ctrl.contains, "cafe, babe", running))
        .child(
            Row::new(true)
                .child(
                    text("Match all contains substrings (strict)")
                        .flex_1()
                        .text_size(px(12.5))
                        .text_color(colors::TEXT),
                )
                .child(
                    toggle()
                        .value(move || strict.get())
                        .disabled(move || running.get())
                        .label(Some(SharedString::from("Match all contains substrings")))
                        .on_change(move |&v: &bool| strict.set(v)),
                ),
        )
        .child(field_label("Regex (optional)"))
        .child(styled_input(ctrl.regex_pattern, "^0x00.*cafe$", running))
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
                                .text_color(colors::TEXT),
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
                Ok(diff) => format!(
                    "~{} attempts/match ({} fixed nibbles)",
                    format_difficulty(diff.expected_attempts),
                    diff.fixed_nibbles
                ),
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
        .icon_tint(colors::UP)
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
                                        colors::ACCENT
                                    } else {
                                        colors::BORDER
                                    }
                                })
                                .bg(move || {
                                    if target.get() == GpuTargetChoice::Single(idx) {
                                        colors::RAISED
                                    } else {
                                        colors::SURFACE
                                    }
                                })
                                .opacity(move || if running.get() { 0.5_f32 } else { 1.0 })
                                .role(AccessibilityRole::Button)
                                .on_press(move || {
                                    if !running.get_untracked() {
                                        target.set(GpuTargetChoice::Single(idx));
                                    }
                                })
                                .child(text(summary).text_size(px(11.5)).text_color(colors::TEXT))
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
    let clip_countdown = ctrl.clipboard_countdown;
    let auto_mask = ctrl.auto_mask_on_blur;

    let c_shield = ctrl.clone();
    let c_clip_toggle = ctrl.clone();
    let c_clip_now = ctrl.clone();
    let c_mask_toggle = ctrl.clone();

    Card::new()
        .icon(IconName::Shield)
        .icon_tint(colors::ACCENT)
        .title("4. Privacy & Capture Shield")
        .subtitle("OS-level anti-screenshot and clipboard hygiene")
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
                                .text_color(colors::TEXT),
                        )
                        .child(
                            text(privacy_shield::platform_support_note())
                                .text_size(px(11.0))
                                .text_color(colors::MUTED),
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
                            text("Auto-Clear Clipboard (30s)")
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors::TEXT),
                        )
                        .child(
                            text(move || match clip_countdown.get() {
                                Some(secs) => format!("Wiping copied secret in {secs}s"),
                                None => {
                                    "Clears copied seeds and private keys automatically".to_owned()
                                }
                            })
                            .text_size(px(11.0))
                            .text_color(colors::MUTED),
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
                                .text_color(colors::TEXT),
                        )
                        .child(
                            text("Hides revealed seeds whenever you switch away")
                                .text_size(px(11.0))
                                .text_color(colors::MUTED),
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

fn appearance_card(ctrl: AppController) -> impl IntoElement {
    let dark_sig = ctrl.dark_mode;
    let icon_sig = ctrl.app_icon;
    let c_mode = ctrl.clone();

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
                    colors::ACCENT
                } else {
                    colors::BORDER
                }
            })
            .bg(move || {
                if icon_sig.get() == style {
                    colors::RAISED
                } else {
                    colors::SURFACE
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
                            colors::TEXT
                        } else {
                            colors::MUTED
                        }
                    }),
            );

        if idx < 4 {
            row_top = row_top.child(tile);
        } else {
            row_bot = row_bot.child(tile);
        }
    }

    Card::new()
        .icon(IconName::Moon)
        .icon_tint(colors::INFO)
        .title("5. Appearance & App Icon")
        .subtitle("Follows Day/Night mode across window, Start Menu, and Taskbar")
        .right(Badge::new(move || icon_sig.get().short_label()).tone(Tone::Accent))
        .child(
            segmented()
                .options(vec![Segment::new("Dark Mode"), Segment::new("Light Mode")])
                .selected(move || u32::from(!dark_sig.get()))
                .on_change(move |&idx: &u32| c_mode.set_dark_mode(idx == 0)),
        )
        .child(field_label(
            "App Icon Style (updates Start Menu & Pinned Taskbar)",
        ))
        .child(view().flex_col().gap_2().child(row_top).child(row_bot))
}

fn results_workspace(ctrl: AppController) -> impl IntoElement {
    let tab = ctrl.active_tab;
    let reveal = ctrl.reveal_secrets;
    let live = ctrl.live_matches;
    let vault_total = ctrl.vault_total;
    let vault_rows = ctrl.vault_rows;
    let vault_search = ctrl.vault_search;
    let status = ctrl.status_message;
    let error = ctrl.error_message;
    let clip_countdown = ctrl.clipboard_countdown;

    let c_tab = ctrl.clone();
    let c_csv = ctrl.clone();
    let c_json = ctrl.clone();
    let c_clear = ctrl.clone();
    let c_live_row = ctrl.clone();
    let c_vault_row = ctrl.clone();

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .bg(colors::BACKGROUND)
        .child(
            // Tactile Toolbar
            view()
                .flex_col()
                .gap_2()
                .px_4()
                .py_3()
                .border_b_1()
                .border_b_color(colors::BORDER)
                .bg(colors::SURFACE)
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
                                                .count(live.get().len() as u32),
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
                                        move || reveal.set(!reveal.get_untracked()),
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
                .border_b_color(colors::LINE)
                .bg(colors::INSET)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(move || status.get())
                                .text_size(px(12.0))
                                .text_color(colors::MUTED),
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
                            .text_color(colors::DANGER)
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
                        .border_b_color(colors::LINE)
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
                                .border_color(colors::BORDER)
                                .rounded(px(radius::CONTROL))
                                .border_curve(BorderCurve::Continuous)
                                .bg(colors::SURFACE)
                                .text_size(px(13.0))
                                .text_color(colors::TEXT),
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
                        let c = c_live_row.clone();
                        view()
                            .flex_1()
                            .child(when(
                                move || live.get().is_empty(),
                                || {
                                    empty_state(
                                        IconName::Shield,
                                        "No live matches yet",
                                        "Privacy Shield protects this window from capture. Configure your vanity filter on the left and press Start Search.",
                                    )
                                },
                            ))
                            .child(when(
                                move || !live.get().is_empty(),
                                move || {
                                    let c_inner = c.clone();
                                    scroll().flex_1().fading_edge_length(|| nsh_core::FadingEdge::both(px(16.0))).child(
                                        view().flex_col().gap_3().child(each(
                                            move || live.get(),
                                            |w| w.address.clone(),
                                            move |w, _| {
                                                let wallet = w.get_untracked();
                                                wallet_card(
                                                    c_inner.clone(),
                                                    wallet,
                                                    None,
                                                    None,
                                                    reveal,
                                                )
                                            },
                                        )),
                                    )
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
                                    scroll().flex_1().fading_edge_length(|| nsh_core::FadingEdge::both(px(16.0))).child(
                                        view().flex_col().gap_3().child(each(
                                            move || vault_rows.get(),
                                            |row| row.id,
                                            move |row, _| {
                                                let item = row.get_untracked();
                                                wallet_card(
                                                    c_inner.clone(),
                                                    item.wallet,
                                                    Some(item.id),
                                                    Some(item.created_at),
                                                    reveal,
                                                )
                                            },
                                        )),
                                    )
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
        .child(IconTile::new(ic).size(52.0).tint(colors::ACCENT))
        .child(
            text(title)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::TEXT),
        )
        .child(text(detail).text_size(px(13.0)).text_color(colors::MUTED))
}

fn wallet_card(
    ctrl: AppController,
    wallet: ecclesia_vanity_core::Wallet,
    vault_id: Option<i64>,
    created_at: Option<String>,
    reveal: Signal<bool>,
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

    let secret_to_copy = wallet
        .mnemonic
        .clone()
        .unwrap_or_else(|| wallet.private_key.clone());
    let addr_to_copy = checksum.clone();
    let mnemonic_opt = wallet.mnemonic.clone();
    let privkey_str = wallet.private_key.clone();

    let c_addr = ctrl.clone();
    let c_secret = ctrl.clone();
    let c_del = ctrl;

    Card::new().flush().child(
        view()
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
                                    .text_color(colors::ACCENT),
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
                                        .text_color(colors::FAINT)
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
                                Button::new("Copy Addr", move || {
                                    c_addr.copy_text("address", addr_to_copy.clone(), false);
                                })
                                .compact()
                                .icon(IconName::Copy),
                            )
                            .child(
                                Button::new("Copy Secret", move || {
                                    c_secret.copy_text("secret", secret_to_copy.clone(), true);
                                })
                                .compact()
                                .icon(IconName::Key),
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
                                    if reveal.get() {
                                        IconName::Key
                                    } else {
                                        IconName::Lock
                                    }
                                })
                                .size(14.0)
                                .tint(Tint::from(colors::MUTED)),
                        )
                        .child(
                            text(move || {
                                format_secret_preview(
                                    mnemonic_opt.as_deref(),
                                    &privkey_str,
                                    reveal.get(),
                                )
                            })
                            .flex_1()
                            .app_class("font-mono")
                            .text_size(px(12.0))
                            .text_color(colors::CODE),
                        ),
                ),
            ),
    )
}
