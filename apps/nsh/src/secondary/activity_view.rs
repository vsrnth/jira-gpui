use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use jira_domain::{Issue, IssueId};
use nsh_base::button;
use nsh_core::prelude::*;

use crate::{
    layout::{ACCENT_TEXT, HAIRLINE, PANEL, SECONDARY_TEXT, SELECTED, SUBTLE},
    presentation::{
        IssueStatusFilter, UpdateFilter, UpdateGroupViewModel, compact_update_rows,
        update_group_event_ids,
    },
    workspace::WorkspaceContext,
};

use super::updates::{unread_event_count, unread_ticket_count, visible_update_group_indices};
use super::{action_button, compact_header};

const UNREAD_FILTER_COUNT_WIDTH: f32 = 96.0;
const READ_SUCCESS_CUE_DURATION: Duration = Duration::from_millis(140);

#[derive(Default)]
struct ReadSuccessCueGate {
    eligible_at: Option<Instant>,
}

impl ReadSuccessCueGate {
    fn begin_if_eligible(&mut self, now: Instant) -> bool {
        if self
            .eligible_at
            .is_some_and(|eligible_at| now < eligible_at)
        {
            return false;
        }
        self.eligible_at = Some(now + READ_SUCCESS_CUE_DURATION);
        true
    }
}

fn activity_count_label(visible_issues: usize, unread_count: usize) -> String {
    let issue_label = if visible_issues == 1 {
        "issue"
    } else {
        "issues"
    };
    let event_label = if unread_count == 1 {
        "unread event"
    } else {
        "unread events"
    };
    format!("{visible_issues} {issue_label} shown · {unread_count} {event_label} total")
}

#[cfg(test)]
mod tests {
    use super::{ReadSuccessCueGate, activity_count_label, description_preview};
    use std::time::{Duration, Instant};

    #[test]
    fn description_preview_only_marks_longer_text_and_respects_unicode() {
        let exact = "界".repeat(1_200);
        assert_eq!(description_preview(&exact), (exact.clone(), false));
        assert_eq!(
            description_preview(&format!("{exact}界")),
            (format!("{exact}…"), true)
        );
        let words = "界".repeat(1_198);
        assert_eq!(
            description_preview(&format!("{words} 終わり")),
            (format!("{words}…"), true)
        );
    }

    #[test]
    fn activity_count_label_singularizes_issue_and_unread_event_independently() {
        assert_eq!(
            activity_count_label(1, 1),
            "1 issue shown · 1 unread event total"
        );
        assert_eq!(
            activity_count_label(1, 2),
            "1 issue shown · 2 unread events total"
        );
        assert_eq!(
            activity_count_label(2, 1),
            "2 issues shown · 1 unread event total"
        );
        assert_eq!(
            activity_count_label(0, 0),
            "0 issues shown · 0 unread events total"
        );
    }

    #[test]
    fn read_success_cue_coalesces_overlapping_completions_and_allows_later_pulses() {
        let start = Instant::now();
        let mut gate = ReadSuccessCueGate::default();

        assert!(gate.begin_if_eligible(start));
        assert!(!gate.begin_if_eligible(start + Duration::from_millis(70)));
        assert!(!gate.begin_if_eligible(start + Duration::from_millis(139)));
        assert!(gate.begin_if_eligible(start + Duration::from_millis(140)));
        assert!(gate.begin_if_eligible(start + Duration::from_millis(280)));
    }
}

#[cfg(all(test, feature = "ui-automation"))]
mod geometry_tests {
    use super::*;
    use crate::{live_workspace::CachedWorkspace, sample_data::sample_users};
    use jira_domain::{EventId, IssueId};
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn ActivityReadingFixture() -> impl IntoElement {
        use crate::sample_data::{FixtureData, fixture_issues, sample_updates};
        let context = WorkspaceContext::new();
        context
            .window_width
            .set(nsh_core::element::window().width.0);
        let mut events = sample_updates();
        events[1].mark_read();
        context.cached.set(CachedWorkspace {
            issues: fixture_issues(FixtureData::Wide),
            events,
        });
        render_updates(context, signal(false))
    }

