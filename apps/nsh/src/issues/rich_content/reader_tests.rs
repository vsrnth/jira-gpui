use super::*;
use jira_domain::{IssueComment, IssueDetail, IssueDetailCore};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::windowed_root;
use std::time::Instant;

fn thread(count: usize) -> IssueDetail {
    let mut issue = crate::sample_data::sample_issues().remove(0);
    issue.rich_description = Some(RichTextDocument::new(
        vec![
            RichBlock::Paragraph(vec![RichInline::Text {
                text: "Fix the café menu".into(),
                marks: vec![RichMark::Strong],
            }]),
            RichBlock::CodeBlock {
                text: "Check the build".into(),
                language: None,
            },
        ],
        false,
    ));
    let comments = (0..count)
        .map(|i| {
            let rich = RichTextDocument::new(
                vec![
                    RichBlock::Paragraph(vec![
                        RichInline::Text {
                            text: format!("Comment {i}. "),
                            marks: vec![RichMark::Strong],
                        },
                        RichInline::Text {
                            text: "Please check the café menu again before the release. ".repeat(3),
                            marks: vec![],
                        },
                    ]),
                    RichBlock::CodeBlock {
                        text: format!("build-{i}"),
                        language: None,
                    },
                ],
                false,
            );
            let mut comment = IssueComment::new(
                (10000 + i).to_string(),
                None,
                rich.plain_text(),
                issue.created_at,
                None,
                vec![],
            )
            .expect("local comment");
            comment.rich_body = Some(rich);
            if i % 10 != 0 {
                comment.parent_id = Some((10000 + i - i % 10).to_string());
            }
            comment
        })
        .collect();
    IssueDetail::new(IssueDetailCore::new(issue, vec![]), comments)
}

#[component]
fn LongThread() -> impl IntoElement {
    long_thread_fixture(false)
}

#[component]
fn EagerThread() -> impl IntoElement {
    long_thread_fixture(true)
}

fn long_thread_fixture(eager: bool) -> impl IntoElement {
    let images = signal(vec![]);
    let detail = thread(500);
    let data = crate::presentation::IssueDetailViewModel::from_domain(&detail, &[]);
    let rows = if eager {
        view()
            .flex_col()
            .gap_2()
            .children(
                data.comments
                    .iter()
                    .map(|comment| comment_row(comment, images, None)),
            )
            .into_element()
    } else {
        render_comments(Rc::new(data.comments), images, None)
    };
    scroll()
        .test_id("thread-scroll")
        .flex_1()
        .child(view().flex_col().selectable(true).child(rows))
}

#[component]
fn DocumentFixture() -> impl IntoElement {
    let images = signal(vec![]);
    let headings = (1..=6)
        .map(|level| RichBlock::Heading {
            level,
            content: vec![RichInline::Text {
                text: format!("Section {level}"),
                marks: vec![],
            }],
        })
        .collect();
    let comment = CommentViewModel {
        id: "10001".into(),
        reply_context: None,
        is_attached_reply: false,
        can_reply: true,
        author: "Amina Yusuf".to_owned(),
        body: "Confirm the deployment details. ".repeat(10),
        rich_body: None,
        created: "Sep 10, 2026".to_owned(),
        updated: Some("Sep 11, 2026".to_owned()),
    };
    view()
        .flex_col()
        .child(crate::issues::section_heading("Description"))
        .child(render_document(
            &RichTextDocument::new(headings, false),
            images,
        ))
        .child(comment_row(&comment, images, None))
}

