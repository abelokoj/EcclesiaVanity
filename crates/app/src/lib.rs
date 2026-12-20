//! Native Shell (NSH) cross-platform desktop UI crate for Ecclesia Vanity.

pub mod format;
pub mod state;
mod ui;

use nsh_base::tokens_of;
use nsh_core::{
    element::{Root, desktop::window as app_window},
    prelude::*,
};

use crate::state::AppController;

/// Application identifier shared with `app/nsh.json` and platform data directories.
pub const APP_ID: &str = "com.ecclesiavanity.app";

const THEME_JSON: &str = include_str!("../../../app/themes/default.json");

#[native_module("ecclesia_vanity/app")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// Root NSH desktop component for Ecclesia Vanity.
#[component]
pub fn App() -> impl IntoElement {
    let ctrl = AppController::new();
    let content = move || ui::workbench(ctrl.clone());
    app_window().id("main").content(content)
}

/// Constructs the configured NSH [`Root`] with Ecclesia Vanity's design tokens and dark default.
#[must_use]
pub fn root() -> Root {
    let tokens = tokens_of(Some(THEME_JSON)).unwrap_or_default();
    Root::of::<App>()
        .tokens(tokens)
        .appearance(Appearance::Dark)
}

#[cfg(test)]
mod tests {
    use nsh_engine::EngineConfig;
    use nsh_testing::{Headless, windowed_root};

    use super::*;

    #[test]
    fn headless_workbench_renders_and_switches_modes_and_tabs() {
        let mut app = Headless::start(EngineConfig::new(windowed_root::<App>()))
            .expect("start headless NSH engine");

        app.wait_for("Ecclesia Vanity")
            .expect("renders brand title");
        app.wait_for("Start Search")
            .expect("renders primary action button");
        app.wait_for("1. Wallet Mode & Derivation")
            .expect("renders mode config section");
        app.wait_for("2. Vanity Filter & Target")
            .expect("renders filter config section");
        app.wait_for("3. Compute Hardware")
            .expect("renders compute hardware section");

        app.press("Private Key Only")
            .expect("switches to direct private key mode");
        app.press("BIP-39 Mnemonic")
            .expect("switches back to mnemonic mode");
        app.wait_for("Seed Length")
            .expect("shows seed length selector in mnemonic mode");

        app.press("Reveal Secrets").expect("reveals secrets");
        app.wait_for("Hide Secrets")
            .expect("button toggles to Hide Secrets");
    }
}
