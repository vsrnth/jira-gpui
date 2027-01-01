use std::time::Duration;

use nsh_engine::{EngineConfig, Root};

use super::*;

#[component]
fn Simulated() -> impl IntoElement {
    enable();
    let attempt = signal(0);
    view().p_4().child(dynamic(move || {
        controls(move || async move {
            timer(Duration::from_millis(500)).await;
            attempt.set(attempt.get() + 1);
            match attempt.get() {
                1 => Status::Failed,
                2 => Status::Available("0.1.49-local".into()),
                _ => Status::Current,
            }
        })
    }))
}

#[test]
fn fixture_has_no_check_or_browser_access() {
    let mut config = EngineConfig::new(Root::of::<crate::fixtures::WorkspaceRoot>());
    config.viewport = Size::new(px(1240.0), px(900.0));
    config.environment.window = config.viewport;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    let (mut app, network, _) = crate::ui_test::start_isolated(config).expect("start preview");
    app.wait_for("id:nav-settings").expect("workspace ready");
    app.press("id:nav-settings").expect("open Settings");
    app.press("role:tab[Desktop]").expect("open Desktop");
    app.wait_for("text:Update checks are disabled in preview.")
        .expect("preview notice");
    for action in [
        "role:button[Check for updates]",
        "role:button[View releases on GitHub]",
    ] {
        assert_eq!(app.screen().enabled(action), Ok(false));
        assert!(app.press(action).is_err());
    }
    assert!(network.requests().is_empty());
    assert!(app.screen().opened_urls().is_empty());
}

#[test]
fn explicit_check_reports_progress_recovers_and_opens_only_the_project_releases() {
    let mut config = EngineConfig::new(Root::of::<Simulated>());
    config.viewport = Size::new(px(320.0), px(420.0));
    config.environment.window = config.viewport;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    let (mut app, network, _) =
        crate::ui_test::start_isolated(config).expect("start simulated checker");
    let check = "role:button[Check for updates]";
    let releases = "role:button[View releases on GitHub]";
    app.wait_for(&format!("text:Installed version {VERSION}"))
        .expect("shows installed version");
    app.wait_for("text:Check GitHub for a newer version of Jira Desk.")
        .expect("starts idle");
    for message in [
        "text:Couldn’t check for updates. Try again later.",
        "text:Jira Desk 0.1.49-local is available on GitHub.",
        "text:Jira Desk is up to date.",
    ] {
        app.press(check).expect("explicit check");
        app.wait_for("text:Checking GitHub for updates…")
            .expect("progress");
        assert_eq!(app.screen().enabled(check), Ok(false));
        app.wait_for(message).expect("simulated result");
        assert_eq!(app.screen().enabled(check), Ok(true));
    }
    let nodes = app.screen().layout_nodes();
    for id in [
        "app-update-check",
        "app-update-releases",
        "app-update-status",
    ] {
        let node = nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some(id))
            .expect("control is present");
        let bounds = node.bounds;
        assert!(!node.hidden && bounds.size.width.0 > 0. && bounds.size.height.0 > 0.);
        if id != "app-update-status" {
            assert!(bounds.size.height.0 >= 32.0, "{id} has a usable target");
        }
        assert!(bounds.origin.x.0 >= 0. && bounds.origin.x.0 + bounds.size.width.0 <= 320.);
        assert!(bounds.origin.y.0 >= 0. && bounds.origin.y.0 + bounds.size.height.0 <= 420.);
    }
    assert!(app.screen().opened_urls().is_empty());
    let copy = "role:button[Copy release link]";
    assert_eq!(app.screen().matches(copy), Ok(false));
    app.fail_open_urls(RELEASES)
        .expect("simulate missing browser");
    app.press(releases).expect("explicit browser action");
    app.wait_for(
        "text:Couldn’t open GitHub. Copy the release link and paste it into your browser.",
    )
    .expect("browser failure");
    app.wait_for(copy).expect("copy fallback available");
    let bounds = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|node| node.test_id.as_deref() == Some("app-update-copy-link") && !node.hidden)
        .expect("visible copy action")
        .bounds;
    assert!(bounds.origin.x.0 >= 0. && bounds.origin.x.0 + bounds.size.width.0 <= 320.);
    assert!(bounds.size.height.0 >= 32. && bounds.origin.y.0 + bounds.size.height.0 <= 420.);
    app.press(copy)
        .expect("copy without opening another browser");
    assert_eq!(app.screen().clipboard(), Some(RELEASES));
    assert_eq!(
        app.screen().opened_urls(),
        ["https://github.com/vsrnth/jira-gpui/releases"]
    );
    assert!(network.requests().is_empty());
}
