//! Shared responsive layout primitives for native workspace screens.

use nsh_base::{button, h_resizable, resizable_panel};
use nsh_core::prelude::*;

/// Below this content width, issue and team details use a single-pane flow.
pub const COMPACT_BREAKPOINT: f32 = 760.0;
// Shared surfaces, foregrounds and separators for the workspace and setup.
pub(crate) const PANEL: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x1b1c1f);
pub(crate) const SIDEBAR: AdaptiveColor = AdaptiveColor::rgb(0xf4f4f3, 0x141416);
pub(crate) const SUBTLE: AdaptiveColor = AdaptiveColor::rgb(0xfafafa, 0x18191c);
pub(crate) const SECONDARY_TEXT: AdaptiveColor = AdaptiveColor::rgb(0x5c6068, 0xb1b4bd);
pub(crate) const ACCENT_TEXT: AdaptiveColor = AdaptiveColor::rgb(0x2858a3, 0xa2c4ff);
pub(crate) const SELECTED: AdaptiveColor = AdaptiveColor::rgb(0xeaf1ff, 0x25344c);
pub(crate) const HAIRLINE: AdaptiveColor = AdaptiveColor::rgb(0xe5e5e5, 0x333438);
/// Adaptive outline for functional controls on both supported appearances.
pub(crate) const CONTROL_OUTLINE: AdaptiveColor = AdaptiveColor::rgb(0x758191, 0x657387);
/// Shared ease-out curve for small native UI transitions.
pub(crate) const UI_EASE_OUT: nsh_core::animation::Easing =
    nsh_core::animation::Easing::Bezier(0.23, 1.0, 0.32, 1.0);
pub(crate) const MIN_FIRST_PANE: f32 = 280.0;
pub(crate) const MAX_FIRST_PANE: f32 = 900.0;
const MIN_SECOND_PANE: f32 = 320.0;

/// Keep 14-point prose near 70 characters per line as text scales.
pub(crate) fn prose_width() -> Points {
    px(470.0 * nsh_core::element::font_scale())
}

/// Match the reading measure of 14-point prose for 15-point descriptions.
pub(crate) fn description_width() -> Points {
    px(500.0 * nsh_core::element::font_scale())
}

/// Compact identity for an avatar without a profile image.
pub(crate) fn initials(name: &str) -> String {
    let letters = name
        .split_whitespace()
        .filter_map(|part| part.chars().next())
        .flat_map(char::to_uppercase)
        .take(2)
        .collect::<String>();
    if letters.is_empty() {
        "?".to_owned()
    } else {
        letters
    }
}

/// A compact, keyboard-accessible hint for truncated content and icon actions.
pub(crate) fn hint(label: impl Into<String>) -> nsh_base::TooltipElement {
    nsh_base::tooltip()
        .max_w(px(320.0))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(HAIRLINE)
        .bg(PANEL)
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
        .border_color(HAIRLINE)
        .bg(PANEL)
        .text_color(ACCENT_TEXT)
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .child(
            canvas(
                Painter::new()
                    .line_width(1.5)
                    .line_cap(nsh_core::canvas::LineCap::Round)
                    .line_join(nsh_core::canvas::LineJoin::Round)
                    .stroke_style_from_view(nsh_core::SvgPaint::CurrentColor)
                    .begin_path()
                    .move_to(10.0, 3.0)
                    .line_to(5.0, 8.0)
                    .line_to(10.0, 13.0)
                    .stroke(),
            )
            .w(px(16.0))
            .h(px(16.0))
            .accessibility_elements_hidden(true),
        )
        .child(text(label).text_size(px(13.0)).font_weight(FontWeight(600)))
        .on_press(move |_: &()| action())
        .into_element()
}

/// Keep both panes usable while respecting the available viewport.
pub fn clamp_split_width(requested: f32, available: f32) -> f32 {
    let max = (available - MIN_SECOND_PANE).clamp(MIN_FIRST_PANE, MAX_FIRST_PANE);
    requested.clamp(MIN_FIRST_PANE, max)
}

/// Paired width controls share the same size, hover and keyboard affordances.
pub(crate) fn width_button(id: &'static str, label: &'static str, widen: bool) -> View {
    let (tail, tip, wing) = if widen {
        (5.5, 13.0, 10.0)
    } else {
        (13.0, 5.5, 8.5)
    };
    let arrow = Painter::new()
        .line_width(1.4)
        .line_cap(nsh_core::canvas::LineCap::Round)
        .line_join(nsh_core::canvas::LineJoin::Round)
        .stroke_style_from_view(nsh_core::SvgPaint::CurrentColor)
        .begin_path()
        .move_to(2.0, 2.5)
        .line_to(2.0, 13.5)
        .move_to(tail, 8.0)
        .line_to(tip, 8.0)
        .move_to(wing, 5.0)
        .line_to(tip, 8.0)
        .line_to(wing, 11.0)
        .stroke();
    view()
        .role(AccessibilityRole::Button)
        .focusable(true)
        .test_id(id)
        .label(label)
        .tooltip(hint(label))
        .w(px(26.0))
        .h(px(26.0))
        .items_center()
        .justify_center()
        .rounded_md()
        .text_color(SECONDARY_TEXT)
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-60",
        )
        .child(
            canvas(arrow)
                .w(px(16.0))
                .h(px(16.0))
                .accessibility_elements_hidden(true),
        )
}

/// Render keyboard-accessible controls for adjusting the list pane width.
pub fn split_pane_controls(
    first_width: Signal<f32>,
    available_width: Signal<f32>,
) -> impl IntoElement {
    // Resizing the window can temporarily hide part of the preferred width.
    // Step from the visible divider so the first click always moves it.
    let visible = move || clamp_split_width(first_width.get(), available_width.get());
    let change = |id, label, delta: f32| {
        let next = move || clamp_split_width(visible() + delta, available_width.get());
        width_button(id, label, delta > 0.0)
            .disabled(move || next() == visible())
            .on_press(move |_: &()| first_width.set(next()))
    };
    view()
        .flex_row()
        .justify_end()
        .child(change("split-pane-narrow", "Narrow list pane", -24.0))
        .child(change("split-pane-widen", "Widen list pane", 24.0))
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
                        .size_range(px(MIN_FIRST_PANE)..px(MAX_FIRST_PANE))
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
