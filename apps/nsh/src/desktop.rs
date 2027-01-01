//! Native shell services. Only the live app provides a Desktop context.
mod login;
mod preferences;
#[cfg(target_os = "linux")]
mod tray_host;

use std::{collections::HashSet, time::Duration};

use jira_domain::{IssueKey, UpdateReadState};
use nsh_core::{
    desktop::{CloseReason, MainWindowOptions, QuitRequestOptions},
    element::{
        ImageSrc, Root,
        desktop::{
            MenuItem, cancel_quit_request, launch_at_login, main_window, on_quit_request, quit,
            set_launch_at_login, set_quit_request_options, set_tray, tray,
        },
    },
    prelude::*,
    storage::Storage,
};
#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;

use crate::workspace::WorkspaceContext;
pub(crate) use preferences::{restore_appearance, save_appearance, settings};

const MIN_WINDOW_WIDTH: i32 = 720;
const APP_ID: &str = "dev.jiradesk.JiraDesk";
const BACKGROUND: &str = "desktop.keepRunning";
const SCHEME: &str = "jiradesk";

/// Use the same identity for native windows, NSH storage and packaging.
/// Fixtures never restore live placements or register with the desktop.
pub fn run() -> std::process::ExitCode {
    let fixture = cfg!(feature = "ui-automation")
        && std::env::args().any(|arg| arg == "--fixture" || arg.starts_with("--fixture="));
    let (root, options) = launch(fixture);
    #[cfg(target_os = "linux")]
    {
        platform::gtk4::gdk::set_allowed_backends("wayland");
        if !fixture && crate::desktop_integration::register_from_environment().is_err() {
            eprintln!("Jira Desk: desktop integration unavailable");
        }
        platform::run_app(platform::AppSource::Rust(root), options).into()
    }
    #[cfg(target_os = "macos")]
    platform::run_app(platform::AppSource::Rust(root), options)
}

fn launch(fixture: bool) -> (Root, platform::AppOptions) {
    let mut root = Root::of::<crate::App>();
    let mut window = MainWindowOptions::default();
    // NSH rejects a zero minimum in either dimension. Leave height at one point.
    window.attributes.min_size = Some(Some(Size::new(px(MIN_WINDOW_WIDTH as f32), px(1.0))));
    if !fixture {
        window.restore_bounds = true;
        // Keep close and quit distinct, including when the tray is unavailable.
        window.attributes.close_on_press = Some(false);
        root = root.app_id(APP_ID).url_schemes([SCHEME]);
    }
    let options = platform::AppOptions {
        app_id: APP_ID.to_owned(),
        title: "Jira Desk".to_owned(),
        size: initial_window_size(fixture),
        #[cfg(target_os = "linux")]
        single_instance: !fixture,
        #[cfg(target_os = "linux")]
        login_item: !fixture && !login::appimage_environment(),
        #[cfg(target_os = "macos")]
        login_item: !fixture,
        ..Default::default()
    };
    (root.main_window(window), options)
}

fn initial_window_size(fixture: bool) -> (i32, i32) {
    if fixture {
        for arg in std::env::args() {
            match arg.strip_prefix("--fixture=").unwrap_or(&arg) {
                "workspace-compact" => return (MIN_WINDOW_WIDTH, 900),
                "workspace-wide" => return (2400, 1100),
                _ => {}
            }
        }
    }
    (1360, 800)
}

#[derive(Clone, Copy)]
struct Desktop {
    owner: Owner,
    background: Signal<bool>,
    confirming: Signal<bool>,
    login: Signal<login::Status>,
}

pub(crate) fn install(context: WorkspaceContext) {
    let desktop = Desktop {
        owner: Owner::current(),
        background: signal(Storage::get_item(BACKGROUND).as_deref() == Some("true")),
        confirming: signal(false),
        login: signal(login::Status::Reading),
    };
    provide_context(desktop);
    crate::update::enable();
    login::request(desktop, None);
    install_activation(context);
    install_tray(context, desktop);
    on_quit_request(move || request_quit(context, desktop));
    set_quit_request_options(QuitRequestOptions::default().system(true));
    main_window().on_close_press(move |reason| {
        if !desktop.background.get_untracked() || reason == CloseReason::System {
            request_quit(context, desktop);
        } else if !desktop.confirming.get_untracked() {
            #[cfg(target_os = "macos")]
            main_window().hide();
            #[cfg(target_os = "linux")]
            tray_host::hide_or_quit(context, desktop);
        }
    });
}

fn request_quit(context: WorkspaceContext, desktop: Desktop) {
    if desktop.confirming.get_untracked() {
        return;
    }
    if !context.issue_state.has_drafts() {
        quit();
        return;
    }
    desktop.confirming.set(true);
    activate();
    desktop.owner.run(move || {
        spawn(async move {
            let discard = confirm_discard().await;
            desktop.confirming.set(false);
            if discard {
                quit();
            } else {
                cancel_quit_request();
            }
        });
    });
}

