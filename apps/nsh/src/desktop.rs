//! Native shell services. Only the live app provides a Desktop context.
mod login;
mod preferences;
#[cfg(target_os = "linux")]
mod tray_host;

use std::{collections::HashSet, time::Duration};

use jira_domain::{IssueKey, UpdateReadState};
use nsh_core::{
    desktop::{CloseReason, MainWindowOptions, QuitMode, QuitRequestOptions},
    element::{
        ImageSrc, Root,
        desktop::{
            MenuItem, WindowRef, cancel_quit_request, current_window, launch_at_login,
            on_quit_request, on_reopen, quit, set_launch_at_login, set_quit_mode,
            set_quit_request_options, set_tray, tray, window as desktop_window,
        },
    },
    prelude::*,
    storage::Storage,
};
#[cfg(target_os = "macos")]
use nsh_platform_apple::notifications::{
    ForeignNotification, ForeignNotificationHandler, set_foreign_handler,
};
#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;

use crate::workspace::WorkspaceContext;
pub(crate) use preferences::{restore_appearance, save_appearance, settings};

const MIN_WINDOW_WIDTH: i32 = 720;
const TITLE: &str = "Jira Desk";
const APP_ID: &str = "dev.jiradesk.JiraDesk";
const BACKGROUND: &str = "desktop.keepRunning";
const SCHEME: &str = "jiradesk";

/// Use the same identity for native windows, NSH storage and packaging.
/// Fixtures never restore live placements or register with the desktop.
pub fn run() -> std::process::ExitCode {
    let (root, options) = launch(crate::app::fixture_argument());
    #[cfg(target_os = "linux")]
    {
        platform::gtk4::gdk::set_allowed_backends("wayland");
        if options.single_instance
            && crate::desktop_integration::register_from_environment().is_err()
        {
            eprintln!("Jira Desk: desktop integration unavailable");
        }
        platform::run_app(platform::AppSource::Rust(root), options).into()
    }
    #[cfg(target_os = "macos")]
    platform::run_app(platform::AppSource::Rust(root), options)
}

