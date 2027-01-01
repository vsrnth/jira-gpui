//! End-to-end shell scenarios for the deterministic local fixture app.

mod activity_team;
mod desktop;
mod journeys;
#[path = "../support/mod.rs"]
mod ui_test;

use jira_nsh::fixtures::{CompactRoot, OnboardingRoot, StressRoot, WideRoot, WorkspaceRoot};
use nsh_core::{
    Size,
    platform::{Idiom, Os},
    prelude::*,
};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{Headless, windowed_root};

fn desktop_config(root: Root, width: f32, height: f32, os: Os) -> EngineConfig {
    let mut config = EngineConfig::new(root);
    config.viewport = Size::new(px(width), px(height));
    config.environment.window = config.viewport;
    config.environment.os = os;
    config.environment.idiom = Idiom::Desktop;
    config.content_culling = true;
    config
}

fn start(root: Root, width: f32, height: f32, os: Os) -> Headless {
    ui_test::start(desktop_config(root, width, height, os))
        .expect("local full-shell fixture starts headlessly")
}

fn both_desktop_profiles(scenario: fn(Os) -> Result<(), String>) -> Result<(), String> {
    for os in [Os::MacOs, Os::Linux] {
        scenario(os).map_err(|error| format!("{os:?}: {error}"))?;
    }
    Ok(())
}

fn bounds(app: &Headless, id: &str) -> Bounds<Points> {
    let node = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some(id))
        .unwrap_or_else(|| {
            let ids = app
                .screen()
                .layout_nodes()
                .into_iter()
                .filter_map(|node| node.test_id)
                .collect::<Vec<_>>();
            panic!("{id} has a semantic layout node; found {ids:?}")
        });
    assert!(!node.hidden, "{id} is visible");
    assert!(node.bounds.size.width.0.is_finite() && node.bounds.size.height.0.is_finite());
    assert!(node.bounds.size.width.0 > 0.0 && node.bounds.size.height.0 > 0.0);
    node.bounds
}

fn inside(app: &Headless, id: &str, width: f32, height: f32) {
    let rect = bounds(app, id);
    assert!(
        rect.origin.x.0 >= -0.5 && rect.origin.y.0 >= -0.5,
        "{id} starts in viewport"
    );
    assert!(
        rect.origin.x.0 + rect.size.width.0 <= width + 0.5,
        "{id} fits viewport width"
    );
    assert!(
        rect.origin.y.0 + rect.size.height.0 <= height + 0.5,
        "{id} fits viewport height"
    );
}

fn inside_width(app: &Headless, id: &str, width: f32) {
    let rect = bounds(app, id);
    assert!(rect.origin.x.0 >= -0.5, "{id} starts inside viewport");
    assert!(
        rect.origin.x.0 + rect.size.width.0 <= width + 0.5,
        "{id} fits viewport width"
    );
}

fn text_fits_pane(app: &Headless, pane: &str, value: &str) -> Result<(), String> {
    let id = app.screen().id(&format!("id:{pane} >> text:{value}"))?;
    let nodes = app.screen().layout_nodes();
    let node = nodes
        .iter()
        .find(|node| node.id == id)
        .expect("text layout");
    let rect = node.bounds;
    let frame = bounds(app, pane);
    assert!(
        !node.hidden && rect.size.width.0 > 0.0 && rect.size.height.0 > 0.0,
        "{value}"
    );
    assert!(
        rect.origin.x >= frame.origin.x
            && rect.origin.x + rect.size.width <= frame.origin.x + frame.size.width,
        "{value} at {rect:?} must fit {frame:?}"
    );
    Ok(())
}

fn text(app: &Headless, needle: &str) -> bool {
    app.screen()
        .texts()
        .iter()
        .any(|value| value.contains(needle))
}

#[test]
fn onboarding_fill_submit_stays_inert_and_bounded() -> Result<(), String> {
    both_desktop_profiles(onboarding_fill_submit_stays_inert_and_bounded_on)
}

