//! Shared responsive layout primitives for native workspace screens.

use nsh_base::{button, h_resizable, resizable_panel};
use nsh_core::prelude::*;

/// Below this content width, issue and team details use a single-pane flow.
pub const COMPACT_BREAKPOINT: f32 = 760.0;
/// Adaptive outline for functional controls on both supported appearances.
pub(crate) const CONTROL_OUTLINE: AdaptiveColor = AdaptiveColor::rgb(0x758191, 0x657387);
/// Shared ease-out curve for small native UI transitions.
pub(crate) const UI_EASE_OUT: nsh_core::animation::Easing =
    nsh_core::animation::Easing::Bezier(0.23, 1.0, 0.32, 1.0);
const MIN_FIRST_PANE: f32 = 280.0;
const MIN_SECOND_PANE: f32 = 320.0;

/// A compact, keyboard-accessible hint for truncated content and icon actions.
pub(crate) fn hint(label: impl Into<String>) -> nsh_base::TooltipElement {
    nsh_base::tooltip()
        .max_w(px(320.0))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .bg(move || nsh_base::theme().background)
        .text_color(move || nsh_base::theme().foreground)
        .child(text(label.into()).text_size(px(12.0)))
}

/// Whether a content viewport should use the compact navigation flow.
pub fn compact(width: f32) -> bool {
    width < COMPACT_BREAKPOINT
}

/// Render the shared compact-detail back control.
pub(crate) fn compact_back_button(
    label: &'static str,
    accessibility_label: &'static str,
    id: &'static str,
    action: impl Fn() + 'static,
) -> AnyElement {
    button()
        .test_id(id)
        .accessibility_label(accessibility_label)
        .flex_row()
        .items_center()
        .justify_start()
        .self_start()
        .gap_2()
        .min_h(px(44.0))
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(CONTROL_OUTLINE)
        .bg(move || nsh_base::theme().background)
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .child(text("←").text_size(px(14.0)))
        .child(text(label))
        .on_press(move |_: &()| action())
        .into_element()
}

/// Keep both panes usable while respecting the available viewport.
pub fn clamp_split_width(requested: f32, available: f32) -> f32 {
    let max = (available - MIN_SECOND_PANE).max(MIN_FIRST_PANE);
    requested.clamp(MIN_FIRST_PANE.min(max), max)
}

/// Render keyboard-accessible controls for adjusting the list pane width.
pub fn split_pane_controls(
    first_width: Signal<f32>,
    available_width: Signal<f32>,
) -> impl IntoElement {
    let narrow_width = first_width;
    let narrow_available = available_width;
    let widen_width = first_width;
    let widen_available = available_width;
    view()
        .flex_row()
        .justify_end()
        .gap_1()
        .child(
            view()
                .role(AccessibilityRole::Button)
                .focusable(true)
                .test_id("split-pane-narrow")
                .label("Narrow list pane")
                .tooltip(hint("Narrow list pane"))
                .w(px(32.0))
                .h(px(32.0))
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(CONTROL_OUTLINE)
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .child(text("−"))
                .on_press(move |_: &()| {
                    narrow_width.update(|width| {
                        *width = clamp_split_width(*width - 24.0, narrow_available.get());
                    });
                }),
        )
        .child(
            view()
                .role(AccessibilityRole::Button)
                .focusable(true)
                .test_id("split-pane-widen")
                .label("Widen list pane")
                .tooltip(hint("Widen list pane"))
                .w(px(32.0))
                .h(px(32.0))
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(CONTROL_OUTLINE)
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .child(text("+"))
                .on_press(move |_: &()| {
                    widen_width.update(|width| {
                        *width = clamp_split_width(*width + 24.0, widen_available.get());
                    });
                }),
        )
}

/// Render the native resizable list and detail panels without width controls.
pub fn split_panes_body(
    first: impl IntoElement,
    second: impl IntoElement,
    first_width: Signal<f32>,
    available_width: Signal<f32>,
    divider_id: &'static str,
) -> AnyElement {
    split_panes_body_with_second_max(
        first,
        second,
        first_width,
        available_width,
        divider_id,
        Some(1200.0),
    )
}

/// Render split panes with a caller-specific maximum for the second pane.
/// Most workspaces keep the shared 1200pt cap; issue details can use the
/// remaining desktop width for long-form content.
pub(crate) fn split_panes_body_with_second_max(
    first: impl IntoElement,
    second: impl IntoElement,
    first_width: Signal<f32>,
    available_width: Signal<f32>,
    divider_id: &'static str,
    second_max_width: Option<f32>,
) -> AnyElement {
    view()
        .test_id(divider_id)
        .role(AccessibilityRole::Group)
        .label("Resizable list and detail panes")
        .flex_1()
        .min_h(px(0.0))
        .child(
            h_resizable()
                .flex_1()
                .min_h(px(0.0))
                .handle_class("w-px bg-border group-hover:bg-primary group-active:bg-primary")
                .handle_accessibility_label("Resize list and detail panes")
                .on_resize(move |sizes: &Vec<Points>| {
                    if let Some(width) = sizes.first() {
                        first_width.set(clamp_split_width(width.0, available_width.get()));
                    }
                })
                .child(
                    resizable_panel()
                        .size(move || {
                            px(clamp_split_width(first_width.get(), available_width.get()))
                        })
                        .size_range(px(MIN_FIRST_PANE)..px(900.0))
                        .child(first),
                )
                .child(
                    resizable_panel()
                        .min_size(px(MIN_SECOND_PANE))
                        .max_size(second_max_width.map(px))
                        .child(second),
                )
                .into_element(),
        )
        .into_element()
}

#[cfg(all(test, feature = "ui-automation"))]
mod compact_back_button_tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn CompactBackFixture() -> impl IntoElement {
        let returns = signal(0_u32);
        view()
            .child(compact_back_button(
                "Back to issue list",
                "Back to issue list",
                "issues-detail-back",
                move || returns.update(|count| *count += 1),
            ))
            .child(dynamic(move || text(format!("returns: {}", returns.get()))))
    }

    #[test]
    fn compact_back_button_exposes_its_label_target_and_return_action() {
        let mut config = EngineConfig::new(Root::of::<CompactBackFixture>());
        config.viewport = Size::new(px(390.0), px(700.0));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config).expect("compact back fixture starts locally");
        app.wait_for("label:Back to issue list")
            .expect("the original accessible name remains available");
        let bounds = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("issues-detail-back"))
            .expect("the compact back control has a stable test id")
            .bounds;
        assert!(
            bounds.size.height.0 >= 44.0,
            "back target is at least 44pt high"
        );
        assert!(bounds.origin.x.0 >= 0.0);
        assert!(bounds.origin.x.0 + bounds.size.width.0 <= 390.0);
        app.press("id:issues-detail-back")
            .expect("the compact back control accepts activation");
        app.wait_for("text:returns: 1")
            .expect("activation invokes the supplied return action once");
    }
}