fn launch(name: Option<String>) -> (Root, platform::AppOptions) {
    let fixture = name.is_some();
    let size = initial_window_size(name.as_deref());
    let mut root = Root::new::<DesktopApp>(move || DesktopProps {
        fixture: name.clone(),
    });
    // NSH applies these launch defaults to the first declared window.
    let mut window = MainWindowOptions::default();
    window.default_size = Some(Size::new(px(size.0 as f32), px(size.1 as f32)));
    window.attributes.title = Some(TITLE.to_owned());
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
        title: TITLE.to_owned(),
        size,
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

fn initial_window_size(fixture: Option<&str>) -> (i32, i32) {
    match fixture {
        Some("workspace-compact") => (MIN_WINDOW_WIDTH, 900),
        Some("workspace-wide") => (2400, 1100),
        _ => (1360, 800),
    }
}

#[derive(Clone, PartialEq, Props)]
struct DesktopProps {
    fixture: Option<String>,
}

#[component]
fn DesktopApp(props: DesktopProps) -> impl IntoElement {
    app_window(props.fixture)
}

pub(crate) fn app_window(fixture: Option<String>) -> impl IntoElement {
    let data = crate::app::fixture_data_argument();
    if fixture.is_some() {
        set_quit_mode(QuitMode::LastWindowClosed);
    }
    desktop_window()
        .id("main")
        .content(move || crate::app::app_with_fixture(fixture.clone(), data))
}

#[derive(Clone, Copy)]
struct Desktop {
    window: Stored<WindowRef>,
    owner: Owner,
    background: Signal<bool>,
    confirming: Signal<bool>,
    login: Signal<login::Status>,
}

pub(crate) fn install(context: WorkspaceContext, root: ElementRef) {
    let desktop = Desktop {
        window: stored(current_window()),
        owner: Owner::current(),
        background: signal(Storage::get_item(BACKGROUND).as_deref() == Some("true")),
        confirming: signal(false),
        login: signal(login::Status::Reading),
    };
    provide_context(desktop);
    crate::update::enable();
    login::request(desktop, None);
    install_activation(context, desktop, root);
    install_tray(context, desktop);
    install_window_handlers(context, desktop);
}

fn install_window_handlers(context: WorkspaceContext, desktop: Desktop) {
    on_reopen(move || desktop.window.get().focus());
    on_quit_request(move || request_quit(context, desktop));
    set_quit_request_options(QuitRequestOptions::default().system(true));
    desktop.window.get().on_close_press(move |reason| {
        if !desktop.background.get_untracked() || reason == CloseReason::System {
            request_quit(context, desktop);
        } else if !desktop.confirming.get_untracked() {
            #[cfg(target_os = "macos")]
            desktop.window.get().hide();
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
    desktop.window.get().focus();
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
                    MenuItem::new("Show Jira Desk").on_select(move || desktop.window.get().focus()),
                    MenuItem::new("Settings…")
                        .disabled(!context.configured.get())
                        .on_select(move || {
                            desktop.window.get().focus();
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

fn open_link(context: WorkspaceContext, window: &WindowRef, key: IssueKey) {
    window.focus();
    context.pending_issue_key.set(Some(key));
    if context.configured.get_untracked() {
        (context.actions.get_untracked().open_issues)();
    }
}

// Launch Services delivers URL opens here, including cold starts.
fn listen_for_links(context: WorkspaceContext) {
    let window = current_window();
    spawn(async move {
        loop {
            if let Some(key) = issue_link(&next_url_scheme_open().await) {
                open_link(context, &window, key);
            }
        }
    });
}

// notify-rust schedules our notifications outside NSH. Its Apple delegate
// forwards only taps on those notifications here, on the main thread.
#[cfg(target_os = "macos")]
struct NotificationPresses(tokio::sync::mpsc::Sender<String>);

#[cfg(target_os = "macos")]
impl ForeignNotificationHandler for NotificationPresses {
    fn pressed(&self, notification: &ForeignNotification) {
        // Never block AppKit or pass the notification payload to the engine.
        let _ = self.0.try_send(notification.id.clone());
    }
}

fn install_activation(context: WorkspaceContext, desktop: Desktop, _root: ElementRef) {
    if let Some(key) = std::env::args().skip(1).find_map(|arg| issue_link(&arg)) {
        open_link(context, &desktop.window.get(), key);
    }
    listen_for_links(context);
    // GTK forwards argv and reports a reopen. Our desktop entry
    // owns scheme registration, since NSH would register the mounted binary.
    #[cfg(target_os = "linux")]
    spawn(async move {
        loop {
            let launch = next_second_instance().await;
            if let Some(key) = launch.args.iter().find_map(|arg| issue_link(arg)) {
                open_link(context, &desktop.window.get(), key);
            }
        }
    });
    #[cfg(target_os = "macos")]
    spawn(async move {
        let (sender, mut presses) = tokio::sync::mpsc::channel(32);
        if run_on_main_thread(move || set_foreign_handler(NotificationPresses(sender)))
            .await
            .is_err()
        {
            eprintln!("Jira Desk: notification activation unavailable");
            return;
        }
        while let Some(id) = presses.recv().await {
            // Only a request retained by the current session can open an issue.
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
        desktop.window.get().focus();
        #[cfg(target_os = "linux")]
        activate_notification(desktop.window.get(), _root, token);
        (context.actions.get_untracked().open_issue)(id);
    });
}

#[cfg(target_os = "linux")]
fn activate_notification(window: WindowRef, root: ElementRef, token: Option<String>) {
    use platform::gtk4::{Window, gdk, prelude::*};
    let Some(token) = token.filter(|token| !token.is_empty() && !token.contains('\0')) else {
        return window.focus();
    };
    let Some(node) = root.node() else {
        return window.focus();
    };
    spawn(async move {
        let activated = run_on_main_thread(move || {
            // Anchor to this workspace, never the hidden host or a focused issue reader.
            let window = platform::native_view(node)?
                .root()?
                .downcast::<Window>()
                .ok()?;
            if !window.is_mapped() {
                window.unminimize();
            }
            // As in NSH's Wayland backend, present() would ask for a second token.
            window.set_visible(true);
            let surface = window.surface()?.downcast::<gdk::Toplevel>().ok()?;
            surface.set_startup_id(&token);
            Some(())
        })
        .await;
        if !matches!(activated, Ok(Some(()))) {
            window.focus();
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
