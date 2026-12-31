//! Window-independent visual preferences. Kept out of Jira account data.
use super::*;
use nsh_core::storage::Storage;

const SIDEBAR_MIN: f32 = 200.0;
const SIDEBAR_MAX: f32 = 320.0;

pub(super) fn apply_appearance(context: WorkspaceContext, preference: AppearancePreference) {
    context.appearance.set(preference);
    set_color_scheme(match preference {
        AppearancePreference::System => Appearance::System,
        AppearancePreference::Light => Appearance::Light,
        AppearancePreference::Dark => Appearance::Dark,
    });
}

pub(super) fn install(context: WorkspaceContext, collapsed: Signal<bool>) {
    apply_appearance(context, crate::desktop::restore_appearance());
    const COLLAPSED: &str = "navigation.collapsed";
    collapsed.set(Storage::get_item(COLLAPSED).as_deref() == Some("true"));
    effect(move || remember(COLLAPSED, collapsed.get(), context.status));
    for (key, width, min, max) in [
        (
            "navigation.width",
            context.sidebar_width,
            SIDEBAR_MIN,
            SIDEBAR_MAX,
        ),
        ("issues.width", context.issue_width, 280., 900.),
        ("team.width", context.team_width, 280., 900.),
        ("activity.width", context.activity_width, 280., 900.),
    ] {
        if let Some(restored) = Storage::get_item(key)
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|value| value.is_finite())
        {
            width.set(restored.clamp(min, max));
        }
        effect(move || remember(key, width.get().round(), context.status));
    }
}

fn remember(key: &str, value: impl ToString, status: Signal<String>) {
    let value = value.to_string();
    if Storage::get_item(key).as_ref() != Some(&value) && Storage::set_item(key, value).is_err() {
        status.set("Could not save the window layout. Local preferences are full.".to_owned());
    }
}

pub(super) fn sidebar_controls(width: Signal<f32>) -> AnyElement {
    let change = |id: &'static str, label: &'static str, symbol: &'static str, delta: f32| {
        view()
            .role(AccessibilityRole::Button)
            .focusable(true)
            .test_id(id)
            .label(label)
            .tooltip(crate::layout::hint(label))
            .w(px(32.0))
            .h(px(32.0))
            .rounded_md()
            .items_center()
            .justify_center()
            .app_class(
                "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
            )
            .disabled(move || {
                if delta < 0.0 {
                    width.get() <= SIDEBAR_MIN
                } else {
                    width.get() >= SIDEBAR_MAX
                }
            })
            .child(text(symbol))
            .on_press(move |_: &()| {
                width.update(|old| *old = (*old + delta).clamp(SIDEBAR_MIN, SIDEBAR_MAX))
            })
    };
    view()
        .flex_row()
        .items_center()
        .px_2()
        .child(
            text("Sidebar width")
                .flex_1()
                .text_size(px(12.0))
                .text_color(move || nsh_base::theme().secondary_foreground),
        )
        .child(change("sidebar-narrow", "Narrow sidebar", "−", -20.0))
        .child(change("sidebar-widen", "Widen sidebar", "+", 20.0))
        .into_element()
}
