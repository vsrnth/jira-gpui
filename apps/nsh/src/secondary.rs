//! Updates, team, and settings screens.

mod updates;

use std::collections::HashSet;

use jira_domain::{Issue, IssueId};
use nsh_base::{button, input};
use nsh_core::prelude::*;

use crate::{
    local_data::{MAX_TEAM_MEMBERS, normalize_issue_jql_scope},
    presentation::{
        IdentityDirectory, IssueStatusFilter, UpdateFilter, UpdateGroupViewModel,
        compact_update_rows, update_group_event_ids,
    },
    workspace::{AppearancePreference, WorkspaceContext},
};

pub(crate) use updates::{unread_event_count, visible_update_group_indices};

fn action_button(label: &'static str, id: &'static str, action: impl Fn() + 'static) -> AnyElement {
    button()
        .test_id(id)
        .child(text(label))
        .on_press(move |_: &()| action())
        .into_element()
}

fn heading(title: &'static str, subtitle: &'static str) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(text(title).text_size(px(22.0)).font_weight(FontWeight(600)))
        .child(text(subtitle).text_size(px(13.0)))
}

fn issue_for_group<'a>(group: &UpdateGroupViewModel, issues: &'a [Issue]) -> Option<&'a Issue> {
    issues.iter().find(|issue| issue.id == group.issue_id)
}

fn is_in_progress(issue: &Issue) -> bool {
    let category = issue
        .status
        .category
        .as_deref()
        .unwrap_or(issue.status.name.as_str());
    let category = if category.eq_ignore_ascii_case("indeterminate") {
        "In progress"
    } else {
        category
    };
    IssueStatusFilter::InProgress.matches(category)
}

/// Activity feed with issue grouping, unread filtering, text/status filtering, and read actions.
pub(crate) fn render_updates(context: WorkspaceContext) -> AnyElement {
    let query = signal(String::new());
    let update_filter = signal(UpdateFilter::Unread);
    let status_filter = signal(IssueStatusFilter::All);
    let expanded = signal(HashSet::<IssueId>::new());
    let selected_issue = signal(None::<IssueId>);

    view()
        .test_id("updates-screen")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .px_5()
        .py_4()
        .child(heading(
            "Activity",
            "Recent changes across your Jira issues",
        ))
        .child(dynamic(move || {
            let Some(issue_id) = selected_issue.get() else {
                return view().into_element();
            };
            let cached = context.cached.get();
            let users = context.users.get();
            let groups = crate::presentation::update_groups_for_events(
                &cached.events,
                &cached.issues,
                &users,
            );
            update_reading_pane(
                &issue_id,
                &cached.issues,
                &groups,
                selected_issue,
                context.actions.get(),
            )
        }))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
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
                    button()
                        .test_id("updates-filter-unread")
                        .selected(move || filter.get() == UpdateFilter::Unread)
                        .child(text(move || {
                            let count =
                                unread_event_count(&crate::presentation::update_groups_for_events(
                                    &events.get().events,
                                    &events.get().issues,
                                    &context.users.get(),
                                ));
                            format!("Unread · {count}")
                        }))
                        .on_press(move |_: &()| filter.set(UpdateFilter::Unread))
                })
                .child(
                    button()
                        .test_id("updates-filter-all")
                        .selected(move || update_filter.get() == UpdateFilter::All)
                        .child(text("All activity"))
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
                        button()
                            .test_id(id)
                            .selected(move || status_filter.get() == filter)
                            .child(text(label))
                            .on_press(move |_: &()| status_filter.set(filter))
                            .into_element()
                    }),
                )
                .child(action_button("Mark all read", "updates-mark-all-read", {
                    let actions = context.actions.get();
                    move || (actions.mark_all_read)()
                })),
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
            let rows = visible.into_iter().map(|index| {
                let group = &groups[index];
                update_group_card(
                    group,
                    &cached.issues,
                    expanded,
                    selected_issue,
                    actions.clone(),
                )
                .into_element()
            });
            view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap_2()
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(view().flex_col().gap_2().children(rows)),
                )
                .into_element()
        }))
        .child(text(move || context.status.get()).text_size(px(12.0)))
        .into_element()
}

