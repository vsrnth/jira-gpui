//! Local headless journeys. No live workspace or system preferences.
use super::*;
use nsh_core::{
    Size,
    platform::{Idiom, Os},
    storage::Storage,
};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::{DragOptions, Headless, windowed_root};

const SIDEBAR_HANDLE: &str = "label:Resize sidebar";
const LIST_HANDLE: &str = "label:Resize list and detail panes";

fn assert_no_width_buttons(app: &Headless) -> Result<(), String> {
    for label in [
        "Narrow sidebar",
        "Widen sidebar",
        "Narrow list pane",
        "Widen list pane",
    ] {
        assert!(!app.screen().matches(&format!("label:{label}"))?, "{label}");
    }
    Ok(())
}

fn config(root: Root, os: Os) -> EngineConfig {
    let mut config = EngineConfig::new(root);
    config.viewport = Size::new(px(1240.0), px(880.0));
    config.environment.window = config.viewport;
    config.environment.os = os;
    config.environment.idiom = Idiom::Desktop;
    config
}

fn bounds(app: &Headless, id: &str) -> Bounds<Points> {
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some(id))
        .unwrap_or_else(|| panic!("missing control {id}"))
        .bounds
}

#[test]
fn app_mark_stays_with_the_workspace_title_when_navigation_reflows() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        windowed_root::<crate::fixtures::WorkspaceRoot>(),
        Os::MacOs,
    ))
    .expect("fixture");
    app.wait_for("id:shell-sidebar")?;
    for (width, region, side) in [
        (1360.0, "shell-sidebar", 22.0),
        (720.0, "shell-header", 24.0),
        (1020.0, "shell-sidebar", 22.0),
    ] {
        app.set_viewport(Size::new(px(width), px(800.0)))?;
        assert!(
            app.screen()
                .matches(&format!("id:{region} >> text:Jira Desk"))?
        );
        let mark = bounds(&app, "jira-desk-mark");
        assert!(mark.is_contained_within(&bounds(&app, region)));
        assert!((mark.size.width.0 - side).abs() <= 0.5);
        assert!((mark.size.height.0 - side).abs() <= 0.5);
    }
    Ok(())
}

#[test]
fn small_app_and_tray_marks_keep_the_eye_and_pupil_distinct() {
    fn render(svg: &[u8]) -> image::RgbaImage {
        let raster = nsh_core::svg::rasterize(svg, 24).expect("valid icon SVG");
        assert_eq!((raster.width, raster.height), (24, 24));
        image::RgbaImage::from_raw(raster.width, raster.height, raster.pixels).expect("RGBA pixels")
    }

    let app = render(include_bytes!(
        "../../../../assets/app-icon/dev.jiradesk.JiraDesk.svg"
    ));
    assert_eq!(app[(0, 0)][3], 0);
    for (x, y) in [(12, 5), (9, 12)] {
        let [red, _, blue, alpha] = app[(x, y)].0;
        assert!(
            alpha > 220 && blue.saturating_sub(red) > 100,
            "blue tile and iris"
        );
    }
    for x in [6, 12] {
        assert!(
            app[(x, 12)].0.iter().all(|&v| v > 200),
            "white eye and pupil"
        );
    }

    let tray = render(include_bytes!("../desktop/tray.svg"));
    assert!(tray[(4, 12)][3] > 200 && tray[(12, 12)][3] > 200);
    assert!(
        tray[(8, 12)][3] < 40 && tray[(12, 2)][3] < 40,
        "open iris and background"
    );
}

