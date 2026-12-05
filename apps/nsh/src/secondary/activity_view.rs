use std::collections::HashSet;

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
use super::updates::{unread_event_count, visible_update_group_indices};

fn issue_for_group<'a>(group: &UpdateGroupViewModel, issues: &'a [Issue]) -> Option<&'a Issue> {
    issues.iter().find(|issue| issue.id == group.issue_id)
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

/// Activity feed with issue grouping, unread filtering, text/status filtering, and read actions.
pub(crate) fn render_updates(context: WorkspaceContext) -> AnyElement {
    let query = signal(String::new());
    let update_filter = signal(UpdateFilter::Unread);
    let status_filter = signal(IssueStatusFilter::All);
    let expanded = signal(HashSet::<IssueId>::new());
    let selected_issue = signal(None::<IssueId>);
    let list_width = signal(570.0_f32);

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
                                .text_size(px(20.0))
                                .font_weight(FontWeight(600)),
                        )
                        .child(action_button("Mark all read", "updates-mark-all-read", {
                            let actions = context.actions.get();
                            move || (actions.mark_all_read)()
                        })),
                )
                .child(text("Local changes detected in your Jira issues").text_size(px(13.0))),
        )
        .child(
            view()
                .test_id("updates-toolbar")
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .px_5()
                .py_2()
                .child(
                    input()
                        .test_id("updates-search")
                        .label("Search issues or activity")
                        .placeholder("Search key, summary, or activity")
                        .value(move || query.get())
                        .on_change(move |value: &str| query.set(value.to_owned()))
                        .flex_1()
                        .min_w(px(220.0)),
                )
                .child({
                    let filter = update_filter;
                    let events = context.cached;
                    let users = context.users;
                    button()
                        .test_id("updates-filter-unread")
                        .selected(move || filter.get() == UpdateFilter::Unread)
                        .child(text(move || {
                            let cached = events.get();
                            let groups = crate::presentation::update_groups_for_events(
                                &cached.events,
                                &cached.issues,
                                &users.get(),
                            );
                            format!("Unread · {}", unread_event_count(&groups))
                        }))
                        .on_press(move |_: &()| filter.set(UpdateFilter::Unread))
                })
                .child(
                    button()
                        .test_id("updates-filter-all")
                        .selected(move || update_filter.get() == UpdateFilter::All)
                        .child(text(move || {
                            let cached = context.cached.get();
                            let groups = crate::presentation::update_groups_for_events(
                                &cached.events,
                                &cached.issues,
                                &context.users.get(),
                            );
                            format!("All · {}", groups.len())
                        }))
                        .on_press(move |_: &()| update_filter.set(UpdateFilter::All)),
                )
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
        .child(dynamic(move || {
            let cached = context.cached.get();
            let users = context.users.get();
            let groups = crate::presentation::update_groups_for_events(
                &cached.events,
                &cached.issues,
                &users,
            );
            let visible = visible_update_group_indices(
                &groups,
                &cached.issues,
                update_filter.get(),
                &query.get(),
                status_filter.get(),
            );
            let actions = context.actions.get();
            let selected = selected_issue.get();
            let rows = visible
                .iter()
                .map(|index| {
                    let group = &groups[*index];
                    activity_row(
                        group,
                        cached
                            .issues
                            .iter()
                            .find(|issue| issue.id == group.issue_id),
                        &cached.issues,
                        selected_issue,
                        selected.as_ref() == Some(&group.issue_id),
                        expanded,
                        actions.clone(),
                    )
                    .into_element()
                })
                .collect::<Vec<_>>();
            let list = view()
                .test_id("update-list")
                .role(AccessibilityRole::List)
                .label("Local Jira activity")
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .child(
                    text(format!(
                        "{} tickets · {} unread events",
                        visible.len(),
                        unread_event_count(&groups)
                    ))
                    .text_size(px(12.0)),
                )
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(view().flex_col().children(rows)),
                )
                .into_element();
            let pane = selected
                .as_ref()
                .map(|issue_id| {
                    update_reading_pane(
                        issue_id,
                        &cached.issues,
                        &groups,
                        selected_issue,
                        actions.clone(),
                    )
                })
                .unwrap_or_else(empty_reading_pane);
            if crate::layout::compact(context.window_width.get()) {
                if selected.is_some() {
                    mobile_reading_pane(pane, selected_issue)
                } else {
                    list
                }
            } else {
                crate::layout::split_panes(
                    list,
                    pane,
                    list_width,
                    context.window_width,
                    "updates-reading-divider",
                )
            }
            .into_element()
        }))
        .into_element()
}