#[test]
fn headings_descend_and_comment_metadata_stays_legible() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(windowed_root::<DocumentFixture>(), 900.0))
        .expect("local document fixture");
    app.wait_for("role:group[Comment by Amina Yusuf]")?;
    let screen = app.screen();
    let mut previous = screen.span_style("text:Description")?;
    for level in 1..=6 {
        let selector = format!("text:Section {level}");
        assert_eq!(screen.accessibility_level(&selector)?, Some(level));
        let current = screen.span_style(&selector)?;
        assert!(current.font_size >= px(15.0));
        assert!(
            (current.font_size, current.font_weight) < (previous.font_size, previous.font_weight)
        );
        previous = current;
    }
    for label in ["Sep 10, 2026", "Edited Sep 11, 2026"] {
        assert_eq!(
            screen.span_style(&format!("text:{label}"))?.font_size,
            px(12.0)
        );
    }
    let mut previous_height = px(21.0);
    for width in [900.0, 320.0] {
        app.set_viewport(Size::new(px(width), px(800.0)))?;
        let comment = app
            .screen()
            .layout_nodes()
            .into_iter()
            .filter_map(|node| node.text)
            .find(|t| t.text.text.starts_with("Confirm the deployment"))
            .expect("plain comment");
        assert!((comment.content.size.width.0 - (width - 16.0)).abs() <= 1.0);
        assert_eq!(comment.text.spans[0].style.line_height, px(21.0));
        assert!(
            comment.content.size.height > previous_height,
            "{:?}",
            comment.content
        );
        previous_height = comment.content.size.height;
    }
    Ok(())
}

#[test]
fn comment_threads_keep_actions_and_indents_inside_the_reader() -> Result<(), String> {
    #[component]
    fn Replies() -> impl IntoElement {
        let mut comments = crate::sample_data::package_comments();
        comments.extend(crate::sample_data::reconciliation_comments());
        let detail = IssueDetail::new(
            IssueDetailCore::new(crate::sample_data::sample_issues().remove(1), vec![]),
            comments,
        );
        let data = crate::presentation::IssueDetailViewModel::from_domain_with_offset(
            &detail,
            &crate::sample_data::sample_users(),
            Some(time::UtcOffset::UTC),
        );
        let target = signal(String::new());
        view()
            .flex_col()
            .child(render_comments(
                Rc::new(data.comments),
                signal(vec![]),
                Some(ReplyControls {
                    on_reply: Some(Rc::new(move |id| target.set(id))),
                    composer: Rc::new(|_| view().into_element()),
                    list_ref: element_ref(),
                    pending_row: stored(None),
                }),
            ))
            .child(text(move || target.get()))
    }

    for os in [nsh_core::platform::Os::MacOs, nsh_core::platform::Os::Linux] {
        let mut options = config(windowed_root::<Replies>(), 320.0);
        options.environment.os = os;
        let mut app = crate::ui_test::start(options).expect("local reply fixture");
        app.wait_for("label:Marco Silva · In reply to Devon Park")?;
        app.wait_for("label:Amina Yusuf · Reply · Original comment unavailable")?;
        assert!(!app.screen().matches("role:button[Copy comment]")?);
        app.press("id:issue-comment-row-10002 >> label:Reply to Marco Silva")?;
        app.wait_for("text:10002")?;
        assert!(!app.screen().matches("id:issue-comment-reply-10006")?);
        app.press("label:Reply to Devon Park")?;
        app.wait_for("text:10001")?;
        for width in [320.0, 720.0] {
            app.set_viewport(Size::new(px(width), px(800.0)))?;
            let nodes = app.screen().layout_nodes();
            let bounds = |id: &str| {
                nodes
                    .iter()
                    .find(|node| node.test_id.as_deref() == Some(id))
                    .expect("row or action")
                    .bounds
            };
            let root = bounds("issue-comment-row-10001");
            let first = bounds("issue-comment-row-10002");
            let second = bounds("issue-comment-row-10004");
            let next = bounds("issue-comment-row-10003");
            let orphan = bounds("issue-comment-row-10006");
            assert!(
                root.bottom() <= first.top()
                    && first.bottom() <= second.top()
                    && second.bottom() <= next.top()
            );
            assert!((12.0..=24.0).contains(&(first.left() - root.left()).0));
            assert_eq!(first.left(), second.left());
            assert_eq!(root.left(), next.left());
            assert_eq!(root.left(), orphan.left());
            assert_eq!(root.right(), orphan.right());
            assert!(bounds("issue-comment-reply-10001").is_contained_within(&root));
            assert!(bounds("issue-comment-reply-10002").is_contained_within(&first));
            assert!(
                nodes.iter().all(
                    |node| node.bounds.left().0 >= -1.0 && node.bounds.right().0 <= width + 1.0
                ),
                "overflow at {width}"
            );
        }
    }
    Ok(())
}

