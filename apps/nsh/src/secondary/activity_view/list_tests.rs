//! Local, isolated large-list fixtures for the two secondary screens.
use super::*;
use crate::{live_workspace::CachedWorkspace, sample_data, secondary::render_team};
use jira_domain::{EventId, IssueKey};
use nsh_engine::{EngineConfig, Root};
use nsh_testing::windowed_root;

const COUNT: usize = 1000;
const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 760.0;

fn tickets() -> CachedWorkspace {
    let template = &sample_data::sample_issues()[0];
    let update = &sample_data::sample_updates()[0];
    let (issues, events) = (1..=COUNT)
        .map(|i| {
            let mut issue = template.clone();
            issue.id = IssueId::new(format!("row-{i:04}")).expect("fixture ID");
            issue.key = IssueKey::new(format!("LIST-{i}")).expect("fixture key");
            issue.summary = format!("Review changes for ticket {i}");
            let mut event = update.clone();
            event.id = EventId::new(format!("event-{i}")).expect("fixture event");
            event.issue_id = issue.id.clone();
            event.issue_key = issue.key.clone();
            (issue, event)
        })
        .unzip();
    CachedWorkspace { issues, events }
}

#[component]
fn LargeActivity() -> impl IntoElement {
    let context = WorkspaceContext::new();
    context
        .window_width
        .set(nsh_core::element::window().width.0);
    context.cached.set(tickets());
    context.actions.update(|actions| {
        actions.mark_read = Rc::new(move |ids, read, _| {
            assert!(read);
            context.cached.update(|cache| {
                for event in &mut cache.events {
                    if ids.contains(&event.id) {
                        event.mark_read();
                    }
                }
            });
        });
    });
    context.users.set(sample_data::sample_users());
    render_updates(context, signal(false))
}

#[component]
fn ExpandableActivity() -> impl IntoElement {
    let context = WorkspaceContext::new();
    context.window_width.set(WIDTH);
    let mut cache = tickets();
    let mut second = cache.events[0].clone();
    second.id = EventId::new("additional-event").expect("extra fixture event");
    second.kind = jira_domain::UpdateKind::IssueAddedToView;
    cache.events.insert(1, second);
    context.cached.set(cache);
    render_updates(context, signal(false))
}

#[component]
fn LargeTeam() -> impl IntoElement {
    let context = WorkspaceContext::new();
    context
        .window_width
        .set(nsh_core::element::window().width.0);
    context.team_cached.set(tickets());
    context.users.set(sample_data::sample_users());
    render_team(context, signal(false))
}

fn start(root: Root, width: f32) -> nsh_testing::Headless {
    let mut config = EngineConfig::new(root);
    config.viewport = Size::new(px(width), px(HEIGHT));
    config.environment.window = config.viewport;
    let mut app = crate::ui_test::start(config).expect("isolated fixture starts");
    app.wait_for("text:LIST-1").expect("first ticket rendered");
    app
}

fn rows(app: &nsh_testing::Headless, row_id: &str) -> usize {
    app.screen()
        .layout_nodes()
        .iter()
        .filter(|node| node.test_id.as_deref() == Some(row_id))
        .count()
}

// Pick a fully visible key, independent of font metrics, overscan and recycled cell order.
fn scrolled_ticket(
    app: &mut nsh_testing::Headless,
    list: &str,
    row: &str,
) -> Result<String, String> {
    assert!((1..=48).contains(&rows(app, row)));
    assert!(!app.screen().matches("text:LIST-1000")?);
    app.scroll(list, px(3600.0))?;
    assert!((1..=48).contains(&rows(app, row)));
    let nodes = app.screen().layout_nodes();
    let ticket = nodes
        .iter()
        .filter(|node| {
            let rect = node.bounds;
            !node.hidden
                && rect.origin.y.0 > 320.0
                && rect.origin.y.0 + rect.size.height.0 < HEIGHT - 100.0
                && rect.origin.x.0 >= 0.0
                && rect.origin.x.0 + rect.size.width.0 <= WIDTH
        })
        .find_map(|node| {
            node.text
                .as_ref()?
                .text
                .text
                .strip_prefix("LIST-")?
                .parse::<usize>()
                .ok()
        })
        .expect("a visible ticket fills the scrolled viewport");
    assert!(ticket > 10, "scrolled to a later row");
    Ok(format!("LIST-{ticket}: Review changes for ticket {ticket}"))
}

