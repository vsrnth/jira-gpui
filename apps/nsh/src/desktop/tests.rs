use super::*;

#[cfg(target_os = "macos")]
#[test]
fn notification_handler_keeps_foreground_banners_and_forwards_only_request_ids() {
    let (sender, mut presses) = tokio::sync::mpsc::channel(1);
    let handler = NotificationPresses(sender);
    let mut notification = ForeignNotification::default();
    notification.id = "opaque-request".into();
    notification.thread_id = "not-an-issue".into();
    assert!(handler.presentation(&notification).banner);
    assert!(presses.try_recv().is_err());
    handler.pressed(&notification);
    assert_eq!(presses.try_recv().as_deref(), Ok("opaque-request"));
    assert!(presses.try_recv().is_err());
    drop(presses);
    handler.pressed(&notification);
}

#[test]
fn live_launch_restores_the_application_window_and_fixtures_are_isolated() {
    let (root, options) = launch(None);
    assert_eq!(options.size, (1360, 800));
    assert_eq!(root.app_id_ref(), Some(options.app_id.as_str()));
    assert_eq!(root.url_schemes_ref(), &["jiradesk"]);
    let main = root.main_window_ref().expect("live window");
    assert!(main.restore_bounds);
    assert_eq!(main.attributes.close_on_press, Some(false));
    #[cfg(target_os = "linux")]
    assert!(options.single_instance);
    let (fixture, options) = launch(Some("workspace".into()));
    assert_eq!(options.size, (1360, 800));
    let preview = fixture.main_window_ref().expect("fixture window");
    assert!(!preview.restore_bounds);
    assert_eq!(preview.attributes.close_on_press, None);
    for window in [main, preview] {
        let mut attributes = window.attributes.clone();
        assert_eq!(attributes.title.as_deref(), Some("Jira Desk"));
        assert_eq!(window.default_size, Some(Size::new(px(1360.0), px(800.0))));
        assert!(attributes.sanitize());
        assert_eq!(
            attributes.min_size,
            Some(Some(Size::new(px(720.0), px(1.0))))
        );
    }
    assert!(fixture.app_id_ref().is_none());
    assert!(!options.login_item);
    #[cfg(target_os = "linux")]
    assert!(!options.single_instance);
}

#[test]
fn only_canonical_issue_urls_reach_the_issue_lookup() {
    assert_eq!(
        issue_link("jiradesk://issue/APP_CORE-12")
            .expect("key")
            .as_str(),
        "APP_CORE-12"
    );
    for url in [
        "https://issue/APP-12",
        "jiradesk://user@issue/APP-12",
        "jiradesk://issue:81/APP-12",
        "jiradesk://issue/../APP-12",
        "jiradesk://issue/app-12",
        "jiradesk://issue/APP-12/",
        "jiradesk://issue/APP-12?edit=true",
        "jiradesk://issue/APP-12#comment",
        "jiradesk://issue/%41PP-12",
        "jiradesk://issue/APP-12\r",
        "jiradesk://issue/APP-12/OTHER-1",
        "jiradesk://issue/",
    ] {
        assert!(issue_link(url).is_none(), "{url:?}");
    }
    assert!(issue_link(&format!("jiradesk://issue/A-{}", "9".repeat(256))).is_none());
}

#[cfg(feature = "ui-automation")]
mod headless {
    use super::*;
    use nsh_core::Checked;
    use nsh_engine::EngineConfig;

    #[test]
    fn desktop_fixture_opens_one_visible_window_and_quits_on_close() -> Result<(), String> {
        use nsh_core::platform::{Idiom, Os};
        for os in [Os::MacOs, Os::Linux] {
            let (root, options) = launch(Some("workspace-compact".into()));
            assert_eq!(options.size, (720, 900));
            let mut config = EngineConfig::new(root);
            config.environment.os = os;
            config.environment.idiom = Idiom::Desktop;
            let (mut app, network, storage) =
                crate::ui_test::start_isolated(config).expect("fixture");
            app.wait_for("id:jira-desk-root")?;
            assert_eq!(app.window_ids()?, ["main"]);
            let state = app
                .window_state("main")?
                .expect("declared workspace window");
            assert!(state.visible);
            assert_eq!(state.content_bounds.size, Size::new(px(720.0), px(900.0)));
            app.press_window_close("main")?;
            assert!(app.quit());
            assert!(network.requests().is_empty());
            assert!(storage.entries().is_empty());
        }
        Ok(())
    }

