//! Native Shell (NSH) cross-platform desktop UI crate for Ecclesia Vanity.

pub mod app_icon;
pub mod format;
pub mod hd_presets;
pub mod os_hardening;
pub mod privacy_shield;
pub mod secret_split;
pub mod settings;
pub mod state;
pub mod system_fonts;
pub mod ui;
pub mod updater;

use nsh_core::{
    desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes},
    element::{
        Root,
        desktop::{main_window, window as app_window},
    },
    prelude::*,
};

use crate::{
    settings::AppSettings,
    state::AppController,
    ui::{
        controls::{Press, Segmented, Toggle},
        icons::Icon,
        theme,
    },
};

/// Application identifier shared with `app/nsh.json` and platform data directories.
pub const APP_ID: &str = "com.ecclesiavanity.app";

#[native_module("ecclesia_vanity/app")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
    registry.register::<Press>();
    registry.register::<Toggle>();
    registry.register::<Segmented>();
    registry.register::<Icon>();
}

fn hidden_titlebar_attrs(
    style: theme::HeaderStyle,
    _ui_scale_percent: u16,
    _font_scale_percent: u16,
) -> WindowAttributes {
    let mut tb = TitleBarOptions::default();
    tb.style = TitleBarStyle::Hidden;
    tb.height = Some(px(style.scaled_caption_height()));
    let mut attrs = WindowAttributes::default();
    attrs.title_bar = Some(tb);
    attrs.min_size = Some(Some(size(px(740.0), px(520.0))));
    attrs.close_on_press = Some(false);
    attrs
}

fn settings_window_attrs() -> WindowAttributes {
    let mut tb = TitleBarOptions::default();
    tb.style = TitleBarStyle::Hidden;
    tb.height = Some(px(36.0));
    let mut attrs = WindowAttributes::default();
    attrs.title_bar = Some(tb);
    attrs.min_size = Some(Some(size(px(620.0), px(460.0))));
    attrs.resizable = Some(true);
    attrs.closable = Some(true);
    attrs.close_on_press = Some(true);
    attrs
}

/// Builds the standalone popped-out Settings window paired with the primary workbench window.
///
/// Opens automatically whenever `ctrl.settings_open && ctrl.settings_undocked` holds on desktop
/// platforms, applies OS Privacy Shield + active App Icon on mount and frame 1, installs
/// window-scoped keyboard shortcuts (`Esc`, `Ctrl/Cmd+,`, `Ctrl/Cmd+L`, zoom), and syncs close
/// events cleanly back to `ctrl.close_settings()`.
fn settings_popup_window(ctrl: AppController, sync_os_chrome: bool) -> impl IntoElement {
    let open_sig = ctrl.settings_open;
    let undocked_sig = ctrl.settings_undocked;
    let c_close = ctrl.clone();
    let c_content = ctrl;

    app_window()
        .id("settings")
        .title("Ecclesia Vanity - Settings")
        .default_size(size(px(880.0), px(680.0)))
        .restore_bounds(true)
        .open(move || open_sig.get() && undocked_sig.get() && os().is_desktop())
        .on_open_change(move |ev| {
            if !ev.open {
                c_close.close_settings();
            }
        })
        .attributes(settings_window_attrs())
        .content(move || {
            c_content.install_settings_window_shortcuts();
            if sync_os_chrome {
                let _ = privacy_shield::refresh_process_windows();
                app_icon::apply_process_window_icons();
                spawn(async {
                    next_frame().await;
                    let _ = privacy_shield::refresh_process_windows();
                    app_icon::apply_process_window_icons();
                });
            }
            ui::settings_window_view(c_content.clone())
        })
}

/// Root NSH desktop component for Ecclesia Vanity.
///
/// Activates OS screen-capture protection ("Privacy Shield") on mount and on the first painted
/// frame, installs the window-unfocus secret auto-mask guard, wires live hidden titlebar caption
/// height switching (Designs A, B, C, and Slim-Caption D), mounts the dockable/undockable
/// Quiet-patterned Settings window, and renders the tactile workbench.
#[component]
pub fn App() -> impl IntoElement {
    let _ = os_hardening::harden_process_memory();
    let ctrl = AppController::new();
    ctrl.install_lifecycle_privacy_guard();
    ctrl.install_global_shortcuts();
    let header_sig = ctrl.header_style;
    let ui_scale_sig = ctrl.ui_scale_percent;
    let font_scale_sig = ctrl.font_scale_percent;
    let c_main_close = ctrl.clone();
    let c_settings_win = ctrl.clone();

    let content = move || {
        // Intercept main window close so unsaved Memory-Only matches are never silently lost (N1),
        // and wipe any pending sensitive clipboard secret before exiting cleanly (L11).
        let c_close_guard = ctrl.clone();
        let win = main_window();
        let win_for_cb = win.clone();
        win.on_close_press(move |_reason| {
            let unsaved = c_close_guard.unsaved_live_match_count();
            if unsaved > 0 && !c_close_guard.confirm_close_unsaved.get_untracked() {
                c_close_guard.confirm_close_unsaved.set(true);
                c_close_guard
                    .active_tab
                    .set(crate::state::ResultsTab::LiveMatches);
                c_close_guard.status_message.set(format!(
                    "Warning: {unsaved} unsaved Memory-Only match(es) will be lost on exit. Save/export first, or press Close again to discard and exit."
                ));
                return;
            }
            c_close_guard.prepare_clean_shutdown();
            win_for_cb.close();
        });

        // Apply OS window display affinity and active Day/Night app icon immediately and again on
        // the first painted frame so newly created native windows receive both from frame 1.
        let _ = privacy_shield::refresh_process_windows();
        app_icon::apply_process_window_icons();
        spawn(async {
            next_frame().await;
            let _ = privacy_shield::refresh_process_windows();
            app_icon::apply_process_window_icons();
        });
        ui::workbench(ctrl.clone())
    };

    view()
        .child(
            app_window()
                .id("main")
                .title("Ecclesia Vanity")
                .default_size(size(px(1280.0), px(820.0)))
                .on_open_change(move |ev| {
                    if !ev.open {
                        c_main_close.close_settings();
                    }
                })
                .attributes(move || {
                    hidden_titlebar_attrs(
                        header_sig.get(),
                        ui_scale_sig.get(),
                        font_scale_sig.get(),
                    )
                })
                .content(content),
        )
        .child(settings_popup_window(c_settings_win, true))
}

/// Constructs the configured NSH [`Root`] with Ecclesia Vanity's design tokens and saved appearance.
#[must_use]
pub fn root() -> Root {
    let saved = AppSettings::load_from(&AppSettings::default_path());
    theme::set_active_theme(saved.theme);
    theme::set_active_scales(saved.ui_scale_percent, saved.font_scale_percent);
    Root::of::<App>()
        .tokens(saved.theme.tokens())
        .app_id(APP_ID)
        .appearance(saved.theme.appearance())
}

#[cfg(test)]
mod tests {
    use nsh_engine::EngineConfig;
    use nsh_testing::{Headless, windowed_root};

    use super::*;