#[test]
fn recycled_compact_team_row_opens_its_ticket() -> Result<(), String> {
    let mut app = start(Root::of::<LargeTeam>(), WIDTH);
    let label = scrolled_ticket(&mut app, "id:team-compact-list", "team-ticket-select")?;
    app.press(&format!("label:{label}"))?;
    let (key, summary) = label.split_once(": ").expect("ticket and summary");
    assert!(
        app.screen()
            .matches(&format!("id:team-issue-detail >> text:{key}"))?
    );
    assert!(
        app.screen()
            .matches(&format!("id:team-issue-detail >> text:{summary}"))?
    );
    app.press("id:team-detail-back")?;
    assert!(app.screen().matches("id:team-compact-list")?);
    Ok(())
}

#[test]
fn recycled_activity_row_selects_and_marks_only_its_group_read() -> Result<(), String> {
    let mut app = start(Root::of::<LargeActivity>(), 1280.0);
    let label = scrolled_ticket(&mut app, "id:update-list", "update-group")?;
    let select = format!("label:Select activity {label}");
    app.press(&select)?;
    assert!(app.screen().selected(&select)?);
    assert!(
        app.screen()
            .matches("id:update-reading-pane >> id:update-pane-mark-read")?
    );
    app.press(&format!("label:{label} >> id:update-mark-read"))?;
    assert!(app.screen().matches("text:Unread · 999")?);
    assert!(!app.screen().matches("id:update-pane-mark-read")?);
    assert!(!app.screen().matches(&select)?);
    let (key, _) = label.split_once(": ").expect("ticket key");
    app.press("id:updates-filter-all")?;
    app.type_text("id:updates-search", key)?;
    assert!(app.screen().selected(&select)?);
    assert!(
        app.screen()
            .matches(&format!("label:{label} >> text:Read"))?
    );
    Ok(())
}

#[test]
fn expanded_activity_group_keeps_its_height_and_identity_after_recycling() -> Result<(), String> {
    let mut app = start(Root::of::<ExpandableActivity>(), WIDTH);
    let group_height = |app: &nsh_testing::Headless| {
        app.screen()
            .layout_nodes()
            .iter()
            .filter(|node| node.test_id.as_deref() == Some("update-group") && !node.hidden)
            .min_by(|a, b| a.bounds.origin.y.0.total_cmp(&b.bounds.origin.y.0))
            .expect("first mounted group")
            .bounds
            .size
            .height
            .0
    };
    let initial = group_height(&app);
    app.press("id:update-expand")?;
    assert!(group_height(&app) > initial);
    app.scroll("id:update-list", px(3600.0))?;
    assert!(!app.screen().matches("text:Show fewer")?);
    app.scroll("id:update-list", px(-4000.0))?;
    assert!(
        app.screen()
            .matches("label:LIST-1: Review changes for ticket 1 >> text:Show fewer")?
    );
    assert!(group_height(&app) > initial);
    app.press("id:update-expand")?;
    assert!((group_height(&app) - initial).abs() <= 1.0);
    Ok(())
}

fn desktop(root: Root, width: f32) -> nsh_testing::Headless {
    let mut config = EngineConfig::new(root);
    config.viewport = Size::new(px(width), px(HEIGHT));
    config.environment.window = config.viewport;
    config.environment.os = nsh_core::platform::Os::MacOs;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    crate::ui_test::start(config).expect("isolated desktop fixture")
}

#[component]
fn KeyboardReadAction() -> impl IntoElement {
    let count = signal(0);
    view()
        .items_start()
        .child(activity_mark_read_button(
            MarkReadLocation::List,
            vec![EventId::new("local-only").expect("valid fixture ID")],
            Rc::new(move |ids, read, cue| {
                assert!(read && cue.is_none());
                assert_eq!(ids.len(), 1);
                count.update(|marked| *marked += 1);
            }),
            Some(Rc::new(|| panic!("keyboard activation must not animate"))),
        ))
        .child(text(move || format!("Read actions: {}", count.get())))
}

