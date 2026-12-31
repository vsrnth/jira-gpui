use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use jira_domain::{Issue, IssueId};
use nsh_base::{button, input};
use nsh_core::prelude::*;

use crate::{
    presentation::{
        IssueStatusFilter, UpdateFilter, UpdateGroupViewModel, compact_update_rows,
        update_group_event_ids,
    },
    workspace::WorkspaceContext,
};

use super::action_button;
use super::updates::{unread_event_count, unread_ticket_count, visible_update_group_indices};

const ACTIVITY_SECONDARY: AdaptiveColor = AdaptiveColor::rgb(0x536075, 0xaab5c7);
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

fn activity_count_label(ticket_count: usize, unread_count: usize) -> String {
    let ticket_label = if ticket_count == 1 {
        "ticket"
    } else {
        "tickets"
    };
    let event_label = if unread_count == 1 {
        "unread event"
    } else {
        "unread events"
    };
    format!("{ticket_count} {ticket_label} · {unread_count} {event_label}")
}

#[cfg(test)]
mod tests {
    use super::{ReadSuccessCueGate, activity_count_label};
    use std::time::{Duration, Instant};

    #[test]
    fn activity_count_label_singularizes_ticket_and_unread_event_independently() {
        assert_eq!(activity_count_label(1, 1), "1 ticket · 1 unread event");
        assert_eq!(activity_count_label(1, 2), "1 ticket · 2 unread events");
        assert_eq!(activity_count_label(2, 1), "2 tickets · 1 unread event");
        assert_eq!(activity_count_label(0, 0), "0 tickets · 0 unread events");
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
    fn unread_count_reservation_keeps_filters_stable_at_phone_and_desktop_widths() {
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

fn activity_action_button(
    label: &'static str,
    id: &'static str,
    action: impl Fn() + 'static,
) -> AnyElement {
    button()
        .test_id(id)
        .child(text(label))
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(crate::layout::CONTROL_OUTLINE)
        .bg(move || nsh_base::theme().background)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move |_: &()| action())
        .into_element()
}

fn activity_mark_read_button(
    label: &'static str,
    id: &'static str,
    event_ids: Vec<jira_domain::EventId>,
    mark_read: crate::workspace::MarkReadAction,
    read_success_cue: Option<Rc<dyn Fn()>>,
) -> AnyElement {
    view()
        .test_id(id)
        .flex_shrink_0()
        .role(AccessibilityRole::Button)
        .label(label)
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(crate::layout::CONTROL_OUTLINE)
        .bg(move || nsh_base::theme().background)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .child(text(label))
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
pub(crate) fn render_updates(context: WorkspaceContext) -> AnyElement {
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

    view()
        .test_id("updates-screen")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .gap_2()
                .px_5()
                .py_3()
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            text("Activity")
                                .text_size(px(22.0))
                                .font_weight(FontWeight(700)),
                        )
                        .child(activity_action_button(
                            "Mark all read",
                            "updates-mark-all-read",
                            {
                                let actions = context.actions.get();
                                move || (actions.mark_all_read)()
                            },
                        )),
                ),
        )
        .child(dynamic(move || {
            if crate::layout::compact(context.window_width.get()) {
                if let Some(issue_id) = selected_issue.get() {
                    mobile_reading_pane(
                        activity_reader(context, feed, selected_issue, Some(issue_id), None),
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
                            query,
                            update_filter,
                            status_filter,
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
                        query,
                        update_filter,
                        status_filter,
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
        .px_3()
        .py_2()
        .child(
            input()
                .test_id("updates-search")
                .label("Search issues or activity")
                .placeholder("Search key, summary, or activity")
                .value(move || query.get())
                .on_change(move |value: &str| query.set(value.to_owned()))
                .flex_1()
                .min_w(px(0.0))
                .w_full()
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(crate::layout::CONTROL_OUTLINE)
                .app_class("focus-visible:ring-2 focus-visible:ring-primary"),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child({
                    let filter = update_filter;
                    button()
                        .test_id("updates-filter-unread")
                        .selected(move || filter.get() == UpdateFilter::Unread)
                        .selected_style(|style| {
                            style
                                .bg(AdaptiveColor::rgb(0xDCEBFA, 0x20374D))
                                .text_color(AdaptiveColor::rgb(0x155A9C, 0xB9D9F8))
                        })
                        .px_3()
                        .py_1()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(move || {
                            if filter.get() == UpdateFilter::Unread {
                                nsh_base::theme().primary
                            } else {
                                nsh_base::theme().border
                            }
                        })
                        .bg(move || nsh_base::theme().background)
                        .text_color(move || {
                            if filter.get() == UpdateFilter::Unread {
                                AdaptiveColor::rgb(0x155A9C, 0xB9D9F8)
                            } else {
                                ACTIVITY_SECONDARY
                            }
                        })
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
                        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                        .on_press(move |_: &()| filter.set(UpdateFilter::Unread))
                })
                .child({
                    button()
                        .test_id("updates-filter-all")
                        .selected(move || update_filter.get() == UpdateFilter::All)
                        .selected_style(|style| {
                            style
                                .bg(AdaptiveColor::rgb(0xDCEBFA, 0x20374D))
                                .text_color(AdaptiveColor::rgb(0x155A9C, 0xB9D9F8))
                        })
                        .px_3()
                        .py_1()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(move || {
                            if update_filter.get() == UpdateFilter::All {
                                nsh_base::theme().primary
                            } else {
                                nsh_base::theme().border
                            }
                        })
                        .bg(move || nsh_base::theme().background)
                        .text_color(move || {
                            if update_filter.get() == UpdateFilter::All {
                                AdaptiveColor::rgb(0x155A9C, 0xB9D9F8)
                            } else {
                                ACTIVITY_SECONDARY
                            }
                        })
                        .child(
                            text(move || format!("All · {}", feed.get().groups.len()))
                                .w(move || {
                                    px(UNREAD_FILTER_COUNT_WIDTH * nsh_core::element::font_scale())
                                })
                                .tabular_nums(),
                        )
                        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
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
                        button()
                            .test_id(id)
                            .accessibility_label(format!("Filter activity status: {label}"))
                            .selected(move || {
                                filter.is_all() && status_filter.get().is_all()
                                    || status_filter.get().values().contains(&filter)
                            })
                            .selected_style(|style| {
                                style
                                    .bg(AdaptiveColor::rgb(0xDCEBFA, 0x20374D))
                                    .text_color(AdaptiveColor::rgb(0x155A9C, 0xB9D9F8))
                            })
                            .px_2()
                            .py_1()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(move || nsh_base::theme().border)
                            .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                            .child(text(label).text_size(px(12.0)))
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

#[allow(clippy::too_many_arguments)]
fn activity_list(
    context: WorkspaceContext,
    feed: Memo<Rc<ActivityFeed>>,
    query: Signal<String>,
    update_filter: Signal<UpdateFilter>,
    status_filter: Signal<IssueStatusFilter>,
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
            let visible = context.cached.with(|cache| {
                visible_update_group_indices(
                    &feed.groups,
                    &cache.issues,
                    update_filter.get(),
                    &query.get(),
                    status_filter.get(),
                )
            });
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
                        .px_3()
                        .py_1()
                        .child(
                            text(activity_count_label(
                                visible.len(),
                                unread_event_count(&feed.groups),
                            ))
                            .text_size(px(12.0))
                            .text_color(ACTIVITY_SECONDARY),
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
                .child(if visible.is_empty() {
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .items_center()
                        .justify_center()
                        .child(
                            text(if feed.groups.is_empty() {
                                "No cached activity"
                            } else {
                                "No matching activity"
                            })
                            .text_color(ACTIVITY_SECONDARY),
                        )
                        .into_element()
                } else {
                    let visible = Rc::new(visible);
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
    read_success_cue: Option<Rc<dyn Fn()>>,
) -> AnyElement {
    dynamic(move || {
        let selected = initial_issue_id.clone().or_else(|| selected_issue.get());
        let Some(issue_id) = selected else {
            return empty_reading_pane();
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
        .flex_row()
        .gap_2()
        .px_2()
        .py_2()
        .border_b_1()
        .border_color(move || nsh_base::theme().border)
        .bg(move || {
            if is_selected.get() {
                AdaptiveColor::rgb(0xEAF3FC, 0x1D2D3E)
            } else {
                nsh_base::theme().background
            }
        })
        .child(view().w(px(3.0)).rounded(px(2.0)).bg(move || {
            if is_selected.get() {
                AdaptiveColor::rgb(0x2673B8, 0x67B2F1)
            } else {
                nsh_base::theme().background
            }
        }))
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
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
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            text(issue_key.clone())
                                                .font_weight(FontWeight(700))
                                                .text_color(move || {
                                                    AdaptiveColor::rgb(0x155A9C, 0x9DCEFA)
                                                }),
                                        )
                                        .child(
                                            text(issue_type)
                                                .min_w(px(0.0))
                                                .text_size(px(12.0))
                                                .text_color(ACTIVITY_SECONDARY),
                                        )
                                        .child(if unread {
                                            text(format!("{} unread", unread_count))
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight(600))
                                                .px_2()
                                                .py_1()
                                                .rounded(px(8.0))
                                                .bg(AdaptiveColor::rgb(0xDCEBFA, 0x20374D))
                                                .text_color(AdaptiveColor::rgb(0x155A9C, 0xB9D9F8))
                                                .into_element()
                                        } else {
                                            text("Read")
                                                .text_size(px(11.0))
                                                .text_color(ACTIVITY_SECONDARY)
                                                .into_element()
                                        }),
                                )
                                .child(
                                    text(summary.clone())
                                        .tooltip(crate::layout::hint(format!(
                                            "{issue_key}: {summary}"
                                        )))
                                        .font_weight(FontWeight(600)),
                                )
                                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                                .on_press(move |_: &()| {
                                    selected.set(Some(select_issue_id.clone()))
                                }),
                        )
                        .child(if unread {
                            activity_mark_read_button(
                                "Mark read",
                                "update-mark-read",
                                event_ids,
                                mark_read.clone(),
                                Some(read_success_cue.clone()),
                            )
                        } else {
                            text("").into_element()
                        }),
                )
                .child(
                    text(latest_at)
                        .text_size(px(11.0))
                        .text_color(ACTIVITY_SECONDARY),
                )
                .child(text(activity_value).text_size(px(12.0)))
                .child(
                    view()
                        .flex_col()
                        .gap_1()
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
                                .text_color(ACTIVITY_SECONDARY)
                                .into_element()
                        })),
                )
                .child(if event_count > 1 {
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
                } else {
                    text("").into_element()
                }),
        )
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
        .map(|text| text.chars().take(1_200).collect::<String>())
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "No cached description is available.".to_owned());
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
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(move || nsh_base::theme().border)
                        .child(
                            text(event.occurred_at.clone())
                                .text_size(px(12.0))
                                .text_color(ACTIVITY_SECONDARY),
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
                        .text_color(ACTIVITY_SECONDARY)
                        .flex_1(),
                ),
        )
        .child(
            text(summary)
                .text_size(px(24.0))
                .font_weight(FontWeight(600)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    text(issue_type)
                        .text_size(px(13.0))
                        .text_color(ACTIVITY_SECONDARY),
                )
                .child(crate::issues::status_badge(
                    status,
                    status_category.as_str(),
                    "activity-status-badge",
                ))
                .child(text(priority).text_size(px(13.0))),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(activity_action_button(
                    "Open in Issues",
                    "update-open-in-issues",
                    move || (open_issue)(issue_id_for_open.clone()),
                ))
                .child(if group.is_some_and(|group| group.unread) {
                    activity_mark_read_button(
                        "Mark activity read",
                        "update-pane-mark-read",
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
                .child(text(description).text_size(px(13.0))),
        )
        .into_element()
}

fn empty_reading_pane() -> AnyElement {
    view()
        .test_id("update-reading-empty")
        .role(AccessibilityRole::Summary)
        .label("Select an activity to read its local issue details")
        .flex_col()
        .flex_1()
        .justify_start()
        .items_start()
        .gap_2()
        .px_5()
        .py_5()
        .child(text("Choose an update").font_weight(FontWeight(600)))
        .child(
            text("Select a ticket to read its cached details and change history.")
                .text_size(px(13.0)),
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
