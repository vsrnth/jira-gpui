//! Desktop navigation and editing through the full, isolated fixture shell.

use super::*;

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
const PACKAGE: &str = "label:Open DESK-179: Package the Wayland build as an AppImage";
const FEED: &str = "label:Open DESK-184: Surface Jira update notifications in the desktop feed";

fn workspace(os: Os, journey: fn(&mut Headless) -> Result<(), String>) -> Result<(), String> {
    let (mut app, network, storage) = ui_test::start_isolated(desktop_config(
        windowed_root::<WorkspaceRoot>(),
        WIDTH,
        HEIGHT,
        os,
    ))
    .map_err(|error| error.to_string())?;
    app.wait_for("id:workspace-shell")?;
    journey(&mut app)?;
    drop(app);
    assert!(
        network.requests().is_empty(),
        "fixture made an HTTP request"
    );
    assert!(storage.entries().is_empty(), "fixture persisted state");
    Ok(())
}

#[test]
fn resize_preserves_filtered_search_and_selected_issue() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, resize_filtered_issue))
}

fn resize_filtered_issue(app: &mut Headless) -> Result<(), String> {
    const MVP: &str = "label:Open DESK-171: Read-only Jira desktop MVP";
    const FILTER: &str = "label:Filter issues: In progress";
    app.type_text("id:issues-search", "DESK-17")?;
    app.press(FILTER)?;
    app.press(MVP)?;
    // Cross the navigation rail breakpoint, unmount the list entirely, and
    // return to split view without reselecting or typing into a new window.
    for width in [1020.0, 1019.0, 720.0, 1020.0, WIDTH] {
        app.set_viewport(Size::new(px(width), px(HEIGHT)))?;
        assert_eq!(app.screen().matches("id:shell-sidebar")?, width >= 1020.0);
        assert!(app.screen().selected("id:nav-issues")?);
        assert!(app.screen().matches(
            "id:issue-detail-description >> text:Deliver a fast Wayland-native Jira overview for an individual or a saved set of users."
        )?);
        inside(app, "issue-detail-heading", width, HEIGHT);
        if width == 720.0 {
            assert!(app.screen().matches("label:Back to issue list")?);
            assert!(!app.screen().matches("id:issues-search")?);
            inside(app, "issues-detail-back", width, HEIGHT);
            continue;
        }
        assert_eq!(
            app.screen().input_text("id:issues-search")?,
            Some("DESK-17")
        );
        assert!(app.screen().selected(FILTER)?);
        assert!(app.screen().selected(MVP)?);
        assert!(app.screen().matches("id:issue-row-DESK-176")?);
        assert!(!app.screen().matches(PACKAGE)?, "status excludes DESK-179");
        assert!(!app.screen().matches(FEED)?, "query excludes DESK-184");
        inside(app, "issues-list-toolbar", width, HEIGHT);
        inside(app, "issue-row-DESK-171", width, HEIGHT);
        let row = bounds(app, "issue-row-DESK-171");
        assert!(
            row.origin.x.0 + row.size.width.0 <= bounds(app, "issue-detail-heading").origin.x.0
        );
    }
    Ok(())
}

#[test]
fn epic_opens_a_child_outside_the_filtered_list() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, open_epic_child))
}

fn open_epic_child(app: &mut Headless) -> Result<(), String> {
    const ROW: &str = "issue-child-DESK-184";
    const CHILD: &str = "id:issue-detail-children >> label:Open child issue DESK-184";
    app.type_text("id:issues-search", "DESK-171")?;
    app.press("id:issue-row-DESK-171")?;
    assert!(!app.screen().matches(FEED)?);
    for width in [WIDTH, 1020.0, 720.0, 320.0, WIDTH] {
        app.set_viewport(Size::new(px(width), px(HEIGHT)))?;
        app.wait_for(CHILD)?;
        assert!(bounds(app, ROW).is_contained_within(&bounds(app, "issue-detail-children")));
        inside_width(app, ROW, width);
        for value in [
            "DESK-184",
            "Surface Jira update notifications in the desktop feed",
            "In Progress",
            "Amina Yusuf",
        ] {
            text_fits_pane(app, ROW, value)?;
        }
    }
    app.press(CHILD)?;
    app.wait_for("text:Developer Experience  /  DESK-184")?;
    assert!(!app.screen().matches("id:issue-detail-children")?);
    Ok(())
}

#[test]
fn comment_draft_survives_issue_and_section_changes_and_review_cancel() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, review_draft))
}