fn onboarding_fill_submit_stays_inert_and_bounded_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<OnboardingRoot>(), 1100.0, 820.0, os);
    app.wait_for("id:onboarding-screen")?;
    for (id, label) in [
        ("onboarding-site", "Jira site"),
        ("onboarding-email", "Atlassian email"),
        ("onboarding-token", "Scoped API token"),
    ] {
        assert!(app.screen().matches(&format!("label:{label}"))?);
        inside(&app, id, 1100.0, 820.0);
    }
    assert_eq!(
        app.screen()
            .accessibility_state("id:remember-credentials")?
            .checked,
        Some(nsh_core::Checked::True)
    );
    app.press("id:remember-credentials")?;
    assert_eq!(
        app.screen()
            .accessibility_state("id:remember-credentials")?
            .checked,
        Some(nsh_core::Checked::False)
    );
    app.press("id:remember-credentials")?;
    app.type_text("id:onboarding-site", "example.atlassian.net")?;
    app.type_text("id:onboarding-email", "person@example.com")?;
    app.type_text("id:onboarding-token", "local-fixture-token")?;
    app.press_key("enter")?;
    assert_eq!(
        app.screen().input_text("id:onboarding-token")?,
        Some("local-fixture-token")
    );
    assert!(!app.screen().enabled("id:connect-to-jira")?);
    assert!(
        app.press("id:connect-to-jira").is_err(),
        "fixture Connect stays disabled after valid values"
    );
    assert!(text(&app, "Jira Desk"));
    Ok(())
}

#[test]
fn desktop_search_filter_split_sidebar_and_appearance() -> Result<(), String> {
    both_desktop_profiles(desktop_search_filter_split_sidebar_and_appearance_on)
}

fn desktop_search_filter_split_sidebar_and_appearance_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<WorkspaceRoot>(), 1440.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    assert!(app.screen().selected("id:nav-issues")?);
    inside(&app, "shell-sidebar", 1440.0, 900.0);
    inside(&app, "issues-list-toolbar", 1440.0, 900.0);
    let before = bounds(&app, "issues-list-toolbar").size.width.0;
    app.press("id:split-pane-widen")?;
    let widened = bounds(&app, "issues-list-toolbar").size.width.0;
    assert!(widened > before + 8.0);
    app.press("id:split-pane-narrow")?;
    assert!((bounds(&app, "issues-list-toolbar").size.width.0 - before).abs() <= 8.0);
    app.type_text("id:issues-search", "DESK-179")?;
    assert!(text(&app, "DESK-179"));
    assert!(!text(&app, "DESK-184"), "search removes nonmatching issues");
    app.clear("id:issues-search")?;
    app.press("label:Filter issues: To do")?;
    assert!(app.screen().selected("label:Filter issues: To do")?);
    assert!(text(&app, "DESK-179"));
    assert!(
        !text(&app, "DESK-184"),
        "To do filter excludes In Progress issues"
    );
    app.press("label:Filter issues: All")?;
    assert!(
        text(&app, "DESK-184"),
        "All restores the complete fixture list"
    );
    assert!(
        app.screen().matches(
            "label:Open DESK-184: Surface Jira update notifications in the desktop feed"
        )?
    );
    app.press("text:DESK-184")?;
    app.wait_for("id:issue-detail-heading")?;
    assert!(
        app.screen().selected(
            "label:Open DESK-184: Surface Jira update notifications in the desktop feed"
        )?
    );
    assert!(text(
        &app,
        "Surface Jira update notifications in the desktop feed"
    ));
    for id in [
        "issue-detail-description",
        "issue-detail-properties",
        "issue-detail-linked-issues",
    ] {
        inside(&app, id, 1440.0, 900.0);
    }
    app.press("id:toggle-sidebar")?;
    assert!(bounds(&app, "shell-sidebar").size.width.0 <= 80.0);
    app.press("id:toggle-sidebar")?;
    assert!(bounds(&app, "shell-sidebar").size.width.0 >= 216.0);
    app.press("id:shell-account")?;
    app.wait_for("id:settings-screen")?;
    assert!(app.screen().selected("id:settings-category-account")?);
    app.press("id:settings-category-appearance")?;
    assert!(app.screen().selected("id:appearance-system")?);
    app.press("id:appearance-light")?;
    assert!(app.screen().selected("id:appearance-light")?);
    app.press("id:appearance-dark")?;
    assert!(app.screen().selected("id:appearance-dark")?);
    inside(&app, "settings-category-appearance", 1440.0, 900.0);
    Ok(())
}