    #[test]
    fn activity_counts_and_description_follow_the_reading_scale() -> Result<(), String> {
        let mut config = EngineConfig::new(Root::of::<ActivityReadingFixture>());
        config.viewport = Size::new(px(1440.0), px(900.0));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config).expect("local activity fixture");
        app.wait_for("id:updates-filter-all")?;
        app.press("id:updates-filter-all")?;
        let select =
            "label:Select activity DESK-184: Surface Jira update notifications in the desktop feed";
        for selector in [
            "text:3 issues shown · 2 unread events total",
            &format!("{select} >> text:1 unread"),
        ] {
            assert!(
                app.screen()
                    .span_style(selector)?
                    .font_variant
                    .has(nsh_core::FontVariant::TABULAR_NUMS)
            );
        }
        assert_eq!(
            app.screen()
                .span_style("id:update-select-issue >> text:Read")?
                .font_size,
            px(12.0)
        );
        app.press(select)?;
        app.wait_for("id:update-reading-pane >> text:Developer Experience  /  DESK-184")?;
        for scale in [1.0, 1.5] {
            app.set_environment("scale text", |env| env.font_scale = scale)?;
            let nodes = app.screen().layout_nodes();
            let timeline = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("update-timeline"))
                .expect("update timeline")
                .bounds;
            let body = nodes
                .iter()
                .filter_map(|node| node.text.as_ref())
                .find(|body| {
                    body.text
                        .text
                        .starts_with("This canonical Jira description")
                })
                .expect("wide description");
            let style = body.text.spans[0].style;
            assert_eq!(style.font_size, px(14.0 * scale));
            assert_eq!(style.line_height, px(21.0 * scale));
            assert!((body.content.left().0 - timeline.left().0).abs() <= 1.0);
            assert!((body.content.right().0 - timeline.right().0).abs() <= 1.0);
            assert!(body.content.size.height.0 >= 3.0 * style.line_height.0);
            assert!(app.screen().selected(select)?);
        }
        Ok(())
    }

    fn events_with_unread_count(count: usize) -> Vec<jira_domain::UpdateEvent> {
        let template = crate::sample_data::sample_updates()[0].clone();
        (0..count)
            .map(|index| {
                let mut event = template.clone();
                event.id = EventId::new(format!("activity-count-{index}"))
                    .expect("fixture event ID is valid");
                event.issue_id = IssueId::new(format!("activity-ticket-{index}"))
                    .expect("fixture issue ID is valid");
                event
            })
            .collect()
    }

    #[component]
    fn ActivityToolbarFixtureRoot() -> impl IntoElement {
        let context = WorkspaceContext::new();
        context.cached.set(CachedWorkspace {
            issues: crate::sample_data::sample_issues(),
            events: events_with_unread_count(9),
        });
        context.users.set(sample_users());
        let cached = context.cached;
        view()
            .flex_col()
            .child(activity_toolbar(
                activity_feed(context),
                signal(String::new()),
                signal(UpdateFilter::Unread),
                signal(IssueStatusFilter::All),
                animated_value(0.0),
            ))
            .child(
                button()
                    .test_id("fixture-count-10")
                    .accessibility_label("Set fixture unread count to 10")
                    .child(text("Set count to 10"))
                    .on_press(move |_: &()| {
                        cached.set(CachedWorkspace {
                            issues: crate::sample_data::sample_issues(),
                            events: events_with_unread_count(10),
                        });
                    }),
            )
            .child(
                button()
                    .test_id("fixture-count-100")
                    .accessibility_label("Set fixture unread count to 100")
                    .child(text("Set count to 100"))
                    .on_press(move |_: &()| {
                        cached.set(CachedWorkspace {
                            issues: crate::sample_data::sample_issues(),
                            events: events_with_unread_count(100),
                        });
                    }),
            )
            .into_element()
    }

    #[test]
    fn unread_count_reservation_keeps_filters_stable_at_narrow_and_wide_toolbar_widths() {
        for width in [390.0, 1440.0] {
            let mut config = EngineConfig::new(Root::of::<ActivityToolbarFixtureRoot>());
            config.viewport = Size::new(px(width), px(900.0));
            config.environment.window = config.viewport;
            let mut app =
                crate::ui_test::start(config).expect("activity toolbar fixture starts locally");
            app.wait_for("id:updates-filter-all")
                .expect("All filter is rendered");

            let initial_all = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("updates-filter-all"))
                .expect("All filter has a stable layout node")
                .bounds;
            assert!(app.screen().texts().contains(&"Unread · 9"));
            assert!(
                app.screen()
                    .matches("text:Unread · 9")
                    .expect("fixture screen query succeeds")
            );
            assert!(
                app.screen()
                    .accessibility_state("id:updates-filter-unread")
                    .expect("fixture screen query succeeds")
                    .selected
            );

            for (control, label) in [
                ("fixture-count-10", "Unread · 10"),
                ("fixture-count-100", "Unread · 100"),
            ] {
                app.press(&format!("id:{control}"))
                    .expect("fixture changes unread count locally");
                assert!(app.screen().texts().contains(&label));
                assert!(
                    app.screen()
                        .matches(&format!("text:{label}"))
                        .expect("fixture screen query succeeds")
                );
                let updated_all = app
                    .screen()
                    .layout_nodes()
                    .into_iter()
                    .find(|node| node.test_id.as_deref() == Some("updates-filter-all"))
                    .expect("All filter has a stable layout node")
                    .bounds;
                assert_eq!(
                    updated_all, initial_all,
                    "All filter geometry stays fixed at {width}pt"
                );
                assert!(
                    app.screen()
                        .accessibility_state("id:updates-filter-unread")
                        .expect("fixture screen query succeeds")
                        .selected
                );
            }
            assert!(initial_all.origin.x.0 >= 0.0);
            assert!(initial_all.origin.x.0 + initial_all.size.width.0 <= width);
        }
    }
}

