//! The only source for both the thumbnail and the viewer is a decoded preview.
use super::*;

pub(super) fn preview(source: ImageSrc, label: String, inline: bool) -> AnyElement {
    let open = signal(false);
    let image = nsh_core::element::image(source.clone())
        .label(label.clone())
        .w_full()
        .app_class(CONTENT_IMAGE_OUTLINE)
        .object_fit(nsh_core::element::ResizeMode::Contain);
    let trigger = nsh_base::button()
        .test_id(if inline {
            "issue-image-inline"
        } else {
            "issue-image-gallery"
        })
        .accessibility_label(format!("Enlarge {label}"))
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .w_full()
        .on_press(move || open.set(true));
    view()
        .w_full()
        .max_w(px(MAX_IMAGE_WIDTH))
        .when(inline, |v| v.h_full())
        .child(if inline {
            trigger.h_full().child(image.h_full()).into_element()
        } else {
            trigger.child(image).into_element()
        })
        .child(when(open, move || {
            viewer(source.clone(), label.clone(), open)
        }))
        .into_element()
}

fn viewer(source: ImageSrc, label: String, open: Signal<bool>) -> impl IntoElement {
    let viewport = element_ref();
    let size = signal(Size::new(px(1.0), px(1.0)));
    let zoom = signal(1.0_f32);
    let change_zoom = move |factor: f32| {
        let next = (zoom.get() * factor).clamp(1.0, 8.0);
        zoom.set(next);
        viewport.zoom_to(next, None, false);
    };
    nsh_base::dialog()
        .label(format!("Image viewer · {label}"))
        .on_cancel(move || open.set(false))
        .child(
            view()
                .flex_1()
                .flex_col()
                .p_3()
                .gap_2()
                .bg(move || nsh_base::theme().background)
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .child(text(label.clone()).flex_1().min_w(px(0.0)).truncate())
                        .child(tool_button("Zoom out", "issue-zoom-out", move || {
                            change_zoom(0.8)
                        }))
                        .child(
                            text(move || format!("{:.0}%", zoom.get() * 100.0))
                                .test_id("issue-image-scale")
                                .tabular_nums(),
                        )
                        .child(tool_button("Zoom in", "issue-zoom-in", move || {
                            change_zoom(1.25)
                        }))
                        .child(tool_button("Fit", "issue-zoom-fit", move || {
                            change_zoom(0.0)
                        }))
                        .child(tool_button("Close", "issue-image-close", move || {
                            open.set(false)
                        })),
                )
                .child(
                    scroll()
                        .element_ref(&viewport)
                        .test_id("issue-image-viewport")
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .zoom_range(1.0, 8.0)
                        .center_content(true)
                        .bounces_zoom(false)
                        .on_scroll(move |event: &ScrollEvent| zoom.set(event.zoom_scale))
                        .on_layout(move |bounds: &Bounds<Points>| size.set(bounds.size))
                        .child(
                            nsh_core::element::image(source)
                                .test_id("issue-image-enlarged")
                                .label(label)
                                .w(move || size.get().width)
                                .h(move || size.get().height)
                                .object_fit(nsh_core::element::ResizeMode::Contain),
                        ),
                ),
        )
}