#[test]
fn desktop_reader_tools_copy_the_selected_fixture_url() -> Result<(), String> {
    both_desktop_profiles(|os| {
        for (root, site, keys) in [
            (
                windowed_root::<WorkspaceRoot>(),
                "jira-desk-demo.atlassian.net",
                ["DESK-184", "DESK-179"],
            ),
            (
                windowed_root::<StressRoot>(),
                "jira-enterprise-north-america-and-europe.atlassian.net",
                ["STRESS-1284", "STRESS-2"],
            ),
        ] {
            let (mut app, network, storage) =
                ui_test::start_isolated(desktop_config(root, 1366.0, 768.0, os))
                    .map_err(|error| error.to_string())?;
            app.wait_for("text:Local preview")?;
            assert!(app.screen().matches(&format!("label:{site}"))?);
            for key in keys {
                let row = format!("id:issue-row-{key}");
                app.press(&row)?;
                app.wait_for("role:group[Issue tools]")?;
                assert!(app.screen().selected(&row)?);
                let breadcrumb = bounds(&app, "issue-detail-breadcrumb");
                let mut right = breadcrumb.origin.x.0 + breadcrumb.size.width.0;
                for (id, label) in [
                    ("issue-find", "Find / Select"),
                    ("issue-copy-key", "Copy key"),
                    ("issue-copy-summary", "Copy summary"),
                    ("issue-copy-url", "Copy Jira URL"),
                    ("issue-open-window", "Open in window"),
                ] {
                    assert!(
                        app.screen()
                            .matches(&format!("id:issue-reader-tools >> role:button[{label}]"))?
                    );
                    inside(&app, id, 1366.0, 768.0);
                    let tool = bounds(&app, id);
                    assert!(tool.origin.x.0 >= right);
                    assert!(
                        tool.origin.y.0 <= breadcrumb.origin.y.0
                            && tool.origin.y.0 + tool.size.height.0
                                >= breadcrumb.origin.y.0 + breadcrumb.size.height.0
                    );
                    right = tool.origin.x.0 + tool.size.width.0;
                }
                app.press("id:issue-copy-url")?;
                let expected = format!("https://{site}/browse/{key}");
                assert_eq!(app.screen().clipboard(), Some(expected.as_str()));
            }
            drop(app);
            assert!(network.requests().is_empty() && storage.entries().is_empty());
        }
        Ok(())
    })
}

#[test]
fn desktop_reader_reflows_without_losing_the_selected_issue() -> Result<(), String> {
    both_desktop_profiles(|os| {
        const ISSUE: &str =
            "label:Open DESK-184: Surface Jira update notifications in the desktop feed";
        let (mut app, network, storage) = ui_test::start_isolated(desktop_config(
            windowed_root::<WorkspaceRoot>(),
            1366.0,
            768.0,
            os,
        ))
        .map_err(|error| error.to_string())?;
        app.wait_for(ISSUE)?;
        app.press(ISSUE)?;
        app.wait_for("id:issue-detail-description")?;

        // Widening the list takes room from the reader without resizing the window.
        for (width, height, widen, columns) in [
            (1366.0, 768.0, false, true),
            (1440.0, 900.0, false, true),
            (1920.0, 1080.0, false, true),
            (1366.0, 768.0, false, true),
            (1366.0, 768.0, true, false),
            (1240.0, 800.0, false, false),
            (1920.0, 1080.0, false, true),
        ] {
            app.set_viewport(Size::new(px(width), px(height)))?;
            if widen {
                let before = bounds(&app, "issues-list-toolbar").size.width.0;
                for _ in 0..6 {
                    app.press("id:split-pane-widen")?;
                }
                assert!(bounds(&app, "issues-list-toolbar").size.width.0 > before + 120.0);
            }
            assert!(app.screen().selected("id:nav-issues")?);
            assert!(app.screen().selected(ISSUE)?);
            assert!(
                app.screen()
                    .matches("text:Developer Experience  /  DESK-184")?
            );
            assert!(app.screen().matches("label:Description")?);
            assert!(app.screen().matches("label:Issue details")?);
            for id in [
                "shell-sidebar",
                "issues-list-toolbar",
                "issue-row-DESK-184",
                "issue-detail-heading",
                "issue-detail-description",
                "issue-detail-properties",
            ] {
                inside(&app, id, width, height);
            }
            let sidebar = bounds(&app, "shell-sidebar");
            let row = bounds(&app, "issue-row-DESK-184");
            let heading = bounds(&app, "issue-detail-heading");
            let description = bounds(&app, "issue-detail-description");
            let details = bounds(&app, "issue-detail-properties");
            assert!(sidebar.origin.x.0 + sidebar.size.width.0 <= row.origin.x.0 + 0.5);
            for region in [heading, description, details] {
                assert!(row.origin.x.0 + row.size.width.0 <= region.origin.x.0 + 0.5);
            }
            if columns {
                assert!((description.origin.y.0 - details.origin.y.0).abs() <= 1.0);
                assert!(description.origin.x.0 + description.size.width.0 <= details.origin.x.0);
            } else {
                assert!(description.origin.y.0 + description.size.height.0 <= details.origin.y.0);
            }
        }
        drop(app);
        assert!(network.requests().is_empty());
        assert!(storage.entries().is_empty());
        Ok(())
    })
}

