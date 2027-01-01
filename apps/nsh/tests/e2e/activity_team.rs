//! Activity and Team workflows using the local synthetic workspace.

use super::*;

fn description_height(app: &Headless, pane: &str) -> Points {
    let reader = bounds(app, pane);
    let body = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter_map(|node| node.text)
        .find(|body| body.text.text.contains("canonical Jira description"))
        .expect("DESK-184 description")
        .content;
    // Both readers inset their content by 20 points on each side.
    assert!((body.left().0 - reader.left().0 - 20.0).abs() <= 1.0);
    assert!((reader.right().0 - body.right().0 - 20.0).abs() <= 1.0);
    body.size.height
}

fn check_description_reflow(app: &mut Headless, list: &str, pane: &str) -> Result<(), String> {
    let list_width = bounds(app, list).size.width;
    let initial = description_height(app, pane);
    app.set_viewport(Size::new(px(2400.0), px(1080.0)))?;
    let reader = bounds(app, pane);
    assert!(
        reader.size.width > px(1200.0),
        "{pane} grows with the window"
    );
    assert!((reader.right().0 - 2400.0).abs() <= 1.0);
    assert!((bounds(app, list).size.width.0 - list_width.0).abs() <= 1.0);
    assert!(description_height(app, pane) < initial);
    app.set_viewport(Size::new(px(320.0), px(780.0)))?;
    assert!(description_height(app, pane) > initial);
    Ok(())
}

#[test]
fn team_long_ticket_metadata_and_linked_fields_fit_the_reader() -> Result<(), String> {
    both_desktop_profiles(|os| {
        for width in [1360.0, 1060.0, 320.0] {
            let mut app = start(windowed_root::<StressRoot>(), 1360.0, 800.0, os);
            app.wait_for("id:nav-team")?;
            app.press("id:nav-team")?;
            app.press("id:team-ticket-table >> text:STRESS-1284")?;
            app.set_viewport(Size::new(px(width), px(780.0)))?;
            let pane = "team-issue-detail";
            for value in [
                "Waiting for security and accessibility review",
                "Story",
                "Lowest",
            ] {
                text_fits_pane(&app, pane, value)?;
            }
            app.scroll("id:team-issue-detail", px(4000.0))?;
            for value in [
                "STRESS-2",
                "is blocked by the cross-team accessibility and localization review",
                "Confirm rendering for translated status names, long account identifiers, and attachment filenames across supported desktop layouts",
                "Waiting for sign-off from the release coordination group",
            ] {
                text_fits_pane(&app, pane, value)?;
            }
        }
        Ok(())
    })
}

#[test]
fn enlarged_activity_count_and_team_project_fit_their_panes() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut config = desktop_config(windowed_root::<WorkspaceRoot>(), 320.0, 780.0, os);
        config.environment.font_scale = 2.0;
        let mut app = ui_test::start(config).expect("large text fixture");
        app.wait_for("id:nav-updates")?;
        app.press("id:nav-updates")?;
        inside_width(&app, "updates-mark-all-read", 320.0);
        inside_width(&app, "updates-mark-all-scope", 320.0);
        text_fits_pane(&app, "updates-mark-all-read", "Mark all activity as read")?;
        text_fits_pane(
            &app,
            "update-list",
            "3 issues shown · 3 unread events total",
        )?;
        app.set_viewport(Size::new(px(1020.0), px(768.0)))?;
        app.press("id:nav-team")?;
        text_fits_pane(&app, "team-issue-detail", "Developer Experience")?;
        text_fits_pane(&app, "team-issue-detail", "DESK-171")?;
        Ok(())
    })
}

#[test]
fn long_activity_preview_discloses_the_full_issue() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<WideRoot>(), 1360.0, 800.0, os);
        app.wait_for("id:nav-updates")?;
        app.press("id:nav-updates")?;
        app.press("id:update-select-issue >> nth=0")?;
        assert!(text(&app, "while preserving its…"));
        inside(&app, "update-read-description", 1360.0, 800.0);
        check_description_reflow(&mut app, "update-list", "update-reading-pane")?;
        app.set_viewport(Size::new(px(1360.0), px(800.0)))?;
        app.press("label:Read full description")?;
        assert!(app.screen().selected("id:nav-issues")?);
        assert!(app.screen().selected("id:issue-row-DESK-184")?);
        assert!(text(
            &app,
            "while preserving its bullet and readable line spacing"
        ));
        Ok(())
    })
}