#[test]
fn setup_controls_fit_the_card_at_minimum_window_width() -> Result<(), String> {
    let mut app =
        crate::ui_test::start(config(windowed_root::<FixtureOnboardingRoot>(), Os::MacOs))
            .expect("fixture");
    app.set_viewport(Size::new(px(720.0), px(780.0)))?;
    app.wait_for("label:Remember login in the system keyring")?;
    let card = bounds(&app, "onboarding-card");
    let site = bounds(&app, "onboarding-site");
    for id in [
        "onboarding-email",
        "onboarding-token",
        "remember-credentials",
        "connect-to-jira",
    ] {
        let field = bounds(&app, id);
        assert!((field.origin.x.0 - site.origin.x.0).abs() <= 1.0, "{id}");
        assert!(
            field.origin.x.0 + field.size.width.0 < card.origin.x.0 + card.size.width.0,
            "{id}"
        );
        assert!(
            field.size.height.0 >= 24.0 && field.size.width.0 > 160.0,
            "{id}"
        );
    }
    assert!(!app.screen().enabled("id:connect-to-jira")?);
    Ok(())
}

#[test]
fn minimum_width_navigation_and_all_fixture_choices_remain_reachable() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        windowed_root::<crate::fixtures::StressRoot>(),
        Os::Linux,
    ))
    .expect("fixture");
    app.wait_for("id:shell-sidebar")?;
    app.set_viewport(Size::new(px(720.0), px(780.0)))?;
    app.wait_for("id:shell-nav")?;
    assert!(app.screen().matches("label:Refresh Jira")?);
    let first = bounds(&app, "nav-issues");
    for id in ["nav-updates", "nav-team", "nav-settings"] {
        let nav = bounds(&app, id);
        assert!(
            (nav.origin.y.0 - first.origin.y.0).abs() <= 1.0,
            "{id} stays on the same row"
        );
        assert!(nav.origin.x.0 + nav.size.width.0 <= 720.5);
    }
    for fixture in sample_data::FixtureData::ALL {
        let target = bounds(&app, fixture.control_id());
        assert!(target.origin.x.0 + target.size.width.0 <= 720.5);
        assert!(target.origin.y.0 + target.size.height.0 <= 780.5);
    }
    app.press("id:fixture-data-one")?;
    assert!(app.screen().selected("id:fixture-data-one")?);
    Ok(())
}

#[test]
fn enlarged_names_keep_initials_inside_avatars_and_team_labels_whole() -> Result<(), String> {
    let mut options = config(windowed_root::<crate::fixtures::WorkspaceRoot>(), Os::MacOs);
    options.environment.font_scale = 2.0;
    let mut app = crate::ui_test::start(options).expect("local workspace fixture");
    app.wait_for("label:Account · Amina Yusuf")?;
    app.press("id:issue-row-DESK-184")?;
    app.wait_for("id:issue-detail-properties >> text:Amina Yusuf")?;
    let nodes = app.screen().layout_nodes();
    let mut diameters = Vec::new();
    for node in &nodes {
        let Some(initials) = node.text.as_ref().filter(|t| t.text.text == "AY") else {
            continue;
        };
        let avatar = nodes
            .iter()
            .find(|view| view.id == node.parent)
            .expect("avatar frame");
        assert_eq!(initials.text.max_lines, 1);
        assert!(initials.content.size.height.0 > 0.0);
        assert!(initials.content.is_contained_within(&avatar.bounds));
        diameters.push(avatar.bounds.size.width);
    }
    assert!(diameters.contains(&px(21.0)) && diameters.contains(&px(28.0)));
    assert_eq!(
        app.screen()
            .span_style("id:shell-account >> text:Amina Yusuf")?
            .font_size,
        px(26.0)
    );

    app.press("id:nav-team")?;
    app.wait_for("id:team-issue-detail >> text:Assignee")?;
    for width in [1440.0, 1020.0] {
        app.set_viewport(Size::new(px(width), px(900.0)))?;
        let nodes = app.screen().layout_nodes();
        let field = |name| -> Result<_, String> {
            let id = app
                .screen()
                .id(&format!("id:team-issue-detail >> text:{name}"))?;
            Ok(nodes
                .iter()
                .find(|n| n.id == id)
                .expect("detail field")
                .bounds)
        };
        let label = field("Assignee")?;
        let value = field("Amina Yusuf")?;
        let pane = bounds(&app, "team-issue-detail");
        assert!(label.size.height.0 > 0.0 && label.size.height.0 < 45.0);
        assert!(!label.intersects(&value));
        assert!(value.origin.x >= pane.origin.x);
        assert!(value.origin.x + value.size.width <= pane.origin.x + pane.size.width);
        if width == 1020.0 {
            assert!(value.origin.y >= label.origin.y + label.size.height);
        } else {
            assert_eq!(label.origin.y, value.origin.y);
        }
    }
    Ok(())
}

