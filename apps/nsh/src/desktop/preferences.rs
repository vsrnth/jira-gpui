use super::*;
use crate::workspace::AppearancePreference;
use nsh_base::checkbox;

const APPEARANCE: &str = "desktop.appearance";

pub(crate) fn restore_appearance() -> AppearancePreference {
    match Storage::get_item(APPEARANCE).as_deref() {
        Some("light") => AppearancePreference::Light,
        Some("dark") => AppearancePreference::Dark,
        _ => AppearancePreference::System,
    }
}

pub(crate) fn save_appearance(value: AppearancePreference) {
    let value = match value {
        AppearancePreference::System => "system",
        AppearancePreference::Light => "light",
        AppearancePreference::Dark => "dark",
    };
    if Storage::set_item(APPEARANCE, value).is_err() {
        eprintln!("Jira Desk: could not save appearance");
    }
}

pub(crate) fn settings(context: WorkspaceContext) -> AnyElement {
    let desktop = use_context::<Desktop>();
    let background = desktop.map_or_else(|| signal(false), |app| app.background);
    let login = desktop.map_or_else(|| signal(login::Status::Ready(false)), |app| app.login);
    view()
        .test_id("desktop-preferences")
        .flex_col()
        .gap_3()
        .child(toggle(
            "desktop-background",
            "Keep Jira Desk running when I close the window",
            move || background.get(),
            || false,
            move |checked| {
                if desktop.is_some() && Storage::set_item(BACKGROUND, checked.to_string()).is_err()
                {
                    context
                        .status
                        .set("Background setting unchanged. Settings storage is full. Report this at github.com/vsrnth/jira-gpui/issues".into());
                    return;
                }
                background.set(checked);
            },
        ))
        .child(
            text(if cfg!(target_os = "linux") {
                "Reopen Jira Desk from the tray. Without a tray, closing the window quits the app."
            } else {
                "Reopen Jira Desk from the menu bar or Dock."
            })
            .text_size(px(13.0))
            .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(toggle(
            "desktop-login",
            "Launch Jira Desk at login",
            move || login.get().enabled(),
            move || login.get().disabled(),
            move |checked| {
                if let Some(desktop) = desktop {
                    login::request(desktop, Some(checked));
                } else {
                    login.set(login::Status::Ready(checked));
                }
            },
        ))
        .child(dynamic(move || {
            let message = match login.get() {
                login::Status::Reading => "Checking login settings…",
                login::Status::Ready(_) => return view().into_element(),
                login::Status::Failed(_) => {
                    "Couldn’t change launch at login. Check your system settings."
                }
                login::Status::ApprovalRequired => {
                    "Approve Jira Desk in your system’s Login Items settings."
                }
                #[cfg(target_os = "linux")]
                login::Status::OtherCopy => {
                    "Login points to another AppImage. Turn this off and back on to use this copy."
                }
                #[cfg(target_os = "linux")]
                login::Status::Unavailable => {
                    "Launch at login is unavailable for this copy of Jira Desk."
                }
            };
            text(message).text_size(px(13.0)).into_element()
        }))
        .child(crate::update::settings())
        .into_element()
}

fn toggle(
    id: &'static str,
    label: &'static str,
    checked: impl Fn() -> bool + Copy + 'static,
    disabled: impl Fn() -> bool + 'static,
    change: impl Fn(bool) + 'static,
) -> AnyElement {
    checkbox()
        .test_id(id)
        .accessibility_label(label)
        .flex_row()
        .items_center()
        .gap_2()
        .indicator_class(Some(
            "h-4 w-4 rounded-sm border border-input bg-background checked:bg-primary checked:border-primary flex items-center justify-center".into(),
        ))
        .indicator(
            text(move || if checked() { "✓" } else { "" })
                .text_size(px(12.0))
                .font_weight(FontWeight(700))
                .accessibility_elements_hidden(true)
                .text_color(move || nsh_base::theme().primary_foreground),
        )
        .checked(checked)
        .disabled(disabled)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .child(text(label).flex_1())
        .on_change(move |checked: &bool| change(*checked))
        .into_element()
}
