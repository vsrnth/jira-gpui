//! Decorative marks accompany visible labels and never replace them.
use nsh_core::{
    SvgPaint,
    canvas::{LineCap, LineJoin},
    prelude::*,
};

use crate::layout::{ACCENT_TEXT, HAIRLINE, PANEL, SECONDARY_TEXT, SELECTED, SUBTLE};

pub(super) fn mark(path: &str, size: f32, weight: f32, color: AdaptiveColor) -> impl IntoElement {
    canvas(
        Painter::new()
            .line_width(weight)
            .line_cap(LineCap::Round)
            .line_join(LineJoin::Round)
            .stroke_style_from_view(SvgPaint::CurrentColor)
            .stroke_svg(path),
    )
    .w(px(size))
    .h(px(size))
    .flex_shrink_0()
    .text_color(color)
    .accessibility_elements_hidden(true)
    .pointer_events(PointerEvents::None)
}

pub(crate) fn search_mark() -> impl IntoElement {
    view()
        .absolute()
        .left(px(9.0))
        .top_0()
        .h_full()
        .justify_center()
        .pointer_events(PointerEvents::None)
        .child(mark(
            "M11.5 6.75a4.75 4.75 0 1 1-9.5 0a4.75 4.75 0 1 1 9.5 0ZM10.25 10.25L14 14",
            16.0,
            1.5,
            SECONDARY_TEXT,
        ))
}

pub(crate) fn issue_type(name: String) -> impl IntoElement {
    let (path, color) = match name.trim().to_ascii_lowercase().as_str() {
        "story" | "user story" => ("M3 14V3Q3 2 4 2H12Q13 2 13 3V14L8 10.5Z", ACCENT_TEXT),
        "task" | "sub-task" | "subtask" => (
            "M4 2H12Q14 2 14 4V12Q14 14 12 14H4Q2 14 2 12V4Q2 2 4 2ZM5 8L7 10L11 6",
            AdaptiveColor::rgb(0x147458, 0x6ddbc2),
        ),
        "bug" | "defect" => (
            "M4 8a4 4 0 0 1 8 0v2a4 4 0 0 1-8 0ZM5 2L6.5 4M11 2L9.5 4M2 5L4 7M12 7L14 5M1 9H4M12 9H15M2 13L4 11M12 11L14 13M8 9V14",
            AdaptiveColor::rgb(0xb5383f, 0xff9599),
        ),
        "epic" => (
            "M9 1L2.5 9H7L6 15L13.5 6H9Z",
            AdaptiveColor::rgb(0x7141b0, 0xc5a5ff),
        ),
        _ => ("M8 2L14 8L8 14L2 8Z", SECONDARY_TEXT),
    };
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .max_w(relative(1.0))
        .child(mark(path, 16.0, 1.5, color))
        .child(text(name).text_size(px(12.0)).text_color(SECONDARY_TEXT))
}

pub(super) fn priority(name: String) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .max_w(relative(1.0))
        .child(mark(
            "M2.5 12V2Q5 1 7 2Q9 3 11.5 2V8Q9 9 7 8Q5 7 2.5 8",
            14.0,
            1.4,
            SECONDARY_TEXT,
        ))
        .child(text(name).text_size(px(12.0)).text_color(SECONDARY_TEXT))
}

pub(super) fn person(name: &str) -> AnyElement {
    if matches!(name, "Unassigned" | "Unknown user" | "") {
        return text(name.to_owned()).into_element();
    }
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            view()
                .w(px(21.0))
                .h(px(21.0))
                .rounded_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .bg(SELECTED)
                .text_color(ACCENT_TEXT)
                .accessibility_elements_hidden(true)
                .child(
                    text(crate::layout::initials(name))
                        .number_of_lines(1)
                        .allow_font_scaling(false)
                        .shrink_to_fit(0.75)
                        .text_size(px(10.0))
                        .font_weight(FontWeight(600)),
                ),
        )
        .child(text(name.to_owned()).flex_1().min_w(px(0.0)))
        .into_element()
}

pub(super) fn empty_reader(cache: Signal<super::CachedWorkspace>) -> impl IntoElement {
    let empty = computed(move || cache.with(|cache| cache.issues.is_empty()));
    view()
        .test_id("issue-reader-empty")
        .role(AccessibilityRole::Summary)
        .label(move || {
            if empty.get() {
                "Refresh Jira or find an exact Jira key."
            } else {
                "Select an issue or find an exact Jira key."
            }
        })
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .bg(PANEL)
        .p_4()
        .gap_2()
        .child(
            view()
                .rounded(px(16.0))
                .p_3()
                .mb_2()
                .bg(SELECTED)
                .child(mark(
                    "M7 4H25Q28 4 28 7V25Q28 28 25 28H7Q4 28 4 25V7Q4 4 7 4ZM12 4V28M7.5 10H8.5M7.5 15H8.5M7.5 20H8.5M16 10H24M16 15H24M16 20H21",
                    32.0,
                    2.0,
                    ACCENT_TEXT,
                )),
        )
        .child(
            text(move || if empty.get() { "Find an issue" } else { "Select an issue" })
                .test_id("issue-reader-prompt")
                .text_size(px(19.0))
                .font_weight(FontWeight(600)),
        )
        .child(
            text(move || {
                if empty.get() {
                    "Enter an issue key in search and choose Find key, or refresh Jira."
                } else {
                    "Search the list or find an exact Jira key."
                }
            })
            .text_center()
            .text_size(px(14.0))
            .text_color(SECONDARY_TEXT),
        )
        .child(when(move || !empty.get(), move || {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .mt_2()
                .text_size(px(12.0))
                .text_color(SECONDARY_TEXT)
                .child(
                    text(nsh_core::element::key_label("mod+k"))
                        .rounded_md()
                        .px_2()
                        .py_1()
                        .border_1()
                        .border_color(HAIRLINE)
                        .bg(SUBTLE),
                )
                .child(text("Search cached issues"))
        }))
}