#[test]
fn enlarged_header_and_settings_labels_fit_in_both_directions() -> Result<(), String> {
    let inside = |child: Bounds<Points>, parent: Bounds<Points>| {
        assert!(child.size.width.0 > 0.0 && child.size.height.0 > 0.0);
        assert!(
            child.is_contained_within(&parent),
            "{child:?} exceeds {parent:?}"
        );
    };
    let element_bounds = |app: &Headless, selector: &str| {
        let id = app.screen().id(selector).expect("visible element");
        app.screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.id == id && !node.hidden)
            .unwrap_or_else(|| panic!("missing element {selector}"))
            .bounds
    };
    for rtl in [false, true] {
        let mut options = config(windowed_root::<crate::fixtures::WorkspaceRoot>(), Os::MacOs);
        options.environment.font_scale = 2.0;
        options.environment.rtl = rtl;
        let mut app = crate::ui_test::start(options).expect("workspace fixture");
        app.wait_for("id:shell-sidebar")?;
        app.press("id:nav-team")?;
        for width in [1366.0, 1020.0] {
            app.set_viewport(Size::new(px(width), px(768.0)))?;
            if width == 1020.0 {
                let sidebar = bounds(&app, "shell-sidebar");
                let handle = element_bounds(&app, SIDEBAR_HANDLE);
                let left = sidebar.origin.x < bounds(&app, "workspace-content").origin.x;
                let edge_distance = if left {
                    sidebar.right() - handle.right()
                } else {
                    handle.origin.x - sidebar.origin.x
                };
                assert!(
                    edge_distance.0.abs() <= 0.5,
                    "resize handle {handle:?} must reach the inner edge of {sidebar:?} (rtl={rtl})"
                );
                app.drag(
                    SIDEBAR_HANDLE,
                    point(px(if left { -40.0 } else { 40.0 }), px(0.0)),
                    DragOptions::default(),
                )?;
                assert_eq!(bounds(&app, "shell-sidebar").size.width, px(200.0));
            }
            let title = element_bounds(&app, "text:Jira Desk");
            let toggle = bounds(&app, "toggle-sidebar");
            assert!(!title.intersects(&toggle));
            assert!(
                !bounds(&app, "team-refresh").intersects(&bounds(&app, "open-command-palette"))
            );
            let header = bounds(&app, "shell-header");
            assert!(
                app.screen()
                    .matches("id:shell-header >> label:Refresh Jira")?
            );
            for id in [
                "team-title",
                "team-configure",
                "team-refresh",
                "open-command-palette",
                "refresh-jira",
            ] {
                inside(bounds(&app, id), header);
            }
        }
        app.set_viewport(Size::new(px(320.0), px(780.0)))?;
        let header = bounds(&app, "shell-header");
        for id in [
            "shell-site",
            "shell-user",
            "open-command-palette",
            "refresh-jira",
        ] {
            inside(bounds(&app, id), header);
        }
        assert!(bounds(&app, "shell-site").size.width.0 >= 60.0);
        app.press("id:nav-settings")?;
        let tab = bounds(&app, "settings-category-notifications");
        inside(tab, bounds(&app, "settings-category-navigation"));
        inside(element_bounds(&app, "text:Desktop notifications"), tab);
        app.press("id:settings-category-notifications")?;
        assert!(
            app.screen()
                .selected("id:settings-category-notifications")?
        );
        assert!(app.screen().matches("label:Send test notification")?);
        inside(
            bounds(&app, "notification-test"),
            bounds(&app, "settings-group"),
        );
        inside(
            element_bounds(&app, "text:Send test notification"),
            bounds(&app, "notification-test"),
        );
    }
    Ok(())
}