    #[component]
    fn IsolatedGalleryHarness() -> impl IntoElement {
        let dir = std::env::temp_dir().join(format!(
            "ecclesia_vanity_gallery_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ctrl = AppController::with_paths(
            dir.join("vault.db"),
            Some(dir.join("settings.json")),
            AppSettings::default(),
        );
        let header_sig = ctrl.header_style;
        let ui_scale_sig = ctrl.ui_scale_percent;
        let font_scale_sig = ctrl.font_scale_percent;
        let c_settings_win = ctrl.clone();
        view()
            .child(
                app_window()
                    .id("isolated-gallery")
                    .title("Ecclesia Vanity")
                    .default_size(size(px(1280.0), px(820.0)))
                    .attributes(move || {
                        hidden_titlebar_attrs(
                            header_sig.get(),
                            ui_scale_sig.get(),
                            font_scale_sig.get(),
                        )
                    })
                    .content(move || ui::workbench(ctrl.clone())),
            )
            .child(settings_popup_window(c_settings_win, false))
    }

    #[test]
    fn headless_workbench_renders_gallery_controls_and_privacy_shield() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        let prev_ui_scale = theme::active_ui_scale_percent();
        let prev_font_scale = theme::active_font_scale_percent();
        theme::set_active_theme(theme::AppTheme::Graphite);
        theme::set_active_scales(100, 100);
        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(
            Root::of::<IsolatedGalleryHarness>()
                .tokens(tokens)
                .appearance(Appearance::Dark),
        );
        cfg.environment.os = nsh_core::platform::Os::Windows;
        cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start headless NSH engine");

        app.wait_for("Ecclesia Vanity")
            .expect("renders brand title");
        app.wait_for("Start Search")
            .expect("renders primary action button");
        app.wait_for("1. Wallet Mode & Derivation")
            .expect("renders mode config card");
        app.wait_for("2. Vanity Filter & Target")
            .expect("renders filter config card");
        app.wait_for("Settings")
            .expect("renders dedicated Settings trigger in merged titlebar");

        // Switch between Mnemonic, Private Key, and CREATE2 Salt modes via spring Segmented control.
        app.press("Private Key")
            .expect("switches to direct private key mode");
        app.press("CREATE2 Salt")
            .expect("switches to EIP-1014 CREATE2 salt mode");
        app.wait_for("Deployer / Factory Address (20-byte hex)")
            .expect("shows CREATE2 deployer input");
        app.press("BIP-39 Mnemonic")
            .expect("switches back to mnemonic mode");
        app.wait_for("Seed Length")
            .expect("shows seed length selector in mnemonic mode");

        // Collapse and restore left sidebar via moved Toggle sidebar icon at (4).
        app.press("Toggle sidebar")
            .expect("collapses left sidebar to slim rail from (4)");
        app.wait_for("Expand sidebar")
            .expect("renders slim rail expand button");
        app.press("Expand sidebar")
            .expect("expands left sidebar back from slim rail");
        app.wait_for("Configuration")
            .expect("restores full sidebar header after expand");
        assert!(
            !app.screen().matches("384px").unwrap_or(false),
            "sidebar header should not display pixel width next to Configuration"
        );

        // Open Quiet-patterned Settings in its own standalone OS window by default, verify
        // Dock <-> Undock switching, all 4 Header Styles, all 8 Themes (including Quiet Dark &
        // Quiet Light), App Icons, Display Scale, Address Font, Animations, Privacy, Hardware,
        // and About pages.
        assert_eq!(
            app.window_ids().expect("lists open windows"),
            vec!["isolated-gallery".to_owned()],
            "only main window is open before clicking Settings"
        );
        app.press("Settings")
            .expect("opens standalone Settings window");
        app.wait_for("Header & Titlebar Style")
            .expect("renders Header & Titlebar Style section in standalone Settings window");
        assert!(
            app.window_ids()
                .expect("lists open windows after opening Settings")
                .iter()
                .any(|id| id == "settings"),
            "undocked Settings must pop open in its own native window"
        );

        // Verify seamless Dock <-> Undock toggle preserves open Settings state & active page.
        app.press("Dock")
            .expect("docks Settings panel inside the main window");
        app.wait_for("Undock")
            .expect("docked Settings panel shows Undock action");
        assert!(
            !app.window_ids()
                .expect("lists open windows while docked")
                .iter()
                .any(|id| id == "settings"),
            "docking Settings closes the standalone popup window"
        );
        app.press("Undock")
            .expect("undocks Settings back out into its own standalone window");
        app.wait_for("Dock")
            .expect("undocked Settings window shows Dock action");
        assert!(
            app.window_ids()
                .expect("lists open windows after undocking")
                .iter()
                .any(|id| id == "settings"),
            "undocking Settings re-opens the standalone Settings window"
        );

        for style in theme::HeaderStyle::ALL {
            app.press(style.label())
                .unwrap_or_else(|e| panic!("switches to {}: {e}", style.label()));
        }
        // Return to default Slim-Caption Design D.
        app.press(theme::HeaderStyle::SlimCaptionBrand.label())
            .expect("selects Design D Slim-Caption C");

        // Switch app icon to Ruby Shield and verify all 8 Dark/Light themes (including Quiet Light
        // and Quiet Dark) update live while Settings stays open AND preserves its scroll position!
        let before_scroll_y = app
            .screen()
            .layout("Glacier")
            .expect("queries Glacier tile layout before scrolling")
            .expect("locates Glacier theme tile before scrolling")
            .bounds
            .origin
            .y
            .0;
        app.scroll("Header & Titlebar Style", px(220.0))
            .expect("scrolls Settings drawer down toward Theme & App Icon");
        let scrolled_y = app
            .screen()
            .layout("Glacier")
            .expect("queries Glacier tile layout after scrolling")
            .expect("locates Glacier theme tile after scrolling")
            .bounds
            .origin
            .y
            .0;
        assert!(
            scrolled_y < before_scroll_y - 40.0,
            "expected Settings scroll to move Glacier upward (before={before_scroll_y}, after={scrolled_y})"
        );

        app.press("Ruby Shield").expect("selects Ruby Shield icon");
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true),
            "default app icon variant starts in Dark artwork"
        );
        app.press("Glacier")
            .expect("switches to Glacier light theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::Glacier);
        let after_theme_y = app
            .screen()
            .layout("Glacier")
            .expect("queries Glacier tile layout after switching theme")
            .expect("locates Glacier tile after switching theme")
            .bounds
            .origin
            .y
            .0;
        assert!(
            (after_theme_y - scrolled_y).abs() < 12.0,
            "clicking a theme must preserve Settings scroll position instead of jumping to top (scrolled={scrolled_y}, after_theme={after_theme_y}, top={before_scroll_y})"
        );
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true),
            "switching to a Light theme must NOT auto-change app icon when auto-switch toggle is OFF"
        );
        app.press("Parchment")
            .expect("switches to Parchment light theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::Parchment);
        let after_parchment_y = app
            .screen()
            .layout("Parchment")
            .expect("queries Parchment tile layout after switching theme")
            .expect("locates Parchment tile after switching theme")
            .bounds
            .origin
            .y
            .0;
        assert!(
            (after_parchment_y - scrolled_y).abs() < 12.0,
            "consecutive theme clicks must keep exact scroll offset (scrolled={scrolled_y}, after_parchment={after_parchment_y})"
        );
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true),
            "app icon must remain fixed across consecutive light themes while auto-switch is OFF"
        );
        // Manual Dark/Light icon variant picker works while auto-switch is OFF.
        app.press("Light Icon")
            .expect("manually switches app icon to Light artwork while auto-switch is OFF");
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, false)
        );
        app.press("Obsidian")
            .expect("switches to Obsidian dark theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::Obsidian);
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, false),
            "manually chosen Light icon stays fixed even after switching to a Dark theme"
        );
        // Enabling the auto-switch toggle immediately aligns the icon with the active theme and
        // tracks subsequent Dark <-> Light theme switches live.
        app.press("Switch app icon with Light / Dark mode")
            .expect("enables automatic Light/Dark app icon switching");
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true),
            "enabling auto-switch immediately syncs icon to active Obsidian dark theme"
        );
        app.press("Ruby Forge")
            .expect("switches to Ruby Forge dark theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::RubyForge);
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true)
        );
        app.press("Quiet Light")
            .expect("switches to Quiet Light theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::QuietLight);
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, false),
            "auto-switch ON updates icon to Light when switching to Quiet Light"
        );
        app.press("Quiet Dark")
            .expect("switches to Quiet Dark theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::QuietDark);
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true),
            "auto-switch ON updates icon to Dark when switching to Quiet Dark"
        );
        app.press("Paper").expect("switches to Paper light theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::Paper);
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, false),
            "auto-switch ON updates icon to Light when switching to Paper"
        );
        app.press("Graphite").expect("restores Graphite dark theme");
        assert_eq!(theme::active_theme(), theme::AppTheme::Graphite);
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true)
        );
        // Turn auto-switch back OFF and restore Dark Icon + default Monolith icon.
        app.press("Switch app icon with Light / Dark mode")
            .expect("disables automatic Light/Dark app icon switching again");
        app.press("Dark Icon")
            .expect("restores manual Dark Icon artwork");
        app.press("0xC0DE").expect("restores default Monolith icon");
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::Monolith, true)
        );

        // Exercise Display & Font Scale card: custom % text inputs (UI scale + Font scale),
        // quick presets, and Reset Scales (100%).
        app.scroll("Theme & App Icon", px(460.0))
            .expect("scrolls Settings drawer down to Display & Font Scale");
        app.wait_for("Display & Font Scale")
            .expect("renders Display & Font Scale card");
        app.clear("Overall UI scale percent")
            .expect("clears default 100% UI scale text");
        app.type_text("Overall UI scale percent", "125")
            .expect("types custom 125% overall app UI scale");
        app.press("Apply UI")
            .expect("applies custom 125% overall app UI scale");
        assert_eq!(theme::active_ui_scale_percent(), 125);
        app.wait_for("UI 125% | Text 125%")
            .expect("displays active 125% UI scale and 125% effective text");
        app.clear("Overall font scale percent")
            .expect("clears default 100% font scale text");
        app.type_text("Overall font scale percent", "120")
            .expect("types custom 120% overall app font scale");
        app.press("Apply Font")
            .expect("applies custom 120% overall app font scale");
        assert_eq!(theme::active_font_scale_percent(), 120);
        app.wait_for("UI 125% | Text 150%")
            .expect("composes 125% UI x 120% Font = 150% effective text");
        app.press("Set UI scale 90%")
            .expect("applies 90% quick UI scale preset");
        assert_eq!(theme::active_ui_scale_percent(), 90);
        app.press("Reset Scales (100%)")
            .expect("resets both UI scale and font scale back to 100%");
        assert_eq!(theme::active_ui_scale_percent(), 100);
        assert_eq!(theme::active_font_scale_percent(), 100);

        // Verify Address Display Font picker and live EIP-55 legibility preview render cleanly.
        app.scroll("Display & Font Scale", px(260.0))
            .expect("scrolls to Address Display Font section");
        app.wait_for("Address Display Font")
            .expect("renders Address Display Font selector");
        app.wait_for("0x0000C0DE9858EfFD232B4033E47d90003D41EC34")
            .expect("renders live EIP-55 address font preview");

        // Animations tab inside dedicated Settings drawer.
        app.press("Animations")
            .expect("switches Settings drawer to Animations tab");
        app.press("Radar Sweep")
            .expect("selects Radar Sweep live search animation");
        app.wait_for("Animation Speed (150% / 1.50x)")
            .expect("renders default 150% (1.50x) animation speed");
        app.press("Increase animation speed")
            .expect("increases animation speed by 25%");
        app.wait_for("Animation Speed (175% / 1.75x)")
            .expect("updates animation speed heading to 175%");
        app.press("Set animation speed 225%")
            .expect("applies 225% animation speed preset");
        app.wait_for("Animation Speed (225% / 2.25x)")
            .expect("updates animation speed heading to 225%");
        app.clear("Animation speed percent")
            .expect("clears animation speed text input");
        app.type_text("Animation speed percent", "125")
            .expect("types custom 125% animation speed");
        app.press("Apply Speed")
            .expect("applies custom 125% animation speed");
        app.wait_for("Animation Speed (125% / 1.25x)")
            .expect("updates animation speed heading to 125%");
        app.press("Reset (150%)")
            .expect("resets animation speed back to default 150%");
        app.wait_for("Animation Speed (150% / 1.50x)")
            .expect("restores default 150% (1.50x) animation speed");
        app.scroll("Live Search Animations", px(260.0))
            .expect("scrolls Animations page down to auto-cycle and scan zone colors");
        app.wait_for("Auto-cycle animation each run")
            .expect("renders auto-cycle animation toggle");
        app.press("Before color Violet")
            .expect("sets Before animation color to Violet");
        app.press("Current color Cyan")
            .expect("sets Current animation color to Cyan");
        app.press("After color Crimson")
            .expect("sets After animation color to Crimson");
        app.press("Reset")
            .expect("resets Before/Current/After animation colors to defaults");

        // Privacy tab inside dedicated Settings drawer.
        app.press("Privacy")
            .expect("switches Settings drawer to Privacy tab");
        app.wait_for("Privacy & Capture Shield")
            .expect("renders privacy shield card inside Settings");
        app.press("Set clipboard timer 60s")
            .expect("updates clipboard auto-clear delay to 60s");
        app.wait_for("Auto-Clear Clipboard (60s)")
            .expect("displays updated 60s clipboard clear delay");
        app.press("Set clipboard timer 30s")
            .expect("restores default 30s clipboard clear delay");

        // Hardware page inside Quiet-patterned Settings.
        app.press("Hardware")
            .expect("switches Settings to Hardware page");
        app.wait_for("Compute Hardware")
            .expect("renders compute hardware group inside Settings");

        // About page inside Quiet-patterned Settings (Software Updates + Application metadata).
        app.press("About").expect("switches Settings to About page");
        app.wait_for("Software Updates")
            .expect("renders Software Updates group on About page");
        app.wait_for("Signed Release Updates")
            .expect("renders Signed Release Updates row on About page");
        if updater::UPDATER_COMPILED {
            app.wait_for("Check for Updates")
                .expect("renders manual Check for Updates button");
            app.wait_for("Update Channel")
                .expect("renders Stable/Beta update channel selector");
            app.press("Stable")
                .expect("switches update channel to Stable");
            app.press("Beta")
                .expect("switches update channel back to Beta");
            app.press("Check for updates on startup")
                .expect("toggles opt-in startup update checks on");
            app.press("Check for updates on startup")
                .expect("toggles opt-in startup update checks back off");
        } else {
            app.wait_for("Offline Build")
                .expect("renders Offline Build badge when updater feature is compiled out");
        }
        app.scroll("Software Updates", px(260.0))
            .expect("scrolls About page down to Application metadata");
        app.wait_for("Project Page")
            .expect("renders Quiet-style About page with project metadata");

        // Closing the standalone Settings window via OS window close button syncs settings_open!
        app.press_window_close("settings")
            .expect("closes standalone Settings window via OS close button");
        assert!(
            !app.window_ids()
                .expect("lists open windows after OS close")
                .iter()
                .any(|id| id == "settings"),
            "OS close button closes the standalone Settings window cleanly"
        );
        // Re-open and close via Back / Close arrow button as well.
        app.press("Settings")
            .expect("re-opens standalone Settings window");
        app.press("Close settings")
            .expect("closes Settings via Quiet Back/Close arrow");

        // Toggle secrets visibility and verify Privacy Lock re-masks them cleanly.
        app.press("Reveal Secrets").expect("reveals secrets");
        app.wait_for("Hide Secrets")
            .expect("button toggles to Hide Secrets");
        app.press("Lock").expect("invokes Privacy Lock");
        app.wait_for("Reveal Secrets")
            .expect("Privacy Lock re-masks secrets");

        // Toggle OS Privacy Shield directly from the merged titlebar pill (platform-accurate).
        #[cfg(target_os = "windows")]
        {
            app.press("Shield ON")
                .expect("disables Privacy Shield from header");
            app.wait_for("Shield OFF")
                .expect("header updates to Shield OFF");
            app.press("Shield OFF")
                .expect("re-enables Privacy Shield from header");
            app.wait_for("Shield ON")
                .expect("header updates back to Shield ON");
        }
        #[cfg(target_os = "macos")]
        {
            app.press("Shield Best-Effort")
                .expect("disables best-effort macOS Privacy Shield from header");
            app.wait_for("Shield OFF")
                .expect("header updates to Shield OFF");
            app.press("Shield OFF")
                .expect("re-enables best-effort macOS Privacy Shield from header");
            app.wait_for("Shield Best-Effort")
                .expect("header updates back to Shield Best-Effort");
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            app.wait_for("Shield N/A")
                .expect("header honestly reports Shield N/A on unsupported OS");
        }

        // Dynamic Prefix/Suffix pair rows & Multi-Regex engine toggle.
        app.press("Add Pair")
            .expect("adds second independent prefix/suffix pair");
        app.wait_for("OR Pair #2")
            .expect("renders second independent pair label");
        app.press("Add Regex")
            .expect("adds second regex pattern row");
        app.wait_for("Match ALL regex patterns (AND)")
            .expect("shows AND/OR regex toggle when multiple regex rows exist");
        app.press("PCRE (\\1)")
            .expect("switches regex engine to PCRE backtracking mode");
        app.wait_for(ecclesia_vanity_core::RegexEngine::PcreBackref.detail())
            .expect("displays active PCRE engine capability summary");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        theme::set_active_scales(prev_ui_scale, prev_font_scale);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[component]
    fn ControllerVerificationProbe() -> impl IntoElement {
        let dir = tempfile::tempdir().expect("tempdir");
        let vault_path = dir.path().join("test_vault.db");
        let settings_path = dir.path().join("settings.json");

        let ctrl = AppController::with_paths(
            vault_path,
            Some(settings_path.clone()),
            AppSettings {
                prevent_screen_capture: false,
                ..AppSettings::default()
            },
        );

        // Verify unencrypted vault defaults to ephemeral Memory-Only mode (M3) and switches to
        // SaveToVault automatically once encryption is enabled.
        assert_eq!(
            ctrl.run_storage_mode.get_untracked(),
            state::RunStorageMode::MemoryOnly
        );
        assert!(!ctrl.passphrase_input_visible.get_untracked());
        assert!(!ctrl.inspector_input_visible.get_untracked());

        // Verify global default split parts = 4 and per-item override works independently.
        assert_eq!(ctrl.effective_split_parts("live:1:1"), 4);
        ctrl.set_global_split_parts(5);
        assert_eq!(ctrl.effective_split_parts("live:1:1"), 5);
        ctrl.set_item_split_parts("live:1:1".to_owned(), 3);
        assert_eq!(ctrl.effective_split_parts("live:1:1"), 3);
        assert_eq!(ctrl.effective_split_parts("live:1:2"), 5);

        // Verify per-item Eye reveal toggle isolates individual cards and global toggle aligns all.
        assert!(!ctrl.is_item_revealed("live:1:1"));
        assert!(!ctrl.is_item_revealed("live:1:2"));
        ctrl.toggle_item_reveal("live:1:1".to_owned());
        assert!(ctrl.is_item_revealed("live:1:1"));
        assert!(!ctrl.is_item_revealed("live:1:2"));
        ctrl.toggle_global_reveal();
        assert!(ctrl.is_item_revealed("live:1:1"));
        assert!(ctrl.is_item_revealed("live:1:2"));
        ctrl.toggle_item_reveal("live:1:2".to_owned());
        assert!(ctrl.is_item_revealed("live:1:1"));
        assert!(!ctrl.is_item_revealed("live:1:2"));

        // Verify HD preset selection updates path and custom selection keeps manual editing open
        // for both wallet generation and Offline Wallet Inspector.
        ctrl.select_hd_preset("m/44'/60'/0'/0");
        assert_eq!(ctrl.hd_path.get_untracked(), "m/44'/60'/0'/0");
        ctrl.select_hd_preset(hd_presets::CUSTOM_HD_PRESET_ID);
        ctrl.set_custom_hd_path("m/44'/60'/7'/0/9".to_owned());
        assert_eq!(ctrl.hd_path.get_untracked(), "m/44'/60'/7'/0/9");
        ctrl.select_inspector_hd_preset("m/44'/60'/0'/0");
        assert_eq!(ctrl.inspector_hd_path.get_untracked(), "m/44'/60'/0'/0");
        ctrl.select_inspector_hd_preset(hd_presets::CUSTOM_HD_PRESET_ID);
        assert_eq!(
            ctrl.inspector_hd_preset.get_untracked(),
            hd_presets::CUSTOM_HD_PRESET_ID
        );

        // Verify multi-pair disjoint filter compilation via controller signals.
        let p0_id = ctrl.pair_rows.get_untracked()[0].id;
        ctrl.set_pair_prefix(p0_id, "0xcccc".to_owned());
        ctrl.set_pair_suffix(p0_id, "cccc".to_owned());
        ctrl.add_pair_row();
        let p1_id = ctrl.pair_rows.get_untracked()[1].id;
        ctrl.set_pair_prefix(p1_id, "0xaaaa".to_owned());
        ctrl.set_pair_suffix(p1_id, "aaaa".to_owned());
        let diff = ctrl
            .compiled_difficulty()
            .expect("multi-pair filter compiles");
        assert_eq!(diff.active_pairs, 2);

        // Verify custom clipboard auto-clear seconds and sidebar shrink/expand persistence.
        assert_eq!(ctrl.clipboard_clear_secs.get_untracked(), 30);
        ctrl.set_clipboard_clear_secs_text("75".to_owned());
        assert_eq!(ctrl.clipboard_clear_secs.get_untracked(), 75);
        ctrl.set_clipboard_clear_secs_text("0".to_owned());
        assert_eq!(
            ctrl.clipboard_clear_secs.get_untracked(),
            75,
            "invalid 0s input must preserve last valid delay"
        );
        ctrl.set_sidebar_width(452, true);
        assert_eq!(ctrl.sidebar_width.get_untracked(), 452);
        ctrl.shrink_sidebar();
        assert_eq!(ctrl.sidebar_width.get_untracked(), 408);
        ctrl.set_sidebar_collapsed(true);
        assert!(ctrl.sidebar_collapsed.get_untracked());

        // Verify all 4 header styles and dedicated Settings drawer controls.
        assert_eq!(
            ctrl.header_style.get_untracked(),
            theme::HeaderStyle::SlimCaptionBrand
        );
        ctrl.set_header_style(theme::HeaderStyle::FullHeightSplit);
        assert_eq!(
            ctrl.header_style.get_untracked(),
            theme::HeaderStyle::FullHeightSplit
        );
        ctrl.open_settings(state::SettingsTab::Privacy);
        assert!(ctrl.settings_open.get_untracked());
        assert!(ctrl.settings_undocked.get_untracked());
        assert_eq!(
            ctrl.settings_tab.get_untracked(),
            state::SettingsTab::Privacy
        );
        ctrl.set_settings_undocked(false);
        assert!(!ctrl.settings_undocked.get_untracked());
        ctrl.toggle_settings_docked();
        assert!(ctrl.settings_undocked.get_untracked());
        ctrl.set_settings_undocked(false);
        ctrl.close_settings();
        assert!(!ctrl.settings_open.get_untracked());

        // Verify 6-theme switching remembers last dark & light theme and persists cleanly.
        ctrl.set_theme(theme::AppTheme::RubyForge);
        assert_eq!(ctrl.theme.get_untracked(), theme::AppTheme::RubyForge);
        assert!(ctrl.dark_mode.get_untracked());
        ctrl.set_theme(theme::AppTheme::Parchment);
        assert_eq!(ctrl.theme.get_untracked(), theme::AppTheme::Parchment);
        assert!(!ctrl.dark_mode.get_untracked());
        ctrl.toggle_appearance();
        assert_eq!(
            ctrl.theme.get_untracked(),
            theme::AppTheme::RubyForge,
            "quick Dark/Light toggle restores last selected dark theme"
        );
        ctrl.toggle_appearance();
        assert_eq!(
            ctrl.theme.get_untracked(),
            theme::AppTheme::Parchment,
            "quick Dark/Light toggle restores last selected light theme"
        );

        // Verify customizable Before/Current/After animation colors (preset, hex, and reset).
        ctrl.set_anim_color(ui::search_anim::AnimColorSlot::Before, "violet");
        ctrl.set_anim_color_text(
            ui::search_anim::AnimColorSlot::Current,
            "#00FFCC".to_owned(),
        );
        ctrl.set_anim_color(ui::search_anim::AnimColorSlot::After, "crimson");
        let pal = ctrl.search_anim_colors.get_untracked();
        assert_eq!(pal.before, "violet");
        assert_eq!(pal.current, "#00ffcc");
        assert_eq!(pal.after, "crimson");

        // Verify UI scale, font scale custom % inputs, and app icon auto-switch toggle persistence.
        assert_eq!(ctrl.ui_scale_percent.get_untracked(), 100);
        assert_eq!(ctrl.font_scale_percent.get_untracked(), 100);
        assert!(!ctrl.app_icon_follow_theme.get_untracked());
        assert!(ctrl.app_icon_dark_variant.get_untracked());
        ctrl.apply_ui_scale_raw("135%");
        assert_eq!(ctrl.ui_scale_percent.get_untracked(), 135);
        ctrl.apply_ui_scale_raw("999");
        assert_eq!(ctrl.ui_scale_percent.get_untracked(), 200);
        ctrl.apply_ui_scale_raw("115");
        assert_eq!(ctrl.ui_scale_percent.get_untracked(), 115);
        ctrl.apply_font_scale_raw("90%");
        assert_eq!(ctrl.font_scale_percent.get_untracked(), 90);
        ctrl.set_app_icon_dark_variant(false);
        assert!(!ctrl.effective_icon_dark_untracked());
        ctrl.set_app_icon_follow_theme(true);
        assert!(ctrl.app_icon_follow_theme.get_untracked());

        // Verify system font discovery, selection, CSS stack formatting, persistence, and reset.
        let discovered = ctrl.system_fonts.get_untracked();
        assert!(
            !discovered.is_empty(),
            "controller discovers installed OS system fonts"
        );
        assert_eq!(
            ctrl.address_font_css().as_ref(),
            system_fonts::DEFAULT_MONO_STACK
        );
        let picked_font = discovered[0].family.clone();
        ctrl.set_address_font(picked_font.clone());
        assert_eq!(ctrl.address_font.get_untracked(), picked_font);
        assert!(ctrl.address_font_css().as_ref().contains(&picked_font));

        // Verify animation speed defaults (150% / 1.50x), stepping, clamping, and persistence.
        assert_eq!(ctrl.search_anim_speed_percent.get_untracked(), 150);
        ctrl.step_search_anim_speed(25);
        assert_eq!(ctrl.search_anim_speed_percent.get_untracked(), 175);
        ctrl.apply_search_anim_speed_raw("999");
        assert_eq!(ctrl.search_anim_speed_percent.get_untracked(), 300);
        ctrl.apply_search_anim_speed_raw("20");
        assert_eq!(ctrl.search_anim_speed_percent.get_untracked(), 50);
        ctrl.apply_search_anim_speed_raw("225%");
        assert_eq!(ctrl.search_anim_speed_percent.get_untracked(), 225);

        // Verify updater preferences default to strict zero-network manual mode and persist.
        assert!(!ctrl.auto_check_updates.get_untracked());
        assert_eq!(
            ctrl.update_channel.get_untracked(),
            updater::UpdateChannel::default()
        );
        assert!(ctrl.skipped_update_version.get_untracked().is_none());
        ctrl.set_update_channel(updater::UpdateChannel::Stable);
        ctrl.set_auto_check_updates(true);
        ctrl.skip_update_version("0.2.0".to_owned());

        // Verify crypto-safety restart guard blocks Install & Relaunch while searching.
        ctrl.running.set(true);
        ctrl.install_update_and_relaunch();
        assert!(
            ctrl.error_message
                .get_untracked()
                .as_deref()
                .is_some_and(|m| m.contains("Stop the active search")),
            "updater must refuse restarting while a vanity search is active"
        );
        ctrl.running.set(false);
        ctrl.error_message.set(None);

        // Verify persisted settings capture split_copy_parts, theme, scales, address_font, icon toggle, animation speed & colors, updater preferences, clipboard delay, and sidebar state.
        ctrl.set_search_anim(ui::search_anim::SearchAnimStyle::OrbitalPrism);
        ctrl.set_auto_cycle_search_anim(true);
        let reloaded = AppSettings::load_from(&settings_path);
        assert!(reloaded.auto_check_updates);
        assert_eq!(reloaded.update_channel, updater::UpdateChannel::Stable);
        assert_eq!(reloaded.skipped_update_version.as_deref(), Some("0.2.0"));
        ctrl.set_auto_check_updates(false);
        assert_eq!(reloaded.split_copy_parts, 5);
        assert_eq!(reloaded.theme, theme::AppTheme::Parchment);
        assert_eq!(reloaded.header_style, theme::HeaderStyle::FullHeightSplit);
        assert!(!reloaded.settings_undocked);
        assert!(!reloaded.dark_mode);
        assert_eq!(reloaded.ui_scale_percent, 115);
        assert_eq!(reloaded.font_scale_percent, 90);
        assert_eq!(reloaded.address_font, picked_font);
        ctrl.reset_address_font();
        assert!(ctrl.address_font.get_untracked().is_empty());
        assert_eq!(
            ctrl.address_font_css().as_ref(),
            system_fonts::DEFAULT_MONO_STACK
        );
        assert!(reloaded.app_icon_follow_theme);
        assert!(!reloaded.app_icon_dark_variant);
        assert_eq!(
            reloaded.search_anim,
            ui::search_anim::SearchAnimStyle::OrbitalPrism
        );
        assert_eq!(reloaded.search_anim_speed_percent, 225);
        ctrl.reset_search_anim_speed();
        assert_eq!(ctrl.search_anim_speed_percent.get_untracked(), 150);
        assert_eq!(reloaded.search_anim_colors.before, "violet");
        assert_eq!(reloaded.search_anim_colors.current, "#00ffcc");
        assert_eq!(reloaded.search_anim_colors.after, "crimson");
        assert!(reloaded.auto_cycle_search_anim);
        assert_eq!(reloaded.clipboard_clear_secs, 75);
        assert_eq!(reloaded.sidebar_width, 408);
        assert!(reloaded.sidebar_collapsed);

        ctrl.reset_anim_colors();
        assert_eq!(
            ctrl.search_anim_colors.get_untracked(),
            ui::search_anim::SearchAnimPalette::default()
        );

        // Verify enabling vault encryption auto-switches MemoryOnly -> SaveToVault,
        // and encrypted backup export + restore round-trips through AppController.
        ctrl.vault_pass_input.set("controller-vault-pw".to_owned());
        ctrl.vault_pass_confirm
            .set("controller-vault-pw".to_owned());
        ctrl.enable_vault_encryption();
        assert!(ctrl.vault_encrypted.get_untracked());
        assert!(ctrl.vault_unlocked.get_untracked());
        assert_eq!(
            ctrl.run_storage_mode.get_untracked(),
            state::RunStorageMode::SaveToVault
        );

        // Export an encrypted backup via VaultStore and restore it into a second encrypted controller.
        let backup_file = dir.path().join("ctrl_backup.evault.json");
        {
            let store = ecclesia_vanity_store::VaultStore::open(dir.path().join("test_vault.db"))
                .expect("open vault");
            let cipher = store.unlock("controller-vault-pw").expect("unlock");
            let sample = ecclesia_vanity_core::derive_wallet_from_mnemonic(
                "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
                "backup-pass",
                &"m/44'/60'/0'/0/0".parse().expect("path"),
            )
            .expect("derive");
            store
                .insert_wallet_with_cipher(&sample, Some(&cipher))
                .expect("insert");
            store
                .export_encrypted_backup_with_params(
                    &backup_file,
                    "backup-seal-pw",
                    Some(&cipher),
                    ecclesia_vanity_store::KdfParams::FAST_TEST,
                )
                .expect("export backup");
            store.clear_all().expect("clear");
        }
        ctrl.refresh_vault();
        assert_eq!(ctrl.vault_total.get_untracked(), 0);
        ctrl.export_pass_input.set("backup-seal-pw".to_owned());
        let report = ctrl
            .restore_encrypted_backup_from_path(backup_file)
            .expect("restore backup via controller");
        assert_eq!(report.inserted, 1);
        assert_eq!(ctrl.vault_total.get_untracked(), 1);
        assert!(ctrl.export_pass_input.get_untracked().is_empty());

        // Verify load_more_vault advances the Vault pagination window by +200.
        assert_eq!(ctrl.vault_limit.get_untracked(), 200);
        ctrl.load_more_vault();
        assert_eq!(ctrl.vault_limit.get_untracked(), 400);

        view().child(text("CONTROLLER_OK"))
    }

    #[test]
    fn controller_handles_separate_runs_per_item_eye_and_out_of_order_split_copy() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        let prev_ui_scale = theme::active_ui_scale_percent();
        let prev_font_scale = theme::active_font_scale_percent();

        let mut app = Headless::start(EngineConfig::new(windowed_root::<
            ControllerVerificationProbe,
        >()))
        .expect("start controller verification probe");
        app.wait_for_within("CONTROLLER_OK", std::time::Duration::from_secs(20))
            .expect("controller assertions succeed inside reactive runtime");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        theme::set_active_scales(prev_ui_scale, prev_font_scale);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[component]
    fn IsolatedSearchHarness() -> impl IntoElement {
        let dir = std::env::temp_dir().join(format!(
            "ecclesia_vanity_e2e_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ctrl = AppController::with_paths(
            dir.join("vault.db"),
            None,
            AppSettings {
                prevent_screen_capture: false,
                ..AppSettings::default()
            },
        );
        // Configure an instant CPU dry-run finding 2 matches per run so two consecutive runs
        // finish deterministically in milliseconds without touching user settings or vault.
        ctrl.use_gpu.set(false);
        ctrl.set_wallet_mode(state::WalletModeKind::PrivateKey);
        ctrl.set_run_storage_mode(state::RunStorageMode::DryRun);
        ctrl.limit_text.set("2".to_owned());
        let p0_id = ctrl.pair_rows.get_untracked()[0].id;
        ctrl.set_pair_prefix(p0_id, "0x0".to_owned());
        ctrl.set_pair_suffix(p0_id, String::new());

        let header_sig = ctrl.header_style;
        let ui_scale_sig = ctrl.ui_scale_percent;
        let font_scale_sig = ctrl.font_scale_percent;
        let c_settings_win = ctrl.clone();
        view()
            .child(
                app_window()
                    .id("isolated-e2e")
                    .title("Ecclesia Vanity Test")
                    .default_size(size(px(1280.0), px(820.0)))
                    .attributes(move || {
                        hidden_titlebar_attrs(
                            header_sig.get(),
                            ui_scale_sig.get(),
                            font_scale_sig.get(),
                        )
                    })
                    .content(move || ui::workbench(ctrl.clone())),
            )
            .child(settings_popup_window(c_settings_win, false))
    }

    #[test]
    fn headless_two_consecutive_runs_separate_index_eye_and_split_copy() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();

        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(Root::of::<IsolatedSearchHarness>().tokens(tokens));
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start isolated headless workbench");

        app.wait_for("Start Search")
            .expect("workbench mounts Start Search CTA");

        // Regression guard: dynamically add Pair/Regex rows, open Settings, switch themes AND
        // header styles (both of which rebuild workbench_body), close Settings, and verify
        // Start Search + difficulty/ETA stay 100% live!
        app.press("Add Pair").expect("adds dynamic pair row #2");
        app.press("Add Regex").expect("adds dynamic regex row #2");
        app.press("Settings").expect("opens Settings drawer");
        app.press("Parchment")
            .expect("switches theme to Parchment after adding dynamic rows");
        app.press(theme::HeaderStyle::FullHeightSplit.label())
            .expect("switches header style to Design B after adding dynamic rows");
        app.press("Obsidian")
            .expect("switches theme to Obsidian after adding dynamic rows");
        app.press(theme::HeaderStyle::SlimCaptionBrand.label())
            .expect("switches header style back to Design D");
        app.press("Close settings")
            .expect("closes Settings drawer before starting search");

        // Run #1: start search and wait for Run #1 completion with 2 indexed matches (#1, #2).
        app.press("Start Search").expect("start Run #1");
        app.wait_for("Run #1").expect("renders Run #1 header");
        app.wait_for("2 / 2 matches")
            .expect("Run #1 reaches 2 matches");
        app.wait_for("Completed")
            .expect("Run #1 transitions to Completed");
        app.wait_for("#1").expect("renders left-side index #1");
        app.wait_for("#2").expect("renders left-side index #2");
        app.wait_for("P4")
            .expect("renders default 4-part split copy chips P1..P4");

        // Per-item Eye toggle: reveal item #1 individually without toggling global Reveal Secrets.
        app.press("Reveal secret #1")
            .expect("clicks individual Eye icon on item #1");
        app.wait_for("Hide secret #1")
            .expect("item #1 Eye toggles to Hide state");
        app.wait_for("Reveal Secrets")
            .expect("global Reveal Secrets remains masked");

        // Out-of-order sectioned copy: copy P4, then P3, then P1, then P2!
        app.press("Copy P4 #1").expect("copies P4 first");
        app.press("Copy P3 #1").expect("copies P3 second");
        app.press("Copy P1 #1").expect("copies P1 third");
        app.press("Copy P2 #1").expect("copies P2 last");
        app.wait_for("Copied P2 (hex 17-32) [4/4 copied] to clipboard (auto-clearing in 30s)")
            .expect("tracks all 4 out-of-order copied parts");

        // Per-item split override: cycle item #1 from 4 Parts -> 5 Parts (P5 appears!).
        app.press("Override split parts #1")
            .expect("overrides split parts for item #1");
        app.wait_for("Split: 5 Parts")
            .expect("item #1 updates to 5 Parts");
        app.wait_for("P5").expect("P5 chip appears on item #1");

        // Run #2: start a second run and verify both Run #2 and Run #1 are shown separately,
        // and that Run #2 starts fresh with default 4 Parts (no leakage from Run #1 override).
        app.press("Start Search").expect("start Run #2");
        app.wait_for("Run #2")
            .expect("renders separate Run #2 header");
        app.wait_for("Run #1")
            .expect("retains separate Run #1 header below Run #2");
        app.wait_for("Split: 4 Parts")
            .expect("Run #2 items keep global 4 Parts default");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[component]
    fn MidSearchAndPresetHarness() -> impl IntoElement {
        let dir = std::env::temp_dir().join(format!(
            "ecclesia_vanity_midsearch_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ctrl = AppController::with_paths(
            dir.join("vault.db"),
            Some(dir.join("settings.json")),
            AppSettings {
                prevent_screen_capture: false,
                ..AppSettings::default()
            },
        );
        // Very hard 8-nibble target so the CPU search runs continuously until we force-stop it!
        // Pin to 1 worker thread so the headless test runtime never gets starved under parallel CI.
        ctrl.use_gpu.set(false);
        ctrl.cpu_threads_text.set("1".to_owned());
        ctrl.set_wallet_mode(state::WalletModeKind::PrivateKey);
        ctrl.set_run_storage_mode(state::RunStorageMode::DryRun);
        ctrl.limit_text.set("5".to_owned());
        let p0_id = ctrl.pair_rows.get_untracked()[0].id;
        ctrl.set_pair_prefix(p0_id, "0xdeadbeef".to_owned());
        ctrl.set_pair_suffix(p0_id, "cafe".to_owned());

        let header_sig = ctrl.header_style;
        let ui_scale_sig = ctrl.ui_scale_percent;
        let font_scale_sig = ctrl.font_scale_percent;
        let phase_sig = ctrl.anim_phase;
        let c_settings_win = ctrl.clone();
        view()
            .child(
                app_window()
                    .id("midsearch-harness")
                    .title("Ecclesia Vanity Mid-Search Test")
                    .default_size(size(px(1280.0), px(820.0)))
                    .attributes(move || {
                        hidden_titlebar_attrs(
                            header_sig.get(),
                            ui_scale_sig.get(),
                            font_scale_sig.get(),
                        )
                    })
                    .content(move || {
                        view()
                            .flex_1()
                            .flex_col()
                            .child(ui::workbench(ctrl.clone()))
                            .child(
                                // Expose quantized animation tick counter for deterministic headless verification.
                                text(move || {
                                    format!("ANIM_TICK_{}", (phase_sig.get() * 100.0) as u64)
                                })
                                .h(px(1.0)),
                            )
                    }),
            )
            .child(settings_popup_window(c_settings_win, false))
    }

    #[test]
    fn headless_mid_search_theme_switch_force_stop_and_saved_runs() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        theme::set_active_theme(theme::AppTheme::Graphite);

        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(
            Root::of::<MidSearchAndPresetHarness>()
                .tokens(tokens)
                .appearance(Appearance::Dark),
        );
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start mid-search headless workbench");

        app.wait_for("Start Search").expect("mounts Start Search");
        app.press("Start Search")
            .expect("starts hard ongoing search");
        app.wait_for("Stop Search")
            .expect("flips to Stop Search immediately");
        app.wait_for("Searching Live")
            .expect("displays live search animation banner");

        // Switch themes AND header layouts MID-SEARCH! Because tasks run under AppController's
        // root Owner, neither the search poller nor the 30 fps animation ticker may be cancelled.
        app.press("Light")
            .expect("toggles Light theme while search is running");
        app.wait_for("Dark")
            .expect("titlebar flips to Dark button after mid-search Light toggle");
        app.press("Settings")
            .expect("opens Settings while search is running");
        app.wait_for("Obsidian")
            .expect("Settings drawer renders Obsidian theme tile mid-search");
        app.press("Obsidian")
            .expect("switches to Obsidian mid-search");
        app.press(theme::HeaderStyle::UnifiedStudio.label())
            .expect("switches to Design A mid-search");
        app.press("Parchment")
            .expect("switches to Parchment mid-search");
        app.press("Close settings").expect("closes Settings");

        // Confirm animation phase continues advancing AFTER mid-search theme switches!
        let tick_before = app
            .screen()
            .texts()
            .into_iter()
            .find_map(|t| {
                t.strip_prefix("ANIM_TICK_")
                    .and_then(|n| n.parse::<u64>().ok())
            })
            .expect("reads anim tick before wait");
        app.wait(std::time::Duration::from_millis(160))
            .expect("advances headless runtime 160ms");
        let tick_after = app
            .screen()
            .texts()
            .into_iter()
            .find_map(|t| {
                t.strip_prefix("ANIM_TICK_")
                    .and_then(|n| n.parse::<u64>().ok())
            })
            .expect("reads anim tick after wait");
        assert!(
            tick_after > tick_before,
            "search animation must keep ticking after mid-search theme switches (before={tick_before}, after={tick_after})"
        );
        assert!(
            app.screen().matches("Stop Search").unwrap_or(false),
            "search must stay actively running across mid-search theme switches"
        );

        // Instant force-stop: pressing Stop Search unlocks the UI immediately!
        app.press("Stop Search")
            .expect("force-stops ongoing search immediately");
        app.wait_for("Start Search")
            .expect("Stop Search immediately restores Start Search");
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|t| t.contains("Force-stopped")),
            "status strip confirms immediate force-stop"
        );

        // Save Last Run under a custom name and verify one-click Load restores all settings!
        app.type_text("Preset name for last run", "DeadBeef Cafe Run")
            .expect("types preset name for last run");
        app.press("Save Last Run")
            .expect("saves last run under custom name");
        app.wait_for("DeadBeef Cafe Run")
            .expect("renders newly saved run preset in Saved Runs card");

        // Mutate sidebar settings away from the saved run, then click Load to restore them.
        app.press("BIP-39 Mnemonic")
            .expect("switches away from saved Direct Key mode");
        app.wait_for("Seed Length")
            .expect("confirms switched to Mnemonic mode");
        app.press("Load preset DeadBeef Cafe Run")
            .expect("loads saved run preset");
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|t| t.contains("Loaded saved run \"DeadBeef Cafe Run\"")),
            "confirms preset loaded back into sidebar"
        );
        assert!(
            !app.screen().matches("Seed Length").unwrap_or(false),
            "loading Direct Key preset must restore Private Key Only mode"
        );

        // Delete saved preset cleanly.
        app.press("Delete preset DeadBeef Cafe Run")
            .expect("deletes saved run preset");
        app.wait_for("Deleted saved run \"DeadBeef Cafe Run\"")
            .expect("confirms saved preset deleted");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[component]
    fn SecurityAndInspectorHarness() -> impl IntoElement {
        let dir = std::env::temp_dir().join(format!(
            "ecclesia_vanity_sec_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ctrl = AppController::with_paths(
            dir.join("vault.db"),
            Some(dir.join("settings.json")),
            AppSettings {
                prevent_screen_capture: false,
                ..AppSettings::default()
            },
        );
        ctrl.use_gpu.set(false);
        ctrl.set_wallet_mode(state::WalletModeKind::PrivateKey);
        ctrl.set_run_storage_mode(state::RunStorageMode::SaveToVault);
        ctrl.limit_text.set("2".to_owned());
        let p0_id = ctrl.pair_rows.get_untracked()[0].id;
        ctrl.set_pair_prefix(p0_id, "0x0".to_owned());
        ctrl.set_pair_suffix(p0_id, String::new());
        ctrl.create2_deployer
            .set("0x00000000000000000000000000000000deadbeef".to_owned());
        ctrl.create2_init_code_hash
            .set("0xbc36789e7a1e281436464229828f817d6612f7b477d66591ff96a9e064bcc98a".to_owned());

        let header_sig = ctrl.header_style;
        let ui_scale_sig = ctrl.ui_scale_percent;
        let font_scale_sig = ctrl.font_scale_percent;
        let c_settings_win = ctrl.clone();
        view()
            .child(
                app_window()
                    .id("security-inspector-harness")
                    .title("Ecclesia Vanity Security Test")
                    .default_size(size(px(1280.0), px(820.0)))
                    .attributes(move || {
                        hidden_titlebar_attrs(
                            header_sig.get(),
                            ui_scale_sig.get(),
                            font_scale_sig.get(),
                        )
                    })
                    .content(move || ui::workbench(ctrl.clone())),
            )
            .child(settings_popup_window(c_settings_win, false))
    }

    #[test]
    fn headless_encrypted_vault_create2_memory_only_and_offline_inspector() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        theme::set_active_theme(theme::AppTheme::Graphite);

        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(
            Root::of::<SecurityAndInspectorHarness>()
                .tokens(tokens)
                .appearance(Appearance::Dark),
        );
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start security harness");

        // 1. Enable Argon2id + AES-256-GCM encrypted vault from Settings -> Privacy.
        app.wait_for("Settings").expect("mounts Settings");
        app.press("Settings").expect("opens Settings");
        app.press("Privacy").expect("switches to Privacy tab");
        app.wait_for("Encrypted Vault at Rest (Argon2id + AES-256-GCM)")
            .expect("shows encrypted vault panel");
        app.type_text("New vault master password", "pq-vault-master-2026")
            .expect("types new password");
        app.type_text("Confirm vault master password", "pq-vault-master-2026")
            .expect("types confirm password");
        app.press("Encrypt Vault (AES-256-GCM)")
            .expect("enables vault encryption");
        app.wait_for("Lock Vault Now")
            .expect("vault is now encrypted and unlocked");
        app.press("Close settings").expect("closes Settings");

        // 2. Run a live search persisting 2 matches into the encrypted vault.
        app.press("Start Search")
            .expect("starts encrypted live run");
        app.wait_for("2 / 2 matches")
            .expect("completes 2 verified encrypted matches");
        app.wait_for("Start Search").expect("run finished");

        // 3. Lock the vault and confirm Vault tab demands unlock + blocks Vault-mode writes,
        //    while Memory-Only CREATE2 grinding succeeds cleanly without touching vault.db!
        app.press("Settings").expect("reopens Settings");
        app.press("Privacy").expect("switches to Privacy tab");
        app.press("Lock Vault Now").expect("locks encrypted vault");
        app.wait_for("Unlock Vault")
            .expect("shows Unlock Vault button");
        app.press("Close settings").expect("closes Settings");

        app.press("SQLite Vault").expect("opens SQLite Vault tab");
        app.wait_for("Encrypted SQLite Vault Locked")
            .expect("shows locked vault prompt");

        // Starting a Vault-mode run while locked must report an actionable guard error.
        app.press("Start Search")
            .expect("attempts start while vault locked");
        app.wait_for(
            "Encrypted vault is locked - unlock it in Settings -> Privacy or switch to Memory-Only mode",
        )
        .expect("blocks write to locked encrypted vault");

        // Switch to CREATE2 Salt + Memory-Only and verify deterministic EIP-1014 grinding works!
        app.press("CREATE2 Salt").expect("switches to CREATE2 mode");
        app.press("Memory-Only")
            .expect("switches to ephemeral Memory-Only mode");
        app.press("Start Search")
            .expect("starts CREATE2 Memory-Only run");
        app.wait_for("CREATE2 Salt (PQ-Upgradable)")
            .expect("renders CREATE2 run header");
        app.wait_for("Start Search").expect("CREATE2 run finished");
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|t| t.starts_with("CREATE2 Salt: 0x")),
            "renders verified CREATE2 salt result"
        );

        // 4. Unlock the encrypted vault inline in SQLite Vault tab and confirm 2 rows decrypt,
        //    then verify two-step single-wallet delete confirmation (Cancel -> Delete -> Confirm).
        app.press("SQLite Vault")
            .expect("switches back to SQLite Vault");
        app.type_text("Vault unlock password", "pq-vault-master-2026")
            .expect("types master password inline");
        app.press("Unlock Vault").expect("unlocks vault inline");
        app.wait_for("Keystore V3")
            .expect("renders decrypted vault cards with Keystore V3 export");
        app.wait_for("Restore Backup")
            .expect("renders Restore Backup toolbar button");
        app.press("Delete >> nth=0")
            .expect("arms two-step delete confirmation on first vault card");
        app.wait_for("Confirm Delete")
            .expect("shows Confirm Delete button before deleting");
        app.press("Cancel")
            .expect("cancels armed single-wallet deletion cleanly");
        app.press("Delete >> nth=0")
            .expect("re-arms single-wallet delete");
        app.press("Confirm Delete")
            .expect("confirms deletion of one vault wallet");
        app.wait_for("Deleted vault entry #2")
            .expect("confirms single vault row deleted");

        // 5. Exercise Offline Wallet Inspector with messy whitespace/tabs (H1 regression test)
        //    and verify masked input + Eye toggle (L9).
        app.press("Inspector").expect("opens Offline Inspector tab");
        app.wait_for("Offline Wallet Inspector & Verifier")
            .expect("renders Offline Inspector card");
        app.wait_for("Inspector HD Derivation Path")
            .expect("renders HD derivation path preset dropdown in Offline Inspector");
        app.wait_for("Show inspector input")
            .expect("inspector mnemonic input is masked by default");
        app.press("Show inspector input")
            .expect("reveals inspector input via Eye button");
        app.wait_for("Hide inspector input")
            .expect("inspector Eye button flips to Hide");
        app.type_text(
            "Inspector mnemonic or private key",
            "  abandon   abandon\tabandon abandon abandon abandon abandon abandon abandon abandon abandon   about  ",
        )
        .expect("types messy-whitespace 12w mnemonic");
        app.press("Verify Offline")
            .expect("runs offline verification");
        app.wait_for("0x9858EfFD232B4033E47d90003D41EC34EcaEda94")
            .expect("canonicalizes whitespace and verifies exact BIP-44 Ethereum index-0 address");
        app.wait_for("m/44'/60'/0'/0/4")
            .expect("derives 5 sequential accounts");

        // 6. Lock the encrypted vault and test two-step Reset Encrypted Vault directly from the
        //    Locked Vault screen (Cancel keeps it locked; Confirm deletes old items & resets).
        app.press("Lock")
            .expect("locks encrypted vault via header Lock");
        app.press("SQLite Vault")
            .expect("switches back to SQLite Vault");
        app.wait_for("Encrypted SQLite Vault Locked")
            .expect("vault is locked again");
        app.press("Reset Encrypted Vault")
            .expect("arms two-step Reset Encrypted Vault");
        app.wait_for("Confirm Reset Vault")
            .expect("shows destructive Confirm Reset Vault button");
        app.press("Cancel")
            .expect("cancels armed Reset Encrypted Vault safely");
        app.wait_for("Encrypted SQLite Vault Locked")
            .expect("canceling reset keeps encrypted vault locked");
        app.press("Reset Encrypted Vault")
            .expect("re-arms Reset Encrypted Vault");
        app.press("Confirm Reset Vault")
            .expect("confirms encrypted vault reset");
        app.wait_for("SQLite vault is empty")
            .expect("reset deletes old saved wallets and clears encryption");
        app.wait_for(
            "Memory-Only mode is active by default until you encrypt your vault or select Vault in Run Storage Policy. Use Save Live to Vault on Live Matches, or switch to Vault mode to persist runs here.",
        )
        .expect("empty vault message reflects Memory-Only default (N13)");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[test]
    fn headless_narrow_viewport_has_zero_overlap_or_clipping_across_all_headers_and_settings() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        let prev_ui_scale = theme::active_ui_scale_percent();
        let prev_font_scale = theme::active_font_scale_percent();
        theme::set_active_theme(theme::AppTheme::Graphite);
        theme::set_active_scales(100, 100);

        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(
            Root::of::<IsolatedGalleryHarness>()
                .tokens(tokens)
                .appearance(Appearance::Dark),
        );
        cfg.environment.os = nsh_core::platform::Os::Windows;
        cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start headless NSH engine");
        app.wait_for("Start Search").expect("initial render ready");
        assert!(
            app.screen().matches("OpenCL Ready").unwrap_or(false)
                || app.screen().matches("No OpenCL GPU").unwrap_or(false)
                || app.screen().matches("CPU Ready").unwrap_or(false),
            "wide 1280px Design D titlebar must display the centered status pill instead of prematurely compacting"
        );

        let assert_in_bounds = |app: &Headless, query: &str, max_right: f32, ctx: &str| {
            let layout = app
                .screen()
                .layout(query)
                .unwrap_or_else(|e| panic!("[{ctx}] layout query failed for {query:?}: {e}"))
                .unwrap_or_else(|| panic!("[{ctx}] element {query:?} not found on screen"));
            let left = layout.bounds.origin.x.0;
            let right = left + layout.bounds.size.width.0;
            assert!(
                left >= -0.5 && right <= max_right + 1.0,
                "[{ctx}] element {query:?} overflowed bounds: left={left:.1}, right={right:.1}, max_right={max_right:.1}"
            );
            (left, right)
        };

        for style in theme::HeaderStyle::ALL {
            // Switch style via standalone Settings at wide width first.
            app.set_viewport(Size::new(px(1280.0), px(820.0)))
                .expect("restores wide viewport");
            app.press("Settings").expect("opens Settings");
            app.wait_for(style.label()).expect("renders style tile");
            app.press(style.label())
                .unwrap_or_else(|e| panic!("selects {}: {e}", style.label()));
            app.press("Close settings").expect("closes Settings");

            for (vw, vh) in [(950.0_f32, 700.0_f32), (740.0_f32, 560.0_f32)] {
                let ctx = format!("{} @ {}x{}", style.badge(), vw as u32, vh as u32);
                app.set_viewport(Size::new(px(vw), px(vh)))
                    .unwrap_or_else(|e| panic!("[{ctx}] set_viewport failed: {e}"));
                app.wait_for("Start Search")
                    .unwrap_or_else(|e| panic!("[{ctx}] Start Search missing: {e}"));

                // Every header action must stay clear of the 76pt 2cm drag buffer + right window edge.
                let header_limit = vw - 74.0;
                let (_, lock_r) = assert_in_bounds(&app, "Lock", header_limit, &ctx);
                let (theme_l, theme_r) = assert_in_bounds(&app, "Light", header_limit, &ctx);
                let (set_l, set_r) = assert_in_bounds(&app, "Settings", header_limit, &ctx);
                let (start_l, _) = assert_in_bounds(&app, "Start Search", header_limit, &ctx);
                assert!(
                    lock_r <= theme_l + 0.5 && theme_r <= set_l + 0.5 && set_r <= start_l + 0.5,
                    "[{ctx}] header buttons overlapped: lock_r={lock_r:.1}, theme=({theme_l:.1}..{theme_r:.1}), set=({set_l:.1}..{set_r:.1}), start_l={start_l:.1}"
                );

                // Every results toolbar button (including Clear Live!) must wrap cleanly inside viewport.
                for btn in [
                    "Reveal Secrets",
                    "Backup Live",
                    "Restore Backup",
                    "Export Live CSV",
                    "Export Live JSON",
                    "Clear Live",
                ] {
                    assert_in_bounds(&app, btn, vw, &ctx);
                }

                // Telemetry labels stay inside viewport.
                for stat in ["RATE", "CHECKED", "MATCHED", "ELAPSED", "EST. ETA"] {
                    assert_in_bounds(&app, stat, vw, &ctx);
                }

                // Tab switching remains reachable even when Design B relocates tabs below.
                app.press("Inspector")
                    .unwrap_or_else(|e| panic!("[{ctx}] Inspector tab press failed: {e}"));
                app.wait_for("Offline Wallet Inspector & Verifier")
                    .unwrap_or_else(|e| panic!("[{ctx}] Inspector view missing: {e}"));
                app.press("Live Matches")
                    .unwrap_or_else(|e| panic!("[{ctx}] Live Matches tab press failed: {e}"));
            }
        }

        // Verify narrow docked Settings (740x560) and narrow standalone Settings (620x460).
        app.set_viewport(Size::new(px(740.0), px(560.0)))
            .expect("sets narrow viewport for Settings");
        app.press("Settings").expect("opens standalone Settings");
        app.wait_for("Header & Titlebar Style")
            .expect("Settings renders");
        app.press("Dock")
            .expect("docks Settings inside narrow main window");
        app.wait_for("Undock")
            .expect("docked Settings renders Undock");
        assert_in_bounds(&app, "Undock", 740.0, "Docked Settings @ 740x560");
        assert_in_bounds(&app, "Close settings", 740.0, "Docked Settings @ 740x560");
        app.press("Undock").expect("undocks Settings back out");
        app.wait_for("Dock")
            .expect("standalone Settings renders Dock");
        app.set_viewport(Size::new(px(620.0), px(460.0)))
            .expect("shrinks standalone Settings to 620x460 min size");
        app.wait_for("Header & Titlebar Style")
            .expect("narrow standalone Settings still renders cleanly");
        assert_in_bounds(&app, "Dock", 620.0, "Standalone Settings @ 620x460");
        assert_in_bounds(
            &app,
            "Close settings",
            620.0,
            "Standalone Settings @ 620x460",
        );

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        theme::set_active_scales(prev_ui_scale, prev_font_scale);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[component]
    fn V2ReviewRegressionHarness() -> impl IntoElement {
        let dir = std::env::temp_dir().join(format!(
            "ecclesia_vanity_v2_review_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ctrl = AppController::with_paths(
            dir.join("vault.db"),
            Some(dir.join("settings.json")),
            AppSettings::default(),
        );
        // Fast CPU CREATE2 config with empty prefix (matches every salt in ~2ms even in debug)
        // and limit 600 (> MAX_ENTRIES_PER_RUN = 500) to exercise N1 Memory-Only cap without
        // dropping keys.
        ctrl.use_gpu.set(false);
        ctrl.set_wallet_mode(crate::state::WalletModeKind::Create2);
        ctrl.create2_deployer
            .set("0x4e59b44847b379578588920ca78fbf26c0b4956c".to_owned());
        ctrl.create2_init_code_hash
            .set("0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned());
        ctrl.set_run_storage_mode(crate::state::RunStorageMode::MemoryOnly);
        ctrl.pair_rows.update(|rows| {
            if let Some(first) = rows.first_mut() {
                first.prefix = String::new();
                first.suffix = String::new();
            }
        });
        ctrl.limit_text.set("600".to_owned());
        ctrl.cpu_threads_text.set("2".to_owned());

        let header_sig = ctrl.header_style;
        let ui_scale_sig = ctrl.ui_scale_percent;
        let font_scale_sig = ctrl.font_scale_percent;
        let c_settings_win = ctrl.clone();
        let c_ctrl_ui = ctrl.clone();
        view()
            .child(
                app_window()
                    .id("v2-review-main")
                    .title("Ecclesia Vanity")
                    .default_size(size(px(1280.0), px(820.0)))
                    .attributes(move || {
                        hidden_titlebar_attrs(
                            header_sig.get(),
                            ui_scale_sig.get(),
                            font_scale_sig.get(),
                        )
                    })
                    .content(move || ui::workbench(c_ctrl_ui.clone())),
            )
            .child(settings_popup_window(c_settings_win, false))
    }

    #[test]
    fn headless_v2_review_n1_memory_only_cap_save_clear_and_n13_empty_vault() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        theme::set_active_theme(theme::AppTheme::Graphite);

        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(
            Root::of::<V2ReviewRegressionHarness>()
                .tokens(tokens)
                .appearance(Appearance::Dark),
        );
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start v2 review regression harness");

        // N13: Empty vault view reflects Memory-Only default.
        app.wait_for("SQLite Vault").expect("renders tabs");
        app.press("SQLite Vault").expect("switches to vault tab");
        app.wait_for(
            "Memory-Only mode is active by default until you encrypt your vault or select Vault in Run Storage Policy. Use Save Live to Vault on Live Matches, or switch to Vault mode to persist runs here.",
        )
        .expect("empty vault message mentions Memory-Only default");
        app.press("Live Matches")
            .expect("switches back to Live Matches");

        // N1: Memory-Only run with limit 600 pauses cleanly at 500 with zero dropped keys.
        app.press("Start Search")
            .expect("starts Memory-Only run with 600 requested");
        app.wait_for("500 / 500 matches")
            .expect("Memory-Only pauses at 500-match cap instead of silently dropping keys");
        app.wait_for(
            "Memory-Only buffer reached 500 matches - search paused so no keys are dropped. Save to Vault or Export Live Matches before continuing.",
        )
        .expect("surfaces clear pause warning banner");
        app.wait_for("Save Live to Vault")
            .expect("offers one-click bulk Save Live to Vault");
        app.wait_for("Backup Live")
            .expect("Live Matches toolbar offers live encrypted backup");

        // N1: Clear Live requires two-step confirmation while unsaved Memory-Only matches exist.
        app.press("Clear Live")
            .expect("arms two-step discard confirmation");
        app.wait_for("Confirm Discard Live")
            .expect("shows Confirm Discard Live button");
        app.press("Cancel")
            .expect("cancels Clear Live without losing matches");
        app.wait_for("500 / 500 matches")
            .expect("all 500 matches preserved after cancel");

        // N1: Bulk Save Live to Vault persists all 500 rows to SQLite and clears unsaved state.
        app.press("Save Live to Vault")
            .expect("saves all 500 live matches to SQLite vault");
        app.wait_for(
            "Saved 500 live match(es) to SQLite vault (unencrypted vault; encrypt in Settings -> Privacy)",
        )
        .expect("confirms all 500 live matches saved");

        // Once persisted, Clear Live clears immediately with zero unsaved keys at risk.
        app.press("Clear Live")
            .expect("clears already-persisted live matches cleanly");
        app.wait_for("No live matches yet")
            .expect("live matches list cleared cleanly");

        // Switch to SQLite Vault tab and confirm all 500 saved wallets are available (paginated).
        app.press("SQLite Vault").expect("opens vault tab");
        app.wait_for("Load More (+200)")
            .expect("vault contains all 500 saved matches with Load More pagination");
        app.wait_for("Showing newest 200 of 500 wallets")
            .expect("vault pagination summary confirms all 500 saved matches");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }

    #[component]
    fn N4N6ReviewHarness() -> impl IntoElement {
        let dir = std::env::temp_dir().join(format!(
            "ecclesia_vanity_n4_n6_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let backup_path = dir.join("sample.evault.json");
        let sample_wallet = ecclesia_vanity_core::inspect_private_key_hex(&"33".repeat(32))
            .expect("build sample wallet");
        let sample_row = ecclesia_vanity_store::StoredWallet {
            id: 1,
            wallet: sample_wallet,
            created_at: "2026-12-21T00:00:00Z".to_owned(),
        };
        ecclesia_vanity_store::export_wallets_encrypted_backup_with_params(
            &backup_path,
            &[sample_row],
            "backup-secret-123",
            ecclesia_vanity_store::KdfParams::FAST_TEST,
        )
        .expect("write test encrypted backup");

        let ctrl = AppController::with_paths(
            dir.join("vault.db"),
            Some(dir.join("settings.json")),
            AppSettings::default(),
        );
        ctrl.use_gpu.set(false);
        ctrl.set_wallet_mode(crate::state::WalletModeKind::PrivateKey);
        ctrl.pair_rows.update(|rows| {
            if let Some(first) = rows.first_mut() {
                // 12-nibble prefix won't hit during a sub-second UI check.
                first.prefix = "0x000000000000".to_owned();
                first.suffix = String::new();
            }
        });
        ctrl.cpu_threads_text.set("1".to_owned());
        ctrl.export_pass_input.set("backup-secret-123".to_owned());
        ctrl.pending_plaintext_restore_path.set(Some(backup_path));

        let header_sig = ctrl.header_style;
        let ui_scale_sig = ctrl.ui_scale_percent;
        let font_scale_sig = ctrl.font_scale_percent;
        let c_settings_win = ctrl.clone();
        let c_ctrl_ui = ctrl.clone();
        view()
            .child(
                app_window()
                    .id("v2-n4-n6-main")
                    .title("Ecclesia Vanity")
                    .default_size(size(px(1280.0), px(820.0)))
                    .attributes(move || {
                        hidden_titlebar_attrs(
                            header_sig.get(),
                            ui_scale_sig.get(),
                            font_scale_sig.get(),
                        )
                    })
                    .content(move || ui::workbench(c_ctrl_ui.clone())),
            )
            .child(settings_popup_window(c_settings_win, false))
    }

    #[test]
    fn headless_v2_review_n4_encrypt_guard_while_running_and_n6_plaintext_restore_banner() {
        let _guard = theme::THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let prev_theme = theme::active_theme();
        theme::set_active_theme(theme::AppTheme::Graphite);

        let tokens = theme::AppTheme::Graphite.tokens();
        let mut cfg = EngineConfig::new(
            Root::of::<N4N6ReviewHarness>()
                .tokens(tokens)
                .appearance(Appearance::Dark),
        );
        cfg.viewport = Size::new(px(1280.0), px(820.0));
        let mut app = Headless::start(cfg).expect("start N4/N6 harness");

        // N6: Plaintext restore warning banner appears and confirms cleanly into SQLite vault.
        app.wait_for("Confirm Plaintext Restore")
            .expect("shows plaintext restore warning banner");
        app.press("Confirm Plaintext Restore")
            .expect("confirms plaintext restore");
        app.wait_for("Restored 1 wallet(s) from encrypted backup (0 duplicate(s) skipped)")
            .expect("restores encrypted backup after explicit confirmation");

        // N4: While search is running, Encrypt Vault in Settings -> Privacy is disabled with notice.
        app.press("Start Search").expect("starts slow CPU search");
        app.wait_for("Stop Search").expect("search is active");
        app.press("Settings").expect("opens Settings while running");
        app.press("Privacy").expect("switches to Privacy tab");
        app.wait_for("Stop the active search before encrypting the vault.")
            .expect("displays N4 inline guard warning while searching");
        app.press("Close settings").expect("closes Settings");
        app.press("Stop Search").expect("stops active search");
        app.wait_for("Start Search")
            .expect("search stopped cleanly");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        theme::set_active_theme(prev_theme);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }
}