#[test]
fn activity_empty_states_explain_how_to_recover_and_preserve_open_history() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<StressRoot>(), 1360.0, 800.0, os);
        app.wait_for("id:nav-updates")?;
        app.press("id:nav-updates")?;
        app.type_text("id:updates-search", "nothing matches this")?;
        assert!(
            app.screen()
                .matches("id:update-list >> text:No matching activity")?
        );
        assert!(text(
            &app,
            "Change your search or filters to see more updates."
        ));
        app.clear("id:updates-search")?;
        app.press("id:updates-mark-all-read")?;
        assert!(app.screen().selected("id:updates-filter-unread")?);
        assert!(
            app.screen()
                .matches("id:update-list >> text:No unread activity")?
        );
        let guidance = "Choose All to see updates you’ve read.";
        assert!(
            app.screen()
                .matches(&format!("id:update-reading-empty >> text:{guidance}"))?
        );
        assert!(!text(&app, "Choose an update"));
        inside(&app, "activity-list-empty", 1360.0, 800.0);
        inside(&app, "activity-reader-prompt", 1360.0, 800.0);
        app.set_viewport(Size::new(px(720.0), px(780.0)))?;
        assert!(
            app.screen()
                .matches(&format!("id:update-list >> text:{guidance}"))?
        );
        inside(&app, "activity-list-empty", 720.0, 780.0);
        app.press("id:updates-filter-all")?;
        app.wait_for("id:update-select-issue >> nth=0")?;
        app.set_viewport(Size::new(px(1360.0), px(800.0)))?;
        app.press("id:fixture-data-empty")?;
        assert!(text(&app, "No cached activity"));
        assert!(text(&app, "Refresh Jira to check for updates."));
        app.press("id:fixture-data-demo")?;
        app.press("id:update-select-issue >> nth=0")?;
        app.press("id:updates-mark-all-read")?;
        assert!(
            app.screen()
                .matches("id:update-reading-pane >> id:update-timeline")?
        );
        assert!(
            app.screen()
                .matches(&format!("id:update-list >> text:{guidance}"))?
        );
        Ok(())
    })
}

#[test]
fn mark_all_activity_explains_and_includes_filtered_out_issues() -> Result<(), String> {
    both_desktop_profiles(|os| {
        for width in [720.0, 1020.0, 1360.0] {
            let mut app = start(windowed_root::<WorkspaceRoot>(), width, 768.0, os);
            app.wait_for("id:nav-updates")?;
            app.press("id:nav-updates")?;
            app.type_text("id:updates-search", "DESK-184")?;
            text_fits_pane(&app, "update-list", "1 issue shown · 3 unread events total")?;
            app.press("label:Filter activity status: Done")?;
            assert!(text(&app, "No matching activity"));
            text_fits_pane(
                &app,
                "update-list",
                "0 issues shown · 3 unread events total",
            )?;
            assert!(text(&app, "Includes updates hidden by filters."));
            inside(&app, "updates-mark-all-read", width, 768.0);
            inside(&app, "updates-mark-all-scope", width, 768.0);
            app.press("role:button[Mark all activity as read]")?;
            app.clear("id:updates-search")?;
            app.press("id:updates-status-all")?;
            assert!(text(&app, "No unread activity"));
            assert!(text(&app, "Unread · 0"));
        }
        Ok(())
    })
}

#[test]
fn desktop_activity_search_filters_reader_and_mark_read() -> Result<(), String> {
    both_desktop_profiles(desktop_activity_search_filters_reader_and_mark_read_on)
}

