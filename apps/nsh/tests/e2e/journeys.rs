//! Cross-screen user journeys against the real app root and local fixture ports.

use std::sync::Arc;

use nsh_testing::{Headless, MemoryStorage, StubNetwork};

use super::*;

#[test]
fn activity_read_opens_linked_issue_and_reopens_cleanly() -> Result<(), String> {
    both_desktop_profiles(activity_read_opens_linked_issue_and_reopens_cleanly_on)
}

fn activity_read_opens_linked_issue_and_reopens_cleanly_on(os: Os) -> Result<(), String> {
    let (mut app, network, storage) = launch_workspace(os)?;
    open_and_read_activity_issue(&mut app)?;
    follow_linked_issue(&mut app)?;
    verify_read_activity_after_navigation(&mut app)?;

    assert!(
        network.requests().is_empty(),
        "fixture journey makes no HTTP requests"
    );
    assert!(
        storage.entries().is_empty(),
        "fixture journey writes no persisted state"
    );
    drop(app);

    verify_fresh_activity_state(os)
}

fn launch_workspace(os: Os) -> Result<(Headless, Arc<StubNetwork>, Arc<MemoryStorage>), String> {
    ui_test::start_isolated(desktop_config(
        windowed_root::<WorkspaceRoot>(),
        1440.0,
        900.0,
        os,
    ))
    .map_err(|error| error.to_string())
}

fn open_and_read_activity_issue(app: &mut Headless) -> Result<(), String> {
    app.wait_for("id:workspace-shell")?;
    assert!(app.screen().selected("id:nav-issues")?);
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    assert!(app.screen().selected("id:updates-filter-unread")?);
    app.press("id:updates-filter-all")?;
    assert!(app.screen().selected("id:updates-filter-all")?);
    app.press("id:update-list >> id:update-select-issue >> nth=0")?;
    app.wait_for("id:update-reading-pane")?;
    assert!(app.screen().matches(
        "id:update-reading-pane >> text:Surface Jira update notifications in the desktop feed"
    )?);
    app.press("id:update-pane-mark-read")?;
    assert!(app.screen().matches("text:Unread · 2")?);
    app.press("id:update-open-in-issues")?;
    app.wait_for("id:issue-detail-heading")?;
    assert!(app.screen().selected("id:nav-issues")?);
    assert!(
        app.screen().selected(
            "label:Open DESK-184: Surface Jira update notifications in the desktop feed"
        )?
    );
    assert!(app.screen().matches(
        "id:issue-detail-description >> text:Poll Jira incrementally and present meaningful status, assignee, priority, and due-date changes without modifying remote issues."
    )?);
    assert!(app.screen().matches("id:issue-detail-linked-issues")?);
    Ok(())
}

fn follow_linked_issue(app: &mut Headless) -> Result<(), String> {
    assert!(app.screen().matches("label:Open linked issue DESK-179")?);
    app.press("label:Open linked issue DESK-179")?;
    app.wait_for("id:issue-detail-heading")?;
    assert!(
        app.screen()
            .selected("label:Open DESK-179: Package the Wayland build as an AppImage")?
    );
    assert!(app.screen().matches("id:issue-detail-heading")?);
    Ok(())
}

fn verify_read_activity_after_navigation(app: &mut Headless) -> Result<(), String> {
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    app.press("id:updates-filter-unread")?;
    assert!(app.screen().selected("id:updates-filter-unread")?);
    assert!(app.screen().matches("text:Unread · 2")?);
    app.press("id:updates-filter-all")?;
    assert!(app.screen().selected("id:updates-filter-all")?);
    assert!(app.screen().matches("id:update-group >> text:DESK-184")?);
    assert!(
        !app.screen()
            .matches("id:update-group >> nth=0 >> id:update-mark-read")?
    );
    Ok(())
}

fn verify_fresh_activity_state(os: Os) -> Result<(), String> {
    let (mut app, network, storage) = launch_workspace(os)?;
    app.wait_for("id:workspace-shell")?;
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    assert!(app.screen().selected("id:updates-filter-unread")?);
    assert!(app.screen().matches("text:Unread · 3")?);
    assert!(app.screen().matches("id:update-group >> text:DESK-184")?);
    assert!(
        app.screen()
            .matches("id:update-group >> nth=0 >> id:update-mark-read")?
    );
    assert!(network.requests().is_empty());
    assert!(storage.entries().is_empty());
    Ok(())
}
