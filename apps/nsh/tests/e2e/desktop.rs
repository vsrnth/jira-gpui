//! Desktop navigation and editing through the full, isolated fixture shell.

use super::*;

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
const PACKAGE: &str = "label:Open DESK-179: Package the Wayland build as an AppImage";
const FEED: &str = "label:Open DESK-184: Surface Jira update notifications in the desktop feed";

fn workspace(os: Os, journey: fn(&mut Headless) -> Result<(), String>) -> Result<(), String> {
    let (mut app, network, storage) = ui_test::start_isolated(desktop_config(
        Root::of::<WorkspaceRoot>(),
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
    app.scroll("id:issue-detail-heading", px(HEIGHT))?;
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
    assert_eq!(
        app.screen().input_text("id:issue-comment-text")?,
        Some(DRAFT)
    );
    Ok(())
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