#[test]
fn activity_read_action_is_keyboard_reachable_and_fires_once() -> Result<(), String> {
    let mut app = desktop(windowed_root::<KeyboardReadAction>(), 320.0);
    app.wait_for("role:button[Mark read]")?;
    let action = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.test_id.as_deref() == Some("update-mark-read"))
        .expect("read action");
    assert!((28.0..=32.0).contains(&action.bounds.size.width.0));
    assert!((28.0..=32.0).contains(&action.bounds.size.height.0));
    app.hover("id:update-mark-read")?;
    app.run_for(Duration::from_millis(650))?;
    assert!(app.screen().matches("text:Mark read")?);
    app.press_key("tab")?;
    app.press_key("enter")?;
    assert!(app.screen().matches("text:Read actions: 1")?);
    Ok(())
}

#[test]
fn empty_activity_reader_prompt_stays_centered_until_selection() -> Result<(), String> {
    let mut app = desktop(windowed_root::<LargeActivity>(), 1280.0);
    app.wait_for("label:Select an activity to read its local issue details")?;
    let nodes = app.screen().layout_nodes();
    let bounds = |id| {
        nodes
            .iter()
            .find(|n| n.test_id.as_deref() == Some(id) && !n.hidden)
            .expect("visible reader")
            .bounds
    };
    let pane = bounds("update-reading-empty");
    let prompt = bounds("activity-reader-prompt");
    let centered = |start: Points, length: Points| start.0 + length.0 * 0.5;
    assert!(
        (centered(pane.origin.x, pane.size.width) - centered(prompt.origin.x, prompt.size.width))
            .abs()
            < 3.0
    );
    assert!(
        (centered(pane.origin.y, pane.size.height) - centered(prompt.origin.y, prompt.size.height))
            .abs()
            < 50.0
    );
    app.press("id:update-select-issue >> nth=0")?;
    app.wait_for("id:update-reading-pane")?;
    assert!(!app.screen().matches("id:activity-reader-prompt")?);
    Ok(())
}

#[test]
fn compact_ticket_hints_follow_the_hovered_summary() -> Result<(), String> {
    for root in [
        windowed_root::<LargeActivity>(),
        windowed_root::<LargeTeam>(),
    ] {
        let mut app = desktop(root, WIDTH);
        let summary = "text:Review changes for ticket 1";
        let tooltip = "text:LIST-1: Review changes for ticket 1";
        app.wait_for(summary)?;
        assert!(!app.screen().matches(tooltip)?);
        app.hover(summary)?;
        app.run_for(Duration::from_millis(650))?;
        assert!(app.screen().matches(tooltip)?);
        app.hover("text:Review changes for ticket 2")?;
        assert!(!app.screen().matches(tooltip)?);
    }
    Ok(())
}

#[test]
fn team_table_hover_discloses_single_line_summary() -> Result<(), String> {
    let mut app = desktop(windowed_root::<LargeTeam>(), 1280.0);
    let summary = "text:Review changes for ticket 2";
    app.wait_for(summary)?;
    assert_eq!(app.screen().count(summary)?, 1);
    app.hover(summary)?;
    app.run_for(Duration::from_millis(650))?;
    assert_eq!(app.screen().count(summary)?, 2);
    app.hover("id:team-refresh")?;
    assert_eq!(app.screen().count(summary)?, 1);
    Ok(())
}

// cargo test-ui --lib benchmark_secondary_lists -- --ignored --nocapture --test-threads=1
#[test]
#[ignore = "manual local timings, no wall-clock thresholds"]
fn benchmark_secondary_lists() {
    for (root, list, row) in [
        (
            Root::of::<LargeActivity>(),
            "id:update-list",
            "update-group",
        ),
        (
            Root::of::<LargeTeam>(),
            "id:team-compact-list",
            "team-ticket-select",
        ),
    ] {
        for repeat in 1..=3 {
            let begin = Instant::now();
            let mut app = start(root.clone(), WIDTH);
            let startup = begin.elapsed();
            let initial = rows(&app, row);
            let begin = Instant::now();
            app.scroll(list, px(1200.0)).expect("scroll forward");
            let forward = begin.elapsed();
            let scrolled = rows(&app, row);
            let begin = Instant::now();
            app.scroll(list, px(-1200.0)).expect("scroll back");
            let back = begin.elapsed();
            eprintln!(
                "{list} n={COUNT} run={repeat} start={startup:?} forward={forward:?} back={back:?} mounted={initial}/{scrolled}"
            );
        }
    }
}
