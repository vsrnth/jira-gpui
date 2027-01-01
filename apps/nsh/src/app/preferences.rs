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

pub(super) fn sidebar_resize_handle(
    width: Signal<f32>,
    preview: Signal<Option<f32>>,
) -> impl IntoElement {
    use nsh_base::{HandleEdge, resize_handle};

    let (edge, direction) = if nsh_core::element::layout_rtl() {
        (HandleEdge::Leading, -1.0)
    } else {
        (HandleEdge::Trailing, 1.0)
    };
    // Drag offsets are relative to the press. Only persist the final width.
    let resized = move |offset: &Points| {
        (width.get_untracked() + direction * offset.0).clamp(SIDEBAR_MIN, SIDEBAR_MAX)
    };
    resize_handle()
        .edge(edge)
        // Include the sidebar's one-point border in the drag target.
        .me(px(-1.0))
        .accessibility_label("Resize sidebar")
        .on_drag_move(move |offset: &Points| preview.set(Some(resized(offset))))
        .on_drag_end(move |offset: &Points| {
            width.set(resized(offset));
            preview.set(None);
        })
        .child(view().app_class(
            "absolute top-0 bottom-0 end-0 w-px group-hover:bg-primary group-active:bg-primary",
        ))
}