fn review_draft(app: &mut Headless) -> Result<(), String> {
    const DRAFT: &str = "Please check the Wayland build.";
    app.press(PACKAGE)?;
    app.press("id:issue-comment-options-toggle")?;
    app.press("id:issue-comment-write")?;
    assert!(!app.screen().enabled("label:Review comment")?);
    app.type_text("label:Comment text", DRAFT)?;
    app.press(FEED)?;
    assert!(app.screen().selected(FEED)?);
    assert!(!app.screen().matches("id:issue-comment-editor")?);
    app.press(PACKAGE)?;
    assert_eq!(
        app.screen().input_text("id:issue-comment-text")?,
        Some(DRAFT)
    );
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    app.press("id:nav-issues")?;
    assert!(app.screen().selected(PACKAGE)?);
    assert_eq!(
        app.screen().input_text("id:issue-comment-text")?,
        Some(DRAFT)
    );
    inside(app, "issue-comment-editor", WIDTH, HEIGHT);
    app.press("label:Review comment")?;
    assert!(
        app.screen()
            .matches("label:Post this comment to DESK-179?")?
    );
    assert!(
        app.screen()
            .matches(&format!("id:issue-confirmation >> text:{DRAFT}"))?
    );
    inside(app, "issue-confirmation", WIDTH, HEIGHT);
    inside(app, "issue-confirm-cancel", WIDTH, HEIGHT);
    app.press("id:issue-confirm-cancel")?;
    assert!(!app.screen().matches("id:issue-confirmation")?);
    app.press("label:Close comment")?;
    assert!(!app.screen().matches("id:issue-comment-editor")?);
    app.press("label:Resume draft")?;
    assert_eq!(
        app.screen().input_text("id:issue-comment-text")?,
        Some(DRAFT)
    );
    assert!(!app.screen().matches("label:Discard draft")?);
    app.clear("label:Comment text")?;
    assert!(!app.screen().enabled("label:Review comment")?);
    app.press("label:Close comment")?;
    assert!(!app.screen().matches("label:Resume draft")?);
    Ok(())
}

#[test]
fn reply_keeps_its_parent_through_navigation_and_confirm_cancel() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, review_reply))
}

fn review_reply(app: &mut Headless) -> Result<(), String> {
    const DRAFT: &str = "I can test this on Fedora.";
    const TARGET: &str = "id:issue-reply-context >> text:Replying to Devon Park";
    app.press(PACKAGE)?;
    app.scroll("id:issue-detail-heading", px(5000.0))?;
    app.press("label:Reply to Devon Park")?;
    app.wait_for(TARGET)?;
    inside(app, "issue-reply-context", WIDTH, HEIGHT);
    assert!(!app.screen().enabled("label:Review reply")?);
    app.type_text("label:Comment text", DRAFT)?;
    app.press(FEED)?;
    assert!(!app.screen().matches("id:issue-comment-editor")?);
    app.press(PACKAGE)?;
    app.wait_for(TARGET)?;
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    app.press("id:nav-issues")?;
    app.wait_for(TARGET)?;
    assert_eq!(app.screen().input_text("label:Comment text")?, Some(DRAFT));
    app.press("label:Review reply")?;
    app.wait_for("id:issue-confirmation")?;
    assert!(app.screen().matches("label:Post reply to Devon Park on DESK-179?\n“Can we test the AppImage on a clean Wayland session?”")?);
    assert!(
        app.screen()
            .matches(&format!("id:issue-confirmation >> text:{DRAFT}"))?
    );
    inside(app, "issue-confirmation", WIDTH, HEIGHT);
    inside(app, "issue-confirm-accept", WIDTH, HEIGHT);
    app.press("id:issue-confirm-cancel")?;
    app.wait_for(TARGET)?;
    app.press("label:Close reply")?;
    assert!(!app.screen().matches("id:issue-comment-editor")?);
    app.press("label:Resume draft")?;
    app.wait_for(TARGET)?;
    assert_eq!(app.screen().input_text("label:Comment text")?, Some(DRAFT));
    Ok(())
}

#[test]
fn child_reply_opens_inline_and_escape_keeps_its_draft() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, child_reply))
}