#[test]
fn list_width_limits_keep_the_divider_and_reader_in_sync() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut app = start(windowed_root::<WorkspaceRoot>(), 1920.0, 1080.0, os);
        let width = |app: &Headless| bounds(app, "issues-list-toolbar").size.width.0;
        let widen = "label:Widen list pane";
        let narrow = "label:Narrow list pane";
        app.wait_for("id:issue-row-DESK-184")?;
        app.press("id:issue-row-DESK-184")?;
        for _ in 0..23 {
            app.press(widen)?;
        }
        assert_eq!(width(&app), 900.0);
        assert!(!app.screen().enabled(widen)?);
        assert!(app.press(widen).is_err());
        assert!(app.screen().matches("id:issue-detail-content-columns")?);
        app.press(narrow)?;
        assert_eq!(width(&app), 876.0);

        app.set_viewport(Size::new(px(1020.0), px(768.0)))?;
        assert!(!app.screen().enabled(widen)?);
        let before = width(&app);
        // At the 320-point reader minimum, the divider takes one point
        // from the list. Below the limit the reader absorbs the divider.
        let limit = bounds(&app, "issues-list-detail-divider").size.width.0 - 320.0;
        assert_eq!(before, limit - 1.0);
        app.press(narrow)?;
        assert_eq!(width(&app), limit - 24.0);
        assert!(app.screen().enabled(widen)?);
        for _ in 0..8 {
            app.press(narrow)?;
        }
        assert_eq!(width(&app), 280.0);
        assert!(!app.screen().enabled(narrow)?);
        assert!(app.screen().selected("id:issue-row-DESK-184")?);
        Ok(())
    })
}

#[test]
fn reader_wraps_long_names_and_scaled_breadcrumbs() -> Result<(), String> {
    both_desktop_profiles(|os| {
        for (width, scale) in [(1360.0, 1.0), (320.0, 1.0), (320.0, 2.0), (1020.0, 2.0)] {
            let mut config = desktop_config(windowed_root::<StressRoot>(), width, 800.0, os);
            config.environment.font_scale = scale;
            let mut app = ui_test::start(config).expect("local stress fixture");
            app.wait_for("id:issue-row-STRESS-1284")?;
            app.press("id:issue-row-STRESS-1284")?;
            app.wait_for("text:Developer Experience  /  STRESS-1284")?;
            inside(&app, "issue-detail-breadcrumb", width, 800.0);
            let nodes = app.screen().layout_nodes();
            for label in [
                "Assignee", "Reporter", "Created", "Updated", "Due date", "Labels",
            ] {
                let id = app
                    .screen()
                    .id(&format!("id:issue-detail-properties >> text:{label}"))?;
                let rect = nodes
                    .iter()
                    .find(|n| n.id == id)
                    .expect("property label")
                    .bounds;
                assert!((rect.size.width.0 - 82.0 * scale).abs() <= 1.0);
                assert!(
                    (13.0 * scale..=18.0 * scale).contains(&rect.size.height.0),
                    "{label} should fit one line at {scale}×: {rect:?}"
                );
            }
            text_fits_pane(
                &app,
                "issue-detail-properties",
                "Aleksandra Wiśniewska-Kowalczyk",
            )?;
            text_fits_pane(
                &app,
                "issue-detail-status-badge",
                "Waiting for security and accessibility review",
            )?;
        }
        Ok(())
    })
}

#[test]
fn wide_issue_detail_uses_distinct_columns() -> Result<(), String> {
    both_desktop_profiles(wide_issue_detail_uses_distinct_columns_on)
}