    fn fixture_desktop(background: bool) -> Desktop {
        Desktop {
            window: stored(current_window()),
            owner: Owner::current(),
            background: signal(background),
            confirming: signal(false),
            login: signal(login::Status::Ready(false)),
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn closing_to_background_and_reopening_target_the_workspace() -> Result<(), String> {
        #[component]
        fn BackgroundRoot() -> impl IntoElement {
            install_window_handlers(WorkspaceContext::new(), fixture_desktop(true));
            text("Workspace")
        }
        let live = launch(None).0;
        let root = nsh_testing::windowed_root::<BackgroundRoot>()
            .main_window(live.main_window_ref().expect("live defaults").clone());
        let mut config = EngineConfig::new(root);
        config.environment.os = nsh_core::platform::Os::MacOs;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let mut app = crate::ui_test::start(config).expect("fixture");
        app.wait_for("text:Workspace")?;
        app.press_window_close("main")?;
        assert!(!app.quit());
        assert!(!app.window_state("main")?.expect("hidden workspace").visible);
        app.reopen()?;
        assert!(app.window_state("main")?.expect("workspace").focused);
        Ok(())
    }

    #[component]
    fn FullPreferencesRoot() -> impl IntoElement {
        let context = WorkspaceContext::new();
        Storage::set_item("x", "x".repeat(nsh_core::storage::QUOTA - 1))
            .expect("fill fixture storage");
        provide_context(fixture_desktop(false));
        view()
            .flex_col()
            .child(settings(context))
            .child(text(move || context.status.get()))
    }

    #[test]
    fn full_preferences_keep_background_setting_off_and_explain_recovery() -> Result<(), String> {
        let config = EngineConfig::new(Root::of::<FullPreferencesRoot>());
        let mut app = crate::ui_test::start(config).expect("fixture");
        let toggle = "id:desktop-background";
        app.wait_for(toggle)?;
        app.press(toggle)?;
        app.wait_for("text:Background setting unchanged. Settings storage is full. Report this at github.com/vsrnth/jira-gpui/issues")?;
        assert_eq!(
            app.screen().accessibility_state(toggle)?.checked,
            Some(Checked::False)
        );
        Ok(())
    }

    #[component]
    fn DesktopRoot() -> impl IntoElement {
        let context = WorkspaceContext::new();
        context.settings_category.set("desktop".into());
        crate::secondary::render_settings(context, signal(false))
    }

    #[test]
    fn settings_controls_are_accessible_bounded_and_local_in_preview() {
        for width in [720.0, 1040.0] {
            let mut config = EngineConfig::new(Root::of::<DesktopRoot>());
            config.viewport = Size::new(px(width), px(760.0));
            config.environment.window = config.viewport;
            let (mut app, network, storage) =
                crate::ui_test::start_isolated(config).expect("fixture");
            app.wait_for("id:desktop-preferences")
                .expect("Desktop settings");
            for id in ["desktop-background", "desktop-login"] {
                let selector = format!("id:{id}");
                let checked = |app: &nsh_testing::Headless| {
                    app.screen()
                        .accessibility_state(&selector)
                        .expect("checkbox")
                        .checked
                };
                assert_eq!(checked(&app), Some(Checked::False));
                app.press(&selector).expect("switch on");
                assert_eq!(checked(&app), Some(Checked::True));
                app.press(&selector).expect("switch off");
                assert_eq!(checked(&app), Some(Checked::False));
                let nodes = app.screen().layout_nodes();
                let node = nodes
                    .iter()
                    .find(|node| node.test_id.as_deref() == Some(id))
                    .expect("checkbox");
                assert!(!node.hidden);
                assert!(node.bounds.size.width.0 > 100.0 && node.bounds.size.height.0 >= 16.0);
                assert!(
                    node.bounds.origin.x.0 >= 0.0
                        && node.bounds.origin.x.0 + node.bounds.size.width.0 <= width + 1.0
                );
            }
            assert!(
                app.screen()
                    .matches("id:app-update-check")
                    .expect("update control")
            );
            assert!(network.requests().is_empty());
            assert!(storage.entries().is_empty());
        }
    }

    #[component]
    fn LinkRoot() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let routed = signal(0);
        context.actions.update(move |actions| {
            actions.open_issues = std::rc::Rc::new(move || routed.update(|n| *n += 1));
        });
        listen_for_links(context);
        view()
            .flex_col()
            .child(text(move || {
                let key = context
                    .pending_issue_key
                    .get()
                    .map_or_else(String::new, |key| key.to_string());
                format!("Pending {key}, opened {}", routed.get())
            }))
            .child(
                nsh_base::button()
                    .test_id("configure")
                    .child(text("Sign in"))
                    .on_press(move |_: &()| context.configured.set(true)),
            )
    }

    #[test]
    fn links_wait_for_sign_in_and_route_only_valid_issue_keys() {
        let config = EngineConfig::new(Root::of::<LinkRoot>().url_schemes([SCHEME]));
        let (mut app, network, _) = crate::ui_test::start_isolated(config).expect("fixture");
        app.send_url_scheme("jiradesk://issue/APP-1");
        app.wait_for("text:Pending APP-1, opened 0")
            .expect("link waits");
        app.press("id:configure").expect("local sign in");
        app.open_with_url("jiradesk://issue/APP-2?comment=bad")
            .expect("invalid link");
        assert!(
            app.screen()
                .matches("text:Pending APP-1, opened 0")
                .expect("unchanged")
        );
        app.open_with_url("jiradesk://issue/APP-3")
            .expect("valid link");
        app.wait_for("text:Pending APP-3, opened 1")
            .expect("routed once");
        assert!(network.requests().is_empty());
    }

    #[component]
    fn ConfirmRoot() -> impl IntoElement {
        let result = signal("Waiting");
        view()
            .flex_col()
            .child(
                nsh_base::button()
                    .test_id("quit")
                    .child(text("Quit"))
                    .on_press(move |_: &()| {
                        spawn(async move {
                            result.set(if confirm_discard().await {
                                "Discard"
                            } else {
                                "Keep"
                            });
                        });
                    }),
            )
            .child(text(move || result.get()))
    }

    #[test]
    fn quit_requires_an_explicit_discard_action() {
        let mut app =
            crate::ui_test::start(EngineConfig::new(Root::of::<ConfirmRoot>())).expect("fixture");
        app.answer_dialogs_myself();
        app.wait_for("id:quit").expect("quit");
        for (answer, result) in [
            (nsh_testing::DialogAnswer::Dismiss, "Keep"),
            (
                nsh_testing::DialogAnswer::Press("Keep editing".into()),
                "Keep",
            ),
            (
                nsh_testing::DialogAnswer::Press("Discard and quit".into()),
                "Discard",
            ),
        ] {
            app.press("id:quit").expect("quit");
            assert_eq!(
                app.pending_dialog().expect("prompt").title.as_deref(),
                Some("Discard unsent comments?")
            );
            app.answer_dialog(answer).expect("answer");
            app.wait_for(&format!("text:{result}"))
                .expect("correct response");
        }
    }
}