fn child_reply(app: &mut Headless) -> Result<(), String> {
    const TARGET: &str = "id:issue-reply-context >> text:Replying to Marco Silva";
    app.press(PACKAGE)?;
    app.scroll("id:issue-detail-heading", px(5000.0))?;
    app.press("label:Reply to Marco Silva")?;
    app.wait_for(TARGET)?;
    app.press_key("escape")?;
    assert!(!app.screen().matches("id:issue-comment-editor")?);
    assert!(!app.screen().matches("label:Resume draft")?);

    app.press("label:Reply to Marco Silva")?;
    app.wait_for(TARGET)?;
    let reply = bounds(app, "issue-comment-row-10002");
    let editor = bounds(app, "issue-comment-editor");
    let next = bounds(app, "issue-comment-row-10004");
    assert!(reply.origin.y.0 + reply.size.height.0 <= editor.origin.y.0);
    assert!(editor.origin.y.0 + editor.size.height.0 <= next.origin.y.0);
    assert_comment_actions_visible(app);
    app.press_key("x")?;
    assert_eq!(app.screen().input_text("label:Comment text")?, Some("x"));
    app.press_key("escape")?;
    assert!(!app.screen().matches("id:issue-comment-editor")?);
    app.press("label:Resume draft")?;
    app.wait_for(TARGET)?;
    assert_eq!(app.screen().input_text("label:Comment text")?, Some("x"));
    app.press("label:Review reply")?;
    app.wait_for("label:Post reply to Marco Silva in Devon Park’s thread on DESK-179?\n“Tested on Ubuntu. The window opens and keyboard navigation works.”")?;
    app.press_key("escape")?;
    app.wait_for(TARGET)?;
    assert!(!app.screen().matches("id:issue-confirmation")?);
    Ok(())
}

#[test]
fn reply_targets_remain_clear_when_switching_threads_in_a_narrow_reader() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<CompactRoot>(), 320.0, HEIGHT, os);
        app.wait_for(PACKAGE)?;
        app.press(PACKAGE)?;
        for (id, author, key) in [("10002", "Marco Silva", "x"), ("10003", "Amina Yusuf", "y")] {
            app.scroll("id:issue-detail-heading", px(5000.0))?;
            app.press(&format!(
                "id:issue-comment-row-{id} >> label:Reply to {author}"
            ))?;
            app.wait_for(&format!(
                "id:issue-reply-context >> text:Replying to {author}"
            ))?;
            app.press_key(key)?;
            assert_eq!(app.screen().input_text("label:Comment text")?, Some(key));
            inside(&app, "issue-reply-context", 320.0, HEIGHT);
            inside(&app, "issue-comment-actions", 320.0, HEIGHT);
            assert_comment_actions_visible(&app);
        }
        app.press("label:Review reply")?;
        app.wait_for("label:Post reply to Amina Yusuf on DESK-179?\n“I added the build steps to the release notes.”")?;
        inside(&app, "issue-confirm-accept", 320.0, HEIGHT);
        app.press_key("escape")?;
        assert!(!app.screen().matches("label:Discard draft")?);
        app.clear("label:Comment text")?;
        assert!(!app.screen().enabled("label:Review reply")?);
        app.press("label:Close reply")?;
        assert!(!app.screen().matches("id:issue-comment-editor")?);
        app.press("id:issue-comment-options-toggle")?;
        app.wait_for("label:Write comment")?;
        app.press_key("escape")?;
        app.press("label:Resume draft")?;
        app.wait_for("id:issue-reply-context >> text:Replying to Marco Silva")?;
        assert_eq!(app.screen().input_text("label:Comment text")?, Some("x"));
        assert!(!app.screen().matches("label:Resume draft")?);
        Ok(())
    })
}

#[test]
fn command_palette_opens_cached_issue_from_activity() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, open_cached_issue))
}

fn open_cached_issue(app: &mut Headless) -> Result<(), String> {
    app.press("id:nav-updates")?;
    assert!(app.screen().selected("id:nav-updates")?);
    assert!(app.screen().matches("label:Open command palette")?);
    app.press_key("mod+k")?;
    app.wait_for("id:command-palette")?;
    app.type_text("label:Search issues and commands", "DESK-179")?;
    inside(app, "command-palette", WIDTH, HEIGHT);
    assert_eq!(app.screen().count("id:command-palette >> role:option")?, 1);
    assert!(app.screen().matches(
        "id:command-palette >> label:DESK-179  Package the Wayland build as an AppImage"
    )?);
    app.press_key("enter")?;
    app.wait_for("id:issue-detail-heading")?;
    assert!(!app.screen().matches("id:command-palette")?);
    assert!(app.screen().selected("id:nav-issues")?);
    assert!(app.screen().selected(PACKAGE)?);
    assert!(app.screen().matches(
        "id:issue-detail-description >> text:Produce a repeatable AppImage build with the runtime libraries required by Native Shell's Wayland backend."
    )?);
    inside(app, "issue-detail-heading", WIDTH, HEIGHT);
    Ok(())
}

