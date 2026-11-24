#[cfg(any(target_os = "macos", target_os = "linux"))]
mod app;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod config;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod credential_store;
#[cfg(target_os = "linux")]
mod desktop_integration;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod diagnostics;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod issues;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod live_workspace;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod local_data;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod presentation;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod responsive;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod sample_data;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod secondary;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod workspace;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    use nsh_core::element::Root;
    use nsh_platform_macos::{AppOptions, AppSource};
    let options = AppOptions {
        app_id: "dev.jiradesk.JiraDesk".to_owned(),
        title: "Jira Desk".to_owned(),
        size: (1240, 900),
        ..AppOptions::default()
    };
    nsh_platform_macos::run_app(AppSource::Rust(Root::of::<app::App>()), options)
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use nsh_core::element::Root;
    use nsh_platform_linux::{AppOptions, AppSource};
    nsh_platform_linux::gtk4::gdk::set_allowed_backends("wayland");
    if desktop_integration::register_from_environment().is_err() {
        eprintln!("Jira Desk: desktop integration unavailable");
    }
    let options = AppOptions {
        app_id: "dev.jiradesk.JiraDesk".to_owned(),
        title: "Jira Desk".to_owned(),
        size: (1240, 900),
        ..AppOptions::default()
    };
    nsh_platform_linux::run_app(AppSource::Rust(Root::of::<app::App>()), options).into()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {
    eprintln!("Jira Desk does not support this operating system yet.");
}
