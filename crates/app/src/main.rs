//! Ecclesia Vanity desktop binary powered by Native Shell (NSH).

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> impl std::process::Termination {
    env_logger::Builder::from_default_env()
        .format_timestamp_millis()
        .init();

    // Record the executable path before any self-update swaps files and clean up leftovers
    // from an earlier update.
    ecclesia_vanity_app::updater::startup_housekeeping();

    // Register both NSH base widgets and Ecclesia Vanity's custom tactile components.
    platform::set_ui_sets(vec![nsh_base::registry(), ecclesia_vanity_app::registry()]);

    let exit = platform::run_app(
        platform::AppSource::Rust(ecclesia_vanity_app::root()),
        platform::AppOptions {
            title: "Ecclesia Vanity".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: ecclesia_vanity_app::APP_ID.to_owned(),
            size: (1280, 820),
            ..Default::default()
        },
    );

    // Apply any verified "Install on Quit" update cleanly once all windows have closed.
    ecclesia_vanity_app::updater::finish_staged_on_quit();

    exit
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("The Ecclesia Vanity desktop binary targets Windows, macOS, and Linux.");