fn wide_issue_detail_uses_distinct_columns_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<WideRoot>(), 2000.0, 1000.0, os);
    app.wait_for("id:workspace-shell")?;
    app.press("label:Open DESK-184: Surface Jira update notifications in the desktop feed")?;
    app.wait_for("id:issue-detail-description")?;
    let description = bounds(&app, "issue-detail-description");
    let metadata = bounds(&app, "issue-detail-properties");
    let gutter = metadata.left().0 - description.right().0;
    assert!(
        (23.0..=25.0).contains(&gutter),
        "Description leaves {gutter}pt before Details"
    );
    assert!(app.screen().selected("id:issue-row-DESK-184")?);
    assert!(app.screen().matches("label:Description")?);
    assert!(text(&app, "canonical Jira description"));
    let paragraphs = app
        .screen()
        .layout_nodes()
        .into_iter()
        .filter(|node| node.test_id.as_deref() == Some("rich-content-paragraph"))
        .collect::<Vec<_>>();
    assert!(
        paragraphs.len() >= 4,
        "paragraph and list content remain accessible"
    );
    for (index, node) in paragraphs.iter().enumerate() {
        let rect = node
            .text
            .as_ref()
            .expect("rendered description text")
            .content;
        assert!(!node.hidden && rect.is_contained_within(&description));
        assert!((rect.right().0 - description.right().0).abs() <= 1.0);
        if index == 0 {
            assert!((rect.left().0 - description.left().0).abs() <= 1.0);
        } else {
            assert!(rect.left() > description.left(), "list text stays indented");
        }
    }
    app.set_viewport(Size::new(px(720.0), px(900.0)))?;
    assert!(app.screen().matches("label:Back to issue list")?);
    assert!(
        app.screen()
            .matches("text:Developer Experience  /  DESK-184")?
    );
    app.wait_for("id:issue-detail-description")?;
    let compact_description = bounds(&app, "issue-detail-description");
    let compact_metadata = bounds(&app, "issue-detail-properties");
    assert!(
        compact_metadata.top() >= compact_description.bottom(),
        "compact detail stacks metadata below description"
    );
    inside_width(&app, "issue-detail-description", 720.0);
    assert!(compact_description.size.height > description.size.height);
    app.set_viewport(Size::new(px(2000.0), px(1000.0)))?;
    assert!(app.screen().selected("id:issue-row-DESK-184")?);
    let restored = bounds(&app, "issue-detail-description");
    assert!((restored.size.height.0 - description.size.height.0).abs() <= 1.0);
    Ok(())
}

#[test]
fn scaled_reader_disclosures_fit_a_narrow_pane() -> Result<(), String> {
    both_desktop_profiles(|os| {
        let mut config = desktop_config(windowed_root::<CompactRoot>(), 320.0, 900.0, os);
        config.environment.font_scale = 2.0;
        let mut app = ui_test::start(config).expect("large text fixture");
        app.wait_for("id:issue-row-DESK-184")?;
        app.press("id:issue-row-DESK-184")?;
        app.wait_for("id:issue-detail-heading")?;
        app.scroll("id:issue-detail-heading", px(5000.0))?;
        let comments = bounds(&app, "issue-comments-toggle");
        let options = bounds(&app, "issue-comment-options-toggle");
        assert!(
            !comments.intersects(&options),
            "{comments:?} overlaps {options:?}"
        );
        let nodes = app.screen().layout_nodes();
        for (id, label) in [
            ("issue-comments-toggle", "Comments  0"),
            ("issue-attachments-toggle", "Attachments  0"),
            ("issue-comment-options-toggle", "···"),
        ] {
            inside(&app, id, 320.0, 900.0);
            let trigger = bounds(&app, id);
            let text_id = app.screen().id(&format!("id:{id} >> text:{label}"))?;
            let text = nodes
                .iter()
                .find(|node| node.id == text_id)
                .expect("label layout");
            assert!(
                nodes
                    .iter()
                    .filter(|n| n.parent == text.parent)
                    .all(|n| n.bounds.is_contained_within(&trigger)),
                "icon or text outside {id}"
            );
        }
        app.press("label:Comment options")?;
        app.wait_for("id:issue-comment-options-menu")?;
        inside(&app, "issue-comment-options-menu", 320.0, 900.0);
        Ok(())
    })
}