fn desktop_activity_search_filters_reader_and_mark_read_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<WorkspaceRoot>(), 1440.0, 900.0, os);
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
    assert!(!app.screen().matches("label:Read full description")?);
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
fn team_table_keeps_scaled_text_centered_and_age_sort_reachable() -> Result<(), String> {
    both_desktop_profiles(|os| {
        for scale in [1.0, 2.0] {
            let mut config = desktop_config(windowed_root::<WorkspaceRoot>(), 1440.0, 900.0, os);
            config.environment.font_scale = scale;
            let mut app = ui_test::start(config).expect("isolated Team fixture");
            app.wait_for("id:nav-team")?;
            app.press("id:nav-team")?;
            app.wait_for("label:In-progress team issues")?;
            let table_text = |app: &Headless, label: &str| -> Result<_, String> {
                let id = app
                    .screen()
                    .id(&format!("id:team-ticket-table >> text:{label}"))?;
                let nodes = app.screen().layout_nodes();
                let mut node = nodes.iter().find(|n| n.id == id).expect("table label");
                let text = node.text.as_ref().expect("rendered text");
                while !node.clips {
                    node = nodes.iter().find(|n| n.id == node.parent).expect("cell");
                }
                let cell = node.bounds;
                let style = &text.text.spans[0].style;
                assert_eq!(style.font_size, px(13.0 * scale));
                assert!(style.line_height <= text.content.size.height);
                assert!(text.content.is_contained_within(&cell));
                assert!((text.content.center().y.0 - cell.center().y.0).abs() <= 1.0);
                assert!(cell.size.height.0 >= text.content.size.height.0 + 8.0);
                if scale == 1.0 {
                    assert_eq!(cell.size.height, px(44.0));
                }
                Ok(text.content.size.width.0)
            };
            assert!(table_text(&app, "Issue")? >= 33.0 * scale);
            assert!(table_text(&app, "DESK-184")? >= 65.0 * scale);
            if scale > 1.0 {
                app.scroll("id:data-table-scrollbar", px(1000.0))?;
            }
            assert!(table_text(&app, "Assignee")? >= 60.0 * scale);
            assert!(table_text(&app, "Updated")? >= 53.0 * scale);
            app.press("id:team-ticket-table >> id:sort:age")?;
            app.press("id:team-ticket-table >> text:DESK-184")?;
            app.wait_for("id:team-issue-detail >> text:DESK-184")?;
        }
        Ok(())
    })
}

#[test]
fn team_uses_tabular_counts_and_a_bounded_description() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<WideRoot>(), 1920.0, 1080.0, os);
        app.wait_for("id:nav-team")?;
        app.press("id:nav-team")?;
        app.press("id:team-ticket-table >> text:DESK-184")?;
        app.wait_for("id:team-issue-detail >> text:DESK-184")?;
        let nodes = app.screen().layout_nodes();
        let find = |fragment: &str| {
            nodes
                .iter()
                .filter_map(|node| node.text.as_ref())
                .find(|text| text.text.text.contains(fragment))
                .unwrap_or_else(|| panic!("missing {fragment}"))
        };
        for fragment in [
            "In-progress issues:",
            "Configured members:",
            "Last updated ",
        ] {
            assert!(
                find(fragment).text.spans[0]
                    .style
                    .font_variant
                    .has(nsh_core::FontVariant::TABULAR_NUMS)
            );
        }
        let description = find("This canonical Jira description");
        let style = &description.text.spans[0].style;
        assert_eq!(style.line_height.0, 1.5 * style.font_size.0);
        check_description_reflow(&mut app, "team-list-pane", "team-issue-detail")?;
        assert!(
            app.screen()
                .matches("id:team-issue-detail >> text:DESK-184")?
        );
        Ok(())
    })
}

#[test]
fn desktop_team_age_sort_selection_opens_issue() -> Result<(), String> {
    both_desktop_profiles(desktop_team_age_sort_selection_opens_issue_on)
}

fn desktop_team_age_sort_selection_opens_issue_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<WorkspaceRoot>(), 1440.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    app.press("id:nav-team")?;
    app.wait_for("id:team-ticket-table")?;
    app.wait_for("id:team-issue-detail")?;
    inside(&app, "team-ticket-table", 1440.0, 900.0);
    inside(&app, "team-issue-detail", 1440.0, 900.0);
    text_fits_pane(&app, "team-ticket-table", "Updated")?;
    assert!(text(&app, "Last updated "));
    assert!(text(&app, " ago · "));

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
    let mut app = start(windowed_root::<CompactRoot>(), 720.0, 900.0, os);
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
            .texts()
            .iter()
            .any(|s| s.starts_with("Updated ") && s.ends_with(" ago"))
    );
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
    app.press("label:Back to team issues")?;
    app.wait_for("id:team-compact-list")?;
    assert!(
        app.screen()
            .matches("id:team-compact-list >> text:DESK-184")?
    );
    Ok(())
}