fn toggle_status_filter(
    current: IssueStatusFilter,
    option: IssueStatusFilter,
) -> IssueStatusFilter {
    if option.is_all() {
        return IssueStatusFilter::All;
    }
    let mut selected = current.values();
    if selected.contains(&option) {
        selected.retain(|value| *value != option);
    } else {
        selected.push(option);
    }
    IssueStatusFilter::from_values(selected)
}

pub(crate) fn activity_header(context: WorkspaceContext) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_4()
        .child(
            text("Activity")
                .role(AccessibilityRole::Header)
                .text_size(px(16.0))
                .font_weight(FontWeight(600)),
        )
        .child(view().max_w(relative(1.0)).child(super::toolbar_action(
            "Mark all activity as read",
            "updates-mark-all-read",
            move || (context.actions.get().mark_all_read)(),
        )))
        .child(
            text("Includes updates hidden by filters.")
                .test_id("updates-mark-all-scope")
                .max_w(relative(1.0))
                .text_size(px(12.0))
                .text_color(SECONDARY_TEXT),
        )
        .into_element()
}

enum MarkReadLocation {
    List,
    Reader,
}

fn activity_mark_read_button(
    location: MarkReadLocation,
    event_ids: Vec<jira_domain::EventId>,
    mark_read: crate::workspace::MarkReadAction,
    read_success_cue: Option<Rc<dyn Fn()>>,
) -> AnyElement {
    let (label, id) = match location {
        MarkReadLocation::List => ("Mark read", "update-mark-read"),
        MarkReadLocation::Reader => ("Mark activity read", "update-pane-mark-read"),
    };
    view()
        .test_id(id)
        .flex_shrink_0()
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label(label)
        .tooltip(crate::layout::hint(label))
        .items_center()
        .justify_center()
        .min_h(px(30.0))
        .min_w(px(30.0))
        .rounded_md()
        .text_color(SECONDARY_TEXT)
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .child(match location {
            MarkReadLocation::List => canvas(
                Painter::new()
                    .line_width(1.5)
                    .line_cap(nsh_core::canvas::LineCap::Round)
                    .line_join(nsh_core::canvas::LineJoin::Round)
                    .stroke_style_from_view(nsh_core::SvgPaint::CurrentColor)
                    .stroke_svg("M2 6L8 2L14 6V12.5Q14 14 12.5 14H3.5Q2 14 2 12.5ZM2 6L8 10L14 6"),
            )
            .w(px(16.0))
            .h(px(16.0))
            .accessibility_elements_hidden(true)
            .pointer_events(PointerEvents::None)
            .into_element(),
            MarkReadLocation::Reader => text(label)
                .px_2()
                .text_size(px(13.0))
                .font_weight(FontWeight(500))
                .into_element(),
        })
        .on_press(move |event: &PressEvent| {
            let cue = if event.clicks > 0 {
                read_success_cue.as_ref().map(|read_success_cue| {
                    let read_success_cue = read_success_cue.clone();
                    Box::new(move || read_success_cue()) as Box<dyn FnOnce()>
                })
            } else {
                None
            };
            mark_read(event_ids.clone(), true, cue);
        })
        .into_element()
}

