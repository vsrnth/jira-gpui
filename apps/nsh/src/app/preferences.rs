//! Window-independent visual preferences. Kept out of Jira account data.
use super::*;
use crate::layout::{MAX_FIRST_PANE, MIN_FIRST_PANE};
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
        (
            "issues.width",
            context.issue_width,
            MIN_FIRST_PANE,
            MAX_FIRST_PANE,
        ),
        (
            "team.width",
            context.team_width,
            MIN_FIRST_PANE,
            MAX_FIRST_PANE,
        ),
        (
            "activity.width",
            context.activity_width,
            MIN_FIRST_PANE,
            MAX_FIRST_PANE,
        ),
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
        status.set("Layout applies to this session only. Settings storage is full. Report this at github.com/vsrnth/jira-gpui/issues".to_owned());
    }
}

pub(super) fn sidebar_controls(width: Signal<f32>) -> AnyElement {
    let change = |id: &'static str, label: &'static str, delta: f32| {
        crate::layout::width_button(id, label, delta > 0.0)
            .disabled(move || {
                if delta < 0.0 {
                    width.get() <= SIDEBAR_MIN
                } else {
                    width.get() >= SIDEBAR_MAX
                }
            })
            .on_press(move |_: &()| {
                width.update(|old| *old = (*old + delta).clamp(SIDEBAR_MIN, SIDEBAR_MAX))
            })
    };
    view()
        .role(AccessibilityRole::Group)
        .label("Sidebar width")
        .flex_row()
        .items_center()
        .child(change("sidebar-narrow", "Narrow sidebar", -20.0))
        .child(change("sidebar-widen", "Widen sidebar", 20.0))
        .into_element()
}