fn update_group_card(
    group: &UpdateGroupViewModel,
    issues: &[Issue],
    expanded: Signal<HashSet<IssueId>>,
    selected_issue: Signal<Option<IssueId>>,
    actions: crate::workspace::WorkspaceActions,
) -> impl IntoElement {
    let issue_id = group.issue_id.clone();
    let event_ids = update_group_event_ids(group);
    let events = compact_update_rows(&group.events);
    let event_count = events.len();
    let expanded_now = expanded.get().contains(&issue_id);
    let limit = if expanded_now {
        events.len()
    } else {
        events.len().min(3)
    };
    let issue_summary = issue_for_group(group, issues)
        .map(|issue| issue.summary.clone())
        .unwrap_or_else(|| group.issue_summary.clone());
    view()
        .role(AccessibilityRole::Group)
        .label(format!("{}: {}", group.issue_key, issue_summary))
        .test_id("update-group")
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0xd7dce3))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .flex_col()
                        .flex_1()
                        .child(text(format!("{}  ·  {issue_summary}", group.issue_key)))
                        .child(text(group.latest_occurred_at.clone()).text_size(px(12.0))),
                )
                .child(if group.unread {
                    text(format!("{} unread", group.unread_count))
                        .font_weight(FontWeight(600))
                        .into_element()
                } else {
                    text("Read").into_element()
                }),
        )
        .children(events.into_iter().take(limit).map(|event| {
            let copy = match event {
                crate::presentation::CompactedUpdateRow::Event(event) => {
                    format!("{} · {}", event.occurred_at, event.change)
                }
                crate::presentation::CompactedUpdateRow::GenericSummary { count, occurred_at } => {
                    format!(
                        "{occurred_at} · {}",
                        crate::presentation::generic_summary_label(count)
                    )
                }
            };
            text(copy).text_size(px(13.0)).into_element()
        }))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(action_button(
                    "Read ticket",
                    "update-read-ticket",
                    move || {
                        selected_issue.set(Some(issue_id.clone()));
                    },
                ))
                .child(if group.unread {
                    let actions = actions.clone();
                    action_button("Mark read", "update-mark-read", move || {
                        (actions.mark_read)(event_ids.clone(), true)
                    })
                } else {
                    text("").into_element()
                })
                .child(if event_count > 3 {
                    let issue_id = group.issue_id.clone();
                    let label = if expanded_now {
                        "Show fewer"
                    } else {
                        "Show all"
                    };
                    action_button(label, "update-expand", move || {
                        expanded.update(|items| {
                            if !items.insert(issue_id.clone()) {
                                items.remove(&issue_id);
                            }
                        });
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
    selected_issue: Signal<Option<IssueId>>,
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
                    text(format!("{} · {}", event.occurred_at, event.change)).into_element()
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let issue_id_for_open = issue_id.clone();
    view()
        .test_id("update-reading-pane")
        .role(AccessibilityRole::Group)
        .label(format!("{key}: {summary}"))
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0x8aa2bf))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(text(format!("{key} · {summary}")).flex_1())
                .child(action_button("Close", "update-reading-close", move || {
                    selected_issue.set(None);
                })),
        )
        .child(text(description).text_size(px(13.0)))
        .child(text("Update timeline").font_weight(FontWeight(600)))
        .children(timeline)
        .child(action_button(
            "Open in Issues",
            "update-open-in-issues",
            move || (actions.open_issue)(issue_id_for_open.clone()),
        ))
        .into_element()
}