/// Activity feed with issue grouping, unread filtering, text/status filtering, and read actions.
pub(crate) fn render_updates(context: WorkspaceContext, desktop_rail: Signal<bool>) -> AnyElement {
    let cue_owner = Owner::current();
    let cue_opacity = animated_value(0.0);
    let cue_gate = std::cell::RefCell::new(ReadSuccessCueGate::default());
    let read_success_cue: Rc<dyn Fn()> = Rc::new(move || {
        if cue_owner.is_live() && cue_gate.borrow_mut().begin_if_eligible(Instant::now()) {
            cue_opacity.set(0.16);
            cue_opacity.timing(
                0.0,
                READ_SUCCESS_CUE_DURATION.as_millis() as f32,
                crate::layout::UI_EASE_OUT,
            );
        }
    });
    let query = signal(String::new());
    let update_filter = signal(UpdateFilter::Unread);
    let status_filter = signal(IssueStatusFilter::All);
    let expanded = signal(HashSet::<IssueId>::new());
    let selected_issue = signal(None::<IssueId>);
    let list_width = context.activity_width;
    let feed = activity_feed(context);
    let visible = computed(move || {
        context.cached.with(|cache| {
            Rc::new(visible_update_group_indices(
                &feed.get().groups,
                &cache.issues,
                update_filter.get(),
                &query.get(),
                status_filter.get(),
            ))
        })
    });
    let empty = computed(move || {
        if !visible.with(|rows| rows.is_empty()) {
            return None;
        }
        let feed = feed.get();
        Some(if feed.groups.is_empty() {
            EmptyActivity {
                list: "No cached activity",
                reader: "No updates yet",
                guidance: "Refresh Jira to check for updates.",
            }
        } else if update_filter.get() == UpdateFilter::Unread
            && unread_ticket_count(&feed.groups) == 0
        {
            EmptyActivity {
                list: "No unread activity",
                reader: "You’re all caught up",
                guidance: "Choose All to see updates you’ve read.",
            }
        } else {
            EmptyActivity {
                list: "No matching activity",
                reader: "No updates match these filters",
                guidance: "Change your search or filters to see more updates.",
            }
        })
    });

    view()
        .test_id("updates-screen")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .bg(SUBTLE)
        .child(compact_header(desktop_rail, move || {
            activity_header(context)
        }))
        .child(dynamic(move || {
            if crate::layout::compact(context.window_width.get()) {
                if let Some(issue_id) = selected_issue.get() {
                    mobile_reading_pane(
                        activity_reader(context, feed, selected_issue, Some(issue_id), empty, None),
                        selected_issue,
                    )
                } else {
                    view()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(activity_toolbar(
                            feed,
                            query,
                            update_filter,
                            status_filter,
                            cue_opacity,
                        ))
                        .child(activity_list(
                            context,
                            feed,
                            visible,
                            empty,
                            selected_issue,
                            expanded,
                            true,
                            read_success_cue.clone(),
                        ))
                        .into_element()
                }
            } else {
                let list = view()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(activity_toolbar(
                        feed,
                        query,
                        update_filter,
                        status_filter,
                        cue_opacity,
                    ))
                    .child(activity_list(
                        context,
                        feed,
                        visible,
                        empty,
                        selected_issue,
                        expanded,
                        false,
                        read_success_cue.clone(),
                    ));
                crate::layout::split_panes_body(
                    list,
                    activity_reader(
                        context,
                        feed,
                        selected_issue,
                        None,
                        empty,
                        Some(read_success_cue.clone()),
                    ),
                    list_width,
                    context.window_width,
                    "updates-reading-divider",
                )
            }
            .into_element()
        }))
        .into_element()
}

// Group once per cache or identity change, shared by both badges, the list and the reader.
#[derive(PartialEq)]
struct ActivityFeed {
    groups: Vec<UpdateGroupViewModel>,
    issue_types: HashMap<IssueId, String>,
}

fn activity_feed(context: WorkspaceContext) -> Memo<Rc<ActivityFeed>> {
    computed(move || {
        context.cached.with(|cache| {
            Rc::new(ActivityFeed {
                groups: context.users.with(|users| {
                    crate::presentation::update_groups_for_events(
                        &cache.events,
                        &cache.issues,
                        users,
                    )
                }),
                issue_types: cache
                    .issues
                    .iter()
                    .map(|issue| (issue.id.clone(), issue.issue_type.name.clone()))
                    .collect(),
            })
        })
    })
}

fn activity_filter() -> nsh_base::ButtonElement {
    button()
        .selected_style(|style| {
            style
                .bg(SELECTED)
                .text_color(ACCENT_TEXT)
                .font_weight(FontWeight(600))
        })
        .px(px(6.0))
        .min_h(px(26.0))
        .min_w(px(30.0))
        .items_center()
        .justify_center()
        .rounded_md()
        .text_size(px(12.0))
        .text_color(SECONDARY_TEXT)
        .font_weight(FontWeight(500))
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
}