#[test]
fn desktop_issue_tools_and_fixture_notice_share_the_existing_chrome() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        windowed_root::<crate::fixtures::StressRoot>(),
        Os::Linux,
    ))
    .expect("fixture");
    app.wait_for("id:shell-sidebar")?;
    app.press("id:fixture-data-one")?;
    for width in [1366.0, 1019.0, 1020.0] {
        app.set_viewport(Size::new(px(width), px(768.0)))?;
        let desktop = width >= 1020.0;
        let region = if desktop {
            "shell-header"
        } else {
            "issues-list-toolbar"
        };
        assert!(
            app.screen()
                .matches(&format!("id:{region} >> label:1 cached issue"))?
        );
        assert_eq!(app.screen().count("id:cached-issue-count")?, 1);
        assert_no_width_buttons(&app)?;
        assert_eq!(app.screen().matches(SIDEBAR_HANDLE)?, desktop);
        assert!(app.screen().matches(LIST_HANDLE)?);
        if desktop {
            let header = bounds(&app, "shell-header");
            let count = bounds(&app, "cached-issue-count");
            assert!(header.size.height.0 <= 48.5);
            assert!(count.right() <= bounds(&app, "open-command-palette").origin.x);
            let status = bounds(&app, "workspace-status-region");
            let switch = bounds(&app, "fixture-data-switch");
            assert!(status.origin.x.0 + status.size.width.0 <= switch.origin.x.0 + 0.5);
            assert!(bounds(&app, "fixture-status-footer").size.height.0 <= 36.0);
            assert!(
                app.screen()
                    .matches("text:Local fixture · no network or credentials")?
            );
            let settings = bounds(&app, "nav-settings");
            assert!(settings.origin.y.0 > 600.0);
            let issues = bounds(&app, "nav-issues");
            assert_eq!(settings.origin.x, issues.origin.x);
            assert_eq!(settings.size.width, issues.size.width);
        }
    }
    // A wide sidebar can leave room for only one content pane on a desktop.
    app.drag(
        SIDEBAR_HANDLE,
        point(px(120.0), px(0.0)),
        DragOptions::default(),
    )?;
    assert_eq!(bounds(&app, "shell-sidebar").size.width, px(320.0));
    assert!(!app.screen().matches(LIST_HANDLE)?);
    assert!(!app.screen().matches("id:issues-list-detail-divider")?);
    Ok(())
}

#[test]
fn section_tools_move_between_headers_and_account_survives_collapse() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        windowed_root::<crate::fixtures::WorkspaceRoot>(),
        Os::MacOs,
    ))
    .expect("fixture");
    app.wait_for("id:shell-sidebar")?;
    assert!(app.screen().texts().contains(&"Local preview"));
    assert!(app.screen().matches("id:command-shortcut")?);
    app.drag(
        SIDEBAR_HANDLE,
        point(px(100.0), px(0.0)),
        DragOptions::default(),
    )?;
    for (tab, title, action) in [
        ("nav-team", "Team tracker", "team-refresh"),
        ("nav-updates", "Activity", "updates-mark-all-read"),
    ] {
        app.press(&format!("id:{tab}"))?;
        for width in [1020.0, 1019.0, 1020.0] {
            app.set_viewport(Size::new(px(width), px(880.0)))?;
            assert_no_width_buttons(&app)?;
            let desktop = width >= 1020.0;
            assert_eq!(
                app.screen()
                    .matches(&format!("id:shell-header >> text:{title}"))?,
                desktop
            );
            assert_eq!(
                app.screen()
                    .layout_nodes()
                    .iter()
                    .filter(|node| node.test_id.as_deref() == Some(action))
                    .count(),
                1
            );
            let tool = bounds(&app, action);
            let header = bounds(&app, "shell-header");
            let bottom = header.origin.y.0 + header.size.height.0;
            if desktop {
                assert!(tool.origin.y.0 + tool.size.height.0 <= bottom + 0.5);
                assert!(
                    tool.origin.x.0 + tool.size.width.0
                        <= bounds(&app, "open-command-palette").origin.x.0
                );
            } else {
                assert!(tool.origin.y.0 >= bottom);
            }
        }
    }
    app.press("id:toggle-sidebar")?;
    assert!(!app.screen().matches(SIDEBAR_HANDLE)?);
    let account = bounds(&app, "shell-account");
    assert!(account.origin.x.0 + account.size.width.0 <= 64.5);
    app.press("label:Account · Amina Yusuf")?;
    app.wait_for("id:settings-logout")?;
    app.wait_for("role:button[Forget saved Jira login]")?;
    assert!(app.screen().texts().iter().any(|text| {
        text.contains("To stay signed out, choose Forget saved Jira login before logging out.")
    }));
    let guidance = bounds(&app, "settings-login-guidance");
    let group = bounds(&app, "settings-group");
    assert!(
        guidance.origin.x.0 + guidance.size.width.0 <= group.origin.x.0 + group.size.width.0 + 0.5
    );
    assert!(
        guidance.origin.y.0 + guidance.size.height.0 <= bounds(&app, "settings-logout").origin.y.0
    );
    Ok(())
}

