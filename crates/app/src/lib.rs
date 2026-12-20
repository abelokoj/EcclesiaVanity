//! Native Shell (NSH) cross-platform desktop UI crate for Ecclesia Vanity.

pub mod app_icon;
pub mod format;
pub mod privacy_shield;
pub mod settings;
pub mod state;
pub mod ui;

use nsh_base::tokens_of;
use nsh_core::{
    element::{Root, desktop::window as app_window},
    prelude::*,
};

use crate::{
    settings::AppSettings,
    state::AppController,
    ui::{
        controls::{Press, Segmented, Toggle},
        icons::Icon,
    },
};

/// Application identifier shared with `app/nsh.json` and platform data directories.
pub const APP_ID: &str = "com.ecclesiavanity.app";

const THEME_JSON: &str = include_str!("../../../app/themes/default.json");

#[native_module("ecclesia_vanity/app")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
    registry.register::<Press>();
    registry.register::<Toggle>();
    registry.register::<Segmented>();
    registry.register::<Icon>();
}

/// Root NSH desktop component for Ecclesia Vanity.
///
/// Activates OS screen-capture protection ("Privacy Shield") on mount and on the first painted
/// frame, installs the window-unfocus secret auto-mask guard, and renders the tactile workbench.
#[component]
pub fn App() -> impl IntoElement {
    let ctrl = AppController::new();
    ctrl.install_lifecycle_privacy_guard();

    let content = move || {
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

    app_window()
        .id("main")
        .title("Ecclesia Vanity")
        .default_size(size(px(1280.0), px(820.0)))
        .content(content)
}

/// Constructs the configured NSH [`Root`] with Ecclesia Vanity's design tokens and saved appearance.
#[must_use]
pub fn root() -> Root {
    let saved = AppSettings::load_from(&AppSettings::default_path());
    let tokens = tokens_of(Some(THEME_JSON)).unwrap_or_default();
    Root::of::<App>()
        .tokens(tokens)
        .app_id(APP_ID)
        .appearance(if saved.dark_mode {
            Appearance::Dark
        } else {
            Appearance::Light
        })
}

#[cfg(test)]
mod tests {
    use nsh_engine::EngineConfig;
    use nsh_testing::{Headless, windowed_root};

    use super::*;

    #[test]
    fn headless_workbench_renders_gallery_controls_and_privacy_shield() {
        let prev_shield = privacy_shield::is_active();
        let (prev_icon, prev_dark) = app_icon::active_icon_variant();
        let mut app = Headless::start(EngineConfig::new(windowed_root::<App>()))
            .expect("start headless NSH engine");

        app.wait_for("Ecclesia Vanity")
            .expect("renders brand title");
        app.wait_for("Start Search")
            .expect("renders primary action button");
        app.wait_for("1. Wallet Mode & Derivation")
            .expect("renders mode config card");
        app.wait_for("2. Vanity Filter & Target")
            .expect("renders filter config card");
        app.wait_for("3. Compute Hardware")
            .expect("renders hardware config card");
        app.wait_for("4. Privacy & Capture Shield")
            .expect("renders privacy shield card");
        app.wait_for("5. Appearance & App Icon")
            .expect("renders app icon selector card");

        // Switch between Mnemonic and Private Key modes via spring Segmented control.
        app.press("Private Key Only")
            .expect("switches to direct private key mode");
        app.press("BIP-39 Mnemonic")
            .expect("switches back to mnemonic mode");
        app.wait_for("Seed Length")
            .expect("shows seed length selector in mnemonic mode");

        // Switch app icon to Ruby Shield and verify Day/Night mode updates the active icon variant.
        app.press("Ruby Shield").expect("selects Ruby Shield icon");
        assert_eq!(
            app_icon::active_icon_variant().0,
            app_icon::AppIconStyle::RubyShield
        );
        app.press("Light Mode").expect("switches to Light mode");
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, false)
        );
        app.press("Dark Mode").expect("switches back to Dark mode");
        assert_eq!(
            app_icon::active_icon_variant(),
            (app_icon::AppIconStyle::RubyShield, true)
        );
        app.press("0xC0DE").expect("restores default Monolith icon");
        assert_eq!(
            app_icon::active_icon_variant().0,
            app_icon::AppIconStyle::Monolith
        );

        // Toggle secrets visibility and verify Privacy Lock re-masks them cleanly.
        app.press("Reveal Secrets").expect("reveals secrets");
        app.wait_for("Hide Secrets")
            .expect("button toggles to Hide Secrets");
        app.press("Lock").expect("invokes Privacy Lock");
        app.wait_for("Reveal Secrets")
            .expect("Privacy Lock re-masks secrets");

        // Toggle OS Privacy Shield directly from the top bar pill.
        app.press("Shield ON")
            .expect("disables Privacy Shield from header");
        app.wait_for("Shield OFF")
            .expect("header updates to Shield OFF");
        app.press("Shield OFF")
            .expect("re-enables Privacy Shield from header");
        app.wait_for("Shield ON")
            .expect("header updates back to Shield ON");

        let _ = privacy_shield::apply_screen_capture_protection(prev_shield);
        app_icon::set_active_icon_quiet(prev_icon, prev_dark);
    }
}
