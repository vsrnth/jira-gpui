//! Activity and Team workflows using the local synthetic workspace.

use super::*;

#[test]
fn desktop_activity_search_filters_reader_and_mark_read() -> Result<(), String> {
    both_desktop_profiles(desktop_activity_search_filters_reader_and_mark_read_on)
}

fn desktop_activity_search_filters_reader_and_mark_read_on(os: Os) -> Result<(), String> {
    let mut app = start(Root::of::<WorkspaceRoot>(), 1440.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    assert!(app.screen().selected("id:updates-filter-unread")?);
    inside(&app, "updates-toolbar", 1440.0, 900.0);

    app.type_text("id:updates-search", "DESK-184")?;
    assert!(text(&app, "DESK-184"));
    assert!(!text(&app, "DESK-176"), "search hides unrelated activity");

    app.clear("id:updates-search")?;
    app.press("id:updates-filter-all")?;
    assert!(app.screen().selected("id:updates-filter-all")?);
    app.press("id:updates-status-in-progress")?;
    assert!(app.screen().selected("id:updates-status-in-progress")?);
    app.press("id:updates-status-all")?;
    assert!(app.screen().selected("id:updates-status-all")?);

    app.press("id:update-list >> id:update-select-issue >> nth=0")?;
    app.wait_for("id:update-reading-pane")?;
    assert!(app.screen().matches("id:update-reading-pane")?);
    assert!(app.screen().matches(
        "id:update-reading-pane >> text:Surface Jira update notifications in the desktop feed"
    )?);
    assert!(
        app.screen()
            .matches("id:update-reading-pane >> text:In Progress")?
    );
    app.wait_for("id:update-timeline-event")?;
    inside(&app, "update-reading-pane", 1440.0, 900.0);
    inside(&app, "update-timeline", 1440.0, 900.0);
    assert!(
        app.screen()
            .layout_nodes()
            .iter()
            .any(|node| node.test_id.as_deref() == Some("update-timeline-event") && !node.hidden),
        "selected issue exposes a visible cached timeline event"
    );

    app.press("id:update-pane-mark-read")?;
    assert!(text(&app, "Unread · 2"));
    assert!(app.screen().selected("id:updates-filter-all")?);
    app.press("id:updates-mark-all-read")?;
    assert!(text(&app, "Unread · 0"));
    assert!(
        app.screen()
            .matches("id:update-reading-pane >> id:update-timeline")?
    );
    Ok(())
}

#[test]
fn desktop_team_age_sort_selection_opens_issue() -> Result<(), String> {
    both_desktop_profiles(desktop_team_age_sort_selection_opens_issue_on)
}

fn desktop_team_age_sort_selection_opens_issue_on(os: Os) -> Result<(), String> {
    let mut app = start(Root::of::<WorkspaceRoot>(), 1440.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    app.press("id:nav-team")?;
    app.wait_for("id:team-ticket-table")?;
    app.wait_for("id:team-issue-detail")?;
    inside(&app, "team-ticket-table", 1440.0, 900.0);
    inside(&app, "team-issue-detail", 1440.0, 900.0);

    let initial_order = app
        .screen()
        .texts()
        .into_iter()
        .filter(|value| matches!(*value, "DESK-171" | "DESK-184"))
        .take(2)
        .collect::<Vec<_>>();
    assert_eq!(initial_order, ["DESK-171", "DESK-184"]);
    assert!(
        app.screen()
            .matches("id:team-issue-detail >> text:Read-only Jira desktop MVP")?
    );

    app.press("id:team-ticket-table >> id:sort:age")?;
    let ascending_order = app
        .screen()
        .texts()
        .into_iter()
        .filter(|value| matches!(*value, "DESK-171" | "DESK-184"))
        .take(2)
        .collect::<Vec<_>>();
    assert_eq!(ascending_order, ["DESK-184", "DESK-171"]);

    app.press("id:team-ticket-table >> text:DESK-184")?;
    assert!(app.screen().matches("id:team-issue-detail")?);
    assert!(app.screen().matches(
        "id:team-issue-detail >> text:Surface Jira update notifications in the desktop feed"
    )?);
    assert!(
        app.screen()
            .matches("id:team-issue-detail >> text:In Progress")?
    );
    inside(&app, "team-status-badge", 1440.0, 900.0);
    app.press("id:team-open-in-issues")?;
    app.wait_for("id:issue-detail-heading")?;
    assert!(app.screen().selected("id:nav-issues")?);
    assert!(
        app.screen().selected(
            "label:Open DESK-184: Surface Jira update notifications in the desktop feed"
        )?
    );
    Ok(())
}

#[test]
fn compact_activity_team_back_and_row_mark_read() -> Result<(), String> {
    both_desktop_profiles(compact_activity_team_back_and_row_mark_read_on)
}

fn compact_activity_team_back_and_row_mark_read_on(os: Os) -> Result<(), String> {
    let mut app = start(Root::of::<CompactRoot>(), 720.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    assert!(app.screen().selected("id:updates-filter-unread")?);
    inside(&app, "updates-toolbar", 720.0, 900.0);
    let initial_unread_width = bounds(&app, "updates-filter-unread").size.width.0;

    app.press("id:update-list >> id:update-select-issue >> nth=0")?;
    app.wait_for("id:update-mobile-reading")?;
    assert!(app.screen().matches("id:update-reading-pane")?);
    assert!(app.screen().matches(
        "id:update-reading-pane >> text:Surface Jira update notifications in the desktop feed"
    )?);
    assert!(
        app.screen()
            .matches("id:update-reading-pane >> text:In Progress")?
    );
    inside(&app, "update-reading-back", 720.0, 900.0);
    inside(&app, "activity-status-badge", 720.0, 900.0);
    assert!(
        app.screen()
            .layout_nodes()
            .iter()
            .all(|node| node.test_id.as_deref() != Some("updates-reading-divider")),
        "compact Activity uses one pane without a split divider"
    );
    app.press("id:update-reading-back")?;
    app.wait_for("id:update-list")?;
    assert!(
        app.screen()
            .matches("id:update-group >> nth=0 >> text:DESK-184")?
    );

    // The fixture sorts DESK-184 first. Its row-level action is the first mark-read control.
    assert!(
        app.screen()
            .matches("id:update-group >> nth=0 >> id:update-mark-read")?
    );
    assert!(
        app.screen()
            .matches("id:update-group >> nth=1 >> id:update-mark-read")?
    );
    app.press("id:update-list >> id:update-mark-read >> nth=0")?;
    assert!(text(&app, "Unread · 2"));
    assert!(app.screen().selected("id:updates-filter-unread")?);
    assert!(!text(
        &app,
        "Surface Jira update notifications in the desktop feed"
    ));
    assert!(
        app.screen()
            .matches("id:update-group >> nth=0 >> text:DESK-179")?
    );
    let next_unread_width = bounds(&app, "updates-filter-unread").size.width.0;
    assert!((next_unread_width - initial_unread_width).abs() <= 8.0);

    app.press("id:updates-filter-all")?;
    assert!(app.screen().selected("id:updates-filter-all")?);
    assert!(
        app.screen()
            .matches("id:update-group >> nth=0 >> text:DESK-184")?
    );
    assert!(
        !app.screen()
            .matches("id:update-group >> nth=0 >> id:update-mark-read")?
    );

    app.press("id:nav-team")?;
    app.wait_for("id:team-compact-list")?;
    inside(&app, "team-compact-list", 720.0, 900.0);
    assert!(
        app.screen()
            .matches("id:team-compact-list >> text:DESK-184")?
    );
    app.press("label:DESK-184: Surface Jira update notifications in the desktop feed")?;
    app.wait_for("id:team-issue-detail")?;
    assert!(app.screen().matches("id:team-issue-detail")?);
    assert!(app.screen().matches(
        "id:team-issue-detail >> text:Surface Jira update notifications in the desktop feed"
    )?);
    assert!(
        app.screen()
            .matches("id:team-issue-detail >> text:In Progress")?
    );
    inside(&app, "team-detail-back", 720.0, 900.0);
    inside(&app, "team-status-badge", 720.0, 900.0);
    app.press("id:team-detail-back")?;
    app.wait_for("id:team-compact-list")?;
    assert!(
        app.screen()
            .matches("id:team-compact-list >> text:DESK-184")?
    );
    Ok(())
}
