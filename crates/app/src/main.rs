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

    platform::run_app(
        platform::AppSource::Rust(ecclesia_vanity_app::root()),
        platform::AppOptions {
            title: "Ecclesia Vanity".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: ecclesia_vanity_app::APP_ID.to_owned(),
            size: (1240, 800),
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("The Ecclesia Vanity desktop binary targets Windows, macOS, and Linux.");