/// Team issue view and member configuration.
pub(crate) fn render_team(context: WorkspaceContext) -> AnyElement {
    let saved_members = context.preferences.get().team_members;
    let initial_members = if saved_members.is_empty() {
        context.team_members.get()
    } else {
        saved_members
            .iter()
            .map(|member| member.identifier.clone())
            .collect()
    };
    let members_input = signal(initial_members.join("\n"));
    let search = signal(String::new());
    let issues = context.team_cached;
    view()
        .test_id("team-screen")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .px_5()
        .py_4()
        .child(heading(
            "Team tracker",
            "In progress Jira issues assigned to your configured team",
        ))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(
                    input()
                        .test_id("team-search")
                        .label("Search team members")
                        .placeholder("Find a Jira user")
                        .value(move || search.get())
                        .on_change(move |value: &str| search.set(value.to_owned()))
                        .flex_1(),
                )
                .child(action_button("Search", "team-search-submit", {
                    let actions = context.actions.get();
                    move || (actions.search_users)(search.get())
                })),
        )
        .child(dynamic(move || {
            let term = search.get().trim().to_lowercase();
            let matches = context
                .team_search_results
                .get()
                .into_iter()
                .filter(|user| {
                    term.is_empty()
                        || user.display_name.to_lowercase().contains(&term)
                        || user.account_id.to_string().to_lowercase().contains(&term)
                });
            view()
                .flex_col()
                .gap_1()
                .children(matches.map(|user| {
                    let account = user.account_id.to_string();
                    let label = user.display_name.clone();
                    let input = members_input;
                    let add_account = account.clone();
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(text(label))
                        .child(action_button("Add", "team-add-member", move || {
                            input.update(|current| {
                                if !current.lines().any(|line| line.trim() == add_account) {
                                    if !current.is_empty() && !current.ends_with('\n') {
                                        current.push('\n');
                                    }
                                    current.push_str(&add_account);
                                }
                            });
                        }))
                }))
                .into_element()
        }))
        .child(
            input()
                .test_id("team-members")
                .label("Team tracker members, one account ID or email per line")
                .multiline(true)
                .value(move || members_input.get())
                .on_change(move |value: &str| members_input.set(value.to_owned()))
                .h(px(112.0)),
        )
        .child(text(move || {
            format!(
                "{} configured · maximum {MAX_TEAM_MEMBERS}",
                members_input
                    .get()
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .count()
            )
        }))
        .child(text(move || {
            if context.is_searching_users.get() {
                "Searching Jira users…".to_owned()
            } else {
                String::new()
            }
        }))
        .child(dynamic(move || {
            let current = members_input.get();
            let saved = context.preferences.get().team_members;
            view()
                .flex_col()
                .gap_1()
                .children(saved.into_iter().filter_map(|member| {
                    if !current.lines().any(|line| line.trim() == member.identifier) {
                        return None;
                    }
                    let identifier = member.identifier.clone();
                    let remove_input = members_input;
                    Some(
                        view()
                            .test_id("team-member-row")
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(text(member.display_name))
                            .child(action_button("Remove", "team-remove-member", move || {
                                remove_input.update(|value| {
                                    *value = value
                                        .lines()
                                        .filter(|line| line.trim() != identifier)
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                });
                            })),
                    )
                }))
                .into_element()
        }))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(action_button("Save team", "team-save", {
                    let actions = context.actions.get();
                    move || {
                        let members = members_input
                            .get()
                            .lines()
                            .map(str::trim)
                            .filter(|line| !line.is_empty())
                            .map(str::to_owned)
                            .collect();
                        (actions.save_team)(members);
                    }
                }))
                .child(action_button("Refresh team", "team-refresh", {
                    let actions = context.actions.get();
                    move || (actions.refresh_team)()
                })),
        )
        .child(dynamic(move || {
            let issues = issues.get().issues;
            let users = context.users.get();
            let mut identities = IdentityDirectory::from_users(&users);
            for issue in &issues {
                identities.include_issue(issue);
            }
            let rows = issues.into_iter().filter(is_in_progress).map(|issue| {
                let name = identities.display(issue.assignee.as_ref(), "Unassigned");
                let key = issue.key.to_string();
                let summary = issue.summary.clone();
                let open = context.actions.get();
                let id = issue.id.clone();
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(text(format!("{key} · {summary} · {name}")).flex_1())
                    .child(action_button("Open", "team-open-issue", move || {
                        (open.open_issue)(id.clone())
                    }))
            });
            view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap_2()
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(view().flex_col().gap_2().children(rows)),
                )
                .into_element()
        }))
        .child(text(move || context.status.get()).text_size(px(12.0)))
        .into_element()
}

