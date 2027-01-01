//! Secondary windows deliberately retain only the displayed, read-only snapshot.
//! In particular, the main window's image signal is reused across issue changes.
use super::*;
use crate::issues::section_heading;
use crate::presentation::IssueDetailViewModel;
use nsh_core::element::desktop;

pub(super) struct Reader {
    pub key: String,
    pub summary: String,
    pub data: IssueDetailViewModel,
    pub url: Option<String>,
}

pub(super) fn browse_url(site_label: &str, key: &str) -> Option<String> {
    let key = jira_domain::IssueKey::new(key).ok()?;
    let base =
        jira_http::JiraBaseUrl::parse(crate::config::normalize_manual_base_url(site_label)).ok()?;
    let url = base.as_url().join(&format!("/browse/{key}")).ok()?;
    safe_browser_url(url.as_str()).then(|| url.into())
}

pub(super) struct Launcher {
    pub images: Signal<Vec<(String, ImageSrc)>>,
    pub generation: Signal<u64>,
}

fn reader_action(
    compact: bool,
    label: &'static str,
    id: &'static str,
    path: &'static str,
    action: impl Fn() + 'static,
) -> AnyElement {
    // The independent reader has its own full-width, text-labelled toolbar.
    if !compact {
        return tool_button(label, id, action);
    }
    view()
        .test_id(id)
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label(label)
        .tooltip(crate::layout::hint(label))
        .w(px(28.0))
        .h(px(28.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_md()
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .child(crate::issues::visuals::mark(
            path,
            16.0,
            1.5,
            crate::layout::SECONDARY_TEXT,
        ))
        .on_press(move |_: &()| action())
        .into_element()
}

pub(super) fn actions(reader: Rc<Reader>, launch: Option<Launcher>) -> AnyElement {
    let find_open = signal(false);
    let key = reader.key.clone();
    let summary = reader.summary.clone();
    let find = reader.clone();
    let failed = signal(false);
    let compact = launch.is_some();
    view()
        .test_id("issue-reader-tools")
        .role(AccessibilityRole::Group)
        .label("Issue tools")
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(if compact { 2.0 } else { 4.0 }))
        .child(reader_action(
            compact, "Find / Select", "issue-find",
            "M11.5 6.75a4.75 4.75 0 1 1-9.5 0a4.75 4.75 0 1 1 9.5 0ZM10.25 10.25L14 14",
            move || find_open.set(true),
        ))
        .child(reader_action(
            compact, "Copy key", "issue-copy-key",
            "M6.25 2L4.25 14M11.75 2L9.75 14M2.5 5.5H14M2 10.5H13.5",
            move || drop(set_clipboard_text(key.clone())),
        ))
        .child(reader_action(
            compact, "Copy summary", "issue-copy-summary",
            "M4 10H3Q1.5 10 1.5 8.5V3Q1.5 1.5 3 1.5H8.5Q10 1.5 10 3V4M7.5 6H13Q14.5 6 14.5 7.5V13Q14.5 14.5 13 14.5H7.5Q6 14.5 6 13V7.5Q6 6 7.5 6Z",
            move || drop(set_clipboard_text(summary.clone())),
        ))
        .child(reader.url.clone().map(|url| {
            reader_action(
                compact, "Copy Jira URL", "issue-copy-url",
                "M6.5 9.5L9.5 6.5M5 7L3 9A3 3 0 0 0 7 13L9 11M7 5L9 3A3 3 0 0 1 13 7L11 9",
                move || drop(set_clipboard_text(url.clone())),
            )
        }))
        .child(launch.map(|Launcher { images, generation }| {
            let session = generation.get();
            reader_action(
                compact, "Open in window", "issue-open-window",
                "M6.5 3H3.5Q2 3 2 4.5V12.5Q2 14 3.5 14H11.5Q13 14 13 12.5V9.5M9 2H14V7M14 2L7.5 8.5",
                move || {
                    if generation.try_get() == Some(session) {
                        failed.set(!open(reader.clone(), images.get(), generation, session));
                    }
                },
            )
        }))
        .child(when(failed, || text("Could not open the issue window. Try again.").text_size(px(13.0))))
        .child(when(find_open, move || {
            find::dialog(&find, find_open).into_element()
        }))
        .into_element()
}

fn open(
    reader: Rc<Reader>,
    images: Vec<(String, ImageSrc)>,
    generation: Signal<u64>,
    session: u64,
) -> bool {
    let window = desktop::window()
        .title(format!("{} · Jira Desk", reader.key))
        .default_size(Size::new(px(820.0), px(840.0)))
        .content(move || {
            // This effect belongs to the independent window, not the detail pane.
            let current = desktop::current_window();
            effect(move || {
                if generation.try_get() != Some(session) {
                    current.close();
                }
            });
            let reader = reader.clone();
            let images = signal(images.clone());
            dynamic(move || {
                if generation.try_get() != Some(session) {
                    return view().into_element();
                }
                window_body(reader.clone(), images)
            })
        });
    desktop::open_window(window).is_some()
}

fn window_body(reader: Rc<Reader>, images: Signal<Vec<(String, ImageSrc)>>) -> AnyElement {
    let data = &reader.data;
    let description = match data.rich_description.as_ref() {
        Some(doc) => match legacy_markdown_source(doc) {
            Some(source) => render_legacy_markdown(source, signal_with(None, SignalEquals::Never))
                .into_element(),
            None => render_document(doc, images).into_element(),
        },
        None => text(data.description.clone())
            .select_text()
            .w_full()
            .min_w(px(0.0))
            .into_element(),
    };
    let docs = data
        .rich_description
        .iter()
        .chain(data.comments.iter().filter_map(|c| c.rich_body.as_ref()))
        .collect::<Vec<_>>();
    let labels = image_ids(&docs)
        .into_iter()
        .map(|(id, filename, alt, ..)| {
            let name = image_accessible_name(alt.as_deref(), &filename, &id);
            (id, name)
        })
        .collect();
    view()
        .test_id("issue-reader-window")
        .flex_1()
        .flex_col()
        .p_4()
        .gap_2()
        .bg(move || nsh_base::theme().background)
        .text_color(move || nsh_base::theme().foreground)
        .child(
            text(format!("{} · Read only", reader.key))
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(actions(reader.clone(), None))
        .child(
            scroll().flex_1().min_h(px(0.0)).child(
                view()
                    .flex_col()
                    .gap_3()
                    .selectable(true)
                    .child(
                        text(reader.summary.clone())
                            .select_text()
                            .text_size(px(24.0))
                            .line_height(nsh_core::LineHeight::Multiple(1.4))
                            .font_weight(FontWeight(700)),
                    )
                    .child(section_heading("Description"))
                    .child(
                        view()
                            .text_size(px(15.0))
                            .line_height(nsh_core::LineHeight::Multiple(1.5))
                            .child(description),
                    )
                    .child(
                        section_heading(format!("Comments ({})", data.comments.len()))
                            .tabular_nums(),
                    )
                    .child(render_comments(Rc::new(data.comments.clone()), images))
                    .child(render_gallery(images, labels)),
            ),
        )
        .into_element()
}