// Tab until the intended control gains its focus ring. Observing the mounted
// style avoids relying on a fixed count of links or actions before the target.
fn tab_to_ring(app: &mut Headless, target: &str) -> Result<(), String> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let id = app.screen().id(target)?;
    let reached = Arc::new(AtomicBool::new(false));
    let observed = reached.clone();
    app.observe(move |_, batch| {
        for item in &batch.items {
            if let nsh_core::MountItem::ViewStyle { id: node, style } = item
                && *node == id
                && style.effects.as_ref().is_some_and(|effects| {
                    effects
                        .box_shadows
                        .iter()
                        .any(|shadow| shadow.spread.0 >= 2.0)
                })
            {
                observed.store(true, Ordering::Relaxed);
            }
        }
    });
    for _ in 0..32 {
        app.press_key("tab")?;
        if reached.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
    Err(format!("Tab never revealed a focus ring on {target}"))
}

#[test]
fn keyboard_comment_menu_restores_focus_then_reveals_the_draft() -> Result<(), String> {
    both_desktop_profiles(|os| workspace(os, compose_from_keyboard))
}

fn compose_from_keyboard(app: &mut Headless) -> Result<(), String> {
    app.set_viewport(Size::new(px(1366.0), px(768.0)))?;
    app.press(FEED)?;
    tab_to_ring(app, "label:Comment options")?;
    app.press_key("enter")?;
    app.wait_for("id:issue-comment-options-menu")?;
    assert!(
        app.screen()
            .matches("role:menuitem >> text:Hide comments and attachments")?
    );
    let menu = bounds(app, "issue-comment-options-menu");
    let view = bounds(app, "issue-comment-view");
    let write = bounds(app, "issue-comment-write");
    assert!(view.origin.y.0 >= menu.origin.y.0);
    assert!(view.origin.y.0 + view.size.height.0 <= write.origin.y.0);
    assert!(write.origin.y.0 + write.size.height.0 <= menu.origin.y.0 + menu.size.height.0);
    app.press_key("down")?;
    app.press_key("escape")?;
    assert!(!app.screen().matches("id:issue-comment-options-menu")?);
    app.press_key("enter")?;
    app.wait_for("label:Write comment")?;
    app.press_key("down")?;
    app.press_key("enter")?;
    app.press_key("x")?;
    assert_eq!(app.screen().input_text("label:Comment text")?, Some("x"));
    assert!(app.screen().enabled("label:Review comment")?);
    assert!(
        app.screen()
            .span_style("id:issue-comment-count >> text:characters")?
            .font_variant
            .has(nsh_core::FontVariant::TABULAR_NUMS)
    );
    assert_comment_actions_visible(app);
    app.set_viewport(Size::new(px(1360.0), px(700.0)))?;
    app.press("id:issue-comment-options-toggle")?;
    app.press("id:issue-comment-write")?;
    app.press_key("y")?;
    assert_eq!(app.screen().input_text("label:Comment text")?, Some("xy"));
    assert_comment_actions_visible(app);
    app.press(PACKAGE)?;
    app.press(FEED)?;
    app.press_key("down")?;
    assert!(
        app.screen().selected(PACKAGE)?,
        "a restored draft must not take focus from the list"
    );
    Ok(())
}

fn assert_comment_actions_visible(app: &Headless) {
    let editor = bounds(app, "issue-comment-editor");
    let actions = bounds(app, "issue-comment-actions");
    assert!(editor.origin.y.0 >= bounds(app, "shell-header").size.height.0);
    assert!(
        actions.origin.y.0 + actions.size.height.0 + 7.5
            <= bounds(app, "workspace-status-region").origin.y.0
    );
}

#[test]
fn download_shows_focus_before_keyboard_activation() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<StressRoot>(), WIDTH, HEIGHT, os);
        app.wait_for("id:issue-row-STRESS-1284")?;
        app.press("id:issue-row-STRESS-1284")?;
        tab_to_ring(&mut app, "id:issue-attachment-download")?;
        app.press_key("enter")?;
        app.wait_for("text:Connect to Jira before downloading attachments.")?;
        Ok(())
    })
}

#[test]
fn lookup_feedback_tracks_the_cache_and_query() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<StressRoot>(), WIDTH, HEIGHT, os);
        app.wait_for("id:fixture-data-empty")?;
        app.press("id:fixture-data-empty")?;
        app.wait_for("label:Refresh Jira or find an exact Jira key.")?;
        assert!(!app.screen().matches("text:Search cached issues")?);
        app.press("id:fixture-data-demo")?;
        app.type_text("id:issues-search", "abc")?;
        app.press("id:issue-find-key")?;
        let invalid = "text:Enter a valid Jira issue key.";
        app.wait_for(invalid)?;
        assert!(
            app.screen()
                .matches("text:Search the list or find an exact Jira key.")?
        );
        app.clear("id:issues-search")?;
        app.type_text("id:issues-search", "DESK-184")?;
        assert!(!app.screen().matches(invalid)?);
        assert!(app.screen().matches(FEED)?);
        Ok(())
    })
}
