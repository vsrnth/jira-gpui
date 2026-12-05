//! Updates, team, and settings screens.

mod team;
mod updates;

use std::collections::HashSet;

use jira_domain::{Issue, IssueId, Timestamp};
use nsh_base::{
    DataTableColumn, DataTableRows, DataTableSelection, DataTableSort, DataTableSortDirection,
    button, data_table, input,
};
use nsh_core::prelude::*;

use crate::{
    local_data::{MAX_TEAM_MEMBERS, normalize_issue_jql_scope},
    presentation::{
        IssueStatusFilter, UpdateFilter, UpdateGroupViewModel, compact_update_rows,
        update_group_event_ids,
    },
    workspace::{AppearancePreference, WorkspaceContext},
};

use team::{TeamSort, TeamSortDirection, TeamSortField, TeamTicketRow, team_ticket_rows};
pub(crate) use updates::{unread_event_count, visible_update_group_indices};

fn action_button(label: &'static str, id: &'static str, action: impl Fn() + 'static) -> AnyElement {
    button()
        .test_id(id)
        .child(text(label))
        .on_press(move |_: &()| action())
        .into_element()
}

fn issue_for_group<'a>(group: &UpdateGroupViewModel, issues: &'a [Issue]) -> Option<&'a Issue> {
    issues.iter().find(|issue| issue.id == group.issue_id)
}

#[cfg(test)]
fn issue_status_category(issue: &Issue) -> String {
    let category = issue
        .status
        .category
        .as_deref()
        .filter(|category| !category.trim().is_empty())
        .unwrap_or(issue.status.name.as_str());
    if category.eq_ignore_ascii_case("indeterminate") {
        "in progress".to_owned()
    } else {
        category.trim().to_ascii_lowercase()
    }
}

#[cfg(test)]
fn is_in_progress(issue: &Issue) -> bool {
    IssueStatusFilter::InProgress.matches(&issue_status_category(issue))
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

/// Sortable in-progress tickets with a read-only local detail pane.
pub(crate) fn render_team(context: WorkspaceContext) -> AnyElement {
    let sort = signal(TeamSort::default());
    let table_width = signal(596.0_f32);
    let cached = context.team_cached;
    let selected = context.team_selected_issue;
    let actions = context.actions.get();

    view()
        .test_id("team-screen")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .gap_1()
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
                        .child(text("In-progress team tickets").text_size(px(20.0)).font_weight(FontWeight(600)))
                        .child(view().flex_row().gap_2()
                            .child(action_button("Configure team", "team-configure", {
                                let actions = actions.clone();
                                move || (actions.open_team_settings)()
                            }))
                            .child(action_button("Refresh", "team-refresh", {
                                let actions = actions.clone();
                                move || (actions.refresh_team)()
                            }))),
                )
                .child(text(move || {
                    let prefs = context.preferences.get();
                    let count = context.team_members.get().len().max(prefs.team_members.len());
                    let cached = cached.get();
                    let rows = team_ticket_rows(&cached.issues, &cached.events, &context.users.get(), Timestamp::now_utc(), TeamSort::default());
                    if count == 0 {
                        "No teammates configured · configure a team to see assigned work".to_owned()
                    } else {
                        format!("{} in-progress tickets displayed · {count} configured {} · cached updates remain isolated from Jira issues", rows.len(), if count == 1 { "team member" } else { "team members" })
                    }
                }).text_size(px(12.0)).text_color(move || nsh_base::theme().muted_foreground)),
        )
        .child(dynamic(move || {
            let cache = cached.get();
            let mut rows = team_ticket_rows(
                &cache.issues,
                &cache.events,
                &context.users.get(),
                Timestamp::now_utc(),
                sort.get(),
            );
            let configured = !context.team_members.get().is_empty()
                || !context.preferences.get().team_members.is_empty();
            let compact = crate::layout::compact(context.window_width.get());
            if selected.get().is_none() && !compact && let Some(first) = rows.first() {
                selected.set(Some(first.issue_id.clone()));
            }
            let selected_id = selected.get();
            let active_issue = selected_id
                .as_ref()
                .and_then(|id| cache.issues.iter().find(|issue| &issue.id == id));
            let active_row = selected_id
                .as_ref()
                .and_then(|id| rows.iter().find(|row| &row.issue_id == id))
                .cloned();
            let detail = active_issue
                .zip(active_row.as_ref())
                .map(|(issue, row)| team_issue_detail(issue, row, actions.clone()))
                .unwrap_or_else(|| empty_team_detail(configured));

            if compact {
                if active_issue.is_some() {
                    compact_team_detail(detail, selected)
                } else {
                    compact_team_list(&rows, selected, configured)
                }
            } else {
                let table = team_table(&mut rows, selected, sort);
                crate::layout::split_panes(
                    table,
                    detail,
                    table_width,
                    context.window_width,
                    "team-detail-divider",
                )
            }
            .into_element()
        }))
        .into_element()
}

