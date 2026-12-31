//! Secondary windows deliberately retain only the displayed, read-only snapshot.
//! In particular, the main window's image signal is reused across issue changes.
use super::*;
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

pub(super) fn actions(reader: Rc<Reader>, launch: Option<Launcher>) -> AnyElement {
    let find_open = signal(false);
    let key = reader.key.clone();
    let summary = reader.summary.clone();
    let find = reader.clone();
    let failed = signal(false);
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(tool_button("Find / Select", "issue-find", move || {
            find_open.set(true)
        }))
        .child(tool_button("Copy key", "issue-copy-key", move || {
            set_clipboard(key.clone())
        }))
        .child(tool_button(
            "Copy summary",
            "issue-copy-summary",
            move || set_clipboard(summary.clone()),
        ))
        .child(reader.url.clone().map(|url| {
            tool_button("Copy Jira URL", "issue-copy-url", move || {
                set_clipboard(url.clone())
            })
        }))
        .child(launch.map(|Launcher { images, generation }| {
            let session = generation.get();
            tool_button("Open in window", "issue-open-window", move || {
                if generation.try_get() == Some(session) {
                    failed.set(!open(reader.clone(), images.get(), generation, session));
                }
            })
        }))
        .child(when(failed, || text("Could not open the issue window.")))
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
        None => text(data.description.clone()).select_text().into_element(),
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
                            .font_weight(FontWeight(700)),
                    )
                    .child(text("Description").font_weight(FontWeight(600)))
                    .child(description)
                    .child(
                        text(format!("Comments ({})", data.comments.len()))
                            .font_weight(FontWeight(600)),
                    )
                    .child(render_comments(Rc::new(data.comments.clone()), images))
                    .child(render_gallery(images, labels)),
            ),
        )
        .into_element()
}