/// Preferences, notification diagnostics, account details, and logout.
pub(crate) fn render_settings(context: WorkspaceContext) -> AnyElement {
    let scope_input = signal(
        context
            .scope
            .get()
            .unwrap_or_else(|| jira_application::DEFAULT_JQL_SCOPE.to_owned()),
    );
    let scope_chars = move || scope_input.get().chars().count();
    let scope_bytes = move || scope_input.get().len();
    let scope_invalid = move || normalize_issue_jql_scope(Some(scope_input.get())).is_err();
    let appearance = context.appearance;
    let actions = context.actions.get();
    scroll()
        .test_id("settings-screen")
        .flex_1()
        .child(view()
        .flex_col()
        .gap_4()
        .px_5()
        .py_4()
        .child(heading("Settings", "Preferences for this Jira Desk workspace"))
        .child(view().role(AccessibilityRole::Group).label("Appearance settings")
            .flex_col().gap_2()
            .child(text("Appearance").font_weight(FontWeight(600)))
            .child(text("Follow the system or choose a fixed theme.").text_size(px(13.0)))
            .child(view().flex_row().gap_2()
                .child(appearance_button("System", AppearancePreference::System, appearance, context.actions))
                .child(appearance_button("Light", AppearancePreference::Light, appearance, context.actions))
                .child(appearance_button("Dark", AppearancePreference::Dark, appearance, context.actions))))
        .child(view().role(AccessibilityRole::Group).label("Jira issue scope settings")
            .flex_col().gap_2()
            .child(text("Issue scope").font_weight(FontWeight(600)))
            .child(text("Choose the scope used for assigned or watched issues. Jira Desk applies account membership, incremental updated overlap, and ordering.").text_size(px(13.0)))
            .child(input().test_id("settings-scope")
                .label("JQL scope")
                .multiline(true)
                .value(move || scope_input.get())
                .on_change(move |value: &str| scope_input.set(value.to_owned()))
                .h(px(96.0)))
            .child(text(move || format!("{} characters · {} bytes · maximum {} bytes", scope_chars(), scope_bytes(), jira_application::MAX_JQL_SCOPE_LENGTH)).text_size(px(12.0)))
            .child(view().flex_row().gap_2()
                .child(button().test_id("settings-scope-save").disabled(scope_invalid)
                    .child(text("Save and refresh"))
                    .on_press({
                    let actions = actions.clone();
                    move |_: &()| {
                        let scope = scope_input.get();
                        (actions.save_scope)(if scope.trim() == jira_application::DEFAULT_JQL_SCOPE { None } else { Some(scope) });
                    }
                }))
                .child(action_button("Use default scope", "settings-scope-reset", {
                    let actions = actions.clone();
                    move || {
                        scope_input.set(jira_application::DEFAULT_JQL_SCOPE.to_owned());
                        (actions.save_scope)(None);
                    }
                }))))
        .child(view().role(AccessibilityRole::Group).label("Desktop notification settings")
            .flex_col().gap_2()
            .child(text("Desktop notifications").font_weight(FontWeight(600)))
            .child(text("Send a local notification test. This never calls Jira or changes the update feed.").text_size(px(13.0)))
            .child(action_button("Send test notification", "notification-test", {
                let actions = actions.clone();
                move || (actions.test_notification)()
            })))
        .child(view().role(AccessibilityRole::Group).label("Jira account")
            .flex_col().gap_2()
            .child(text("Account").font_weight(FontWeight(600)))
            .child(text(move || context.authenticated_user.get().map(|user| format!("{} · {}", user.display_name, user.account_id)).unwrap_or_else(|| "No Jira account connected".to_owned())))
            .child(text(move || context.site_label.get()).text_size(px(13.0)))
            .child(action_button("Log out", "settings-logout", {
                let actions = actions.clone();
                move || (actions.logout)()
            }))
            .child(action_button("Forget saved Jira login", "settings-forget-login", {
                move || (actions.forget_saved_login)()
            })))
        .child(text(move || context.status.get()).text_size(px(12.0))))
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
}
