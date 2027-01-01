//! Manual application updates, independent of Jira sessions and activity polling.

mod github;

use nsh_base::button;
use nsh_core::prelude::*;

const VERSION: &str = match option_env!("JIRA_DESK_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
const RELEASES: &str = "https://github.com/vsrnth/jira-gpui/releases";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Preview,
    Idle,
    Checking,
    Current,
    Available(String),
    NoRelease,
    Failed,
}

impl Status {
    fn message(&self) -> String {
        match self {
            Self::Preview => "Update checks are disabled in preview.".into(),
            Self::Idle => "Check GitHub for a newer version of Jira Desk.".into(),
            Self::Checking => "Checking GitHub for updates…".into(),
            Self::Current => "Jira Desk is up to date.".into(),
            Self::Available(version) => format!("Jira Desk {version} is available on GitHub."),
            Self::NoRelease => "No public release found on GitHub.".into(),
            Self::Failed => "Couldn’t check for updates. Try again later.".into(),
        }
    }
}

#[derive(Clone, Copy)]
struct Updates {
    owner: Owner,
    status: Signal<Status>,
}

/// Only the live root provides this context. Keep an in-flight check alive
/// across Settings tab changes, without sharing it with other app roots.
pub(crate) fn enable() {
    provide_context(Updates {
        owner: Owner::current(),
        status: signal(Status::Idle),
    });
}

pub(crate) fn settings() -> AnyElement {
    controls(github::check)
}

fn action(id: &'static str, label: &'static str) -> nsh_base::ButtonElement {
    button()
        .test_id(id)
        .accessibility_label(label)
        .disabled_style(|style| style.opacity(0.5))
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(crate::layout::CONTROL_OUTLINE)
        .app_class("hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary")
        .child(text(label))
}

fn controls<F: Future<Output = Status> + 'static>(check: impl Fn() -> F + 'static) -> AnyElement {
    let updates = use_context::<Updates>();
    let status = updates.map_or_else(|| signal(Status::Preview), |updates| updates.status);
    let unavailable = move || matches!(status.get(), Status::Preview | Status::Checking);
    let open_failed = signal(false);
    view()
        .flex_col()
        .gap_2()
        .child(text(format!("Installed version {VERSION}")).test_id("app-version"))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    action("app-update-check", "Check for updates")
                        .disabled(unavailable)
                        .on_press(move |_: &()| {
                            let Some(updates) = updates else { return };
                            if unavailable() {
                                return;
                            }
                            open_failed.set(false);
                            status.set(Status::Checking);
                            let result = check();
                            updates.owner.run(|| {
                                spawn(async move { status.set(result.await) });
                            });
                        }),
                )
                .child(
                    action("app-update-releases", "View releases on GitHub")
                        .disabled(updates.is_none())
                        .on_press(move |_: &()| {
                            if updates.is_some() {
                                spawn(async move { open_failed.set(!open_url(RELEASES).await) });
                            }
                        }),
                ),
        )
        .child(
            text(move || status.get().message())
                .test_id("app-update-status")
                .text_size(px(13.0))
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(dynamic(move || {
            open_failed.get().then(|| {
                view()
                    .flex_col()
                    .gap_2()
                    .child(
                        text("Couldn’t open GitHub. Copy the release link and paste it into your browser.")
                            .role(AccessibilityRole::Alert)
                            .text_size(px(13.0))
                            .text_color(move || nsh_base::theme().destructive),
                    )
                    .child(
                        action("app-update-copy-link", "Copy release link")
                            .self_start()
                            .on_press(|_: &()| drop(set_clipboard_text(RELEASES))),
                    )
            })
        }))
        .into_element()
}

#[cfg(all(test, feature = "ui-automation"))]
mod tests;