fn team_table(
    rows: &mut [TeamTicketRow],
    selected: Signal<Option<IssueId>>,
    sort: Signal<TeamSort>,
) -> AnyElement {
    let columns = [
        ("ticket", "Ticket", 96.0, 76.0),
        ("summary", "Summary", 280.0, 140.0),
        ("assignee", "Assignee", 150.0, 100.0),
        ("age", "Age", 72.0, 56.0),
    ]
    .into_iter()
    .map(|(key, title, width, min_width)| {
        let mut column = DataTableColumn::default();
        column.key = key.into();
        column.title = Some(title.into());
        column.width = Some(px(width));
        column.min_width = Some(px(min_width));
        column.sortable = true;
        column.movable = Some(false);
        column
    })
    .collect::<Vec<_>>();
    let values = DataTableRows::new(rows.len())
        .texts("ticket", rows.iter().map(|row| row.key.as_str()))
        .texts("summary", rows.iter().map(|row| row.summary.as_str()))
        .texts("assignee", rows.iter().map(|row| row.assignee.as_str()))
        .texts("age", rows.iter().map(|row| row.age.as_str()));
    let selection_index = selected
        .get()
        .as_ref()
        .and_then(|id| rows.iter().position(|row| &row.issue_id == id));
    let selection = selection_index.map(|row| {
        let mut selection = DataTableSelection::default();
        selection.row = Some(row as u32);
        selection
    });
    let mut table_sort = DataTableSort::default();
    table_sort.key = match sort.get().field {
        TeamSortField::Ticket => "ticket",
        TeamSortField::Summary => "summary",
        TeamSortField::Assignee => "assignee",
        TeamSortField::Age => "age",
    }
    .into();
    table_sort.direction = match sort.get().direction {
        TeamSortDirection::Ascending => DataTableSortDirection::Ascending,
        TeamSortDirection::Descending => DataTableSortDirection::Descending,
    };
    let rows_for_select = rows
        .iter()
        .map(|row| row.issue_id.clone())
        .collect::<Vec<_>>();
    let table = data_table()
        .test_id("team-ticket-table")
        .h_full()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .accessibility_label("In-progress team tickets")
        .row_height(px(44.0))
        .columns(columns)
        .data(values)
        .sort(Some(table_sort))
        .selection(selection)
        .on_selection_change(move |next: &Option<DataTableSelection>| {
            if let Some(row) = next.and_then(|selection| selection.row) {
                selected.set(rows_for_select.get(row as usize).cloned());
            }
        })
        .on_sort_change(move |next: &Option<DataTableSort>| {
            let Some(next) = next else {
                sort.set(TeamSort::default());
                return;
            };
            let field = match next.key.as_ref() {
                "ticket" => TeamSortField::Ticket,
                "summary" => TeamSortField::Summary,
                "assignee" => TeamSortField::Assignee,
                "age" => TeamSortField::Age,
                _ => return,
            };
            sort.set(TeamSort {
                field,
                direction: match next.direction {
                    DataTableSortDirection::Ascending => TeamSortDirection::Ascending,
                    DataTableSortDirection::Descending => TeamSortDirection::Descending,
                },
            });
        });
    table.into_element()
}