#[test]
fn onboarding_enter_moves_to_email_then_secure_input() -> Result<(), String> {
    for os in [Os::MacOs, Os::Linux] {
        let mut app = crate::ui_test::start(config(windowed_root::<FixtureOnboardingRoot>(), os))
            .expect("fixture");
        app.wait_for("label:Jira site")?;
        app.type_text("id:onboarding-site", "example")?;
        app.press_key("enter")?;
        app.press_key("a")?;
        assert_eq!(app.screen().input_text("id:onboarding-email")?, Some("a"));
        app.press_key("enter")?;
        app.press_key("b")?;
        assert_eq!(app.screen().input_text("id:onboarding-token")?, Some("b"));
        assert_eq!(app.screen().input_text("id:onboarding-email")?, Some("a"));
    }
    Ok(())
}

#[component]
fn ValidationRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    onboarding(
        context,
        signal(String::new()),
        signal(String::new()),
        signal(String::new()),
        signal(false),
        signal(false),
        signal(String::new()),
        Rc::new(move || context.status.set("Validated locally".to_owned())),
        true,
    )
}

#[test]
fn onboarding_rejects_and_focuses_each_invalid_field_until_corrected() -> Result<(), String> {
    for os in [Os::MacOs, Os::Linux] {
        let (mut app, network, storage) =
            crate::ui_test::start_isolated(config(windowed_root::<ValidationRoot>(), os))
                .expect("fixture");
        app.set_viewport(Size::new(px(1366.0), px(768.0)))?;
        app.wait_for("id:connect-to-jira")?;
        for (id, kind) in [
            ("onboarding-site", ConnectionField::Site),
            ("onboarding-email", ConnectionField::Email),
            ("onboarding-token", ConnectionField::Token),
        ] {
            let selector = format!("id:{id}");
            app.press("id:connect-to-jira")?;
            assert!(app.screen().accessibility_state(&selector)?.invalid);
            assert_eq!(
                app.screen()
                    .accessibility_description(&selector)?
                    .as_deref(),
                Some(kind.guidance())
            );
            assert!(app.screen().matches("role:alert")?);
            assert!(app.screen().texts().contains(&kind.guidance()));
            let input = bounds(&app, id);
            let error = bounds(&app, "onboarding-field-error");
            assert!(input.origin.y.0 + input.size.height.0 <= error.origin.y.0);
            assert!(error.origin.x.0 >= input.origin.x.0 - 0.5);
            assert!(
                error.origin.x.0 + error.size.width.0
                    <= input.origin.x.0 + input.size.width.0 + 0.5
            );
            assert!(error.origin.y.0 + error.size.height.0 <= 768.5);
            assert!(!app.screen().texts().contains(&"Validated locally"));
            // Do not focus or select the field by selector before this keystroke.
            app.press_key("a")?;
            assert_eq!(app.screen().input_text(&selector)?, Some("a"));
            if kind == ConnectionField::Email {
                assert!(app.screen().accessibility_state(&selector)?.invalid);
                app.type_text(&selector, "@example.test")?;
            }
            assert!(!app.screen().accessibility_state(&selector)?.invalid);
            assert!(!app.screen().matches("id:onboarding-field-error")?);
        }
        app.press_key("enter")?;
        app.wait_for("text:Validated locally")?;
        assert!(network.requests().is_empty());
        assert!(storage.entries().is_empty());
    }
    Ok(())
}