async fn confirm_discard() -> bool {
    nsh_base::alert_dialog()
        .title("Discard unsent comments?")
        .description("Quitting Jira Desk will discard your unsent comments.")
        .cancel("cancel", "Keep editing")
        .destructive("discard", "Discard and quit")
        .close_on_escape(true)
        .show()
        .await
        .is_ok_and(|result| result.action.as_deref() == Some("discard"))
}

fn activate() {
    main_window().focus();
}

fn install_tray(context: WorkspaceContext, desktop: Desktop) {
    // Count the same distinct issues as the Activity navigation badge.
    let unread = computed(move || {
        if !context.configured.get() {
            return 0;
        }
        context.cached.with(|cache| {
            cache
                .events
                .iter()
                .filter(|event| event.read_state == UpdateReadState::Unread)
                .map(|event| &event.issue_id)
                .collect::<HashSet<_>>()
                .len() as u32
        })
    });
    effect(move || {
        let count = unread.get();
        set_badge(count);
        let tooltip = match count {
            0 => "Jira Desk".to_owned(),
            1 => "Jira Desk · 1 unread issue".to_owned(),
            _ => format!("Jira Desk · {count} unread issues"),
        };
        set_tray(
            tray()
                .icon(ImageSrc::svg_markup(include_str!("desktop/tray.svg")))
                .tooltip(tooltip)
                .menu([
                    MenuItem::new("Show Jira Desk").on_select(activate),
                    MenuItem::new("Settings…")
                        .disabled(!context.configured.get())
                        .on_select(move || {
                            activate();
                            (context.actions.get().open_settings)();
                        }),
                    MenuItem::separator(),
                    MenuItem::new("Quit Jira Desk")
                        .on_select(move || request_quit(context, desktop)),
                ]),
        );
    });
}

/// Parse the original string before any URL normalization. A percent escape,
/// userinfo, query, fragment or second path component cannot become a key.
fn issue_link(url: &str) -> Option<IssueKey> {
    let key = url.strip_prefix("jiradesk://issue/")?;
    if key.len() > 255 {
        return None;
    }
    IssueKey::new(key).ok()
}

fn open_link(context: WorkspaceContext, key: IssueKey) {
    activate();
    context.pending_issue_key.set(Some(key));
    if context.configured.get_untracked() {
        (context.actions.get_untracked().open_issues)();
    }
}

// Launch Services delivers URL opens here, including cold starts.
fn listen_for_links(context: WorkspaceContext) {
    spawn(async move {
        loop {
            if let Some(key) = issue_link(&next_url_scheme_open().await) {
                open_link(context, key);
            }
        }
    });
}

fn install_activation(context: WorkspaceContext) {
    if let Some(key) = std::env::args().skip(1).find_map(|arg| issue_link(&arg)) {
        open_link(context, key);
    }
    listen_for_links(context);
    // GTK forwards argv and brings this window forward. Our desktop entry
    // owns scheme registration, since NSH would register the mounted binary.
    #[cfg(target_os = "linux")]
    spawn(async move {
        loop {
            let launch = next_second_instance().await;
            if let Some(key) = launch.args.iter().find_map(|arg| issue_link(arg)) {
                open_link(context, key);
            }
        }
    });
    #[cfg(target_os = "macos")]
    spawn(async move {
        loop {
            let id = next_notification_press().await;
            if let Some(workspace) = context.workspace.get_untracked() {
                workspace.record_notification_press(&id);
            }
        }
    });
    set_interval(Duration::from_millis(500), move || {
        let Some(workspace) = context.workspace.get_untracked() else {
            return;
        };
        #[cfg(target_os = "macos")]
        let Some(id) = workspace.take_activated_issue() else {
            return;
        };
        #[cfg(target_os = "linux")]
        let Some((id, token)) = workspace.take_linux_activation() else {
            return;
        };
        #[cfg(target_os = "macos")]
        activate();
        #[cfg(target_os = "linux")]
        activate_notification(token);
        (context.actions.get_untracked().open_issue)(id);
    });
}

#[cfg(target_os = "linux")]
fn activate_notification(token: Option<String>) {
    use platform::gtk4::{ApplicationWindow, Window, glib, prelude::*};
    let Some(token) = token.filter(|token| !token.is_empty() && !token.contains('\0')) else {
        return activate();
    };
    // GTK objects belong on the main loop. In NSH 0.6.1 the main window is
    // the only ApplicationWindow. Auxiliary issue readers are plain Windows.
    let (sender, receiver) = futures_channel::oneshot::channel();
    glib::idle_add_once(move || {
        if let Some(window) = Window::list_toplevels()
            .into_iter()
            .find_map(|widget| widget.downcast::<ApplicationWindow>().ok())
        {
            window.set_startup_id(&token);
            window.present();
            let _ = sender.send(());
        }
    });
    spawn(async move {
        if receiver.await.is_err() {
            activate();
        }
    });
}

#[cfg(target_os = "linux")]
async fn background_task<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, receiver) = futures_channel::oneshot::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = sender.send(task());
        })
        .ok()?;
    receiver.await.ok()
}

#[cfg(test)]
mod tests;