fn activity_toolbar(
    feed: Memo<Rc<ActivityFeed>>,
    query: Signal<String>,
    update_filter: Signal<UpdateFilter>,
    status_filter: Signal<IssueStatusFilter>,
    cue_opacity: AnimatedValue,
) -> AnyElement {
    view()
        .test_id("updates-toolbar")
        .role(AccessibilityRole::Group)
        .label("Activity search and filters")
        .flex_col()
        .gap_2()
        .px_4()
        .pt_3()
        .pb_1()
        .child(
            view()
                .relative()
                .w_full()
                .child(
                    super::field()
                        .test_id("updates-search")
                        .label("Search issues or activity")
                        .placeholder("Search key, summary, or activity")
                        .value(move || query.get())
                        .on_change(move |value: &str| query.set(value.to_owned()))
                        .w_full()
                        .min_h(px(34.0))
                        .pl_8()
                        .pr_2(),
                )
                .child(crate::issues::search_mark()),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child({
                    let filter = update_filter;
                    activity_filter()
                        .test_id("updates-filter-unread")
                        .selected(move || filter.get() == UpdateFilter::Unread)
                        .child(
                            view()
                                .relative()
                                .flex_row()
                                .items_center()
                                .child(
                                    view()
                                        .absolute()
                                        .size_full()
                                        .rounded(px(6.0))
                                        .bg(AdaptiveColor::rgb(0x2673B8, 0x67B2F1))
                                        .pointer_events(PointerEvents::None)
                                        .accessibility_elements_hidden(true)
                                        .bind_opacity(&cue_opacity),
                                )
                                .child(
                                    view()
                                        .test_id("updates-filter-unread-count")
                                        .w(move || {
                                            px(UNREAD_FILTER_COUNT_WIDTH
                                                * nsh_core::element::font_scale())
                                        })
                                        .child(
                                            text(move || {
                                                format!(
                                                    "Unread · {}",
                                                    unread_ticket_count(&feed.get().groups)
                                                )
                                            })
                                            .tabular_nums(),
                                        ),
                                ),
                        )
                        .on_press(move |_: &()| filter.set(UpdateFilter::Unread))
                })
                .child({
                    activity_filter()
                        .test_id("updates-filter-all")
                        .selected(move || update_filter.get() == UpdateFilter::All)
                        .child(
                            text(move || format!("All · {}", feed.get().groups.len()))
                                .w(move || {
                                    px(UNREAD_FILTER_COUNT_WIDTH * nsh_core::element::font_scale())
                                })
                                .tabular_nums(),
                        )
                        .on_press(move |_: &()| update_filter.set(UpdateFilter::All))
                }),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1()
                .children(
                    [
                        ("All statuses", "updates-status-all", IssueStatusFilter::All),
                        ("To do", "updates-status-todo", IssueStatusFilter::ToDo),
                        (
                            "In progress",
                            "updates-status-in-progress",
                            IssueStatusFilter::InProgress,
                        ),
                        ("Done", "updates-status-done", IssueStatusFilter::Done),
                        (
                            "Uncategorized",
                            "updates-status-uncategorized",
                            IssueStatusFilter::Uncategorized,
                        ),
                    ]
                    .into_iter()
                    .map(|(label, id, filter)| {
                        let status_filter_for_click = status_filter;
                        activity_filter()
                            .test_id(id)
                            .accessibility_label(format!("Filter activity status: {label}"))
                            .selected(move || {
                                filter.is_all() && status_filter.get().is_all()
                                    || status_filter.get().values().contains(&filter)
                            })
                            .child(text(label))
                            .on_press(move |_: &()| {
                                status_filter_for_click.update(|selected| {
                                    *selected = toggle_status_filter(*selected, filter)
                                });
                            })
                            .into_element()
                    }),
                ),
        )
        .into_element()
}

#[derive(Clone, Copy, PartialEq)]
struct EmptyActivity {
    list: &'static str,
    reader: &'static str,
    guidance: &'static str,
}