fn empty_team_detail(configured: bool) -> AnyElement {
    view()
        .test_id("team-detail-empty")
        .role(AccessibilityRole::Summary)
        .label(if configured {
            "No in-progress team issues are available"
        } else {
            "Team tracker is not configured"
        })
        .flex_1()
        .justify_center()
        .items_center()
        .gap_2()
        .child(
            text(if configured {
                "No in-progress tickets"
            } else {
                "Configure a team to get started"
            })
            .font_weight(FontWeight(600)),
        )
        .child(
            text(if configured {
                "Refresh after the team issue cache is available."
            } else {
                "Choose teammates in Settings to see their work."
            })
            .text_size(px(13.0)),
        )
        .into_element()
}

fn compact_team_detail(detail: AnyElement, selected: Signal<Option<IssueId>>) -> AnyElement {
    view()
        .test_id("team-mobile-detail")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(action_button(
            "Back to team tickets",
            "team-detail-back",
            move || selected.set(None),
        ))
        .child(detail)
        .into_element()
}

fn compact_team_list(
    rows: &[TeamTicketRow],
    selected: Signal<Option<IssueId>>,
    configured: bool,
) -> AnyElement {
    if rows.is_empty() {
        return empty_team_detail(configured);
    }
    scroll()
        .test_id("team-compact-list")
        .flex_1()
        .min_h(px(0.0))
        .child(view().flex_col().children(rows.iter().map(|row| {
            let id = row.issue_id.clone();
            let key = row.key.clone();
            let summary = row.summary.clone();
            let assignee = row.assignee.clone();
            let age = row.age.clone();
            let selected_id = id.clone();
            button()
                .test_id("team-ticket-select")
                .selected(move || selected.get().as_ref() == Some(&selected_id))
                .flex_col()
                .items_start()
                .gap_1()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .gap_2()
                        .child(text(key).font_weight(FontWeight(600)))
                        .child(
                            text(age)
                                .text_size(px(12.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
                        ),
                )
                .child(text(summary).font_weight(FontWeight(500)))
                .child(
                    text(format!("{assignee} · {}", row.latest_update))
                        .text_size(px(12.0))
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .on_press(move |_: &()| selected.set(Some(id.clone())))
                .into_element()
        })))
        .into_element()
}

fn team_issue_detail(
    issue: &Issue,
    row: &TeamTicketRow,
    actions: crate::workspace::WorkspaceActions,
) -> AnyElement {
    let key = issue.key.to_string();
    let id = issue.id.clone();
    let linked = issue.linked_issues.iter().map(|linked| {
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .py_1()
            .child(text(linked.key.to_string()).font_weight(FontWeight(600)))
            .child(
                text(linked.relationship.clone())
                    .text_size(px(12.0))
                    .text_color(move || nsh_base::theme().muted_foreground),
            )
            .child(text(linked.summary.clone().unwrap_or_default()).flex_1())
            .child(text(linked.status.clone().unwrap_or_default()).text_size(px(12.0)))
            .into_element()
    });
    let created = crate::presentation::format_timestamp_for(issue.created_at, None);
    let updated = crate::presentation::format_timestamp_for(row.updated_at, None);
    let due = issue
        .due_date
        .map(|date| date.to_string())
        .unwrap_or_else(|| "No due date".to_owned());
    let assignee = row.assignee.clone();
    let reporter = issue
        .reporter_display_name
        .clone()
        .unwrap_or_else(|| "Reporter unavailable".to_owned());
    let description = issue
        .description_text
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "No cached description is available.".to_owned());
    let open_issue = actions.open_issue.clone();
    scroll()
        .test_id("team-issue-detail")
        .role(AccessibilityRole::Group)
        .label(format!("{key}: {}", issue.summary))
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(
            view()
                .flex_col()
                .gap_4()
                .px_5()
                .py_4()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            text(format!("{}  /  {key}", issue.project.name))
                                .text_size(px(13.0))
                                .text_color(move || nsh_base::theme().muted_foreground)
                                .flex_1(),
                        )
                        .child(action_button(
                            "Open in Issues",
                            "team-open-in-issues",
                            move || (open_issue)(id.clone()),
                        )),
                )
                .child(
                    text(issue.summary.clone())
                        .text_size(px(24.0))
                        .font_weight(FontWeight(600)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(issue.issue_type.name.clone())
                                .text_size(px(13.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .child(text("·").text_color(move || nsh_base::theme().muted_foreground))
                        .child(text(issue.status.name.clone()).text_size(px(13.0)))
                        .child(text("·").text_color(move || nsh_base::theme().muted_foreground))
                        .child(
                            text(
                                issue
                                    .priority
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| "No priority".to_owned()),
                            )
                            .text_size(px(13.0)),
                        ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text("Latest activity").font_weight(FontWeight(600)))
                        .child(text(row.latest_update.clone()).text_size(px(13.0)))
                        .child(
                            text(format!("Updated {updated} · Age {}", row.age))
                                .text_size(px(12.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
                        ),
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
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text("Linked issues").font_weight(FontWeight(600)))
                        .children(linked),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text("Details").font_weight(FontWeight(600)))
                        .child(detail_pair("Assignee", assignee))
                        .child(detail_pair("Reporter", reporter))
                        .child(detail_pair(
                            "Status category",
                            issue
                                .status
                                .category
                                .clone()
                                .unwrap_or_else(|| "Uncategorized".to_owned()),
                        ))
                        .child(detail_pair("Created", created))
                        .child(detail_pair("Updated", updated))
                        .child(detail_pair("Due date", due)),
                ),
        )
        .into_element()
}

fn detail_pair(label: &'static str, value: String) -> AnyElement {
    view()
        .flex_row()
        .items_start()
        .gap_3()
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(move || nsh_base::theme().muted_foreground)
                .w(px(100.0)),
        )
        .child(text(value).text_size(px(13.0)).flex_1())
        .into_element()
}