#[test]
fn compact_shell_and_issue_comment_options_keep_safe_navigation() -> Result<(), String> {
    both_desktop_profiles(compact_shell_and_issue_comment_options_keep_safe_navigation_on)
}

fn compact_shell_and_issue_comment_options_keep_safe_navigation_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<CompactRoot>(), 720.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    assert!(app.screen().matches("label:Refresh Jira")?);
    assert_eq!(bounds(&app, "shell-header").size.height.0, 52.0);
    assert!(!app.screen().matches("id:shell-sidebar")?);
    assert!(!app.screen().matches("id:issues-list-detail-divider")?);
    app.press("text:DESK-184")?;
    app.wait_for("id:issue-detail-heading")?;
    inside(&app, "issues-detail-back", 720.0, 900.0);
    assert!(app.screen().matches("label:Back to issue list")?);
    app.press("id:issue-comments-toggle")?;
    app.scroll("id:issue-detail-heading", px(900.0))?;
    app.press("id:issue-comment-options-toggle")?;
    app.wait_for("id:issue-comment-options-menu")?;
    assert!(
        app.screen()
            .matches("label:Show comments and attachments")?
    );
    assert!(
        app.screen().enabled("id:issue-comment-write")?,
        "fixture mode allows composing a local draft"
    );
    inside(&app, "issue-comment-options-menu", 720.0, 900.0);
    app.press("id:issue-comment-view")?;
    assert!(text(&app, "Comments"));
    app.press("id:issue-comment-options-toggle")?;
    app.wait_for("id:issue-comment-options-menu")?;
    assert!(
        text(&app, "Hide comments and attachments"),
        "Showing comments and attachments makes the inverse action available"
    );
    app.press("id:issue-comment-options-toggle")?;
    app.wait_for_gone(
        "id:issue-comment-options-menu",
        std::time::Duration::from_secs(2),
    )?;
    assert!(!app.screen().matches("id:issue-comment-options-menu")?);
    app.press("id:issues-detail-back")?;
    app.wait_for("id:issues-list-toolbar")?;
    Ok(())
}

#[test]
fn stress_dataset_switching_keeps_shell_and_bounds() -> Result<(), String> {
    both_desktop_profiles(stress_dataset_switching_keeps_shell_and_bounds_on)
}

fn stress_dataset_switching_keeps_shell_and_bounds_on(os: Os) -> Result<(), String> {
    let mut app = start(windowed_root::<StressRoot>(), 720.0, 900.0, os);
    app.wait_for("id:workspace-shell")?;
    assert!(app.screen().selected("id:fixture-data-worst")?);
    for id in ["nav-issues", "nav-updates", "nav-team", "nav-settings"] {
        inside(&app, id, 720.0, 900.0);
        let target = bounds(&app, id);
        assert!(
            target.size.width.0 >= 43.5 && target.size.height.0 >= 43.5,
            "{id} has a usable compact hit target"
        );
    }
    app.press("text:STRESS-1284")?;
    app.wait_for("id:issue-detail-heading")?;
    assert!(text(&app, "STRESS-1284"));
    app.press("id:issues-detail-back")?;
    app.wait_for("id:issues-list-toolbar")?;
    app.press("id:nav-updates")?;
    app.wait_for("id:updates-toolbar")?;
    assert!(text(&app, "Unread · 2"));
    app.press("id:updates-filter-all")?;
    assert!(app.screen().selected("id:updates-filter-all")?);
    assert!(text(&app, "All · 2"));
    app.press("id:nav-team")?;
    inside(&app, "team-compact-list", 720.0, 900.0);
    app.press("id:nav-settings")?;
    app.wait_for("id:settings-screen")?;
    app.press("id:nav-issues")?;
    app.press("id:fixture-data-empty")?;
    assert!(app.screen().selected("id:fixture-data-empty")?);
    assert!(text(&app, "No cached issues"));
    app.press("id:fixture-data-one")?;
    assert!(app.screen().selected("id:fixture-data-one")?);
    assert!(text(&app, "ONCE-1"));
    app.press("id:fixture-data-large")?;
    assert!(app.screen().selected("id:fixture-data-large")?);
    assert!(text(&app, "1284 cached issues"));
    inside(&app, "issues-list-toolbar", 720.0, 900.0);
    app.press("id:fixture-data-worst")?;
    assert!(app.screen().selected("id:fixture-data-worst")?);
    assert!(text(&app, "STRESS-1284"));
    Ok(())
}
