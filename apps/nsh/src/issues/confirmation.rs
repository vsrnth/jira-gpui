//! Native modals scope Tab to the dialog and restore the previously focused
//! control when dismissed. Keep the opener mounted while presenting it.
use std::rc::Rc;

use nsh_base::{button, dialog};
use nsh_core::prelude::*;

pub(super) fn confirm_action(
    label: String,
    accessible_label: String,
    title: String,
    confirm: &'static str,
    valid: impl Fn() -> bool + Clone + 'static,
    preview: impl Fn() -> String + 'static,
    dispatch: impl Fn(String) + 'static,
) -> AnyElement {
    confirm_button(
        button()
            .accessibility_label(accessible_label)
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(crate::layout::CONTROL_OUTLINE)
            .app_class("hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary")
            .child(text(label)),
        title,
        confirm,
        valid,
        preview,
        dispatch,
    )
}

pub(super) fn confirm_button(
    trigger: nsh_base::ButtonElement,
    title: String,
    confirm: &'static str,
    valid: impl Fn() -> bool + Clone + 'static,
    preview: impl Fn() -> String + 'static,
    dispatch: impl Fn(String) + 'static,
) -> AnyElement {
    let review = signal(None::<String>);
    let enabled = valid.clone();
    let dispatch = Rc::new(dispatch);
    view()
        .min_w(px(0.))
        .child(
            trigger
                .disabled(move || !enabled())
                .disabled_style(|style| style.opacity(0.5))
                .on_press(move || {
                    if valid() && review.get_untracked().is_none() {
                        review.set(Some(preview()));
                    }
                }),
        )
        .child(dynamic(move || {
            let Some(body) = review.get() else {
                return view().into_element();
            };
            let dispatch = dispatch.clone();
            let mut card = view()
                .test_id("issue-confirmation")
                .flex_col()
                .w_full()
                .max_w(px(480.))
                .max_h(relative(0.9))
                .rounded_lg()
                .border_1()
                .border_color(move || nsh_base::theme().border)
                .p_4()
                .gap_3()
                .bg(move || nsh_base::theme().background)
                .text_color(move || nsh_base::theme().foreground)
                .child(
                    text(title.clone())
                        .font_weight(FontWeight(600))
                        .text_size(px(16.)),
                );
            if !body.is_empty() {
                card = card.child(
                    scroll()
                        .bounces(|| !reduce_motion())
                        .min_h(px(0.))
                        .max_h(px(280.))
                        .flex_shrink(1.)
                        .child(text(body).test_id("issue-confirmation-body").select_text()),
                );
            }
            dialog()
                .role(AccessibilityRole::AlertDialog)
                .label(title.clone())
                .animation(ModalAnimation::None)
                .close_on_escape(true)
                .on_cancel(move || review.set(None))
                .child(
                    view()
                        .size_full()
                        .p_4()
                        .items_center()
                        .justify_center()
                        .bg(rgba(0x00000066))
                        .child(
                            card.child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap_2()
                                    .justify_end()
                                    .child(
                                        button()
                                            .test_id("issue-confirm-cancel")
                                            .accessibility_label("Cancel")
                                            .px_3()
                                            .py_2()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(crate::layout::CONTROL_OUTLINE)
                                            .app_class(
                                                "focus-visible:ring-2 focus-visible:ring-primary",
                                            )
                                            .on_press(move || review.set(None))
                                            .child(text("Cancel")),
                                    )
                                    .child(
                                        button()
                                            .test_id("issue-confirm-accept")
                                            .accessibility_label(confirm)
                                            .px_3()
                                            .py_2()
                                            .rounded_md()
                                            .bg(move || nsh_base::theme().primary)
                                            .text_color(move || {
                                                nsh_base::theme().primary_foreground
                                            })
                                            .app_class(
                                                "focus-visible:ring-2 focus-visible:ring-primary",
                                            )
                                            .on_press(move || {
                                                // Take the exact preview synchronously. No second activation
                                                // or stale dialog can dispatch the same confirmation.
                                                if let Some(Some(value)) = review.try_get() {
                                                    review.set(None);
                                                    dispatch(value);
                                                }
                                            })
                                            .child(text(confirm)),
                                    ),
                            ),
                        ),
                )
                .into_element()
        }))
        .into_element()
}