/// Preferences, notification diagnostics, account details, and logout.
fn settings_group(
    title: &'static str,
    description: &'static str,
    content: AnyElement,
) -> AnyElement {
    view()
        .role(AccessibilityRole::Group)
        .label(title)
        .test_id("settings-group")
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_md()
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .child(text(title).font_weight(FontWeight(600)))
        .child(
            text(description)
                .text_size(px(13.0))
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(content)
        .into_element()
}

fn team_preferences_editor(
    context: WorkspaceContext,
    members_input: Signal<String>,
    search: Signal<String>,
) -> AnyElement {
    let actions = context.actions.get();
    view()
        .test_id("settings-team-editor")
        .flex_col()
        .gap_3()
        .child(
            view()
                .flex_row()
                .gap_2()
                .items_center()
                .child(
                    input()
                        .test_id("settings-team-search")
                        .label("Search Jira users by name or email")
                        .placeholder("Find a teammate")
                        .value(move || search.get())
                        .on_change(move |value: &str| search.set(value.to_owned()))
                        .flex_1(),
                )
                .child(action_button(
                    "Search Jira",
                    "settings-team-search-submit",
                    {
                        let actions = actions.clone();
                        move || (actions.search_users)(search.get())
                    },
                )),
        )
        .child(
            text(move || {
                if context.is_searching_users.get() {
                    "Searching Jira users…".to_owned()
                } else {
                    String::new()
                }
            })
            .text_size(px(12.0))
            .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(dynamic(move || {
            let query = search.get().trim().to_ascii_lowercase();
            let mut matches = context
                .team_search_results
                .get()
                .into_iter()
                .filter(|user| {
                    user.active
                        && (query.is_empty()
                            || user.display_name.to_ascii_lowercase().contains(&query))
                })
                .collect::<Vec<_>>();
            matches.sort_by(|left, right| {
                left.display_name
                    .to_ascii_lowercase()
                    .cmp(&right.display_name.to_ascii_lowercase())
            });
            view().flex_col().children(matches.into_iter().map(|user| {
                let identifier = user.account_id.to_string();
                let name = user.display_name.clone();
                let add_identifier = identifier.clone();
                let disabled_identifier = identifier.clone();
                let members = members_input;
                let disabled = members_input;
                view()
                    .test_id("settings-team-search-result")
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .py_1()
                    .child(text(name).flex_1())
                    .child(
                        button()
                            .test_id("settings-team-add")
                            .disabled(move || {
                                configured_member_count(&disabled) >= MAX_TEAM_MEMBERS
                                    || disabled
                                        .get()
                                        .lines()
                                        .any(|line| line.trim() == disabled_identifier)
                            })
                            .child(text("Add"))
                            .on_press(move |_: &()| {
                                members.update(|current| {
                                    if configured_member_count(&members_input) < MAX_TEAM_MEMBERS
                                        && !current
                                            .lines()
                                            .any(|line| line.trim() == add_identifier)
                                    {
                                        if !current.is_empty() && !current.ends_with('\n') {
                                            current.push('\n');
                                        }
                                        current.push_str(&add_identifier);
                                    }
                                });
                            }),
                    )
            }))
        }))
        .child(
            text("Configured teammates")
                .text_size(px(13.0))
                .font_weight(FontWeight(600)),
        )
        .child(dynamic(move || {
            let current = members_input.get();
            let saved = context.preferences.get().team_members;
            let users = context.users.get();
            let configured = current
                .lines()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            view()
                .test_id("settings-team-members")
                .flex_col()
                .children(configured.into_iter().map(|identifier| {
                    let saved_member = saved.iter().find(|member| {
                        member.identifier == identifier || member.account_id == identifier
                    });
                    let user = users
                        .iter()
                        .find(|user| user.account_id.as_str() == identifier);
                    let display_name = saved_member
                        .map(|member| member.display_name.clone())
                        .or_else(|| user.map(|user| user.display_name.clone()))
                        .or_else(|| identifier.contains('@').then_some(identifier.clone()))
                        .unwrap_or_else(|| "Saved Jira account".to_owned());
                    let remove = identifier.clone();
                    let members = members_input;
                    view()
                        .test_id("settings-team-member")
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .py_2()
                        .border_b_1()
                        .border_color(move || nsh_base::theme().border)
                        .child(text(display_name).flex_1())
                        .child(action_button("Remove", "settings-team-remove", move || {
                            members.update(|current| {
                                *current = current
                                    .lines()
                                    .filter(|line| line.trim() != remove)
                                    .collect::<Vec<_>>()
                                    .join("\n");
                            })
                        }))
                }))
        }))
        .child(
            text(move || {
                format!(
                    "{} configured · maximum {MAX_TEAM_MEMBERS}",
                    members_input
                        .get()
                        .lines()
                        .filter(|line| !line.trim().is_empty())
                        .count()
                )
            })
            .text_size(px(12.0))
            .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(
                    button()
                        .test_id("settings-team-save")
                        .disabled(move || {
                            !context.configured.get()
                                || context.is_syncing.get()
                                || configured_member_count(&members_input) > MAX_TEAM_MEMBERS
                        })
                        .child(text("Save team"))
                        .on_press({
                            let actions = actions.clone();
                            move |_: &()| {
                                let members = members_input
                                    .get()
                                    .lines()
                                    .map(str::trim)
                                    .filter(|line| !line.is_empty())
                                    .map(str::to_owned)
                                    .collect();
                                (actions.save_team)(members);
                            }
                        }),
                )
                .child(
                    button()
                        .test_id("settings-team-refresh")
                        .disabled(move || !context.configured.get() || context.is_syncing.get())
                        .child(text("Refresh team"))
                        .on_press(move |_: &()| (actions.refresh_team)()),
                ),
        )
        .child(
            text(move || context.status.get())
                .test_id("team-settings-feedback")
                .text_size(px(12.0))
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .into_element()
}

fn configured_member_count(members: &Signal<String>) -> usize {
    members
        .get()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .count()
}

/// Preferences, notification diagnostics, account details, and logout.
pub(crate) fn render_settings(context: WorkspaceContext) -> AnyElement {
    let preferences = context.preferences.get();
    let initial_members = if preferences.team_members.is_empty() {
        context.team_members.get()
    } else {
        preferences
            .team_members
            .iter()
            .map(|member| member.identifier.clone())
            .collect()
    };
    let team_members = signal(initial_members.join("\n"));
    let team_search = signal(String::new());
    let scope = signal(
        context
            .scope
            .get()
            .unwrap_or_else(|| jira_application::DEFAULT_JQL_SCOPE.to_owned()),
    );
    let category = context.settings_category;
    scroll()
        .test_id("settings-screen")
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap_3()
                .px_5()
                .py_4()
                .child(text("Settings").text_size(px(20.0)).font_weight(FontWeight(600)))
                .child(
                    view()
                        .test_id("settings-category-navigation")
                        .role(AccessibilityRole::Tablist)
                        .label("Settings categories")
                        .flex_row()
                        .flex_wrap()
                        .gap_1()
                        .children([
                            ("Appearance", "appearance"),
                            ("Issue scope", "scope"),
                            ("Team tracker", "team"),
                            ("Desktop notifications", "notifications"),
                            ("Jira account", "account"),
                        ].into_iter().map(|(label, id)| settings_category_button(label, id, category))),
                )
                .child(dynamic(move || match category.get().as_str() {
                    "scope" => settings_group(
                        "Issue scope",
                        "Choose the Jira scope used for your assigned or watched account view.",
                        scope_preferences(context, scope),
                    ),
                    "team" => settings_group(
                        "Team tracker",
                        "Find teammates by name and manage who appears in the in-progress tracker. Existing entries remain until you remove them.",
                        team_preferences_editor(context, team_members, team_search),
                    ),
                    "notifications" => settings_group(
                        "Desktop notifications",
                        "Local notification delivery for this device.",
                        notification_preferences(context),
                    ),
                    "account" => settings_group(
                        "Jira account",
                        "Account and local credential controls.",
                        account_preferences(context),
                    ),
                    _ => settings_group(
                        "Appearance",
                        "Follow the system appearance or choose a fixed theme.",
                        appearance_preferences(context),
                    ),
                })),
        )
        .into_element()
}

fn settings_category_button(
    label: &'static str,
    category: &'static str,
    current: Signal<String>,
) -> AnyElement {
    let id = match category {
        "scope" => "settings-category-scope",
        "team" => "settings-category-team",
        "notifications" => "settings-category-notifications",
        "account" => "settings-category-account",
        _ => "settings-category-appearance",
    };
    button()
        .test_id(id)
        .selected(move || current.get() == category)
        .child(text(label))
        .on_press(move |_: &()| current.set(category.to_owned()))
        .into_element()
}

fn appearance_preferences(context: WorkspaceContext) -> AnyElement {
    view()
        .flex_col()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(appearance_button(
                    "System",
                    AppearancePreference::System,
                    context.appearance,
                    context.actions,
                ))
                .child(appearance_button(
                    "Light",
                    AppearancePreference::Light,
                    context.appearance,
                    context.actions,
                ))
                .child(appearance_button(
                    "Dark",
                    AppearancePreference::Dark,
                    context.appearance,
                    context.actions,
                )),
        )
        .into_element()
}

fn scope_preferences(context: WorkspaceContext, scope: Signal<String>) -> AnyElement {
    let invalid = move || normalize_issue_jql_scope(Some(scope.get())).is_err();
    let live = context.configured;
    let syncing = context.is_syncing;
    let actions = context.actions.get();
    view().flex_col().gap_2()
        .child(text("Jira Desk applies assigned-or-watched membership and incremental updated overlap to this expression. Do not include ORDER BY.").text_size(px(12.0)))
        .child(input().test_id("settings-scope").label("JQL scope").multiline(true).value(move || scope.get()).on_change(move |value: &str| scope.set(value.to_owned())).h(px(88.0)))
        .child(text(move || format!("{} characters · {} bytes · maximum {} bytes", scope.get().chars().count(), scope.get().len(), jira_application::MAX_JQL_SCOPE_LENGTH)).test_id("settings-scope-count").text_size(px(12.0)).text_color(move || if invalid() { nsh_base::theme().destructive } else { nsh_base::theme().muted_foreground }))
        .child(view().flex_row().flex_wrap().gap_2()
            .child(button().test_id("settings-scope-save").disabled(move || !live.get() || syncing.get() || invalid())
                .child(text("Save and refresh"))
                .on_press({ let actions = actions.clone(); move |_: &()| {
                    let value = scope.get();
                    (actions.save_scope)(if value.trim() == jira_application::DEFAULT_JQL_SCOPE { None } else { Some(value) });
                }}))
            .child(button().test_id("settings-scope-reset").disabled(move || !live.get() || syncing.get())
                .child(text("Use default scope"))
                .on_press({ let actions = actions.clone(); move |_: &()| {
                    scope.set(jira_application::DEFAULT_JQL_SCOPE.to_owned());
                    (actions.save_scope)(None);
                }})))
        .into_element()
}

fn notification_preferences(context: WorkspaceContext) -> AnyElement {
    let actions = context.actions.get();
    view().flex_col().gap_2()
        .child(text("Send a local test through the operating system notification service. This never calls Jira or changes the update feed.").text_size(px(13.0)))
        .child(button().test_id("notification-test").disabled(move || !context.configured.get())
            .child(text("Send test notification"))
            .on_press(move |_: &()| (actions.test_notification)()))
        .child(text(move || context.status.get()).test_id("notification-test-result").text_size(px(12.0)).text_color(move || nsh_base::theme().muted_foreground))
        .into_element()
}

fn account_preferences(context: WorkspaceContext) -> AnyElement {
    let actions = context.actions.get();
    view().flex_col().gap_2()
        .child(text(move || context.authenticated_user.get().map(|user| format!("{} · {}", user.display_name, user.account_id)).unwrap_or_else(|| "No Jira account connected".to_owned())))
        .child(text(move || context.site_label.get()).text_size(px(13.0)).text_color(move || nsh_base::theme().muted_foreground))
        .child(text("Credentials are stored only in the operating system keychain; Jira issue edits require their own explicit confirmation.").text_size(px(12.0)).text_color(move || nsh_base::theme().muted_foreground))
        .child(view().flex_row().flex_wrap().gap_2()
            .child(action_button("Log out", "settings-logout", { let actions = actions.clone(); move || (actions.logout)() }))
            .child(action_button("Forget saved Jira login", "settings-forget-login", move || (actions.forget_saved_login)())))
        .into_element()
}

fn appearance_button(
    label: &'static str,
    preference: AppearancePreference,
    current: Signal<AppearancePreference>,
    actions: Signal<crate::workspace::WorkspaceActions>,
) -> impl IntoElement {
    button()
        .selected(move || current.get() == preference)
        .test_id(match preference {
            AppearancePreference::System => "appearance-system",
            AppearancePreference::Light => "appearance-light",
            AppearancePreference::Dark => "appearance-dark",
        })
        .child(text(label))
        .on_press(move |_: &()| (actions.get().set_appearance)(preference))
}

#[cfg(test)]
mod tests {
    use super::is_in_progress;

    #[cfg(feature = "ui-automation")]
    use super::*;

    #[cfg(feature = "ui-automation")]
    use crate::{
        live_workspace::CachedWorkspace,
        sample_data::{sample_issues, sample_updates, sample_users},
    };

    #[test]
    fn team_category_accepts_jira_indeterminate_and_status_name_fallbacks() {
        let mut issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture has an issue");
        issue.status.category = Some("indeterminate".to_owned());
        assert!(is_in_progress(&issue));

        issue.status.category = None;
        issue.status.name = "In Progress".to_owned();
        assert!(is_in_progress(&issue));

        issue.status.category = Some("done".to_owned());
        assert!(!is_in_progress(&issue));
    }

    #[cfg(all(feature = "ui-automation", target_os = "macos"))]
    #[component]
    fn ActivityFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let issues = sample_issues();
        let events = sample_updates();
        context.cached.set(CachedWorkspace { issues, events });
        context.users.set(sample_users());
        context.configured.set(true);
        context.window_width.set(390.0);
        render_updates(context)
    }

    #[cfg(all(feature = "ui-automation", target_os = "macos"))]
    #[component]
    fn TeamFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let issues = sample_issues();
        let events = sample_updates();
        context.team_cached.set(CachedWorkspace { issues, events });
        context.users.set(sample_users());
        context.team_members.set(vec!["fixture-member".to_owned()]);
        context.configured.set(true);
        context.window_width.set(1100.0);
        render_team(context)
    }

    #[cfg(all(feature = "ui-automation", target_os = "macos"))]
    #[component]
    fn SettingsFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let users = sample_users();
        context.users.set(users);
        context.configured.set(true);
        render_settings(context)
    }

    #[cfg(all(feature = "ui-automation", target_os = "macos"))]
    mod macos_fixture_ui {
        use super::*;
        use nsh_engine::{EngineConfig, Root};
        use nsh_testing::Headless;

        #[test]
        fn activity_selection_opens_local_reader_and_back_restores_list() {
            let mut app = Headless::start(EngineConfig::new(Root::of::<ActivityFixtureRoot>()))
                .expect("fixture activity screen starts without Jira access");
            app.wait_for("id:updates-screen")
                .expect("activity screen is visible");
            app.wait_for("id:update-group")
                .expect("fixture activity rows are rendered");
            assert!(app.screen().matches("label:Local Jira activity").unwrap());

            app.press("id:update-list >> id:update-select-issue >> nth=0")
                .expect("selecting a ticket opens the local reader");
            app.wait_for("id:update-mobile-reading")
                .expect("compact reading pane is shown");
            app.wait_for("id:update-reading-pane")
                .expect("cached issue detail is visible");
            app.press("id:update-open-in-issues")
                .expect("explicit Issues action is reachable");
            app.press("id:update-reading-back")
                .expect("Back returns to activity list");
            app.wait_for("id:update-list")
                .expect("activity list is restored");

            let screen = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("updates-screen"))
                .expect("activity screen has a stable layout id");
            assert!(screen.bounds.size.width.0 <= 390.0);
            assert!(!screen.hidden);
        }

        #[test]
        fn team_table_and_read_only_detail_share_the_desktop_viewport() {
            let mut config = EngineConfig::new(Root::of::<TeamFixtureRoot>());
            config.viewport = Size::new(px(1370.0), px(900.0));
            config.environment.window = config.viewport;
            let mut app = Headless::start(config).expect("fixture team screen starts locally");
            app.wait_for("id:team-screen")
                .expect("team tracker is visible");
            app.wait_for("id:team-ticket-table")
                .expect("sortable table is mounted");
            app.wait_for("id:team-issue-detail")
                .expect("read-only local issue detail is mounted");
            assert!(
                app.screen()
                    .matches("label:In-progress team tickets")
                    .unwrap()
            );
            app.press("id:team-open-in-issues")
                .expect("explicit Issues action is reachable");

            let nodes = app.screen().layout_nodes();
            let table = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("team-ticket-table"))
                .expect("table geometry is recorded");
            let detail = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("team-issue-detail"))
                .expect("detail geometry is recorded");
            assert!(table.bounds.size.width.0 >= 280.0);
            assert!(detail.bounds.size.width.0 >= 320.0);
            assert!(!table.hidden && !detail.hidden);
        }

        #[test]
        fn settings_exposes_name_search_and_removable_team_preferences() {
            let mut app = Headless::start(EngineConfig::new(Root::of::<SettingsFixtureRoot>()))
                .expect("fixture settings screen starts locally");
            app.wait_for("id:settings-screen")
                .expect("settings screen is visible");
            app.press("id:settings-category-team")
                .expect("team preference tab is accessible");
            app.wait_for("id:settings-team-editor")
                .expect("team preferences are available in Settings");
            assert!(
                app.screen()
                    .matches("label:Search Jira users by name or email")
                    .unwrap()
            );
            assert!(app.screen().matches("id:settings-team-save").unwrap());
        }
    }
}