#[allow(clippy::too_many_arguments)]
fn activity_list(
    context: WorkspaceContext,
    feed: Memo<Rc<ActivityFeed>>,
    visible: Memo<Rc<Vec<usize>>>,
    empty: Memo<Option<EmptyActivity>>,
    selected_issue: Signal<Option<IssueId>>,
    expanded: Signal<HashSet<IssueId>>,
    compact: bool,
    read_success_cue: Rc<dyn Fn()>,
) -> AnyElement {
    view()
        .test_id("update-list")
        .role(AccessibilityRole::List)
        .label("Local Jira activity")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            let feed = feed.get();
            let visible = visible.get();
            view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_4()
                        .py_1()
                        .border_b_1()
                        .border_color(HAIRLINE)
                        .child(
                            text(activity_count_label(
                                visible.len(),
                                unread_event_count(&feed.groups),
                            ))
                            .tabular_nums()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .text_color(SECONDARY_TEXT),
                        )
                        .child(if compact {
                            view().into_element()
                        } else {
                            crate::layout::split_pane_controls(
                                context.activity_width,
                                context.window_width,
                            )
                            .into_element()
                        }),
                )
                .child(if let Some(copy) = empty.get() {
                    view()
                        .test_id("activity-list-empty")
                        .flex_1()
                        .min_h(px(0.0))
                        .items_center()
                        .justify_center()
                        .px_4()
                        .gap_1()
                        .child(text(copy.list).font_weight(FontWeight(600)))
                        .child(when(
                            move || compact || selected_issue.with(Option::is_some),
                            move || {
                                text(copy.guidance)
                                    .text_center()
                                    .text_size(px(13.0))
                                    .text_color(SECONDARY_TEXT)
                            },
                        ))
                        .into_element()
                } else {
                    let key_feed = feed.clone();
                    let key_indices = visible.clone();
                    let read_success_cue = read_success_cue.clone();
                    virtual_list(visible.len(), move |position| {
                        let feed = feed.clone();
                        let visible = visible.clone();
                        let read_success_cue = read_success_cue.clone();
                        dynamic(move || {
                            let group = &feed.groups[visible[position.index()]];
                            activity_row(
                                group,
                                feed.issue_types.get(&group.issue_id).map(String::as_str),
                                selected_issue,
                                expanded,
                                context.actions.get().mark_read,
                                read_success_cue.clone(),
                            )
                            .into_element()
                        })
                    })
                    .keys(move || {
                        key_indices
                            .iter()
                            .map(|&i| key_feed.groups[i].issue_id.clone())
                            .collect::<Vec<_>>()
                    })
                    .estimated_item_size(px(128.0))
                    .bounces(|| !reduce_motion())
                    .flex_1()
                    .min_h(px(0.0))
                    .into_element()
                })
                .into_element()
        }))
        .into_element()
}

fn activity_reader(
    context: WorkspaceContext,
    feed: Memo<Rc<ActivityFeed>>,
    selected_issue: Signal<Option<IssueId>>,
    initial_issue_id: Option<IssueId>,
    empty: Memo<Option<EmptyActivity>>,
    read_success_cue: Option<Rc<dyn Fn()>>,
) -> AnyElement {
    dynamic(move || {
        let selected = initial_issue_id.clone().or_else(|| selected_issue.get());
        let Some(issue_id) = selected else {
            return empty_reading_pane(empty.get());
        };
        let actions = context.actions.get();
        context.cached.with(|cache| {
            update_reading_pane(
                &issue_id,
                &cache.issues,
                &feed.get().groups,
                actions.open_issue,
                actions.mark_read,
                read_success_cue.clone(),
            )
        })
    })
}

fn activity_row(
    group: &UpdateGroupViewModel,
    issue_type: Option<&str>,
    selected_issue: Signal<Option<IssueId>>,
    expanded: Signal<HashSet<IssueId>>,
    mark_read: crate::workspace::MarkReadAction,
    read_success_cue: Rc<dyn Fn()>,
) -> impl IntoElement {
    let issue_id = group.issue_id.clone();
    let event_ids = update_group_event_ids(group);
    let events = compact_update_rows(&group.events);
    let event_count = events.len();
    let expanded_now = expanded.with(|ids| ids.contains(&issue_id));
    let issue_summary = &group.issue_summary;
    let issue_type = issue_type.unwrap_or("Issue").to_owned();
    let latest_change = events
        .first()
        .map(|event| match event {
            crate::presentation::CompactedUpdateRow::Event(event) => event.change.clone(),
            crate::presentation::CompactedUpdateRow::GenericSummary { count, .. } => {
                crate::presentation::generic_summary_label(*count)
            }
        })
        .unwrap_or_else(|| "No cached change details".to_owned());
    let select_issue_id = issue_id.clone();
    let selected = selected_issue;
    let is_selected = computed(move || selected.with(|id| id.as_ref() == Some(&issue_id)));

    let issue_key = group.issue_key.clone();
    let summary = issue_summary.clone();
    let latest_at = group.latest_occurred_at.clone();
    let unread = group.unread;
    let unread_count = group.unread_count;
    let activity_value = latest_change;
    let extra_events = if expanded_now {
        events.into_iter().skip(1).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    view()
        .role(AccessibilityRole::Group)
        .label(format!("{}: {}", group.issue_key, issue_summary))
        .test_id("update-group")
        .w_full()
        .px_2()
        .py(px(2.0))
        .child(
            view()
                .flex_col()
                .w_full()
                .min_w(px(0.0))
                .p_3()
                .gap(px(5.0))
                .rounded_lg()
                .border_1()
                .border_color(move || {
                    if is_selected.get() {
                        HAIRLINE
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .bg(move || {
                    if is_selected.get() {
                        SELECTED
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|style| style.bg(move || if is_selected.get() { SELECTED } else { PANEL }))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            button()
                                .test_id("update-select-issue")
                                .accessibility_label(format!(
                                    "Select activity {issue_key}: {summary}"
                                ))
                                .selected(is_selected)
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .items_start()
                                .gap_1()
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            text(issue_key.clone())
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight(600))
                                                .text_color(SECONDARY_TEXT),
                                        )
                                        .child(crate::issues::issue_type_label(issue_type))
                                        .child(if unread {
                                            text(format!("{} unread", unread_count))
                                                .tabular_nums()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight(600))
                                                .text_color(ACCENT_TEXT)
                                                .into_element()
                                        } else {
                                            text("Read")
                                                .text_size(px(12.0))
                                                .text_color(SECONDARY_TEXT)
                                                .into_element()
                                        }),
                                )
                                .child(
                                    text(summary.clone())
                                        .tooltip(crate::layout::hint(format!(
                                            "{issue_key}: {summary}"
                                        )))
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight(if unread { 600 } else { 500 })),
                                )
                                .app_class("hover:text-primary focus-visible:ring-2 focus-visible:ring-primary")
                                .on_press(move |_: &()| {
                                    selected.set(Some(select_issue_id.clone()))
                                }),
                        )
                        .child(if unread {
                            activity_mark_read_button(
                                MarkReadLocation::List,
                                event_ids,
                                mark_read.clone(),
                                Some(read_success_cue.clone()),
                            )
                        } else {
                            text("").into_element()
                        }),
                )
                .child(text(activity_value).text_size(px(13.0)))
                .child(text(latest_at).text_size(px(12.0)).text_color(SECONDARY_TEXT))
                .children(extra_events.into_iter().map(|event| {
                    let copy = match event {
                        crate::presentation::CompactedUpdateRow::Event(event) => {
                            format!("{} · {}", event.occurred_at, event.change)
                        }
                        crate::presentation::CompactedUpdateRow::GenericSummary {
                            count,
                            occurred_at,
                        } => format!(
                            "{occurred_at} · {}",
                            crate::presentation::generic_summary_label(count)
                        ),
                    };
                    text(copy)
                        .text_size(px(12.0))
                        .text_color(SECONDARY_TEXT)
                        .into_element()
                }))
                .child((event_count > 1).then(|| {
                    let id = group.issue_id.clone();
                    let label = if expanded_now {
                        "Show fewer"
                    } else {
                        "Show all"
                    };
                    action_button(label, "update-expand", move || {
                        expanded.update(|items| {
                            if !items.insert(id.clone()) {
                                items.remove(&id);
                            }
                        })
                    })
                })),
        )
}