#[test]
fn comment_menu_copies_the_clicked_reply_and_keeps_text_selection() -> Result<(), String> {
    let expected = &thread(2).comments[1].body;
    for os in [nsh_core::platform::Os::MacOs, nsh_core::platform::Os::Linux] {
        let mut options = config(windowed_root::<LongThread>(), 320.0);
        options.environment.os = os;
        options.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let (mut app, network, storage) = crate::ui_test::start_isolated(options).expect("fixture");
        let paragraph = "id:issue-comment-row-10001 >> id:rich-content-paragraph";
        app.wait_for(paragraph)?;
        app.drag(paragraph, point(px(-34.0), px(0.0)), Default::default())?;
        app.press_key("mod+c")?;
        let selection = app.screen().clipboard().expect("selected text");
        assert!(!selection.is_empty() && selection != expected && expected.contains(selection));
        app.right_click("text:build-1")?;
        app.choose_menu_item("Copy comment")?;
        assert_eq!(app.screen().clipboard(), Some(expected.as_str()));
        assert!(app.menu().is_none());
        assert!(network.requests().is_empty() && storage.entries().is_empty());
    }
    Ok(())
}

#[test]
fn parent_scroll_reaches_last_comment() {
    for width in [720.0, 1440.0, 320.0] {
        check_last_comment(width);
    }
}

fn check_last_comment(width: f32) {
    let mut config = config(windowed_root::<LongThread>(), width);
    config.viewport = Size::new(px(width), px(900.0));
    config.environment.window = config.viewport;
    let mut app = crate::ui_test::start(config).expect("start local reader");
    app.wait_for("id:rich-content-paragraph")
        .expect("first paragraph");
    assert!(app.screen().layout_nodes().len() < 1200);
    // Row heights change as the parent scrolls and the list measures wrapped text.
    // Page through the thread so each scroll uses the updated content height.
    // At 320pt, the 500 wrapped comments span more than 130,000 points.
    for _ in 0..200 {
        app.scroll("id:thread-scroll", px(800.0))
            .expect("scroll parent");
        if let Some(last) = app.screen().layout_nodes().into_iter().find(|node| {
            node.text
                .as_ref()
                .is_some_and(|t| t.text.text == "build-499")
        }) && last.bounds.top().0 >= 0.0
            && last.bounds.bottom().0 <= 901.0
        {
            assert!(app.screen().matches("text:build-499").expect("last body"));
            assert!(
                app.screen()
                    .matches("id:issue-comment-row-10499 >> text:In reply to Unknown author")
                    .expect("last reply")
            );
            return;
        }
    }
    panic!("last comment did not scroll into view at {width}pt");
}

#[test]
#[ignore = "local timing comparison, run explicitly with --ignored --nocapture"]
fn measure_long_thread() {
    for eager in [true, false] {
        let mut runs = vec![];
        for _ in 0..3 {
            let root = if eager {
                windowed_root::<EagerThread>()
            } else {
                windowed_root::<LongThread>()
            };
            let mut config = config(root, 720.0);
            config.viewport.height = px(900.0);
            config.environment.window = config.viewport;
            let start = Instant::now();
            let mut app = crate::ui_test::start(config).expect("start local reader");
            app.wait_for("id:rich-content-paragraph")
                .expect("first paragraph");
            let elapsed = start.elapsed();
            runs.push(elapsed);
            eprintln!(
                "500 comments, eager={eager}, first layout {elapsed:?}, {} nodes",
                app.screen().layout_nodes().len()
            );
        }
        runs.sort();
        eprintln!("eager={eager}, median {:?}", runs[1]);
    }
}