#[component]
fn TeamRefreshFeedbackRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    load_workspace_fixture(context, sample_data::FixtureData::Demo);
    let generation = context.generation.get();
    view()
        .flex_1()
        .child(
            button()
                .test_id("partial-refresh")
                .child(text("Refresh"))
                .on_press(move || {
                    finish_team_refresh(context, generation, Err(ErrorKind::Offline));
                }),
        )
        .child(
            button()
                .test_id("stale-refresh")
                .child(text("Old response"))
                .on_press(move || {
                    finish_team_refresh(
                        context,
                        generation.wrapping_sub(1),
                        Err(ErrorKind::Authentication),
                    );
                }),
        )
        .child(text(move || {
            context
                .team_cached
                .with(|cache| format!("{} cached team issues", cache.issues.len()))
        }))
        .child(dynamic(move || {
            workspace_status_region(context.status.get())
        }))
}

#[test]
fn failed_team_refresh_preserves_cache_and_reports_partial_success() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        windowed_root::<TeamRefreshFeedbackRoot>(),
        Os::MacOs,
    ))
    .expect("fixture");
    app.wait_for("text:5 cached team issues")?;
    app.press("id:partial-refresh")?;
    let message =
        "Issues updated. Team refresh failed. Check your connection. Use Refresh in Team tracker.";
    app.wait_for(&format!("text:{message}"))?;
    app.press("id:stale-refresh")?;
    assert!(app.screen().texts().contains(&message));
    assert!(app.screen().texts().contains(&"5 cached team issues"));
    Ok(())
}

#[test]
fn responsive_rail_preserves_activity_search_filter_detail_and_pane() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        windowed_root::<crate::fixtures::WorkspaceRoot>(),
        Os::Linux,
    ))
    .expect("fixture");
    app.wait_for("id:shell-sidebar")?;
    app.drag(
        SIDEBAR_HANDLE,
        point(px(20.0), px(0.0)),
        DragOptions::default(),
    )?;
    app.press("id:nav-updates")?;
    app.type_text("id:updates-search", "DESK-184")?;
    app.press("id:updates-filter-all")?;
    app.press("id:update-list >> id:update-select-issue >> nth=0")?;
    let before = bounds(&app, "updates-toolbar");
    for width in [1019., 1020., 1240.] {
        app.set_viewport(Size::new(px(width), px(880.)))?;
        assert_eq!(app.screen().matches("id:shell-sidebar")?, width >= 1020.);
        assert_eq!(
            app.screen().input_text("id:updates-search")?,
            Some("DESK-184")
        );
        assert!(app.screen().selected("id:updates-filter-all")?);
        app.wait_for("id:update-timeline-event")?;
        assert!((bounds(&app, "updates-toolbar").size.width.0 - before.size.width.0).abs() <= 2.);
    }
    assert!((bounds(&app, "shell-sidebar").size.width.0 - 240.).abs() <= 1.);
    Ok(())
}

#[test]
fn keyboard_palette_navigates_commands_and_cached_issues() -> Result<(), String> {
    for os in [Os::MacOs, Os::Linux] {
        let mut app = crate::ui_test::start(config(
            windowed_root::<crate::fixtures::WorkspaceRoot>(),
            os,
        ))
        .expect("fixture");
        app.wait_for("label:Open command palette")?;
        app.press_key("mod+k")?;
        app.wait_for("role:dialog[Command palette]")?;
        let panel = bounds(&app, "command-palette");
        assert!((300.0..=562.0).contains(&panel.size.width.0));
        assert!((100.0..=705.0).contains(&panel.size.height.0));
        app.type_text("label:Search issues and commands", "Activity")?;
        app.press_key("enter")?;
        app.wait_for("id:updates-screen")?;
        assert!(!app.screen().matches("id:command-palette")?);
        app.press("id:open-command-palette")?;
        app.type_text("label:Search issues and commands", "DESK-184")?;
        app.press_key("enter")?;
        app.wait_for("id:issue-detail-heading")?;
        assert!(app.screen().selected("id:nav-issues")?);
        app.press("id:open-command-palette")?;
        app.press("label:Close command palette")?;
        assert!(!app.screen().matches("id:command-palette")?);
        app.press_key("mod+k")?;
        app.press_key("escape")?;
        assert!(!app.screen().matches("id:command-palette")?);
    }
    Ok(())
}