fn description_preview(text: &str) -> (String, bool) {
    let Some((end, next)) = text.char_indices().nth(1_200) else {
        return (text.to_owned(), false);
    };
    let mut preview = &text[..end];
    if !next.is_whitespace()
        && let Some((words, _)) = preview.rsplit_once(char::is_whitespace)
        && !words.trim().is_empty()
    {
        preview = words;
    }
    (format!("{}…", preview.trim_end()), true)
}

fn update_reading_pane(
    issue_id: &IssueId,
    issues: &[Issue],
    groups: &[UpdateGroupViewModel],
    open_issue: Rc<dyn Fn(IssueId)>,
    mark_read: crate::workspace::MarkReadAction,
    read_success_cue: Option<Rc<dyn Fn()>>,
) -> AnyElement {
    let issue = issues.iter().find(|issue| &issue.id == issue_id);
    let group = groups.iter().find(|group| &group.issue_id == issue_id);
    let key = issue
        .map(|issue| issue.key.to_string())
        .or_else(|| group.map(|group| group.issue_key.clone()))
        .unwrap_or_else(|| "Jira issue".to_owned());
    let summary = issue
        .map(|issue| issue.summary.clone())
        .or_else(|| group.map(|group| group.issue_summary.clone()))
        .unwrap_or_else(|| "No issue summary is available in the local cache.".to_owned());
    let description = issue
        .and_then(|issue| issue.description_text.as_deref())
        .filter(|text| !text.trim().is_empty())
        .unwrap_or("No cached description is available.");
    let (description, truncated) = description_preview(description);
    let read_more = truncated.then(|| {
        let id = issue_id.clone();
        let open = open_issue.clone();
        super::control("Read full description", "update-read-description")
            .self_start()
            .max_w(relative(1.0))
            .on_press(move |_: &()| open(id.clone()))
    });
    let timeline_events = group
        .map(|group| {
            group
                .events
                .iter()
                .map(|event| {
                    view()
                        .test_id("update-timeline-event")
                        .role(AccessibilityRole::Group)
                        .label(format!("{}: {}", event.occurred_at, event.change))
                        .flex_col()
                        .gap_1()
                        .py_1()
                        .child(
                            text(event.occurred_at.clone())
                                .text_size(px(12.0))
                                .text_color(SECONDARY_TEXT),
                        )
                        .child(text(event.change.clone()).text_size(px(13.0)))
                        .into_element()
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let timeline = view()
        .test_id("update-timeline")
        .role(AccessibilityRole::List)
        .label("Update timeline")
        .flex_col()
        .gap_2()
        .children(timeline_events);
    let issue_id_for_open = issue_id.clone();
    let id_for_read = group.map(update_group_event_ids).unwrap_or_default();
    let issue_type = issue
        .map(|issue| issue.issue_type.name.clone())
        .unwrap_or_else(|| "Issue".to_owned());
    let status = issue
        .map(|issue| issue.status.name.clone())
        .unwrap_or_else(|| "Current status unavailable".to_owned());
    let status_category = issue
        .and_then(|issue| issue.status.category.clone())
        .unwrap_or_else(|| "Uncategorized".to_owned());
    let priority = issue
        .and_then(|issue| issue.priority.name.clone())
        .unwrap_or_else(|| "No priority".to_owned());
    let project = issue
        .map(|issue| issue.project.name.clone())
        .unwrap_or_else(|| "Jira project".to_owned());
    scroll()
        .bounces(|| !reduce_motion())
        .test_id("update-reading-pane")
        .bg(PANEL)
        .role(AccessibilityRole::Group)
        .label(format!("{key}: {summary}"))
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap_4()
        .px_5()
        .py_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    text(format!("{project}  /  {key}"))
                        .text_size(px(13.0))
                        .text_color(SECONDARY_TEXT)
                        .flex_1(),
                ),
        )
        .child(
            text(summary)
                .text_size(px(21.0))
                .font_weight(FontWeight(600)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(crate::issues::issue_type_label(issue_type))
                .child(crate::issues::status_badge(
                    status,
                    status_category.as_str(),
                    "activity-status-badge",
                ))
                .child(
                    text(priority)
                        .text_size(px(13.0))
                        .text_color(SECONDARY_TEXT),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(action_button(
                    "Open in Issues",
                    "update-open-in-issues",
                    move || (open_issue)(issue_id_for_open.clone()),
                ))
                .child(if group.is_some_and(|group| group.unread) {
                    activity_mark_read_button(
                        MarkReadLocation::Reader,
                        id_for_read,
                        mark_read.clone(),
                        read_success_cue.clone(),
                    )
                } else {
                    view().into_element()
                }),
        )
        .child(text("Update timeline").font_weight(FontWeight(600)))
        .child(timeline)
        .child(
            view()
                .flex_col()
                .gap_2()
                .child(text("Description").font_weight(FontWeight(600)))
                .child(
                    text(description)
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(14.0))
                        .line_height(nsh_core::LineHeight::Multiple(1.5)),
                )
                .child(read_more),
        )
        .into_element()
}

fn empty_reading_pane(empty: Option<EmptyActivity>) -> AnyElement {
    let (title, guidance, label) = match empty {
        Some(copy) => (copy.reader, copy.guidance, copy.guidance),
        None => (
            "Choose an update",
            "Select an issue to see its change history.",
            "Select an activity to read its local issue details",
        ),
    };
    view()
        .test_id("update-reading-empty")
        .role(AccessibilityRole::Summary)
        .label(label)
        .flex_col()
        .flex_1()
        .justify_center()
        .items_center()
        .bg(PANEL)
        .gap_2()
        .p_5()
        .child(
            view().mb_2().child(
                canvas(
                    Painter::new()
                        .line_width(2.0)
                        .line_cap(nsh_core::canvas::LineCap::Round)
                        .line_join(nsh_core::canvas::LineJoin::Round)
                        .stroke_style_from_view(nsh_core::SvgPaint::CurrentColor)
                        .stroke_svg("M2 16H9L13 5L19 27L23 16H30"),
                )
                .w(px(32.0))
                .h(px(32.0))
                .accessibility_elements_hidden(true)
                .text_color(ACCENT_TEXT),
            ),
        )
        .child(
            text(title)
                .test_id("activity-reader-prompt")
                .text_size(px(19.0))
                .font_weight(FontWeight(600)),
        )
        .child(
            text(guidance)
                .text_center()
                .text_color(SECONDARY_TEXT)
                .text_size(px(14.0)),
        )
        .into_element()
}

fn mobile_reading_pane(pane: AnyElement, selected: Signal<Option<IssueId>>) -> AnyElement {
    view()
        .test_id("update-mobile-reading")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .px_5()
                .py_3()
                .child(crate::layout::compact_back_button(
                    "Back to activity",
                    "Back to activity",
                    "update-reading-back",
                    move || selected.set(None),
                )),
        )
        .child(pane)
        .into_element()
}

#[cfg(all(test, feature = "ui-automation"))]
mod list_tests;