fn activity_row(
    group: &UpdateGroupViewModel,
    issue: Option<&Issue>,
    issues: &[Issue],
    selected_issue: Signal<Option<IssueId>>,
    is_selected: bool,
    expanded: Signal<HashSet<IssueId>>,
    actions: crate::workspace::WorkspaceActions,
) -> impl IntoElement {
    let issue_id = group.issue_id.clone();
    let event_ids = update_group_event_ids(group);
    let events = compact_update_rows(&group.events);
    let event_count = events.len();
    let expanded_now = expanded.get().contains(&issue_id);
    let issue_summary = issue_for_group(group, issues)
        .map(|issue| issue.summary.clone())
        .unwrap_or_else(|| group.issue_summary.clone());
    let issue_type = issue
        .map(|issue| issue.issue_type.name.clone())
        .unwrap_or_else(|| "Issue".to_owned());
    let latest_change = events
        .first()
        .map(|event| match event {
            crate::presentation::CompactedUpdateRow::Event(event) => event.change.clone(),
            crate::presentation::CompactedUpdateRow::GenericSummary { count, .. } => {
                crate::presentation::generic_summary_label(*count)
            }
        })
        .unwrap_or_else(|| "No cached change details".to_owned());
    let selected = selected_issue;
    let select_issue_id = issue_id.clone();
    let selected_id = issue_id.clone();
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
        .flex_col()
        .gap_1()
        .px_2()
        .py_2()
        .border_b_1()
        .border_color(move || nsh_base::theme().border)
        .bg(move || {
            if is_selected {
                nsh_base::theme().accent
            } else {
                nsh_base::theme().background
            }
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    button()
                        .test_id("update-select-issue")
                        .selected(move || selected.get().as_ref() == Some(&selected_id))
                        .flex_1()
                        .items_start()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(text(issue_key).font_weight(FontWeight(600)))
                                .child(
                                    text(issue_type)
                                        .text_size(px(12.0))
                                        .text_color(move || nsh_base::theme().muted_foreground),
                                )
                                .child(if unread {
                                    text(format!("{unread_count} unread"))
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight(600))
                                        .text_color(move || nsh_base::theme().primary)
                                        .into_element()
                                } else {
                                    text("Read")
                                        .text_size(px(11.0))
                                        .text_color(move || nsh_base::theme().muted_foreground)
                                        .into_element()
                                }),
                        )
                        .child(text(summary).font_weight(FontWeight(600)))
                        .on_press(move |_: &()| selected.set(Some(select_issue_id.clone()))),
                )
                .child(
                    text(latest_at)
                        .text_size(px(12.0))
                        .text_color(move || nsh_base::theme().muted_foreground),
                ),
        )
        .child(text(activity_value).text_size(px(13.0)).pl_1())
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
                        } => {
                            format!(
                                "{occurred_at} · {}",
                                crate::presentation::generic_summary_label(count)
                            )
                        }
                    };
                    text(copy)
                        .text_size(px(12.0))
                        .text_color(move || nsh_base::theme().muted_foreground)
                        .into_element()
                })),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(if unread {
                    let actions = actions.clone();
                    action_button("Mark read", "update-mark-read", move || {
                        (actions.mark_read)(event_ids.clone(), true)
                    })
                } else {
                    text("").into_element()
                })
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
    _selected_issue: Signal<Option<IssueId>>,
    actions: crate::workspace::WorkspaceActions,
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
    let timeline = group
        .map(|group| {
            group
                .events
                .iter()
                .map(|event| {
                    view()
                        .flex_col()
                        .gap_1()
                        .py_2()
                        .border_b_1()
                        .border_color(move || nsh_base::theme().border)
                        .child(
                            text(event.occurred_at.clone())
                                .text_size(px(12.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .child(text(event.change.clone()).text_size(px(13.0)))
                        .into_element()
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let issue_id_for_open = issue_id.clone();
    let open_issue = actions.open_issue.clone();
    let id_for_read = group.map(update_group_event_ids).unwrap_or_default();
    let issue_type = issue
        .map(|issue| issue.issue_type.name.clone())
        .unwrap_or_else(|| "Issue".to_owned());
    let status = issue
        .map(|issue| issue.status.name.clone())
        .unwrap_or_else(|| "Current status unavailable".to_owned());
    let priority = issue
        .and_then(|issue| issue.priority.name.clone())
        .unwrap_or_else(|| "No priority".to_owned());
    let project = issue
        .map(|issue| issue.project.name.clone())
        .unwrap_or_else(|| "Jira project".to_owned());
    scroll()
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
                        .text_color(move || nsh_base::theme().muted_foreground)
                        .flex_1(),
                )
                .child(action_button(
                    "Open in Issues",
                    "update-open-in-issues",
                    move || (open_issue)(issue_id_for_open.clone()),
                )),
        )
        .child(
            text(summary)
                .text_size(px(24.0))
                .font_weight(FontWeight(600)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(issue_type)
                        .text_size(px(13.0))
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(text("·").text_color(move || nsh_base::theme().muted_foreground))
                .child(text(status).text_size(px(13.0)))
                .child(text("·").text_color(move || nsh_base::theme().muted_foreground))
                .child(text(priority).text_size(px(13.0))),
        )
        .child(
            view()
                .flex_col()
                .gap_2()
                .child(text("Description").font_weight(FontWeight(600)))
                .child(
                    text(description)
                        .text_size(px(13.0))
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(move || nsh_base::theme().border),
                ),
        )
        .child(text("Update timeline").font_weight(FontWeight(600)))
        .children(timeline)
        .child(if group.is_some_and(|group| group.unread) {
            let actions = actions.clone();
            action_button("Mark activity read", "update-pane-mark-read", move || {
                (actions.mark_read)(id_for_read.clone(), true)
            })
        } else {
            text("").into_element()
        })
        .into_element()
}

fn empty_reading_pane() -> AnyElement {
    view()
        .test_id("update-reading-empty")
        .role(AccessibilityRole::Summary)
        .label("Select an activity to read its local issue details")
        .flex_col()
        .flex_1()
        .justify_center()
        .items_center()
        .gap_2()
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
        .child(action_button(
            "Back to activity",
            "update-reading-back",
            move || selected.set(None),
        ))
        .child(pane)
        .into_element()
}