#[component]
fn TeamSearchRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    context.settings_category.set("team".into());
    let actions = WorkspaceActions {
        search_users: Rc::new(move |_| {
            context.invalidate_team_search();
            context.is_searching_users.set(true);
        }),
        ..Default::default()
    };
    context.actions.set(actions);
    let complete = |label: &'static str, age: u64, user: usize| {
        button()
            .test_id(label)
            .child(text(label))
            .on_press(move || {
                let epoch = context.team_search_epoch.get() - age;
                finish_user_search(
                    context,
                    0,
                    epoch,
                    Ok(vec![sample_data::sample_users()[user].clone()]),
                );
            })
    };
    view()
        .flex_1()
        .flex_col()
        .child(complete("stale", 1, 0))
        .child(complete("current", 0, 1))
        .child(
            button()
                .test_id("offline")
                .child(text("offline"))
                .on_press(move || {
                    finish_user_search(
                        context,
                        0,
                        context.team_search_epoch.get(),
                        Err(ErrorKind::Offline),
                    );
                }),
        )
        .child(secondary::render_settings(context, signal(false)))
}

#[test]
fn team_search_preserves_email_matches_and_rejects_out_of_order_completion() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(windowed_root::<TeamSearchRoot>(), Os::MacOs))
        .expect("fixture");
    app.wait_for("label:Search Jira users by name or email")?;
    app.type_text("id:settings-team-search", "private@example.test")?;
    app.submit("id:settings-team-search")?;
    app.press("id:settings-team-search-submit")?;
    app.press("id:stale")?;
    assert!(app.screen().texts().contains(&"Searching Jira users…"));
    assert!(!app.screen().matches("id:settings-team-search-result")?);
    app.press("id:current")?;
    app.press("id:stale")?;
    app.wait_for("text:Devon Park")?;
    assert!(!app.screen().texts().contains(&"Amina Yusuf"));
    app.press("id:settings-team-add")?;
    app.clear("id:settings-team-search")?;
    assert!(!app.screen().matches("id:settings-team-search-result")?);
    app.wait_for("id:settings-team-members >> text:Devon Park")?;
    app.type_text("id:settings-team-search", "another")?;
    app.submit("id:settings-team-search")?;
    app.press("id:offline")?;
    app.wait_for("text:Couldn’t search Jira users. Check your connection. Try Search Jira again.")?;
    assert!(!app.screen().matches("id:team-settings-feedback")?);
    app.clear("id:settings-team-search")?;
    assert!(!app.screen().matches("id:team-search-feedback")?);
    Ok(())
}

#[component]
fn FullPreferencesRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    Storage::set_item("x", "x".repeat(nsh_core::storage::QUOTA - 1)).expect("fill fixture storage");
    preferences::install(context, signal(false));
    dynamic(move || workspace_status_region(context.status.get()))
}

#[test]
fn full_preferences_explain_why_layout_changes_are_temporary() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(windowed_root::<FullPreferencesRoot>(), Os::MacOs))
        .expect("fixture");
    app.wait_for("text:Layout applies to this session only. Settings storage is full. Report this at github.com/vsrnth/jira-gpui/issues")?;
    Ok(())
}