#[component]
fn ReaderFixture() -> impl IntoElement {
    let generation = signal(1_u64);
    let images = signal(vec![]);
    let detail = thread(32);
    let data = crate::presentation::IssueDetailViewModel::from_domain(&detail, &[]);
    let label = signal("team-one".to_owned());
    let active = signal(true);
    view()
        .flex_col()
        .gap_2()
        .child(when(active, move || {
            reader_tools(
                &detail,
                images,
                generation,
                label,
                &data,
                &image_labels(&detail),
            )
        }))
        .child(tool_button("Switch issue", "switch", move || {
            active.set(false)
        }))
        .child(tool_button("Logout", "logout", move || generation.set(2)))
}

fn config(root: Root, width: f32) -> EngineConfig {
    let mut config = EngineConfig::new(root);
    config.viewport = Size::new(px(width), px(800.0));
    config.environment.window = config.viewport;
    config.environment.os = nsh_core::platform::Os::MacOs;
    config
}

#[test]
fn issue_tools_have_named_targets_keyboard_copy_and_pointer_hints() -> Result<(), String> {
    for os in [nsh_core::platform::Os::MacOs, nsh_core::platform::Os::Linux] {
        let mut options = config(windowed_root::<ReaderFixture>(), 320.0);
        options.environment.os = os;
        options.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let (mut app, network, storage) = crate::ui_test::start_isolated(options).expect("fixture");
        app.wait_for("role:group[Issue tools]")?;
        let nodes = app.screen().layout_nodes();
        let mut end = 0.0;
        for (id, label) in [
            ("issue-find", "Find / Select"),
            ("issue-copy-key", "Copy key"),
            ("issue-copy-summary", "Copy summary"),
            ("issue-copy-url", "Copy Jira URL"),
            ("issue-open-window", "Open in window"),
        ] {
            assert!(app.screen().matches(&format!("role:button[{label}]"))?);
            let rect = nodes
                .iter()
                .find(|node| !node.hidden && node.test_id.as_deref() == Some(id))
                .expect("visible tool")
                .bounds;
            assert!((28.0..=30.0).contains(&rect.size.width.0));
            assert!((28.0..=30.0).contains(&rect.size.height.0));
            assert!(rect.origin.x.0 >= end);
            end = rect.origin.x.0 + rect.size.width.0;
        }
        assert!(end <= 160.0);
        app.press_keys(&["tab", "tab", "enter"])?;
        assert_eq!(app.screen().clipboard(), Some("DESK-184"));
        app.hover("id:issue-copy-summary")?;
        app.run_for(std::time::Duration::from_millis(650))?;
        assert!(app.screen().matches("text:Copy summary")?);
        assert!(network.requests().is_empty() && storage.entries().is_empty());
    }
    Ok(())
}

#[test]
fn copy_uses_displayed_identity_and_rejects_untrusted_site_and_key() {
    let issue = thread(32).core.issue;
    let (mut app, network, _) =
        crate::ui_test::start_isolated(config(windowed_root::<ReaderFixture>(), 340.0))
            .expect("fixture");
    app.wait_for("label:Copy Jira URL").expect("copy command");
    for (selector, expected) in [
        ("id:issue-copy-key", issue.key.to_string()),
        ("id:issue-copy-summary", issue.summary),
        (
            "id:issue-copy-url",
            format!("https://team-one.atlassian.net/browse/{}", issue.key),
        ),
    ] {
        app.press(selector).expect("copy");
        assert_eq!(app.screen().clipboard(), Some(expected.as_str()));
    }
    for site in [
        "",
        "site../",
        "https://user:secret@demo.atlassian.net",
        "http://demo.atlassian.net",
        "other.example",
        "demo/?token=private",
    ] {
        assert!(reader::browse_url(site, "ABC-1").is_none());
    }
    assert!(reader::browse_url("team-one", "ABC-1/../other").is_none());
    assert!(network.requests().is_empty());
}

