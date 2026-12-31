//! Local headless journeys. No live workspace or system preferences.
use super::*;
use nsh_core::{
    Size,
    platform::{Idiom, Os},
    storage::Storage,
};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::Headless;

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
fn onboarding_enter_moves_to_email_then_secure_input() -> Result<(), String> {
    for os in [Os::MacOs, Os::Linux] {
        let mut app = crate::ui_test::start(config(Root::of::<FixtureOnboardingRoot>(), os))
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

#[test]
fn responsive_rail_preserves_activity_search_filter_detail_and_pane() -> Result<(), String> {
    let mut app = crate::ui_test::start(config(
        Root::of::<crate::fixtures::WorkspaceRoot>(),
        Os::Linux,
    ))
    .expect("fixture");
    app.wait_for("id:shell-sidebar")?;
    app.press("id:sidebar-widen")?;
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
        let mut app =
            crate::ui_test::start(config(Root::of::<crate::fixtures::WorkspaceRoot>(), os))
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
                    Some(vec![sample_data::sample_users()[user].clone()]),
                );
            })
    };
    view()
        .flex_1()
        .flex_col()
        .child(complete("stale", 1, 0))
        .child(complete("current", 0, 1))
        .child(secondary::render_settings(context))
}

#[test]
fn team_search_preserves_email_matches_and_rejects_out_of_order_completion() -> Result<(), String> {
    let mut app =
        crate::ui_test::start(config(Root::of::<TeamSearchRoot>(), Os::MacOs)).expect("fixture");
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
        crate::ui_test::start_isolated(config(Root::of::<PreferenceRoot>(), Os::MacOs))
            .expect("fixture");
    app.wait_for("label:Show navigation")?;
    assert!((bounds(&app, "shell-sidebar").size.width.0 - 64.).abs() <= 1.);
    assert!(!app.screen().texts().contains(&"Team tracker"));
    app.hover("id:nav-team")?;
    app.run_for(std::time::Duration::from_millis(550))?;
    assert!(app.screen().texts().contains(&"Team tracker"));
    app.press_key("escape")?;
    assert!(!app.screen().texts().contains(&"Team tracker"));
    app.press("id:toggle-sidebar")?;
    assert!((bounds(&app, "shell-sidebar").size.width.0 - 260.).abs() <= 1.);
    assert!((bounds(&app, "issues-list-toolbar").size.width.0 - 416.).abs() <= 2.);
    app.press("id:sidebar-widen")?;
    app.press("id:split-pane-narrow")?;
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
    let mut config = config(Root::of::<crate::fixtures::WorkspaceRoot>(), Os::MacOs);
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