#[component]
fn PreferenceRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    let collapsed = signal(false);
    for (key, value) in [
        ("desktop.appearance", "dark"),
        ("navigation.width", "260"),
        ("navigation.collapsed", "true"),
        ("issues.width", "416"),
        ("team.width", "NaN"),
        ("activity.width", "-100"),
    ] {
        Storage::set_item(key, value).expect("in-memory fixture storage");
    }
    preferences::install(context, collapsed);
    let section = signal(Section::Issues);
    context
        .actions
        .set(make_actions(context, Owner::current(), section, true));
    load_workspace_fixture(context, sample_data::FixtureData::Demo);
    workspace_shell(context, section, signal(true), collapsed, None)
}

#[test]
fn preferences_restore_bounded_widths_and_save_edits_to_memory() -> Result<(), String> {
    let (mut app, _, storage) =
        crate::ui_test::start_isolated(config(windowed_root::<PreferenceRoot>(), Os::MacOs))
            .expect("fixture");
    app.wait_for("label:Show navigation")?;
    assert!((bounds(&app, "shell-sidebar").size.width.0 - 64.).abs() <= 1.);
    assert!(!app.screen().texts().contains(&"Team tracker"));
    app.hover("id:nav-team")?;
    app.run_for(std::time::Duration::from_millis(550))?;
    assert!(app.screen().texts().contains(&"Team tracker"));
    // macOS tooltips follow the pointer until it leaves their trigger.
    app.hover("id:issues-list-toolbar")?;
    assert!(!app.screen().texts().contains(&"Team tracker"));
    app.press("id:toggle-sidebar")?;
    assert!((bounds(&app, "shell-sidebar").size.width.0 - 260.).abs() <= 1.);
    assert!((bounds(&app, "issues-list-toolbar").size.width.0 - 416.).abs() <= 2.);
    app.drag_and_hold(
        SIDEBAR_HANDLE,
        point(px(20.0), px(0.0)),
        DragOptions::default(),
    )?;
    assert_eq!(bounds(&app, "shell-sidebar").size.width, px(280.0));
    assert_eq!(storage.entries()["navigation.width"], "260");
    app.drop_held()?;
    app.drag(
        LIST_HANDLE,
        point(px(-24.0), px(0.0)),
        DragOptions::default(),
    )?;
    app.press("id:nav-settings")?;
    assert!(app.screen().selected("id:appearance-dark")?);
    let entries = storage.entries();
    assert_eq!(entries["navigation.collapsed"], "false");
    assert_eq!(entries["navigation.width"], "280");
    assert_eq!(entries["issues.width"], "392");
    assert_eq!(entries["team.width"], "510");
    assert_eq!(entries["activity.width"], "280");
    Ok(())
}

#[test]
fn logout_requires_explicit_draft_discard() -> Result<(), String> {
    use nsh_testing::DialogAnswer;
    let mut config = config(windowed_root::<crate::fixtures::WorkspaceRoot>(), Os::MacOs);
    config.viewport = Size::new(px(1440.), px(1200.));
    config.environment.window = config.viewport;
    let mut app = crate::ui_test::start(config).expect("fixture");
    app.answer_dialogs_myself();
    app.wait_for("id:issue-row-DESK-179")?;
    app.press("id:issue-row-DESK-179")?;
    app.press("id:issue-comment-options-toggle")?;
    app.press("id:issue-comment-write")?;
    app.type_text("id:issue-comment-text", "Draft to keep")?;
    app.press("id:shell-account")?;
    app.press("id:settings-logout")?;
    assert_eq!(
        app.pending_dialog()
            .and_then(|dialog| dialog.title.as_deref()),
        Some("Discard unsent comments?")
    );
    app.answer_dialog(DialogAnswer::Dismiss)?;
    app.press("id:nav-issues")?;
    assert_eq!(
        app.screen().input_text("id:issue-comment-text")?,
        Some("Draft to keep")
    );
    app.press("id:shell-account")?;
    app.press("id:settings-logout")?;
    app.answer_dialog(DialogAnswer::Press("Discard and log out".into()))?;
    app.wait_for("id:onboarding-screen")?;
    assert!(!app.screen().matches("id:workspace-shell")?);
    Ok(())
}