#[test]
fn find_selects_continuous_text_and_reveals_wrapped_matches() {
    let (mut app, network, _) =
        crate::ui_test::start_isolated(config(windowed_root::<ReaderFixture>(), 390.0))
            .expect("fixture");
    app.wait_for("id:issue-find").expect("find action");
    app.press("id:issue-find").expect("start search");
    app.wait_for("label:Find in issue").expect("find field");
    let full = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("issue-select-thread"))
        .and_then(|node| node.text)
        .expect("thread");
    assert_eq!(full.text.selectable, Some(true));
    assert!(full.text.text.contains("Fix the café menu"));
    assert!(full.text.text.contains("build-31"));
    assert!(full.text.text.contains("In reply to Unknown author"));
    assert!((full.content.size.width.0 - (390.0 - 24.0)).abs() <= 1.0);
    app.set_viewport(Size::new(px(980.0), px(800.0)))
        .expect("wide dialog");
    let wide = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("issue-select-thread"))
        .and_then(|node| node.text)
        .expect("wide searchable text");
    assert!((wide.content.size.width.0 - (980.0 - 24.0)).abs() <= 1.0);
    assert!(wide.content.size.height.0 < full.content.size.height.0);
    assert_eq!(wide.text.spans[0].style.line_height, px(21.0));
    app.type_text("id:issue-find-input", "CAFÉ").expect("type");
    app.wait_for("text:1 of 97")
        .expect("description plus all comments");
    assert!(
        app.screen()
            .span_style("text:1 of 97")
            .expect("counter style")
            .font_variant
            .has(nsh_core::FontVariant::TABULAR_NUMS)
    );
    for width in [980.0, 390.0] {
        app.set_viewport(Size::new(px(width), px(800.0)))
            .expect("resize search results");
        let nodes = app.screen().layout_nodes();
        let current = nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some("issue-current-match"))
            .expect("first match mounted");
        let snippet = nodes
            .iter()
            .filter(|node| node.parent == current.id)
            .filter_map(|node| node.text.as_ref())
            .find(|text| text.text.text.contains("Fix the café menu"))
            .expect("matching description");
        assert!((current.bounds.size.width.0 - (width - 24.0)).abs() <= 1.0);
        assert!((snippet.content.size.width.0 - (current.bounds.size.width.0 - 16.0)).abs() <= 1.0);
    }
    app.press("id:issue-find-previous").expect("previous wraps");
    app.wait_for("text:97 of 97").expect("last match");
    let nodes = app.screen().layout_nodes();
    let current = nodes
        .iter()
        .find(|node| node.test_id.as_deref() == Some("issue-current-match"))
        .expect("last match mounted");
    assert!(
        current.bounds.origin.y.0 >= 0.0
            && current.bounds.origin.y.0 + current.bounds.size.height.0 <= 801.0,
        "{:?}",
        current.bounds
    );
    assert!(
        nodes
            .iter()
            .filter(|n| n.parent == current.id)
            .filter_map(|n| n.text.as_ref())
            .any(|t| t.text.text.contains("build-31")
                && t.text
                    .spans
                    .iter()
                    .any(|span| span.style.background.is_some()))
    );
    app.press("id:issue-find-next").expect("next wraps");
    app.wait_for("text:1 of 97").expect("first match");
    app.clear("id:issue-find-input").expect("clear");
    app.type_text("id:issue-find-input", "not-here")
        .expect("unmatched");
    app.wait_for("text:No matches").expect("empty");
    app.press("id:issue-find-close").expect("dismiss");
    app.wait_for_gone("id:issue-find-input", std::time::Duration::from_secs(1))
        .expect("closed");
    assert!(network.requests().is_empty());
}

#[test]
fn separate_window_keeps_snapshot_until_session_changes() {
    for os in [nsh_core::platform::Os::MacOs, nsh_core::platform::Os::Linux] {
        let mut options = config(windowed_root::<ReaderFixture>(), 720.0);
        options.environment.os = os;
        let (mut app, network, _) = crate::ui_test::start_isolated(options).expect("fixture");
        app.wait_for("id:issue-open-window").expect("window action");
        app.press("id:issue-open-window").expect("open");
        app.wait_for("id:issue-reader-window")
            .expect("native reader");
        app.press("id:switch").expect("navigate elsewhere");
        app.wait_for("text:Check the build")
            .expect("description retained");
        app.wait_for("text:build-0").expect("comment retained");
        assert!(
            app.screen()
                .matches("id:issue-comment-row-10001 >> text:In reply to Unknown author")
                .expect("reply context")
        );
        assert!(
            !app.screen()
                .matches("id:issue-comment-reply-10000")
                .expect("read-only window")
        );
        let code = app
            .screen()
            .span_style("text:Check the build")
            .expect("code");
        assert_eq!(
            code.font_family.expect("code face").name().as_ref(),
            "monospace"
        );
        let nodes = app.screen().layout_nodes();
        let reader = nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some("issue-reader-window"))
            .expect("reader window");
        let content_width = reader.bounds.size.width.0 - 32.0; // p_4 on each side
        assert!(content_width > 500.0);
        for (prefix, width) in [
            ("Fix the café menu", content_width),
            ("Comment 0.", content_width - 16.0),
        ] {
            let paragraph = nodes
                .iter()
                .filter_map(|node| node.text.as_ref())
                .find(|t| t.text.text.starts_with(prefix))
                .expect("reader paragraph");
            assert!((paragraph.content.size.width.0 - width).abs() <= 1.0);
            let style = &paragraph.text.spans[0].style;
            assert_eq!(style.line_height, style.font_size * 1.5);
        }
        assert!(
            !app.screen()
                .matches("id:issue-open-window")
                .expect("selector")
        );
        app.press("id:logout").expect("end session");
        app.wait_for_gone("id:issue-reader-window", std::time::Duration::from_secs(1))
            .expect("reader cleared");
        app.wait_for_gone("text:Check the build", std::time::Duration::from_secs(1))
            .expect("description cleared");
        assert!(network.requests().is_empty());
    }
}

#[component]
fn ImageFixture() -> impl IntoElement {
    let images = signal(vec![(
        "42".into(),
        ImageSrc::rgba(320, 160, [20_u8, 60, 170, 255].repeat(320 * 160)),
    )]);
    let doc = RichTextDocument::new(
        vec![RichBlock::Image(jira_domain::RichImage {
            attachment_id: "42".into(),
            filename: "local.png".into(),
            mime_type: "image/png".into(),
            alt_text: Some("Pipeline diagram".into()),
            width: Some(320),
            height: Some(160),
        })],
        false,
    );
    view()
        .flex_col()
        .child(render_document(&doc, images))
        .child(render_gallery(
            images,
            std::collections::HashMap::from([("42".into(), "Pipeline diagram".into())]),
        ))
}

#[test]
fn inline_and_gallery_open_same_local_image_and_offer_native_zoom() {
    let (mut app, network, _) =
        crate::ui_test::start_isolated(config(windowed_root::<ImageFixture>(), 720.0))
            .expect("fixture");
    for trigger in ["id:issue-image-inline", "id:issue-image-gallery"] {
        app.wait_for(trigger).expect("image action");
        app.press(trigger).expect("open viewer");
        app.wait_for("label:Image viewer · Pipeline diagram")
            .expect("image dialog");
        let image = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("issue-image-enlarged"))
            .expect("enlarged image");
        assert!(image.bounds.size.width.0 > 480.0 && image.bounds.size.width.0 <= 720.0);
        assert!(
            app.screen()
                .span_style("text:100%")
                .expect("counter style")
                .font_variant
                .has(nsh_core::FontVariant::TABULAR_NUMS)
        );
        app.press("id:issue-zoom-in").expect("zoom in");
        assert!(app.screen().sent(&nsh_core::Command::ZoomTo {
            scale: 1.25,
            center: None,
            animated: false
        }));
        app.press("id:issue-zoom-fit").expect("reset zoom");
        assert!(app.screen().sent(&nsh_core::Command::ZoomTo {
            scale: 1.0,
            center: None,
            animated: false
        }));
        app.press("id:issue-image-close").expect("close");
        app.wait_for_gone("id:issue-image-enlarged", std::time::Duration::from_secs(1))
            .expect("closed");
    }
    assert!(network.requests().is_empty());
}
