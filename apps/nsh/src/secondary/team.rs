//! Stable, fixture-friendly row mapping and sorting for the team tracker.

use std::collections::HashMap;

use jira_domain::{Issue, IssueId, Timestamp, UpdateEvent, User};

use crate::presentation::{IdentityDirectory, describe_update_with_directory};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TeamSortField {
    Ticket,
    Summary,
    Assignee,
    Age,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TeamSortDirection {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TeamSort {
    pub(crate) field: TeamSortField,
    pub(crate) direction: TeamSortDirection,
}

impl Default for TeamSort {
    fn default() -> Self {
        Self {
            field: TeamSortField::Age,
            direction: TeamSortDirection::Descending,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TeamTicketRow {
    pub(crate) issue_id: IssueId,
    pub(crate) key: String,
    pub(crate) summary: String,
    pub(crate) assignee: String,
    pub(crate) age: String,
    pub(crate) age_seconds: i64,
    pub(crate) latest_update: String,
    pub(crate) updated_at: Timestamp,
}

pub(crate) fn team_ticket_rows(
    issues: &[Issue],
    events: &[UpdateEvent],
    users: &[User],
    now: Timestamp,
    sort: TeamSort,
) -> Vec<TeamTicketRow> {
    let mut identities = IdentityDirectory::from_users(users);
    for issue in issues {
        identities.include_issue(issue);
    }
    let mut latest_events = HashMap::new();
    for event in events {
        latest_events
            .entry(event.issue_id.clone())
            .and_modify(|current: &mut &UpdateEvent| {
                if event.occurred_at > current.occurred_at
                    || (event.occurred_at == current.occurred_at && event.id > current.id)
                {
                    *current = event;
                }
            })
            .or_insert(event);
    }
    let mut rows = issues
        .iter()
        .filter(|issue| in_progress(issue))
        .map(|issue| {
            let latest_event = latest_events.get(&issue.id).copied();
            let updated_at = latest_event
                .map(|event| event.occurred_at.max(issue.updated_at))
                .unwrap_or(issue.updated_at);
            let latest_update = latest_event
                .filter(|event| event.occurred_at >= issue.updated_at)
                .map(|event| describe_update_with_directory(event, &identities))
                .unwrap_or_else(|| format!("Jira issue updated · currently {}", issue.status.name));
            let age_seconds = (now - updated_at).whole_seconds().max(0);
            TeamTicketRow {
                issue_id: issue.id.clone(),
                key: issue.key.to_string(),
                summary: issue.summary.clone(),
                assignee: identities.display(issue.assignee.as_ref(), "Unassigned"),
                age: format_age(age_seconds),
                age_seconds,
                latest_update,
                updated_at,
            }
        })
        .collect::<Vec<_>>();
    sort_team_rows(&mut rows, sort);
    rows
}

pub(crate) fn sort_team_rows(rows: &mut [TeamTicketRow], sort: TeamSort) {
    rows.sort_by(|left, right| {
        let ordering = match sort.field {
            TeamSortField::Ticket => left
                .key
                .to_ascii_lowercase()
                .cmp(&right.key.to_ascii_lowercase()),
            TeamSortField::Summary => left
                .summary
                .to_ascii_lowercase()
                .cmp(&right.summary.to_ascii_lowercase()),
            TeamSortField::Assignee => left
                .assignee
                .to_ascii_lowercase()
                .cmp(&right.assignee.to_ascii_lowercase()),
            TeamSortField::Age => left.age_seconds.cmp(&right.age_seconds),
        };
        let ordering = if sort.direction == TeamSortDirection::Descending {
            ordering.reverse()
        } else {
            ordering
        };
        ordering.then_with(|| left.issue_id.cmp(&right.issue_id))
    });
}

pub(crate) fn in_progress(issue: &Issue) -> bool {
    let category = issue
        .status
        .category
        .as_deref()
        .filter(|category| !category.trim().is_empty())
        .unwrap_or(issue.status.name.as_str());
    category.trim().eq_ignore_ascii_case("in progress")
        || category.trim().eq_ignore_ascii_case("indeterminate")
}

fn format_age(seconds: i64) -> String {
    const DAY: i64 = 86_400;
    const HOUR: i64 = 3_600;
    const MINUTE: i64 = 60;
    if seconds >= DAY {
        format!("{}d ago", seconds / DAY)
    } else if seconds >= HOUR {
        format!("{}h ago", seconds / HOUR)
    } else if seconds >= MINUTE {
        format!("{}m ago", seconds / MINUTE)
    } else {
        "<1m ago".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{TeamSort, TeamSortDirection, TeamSortField, sort_team_rows, team_ticket_rows};
    use crate::sample_data::{sample_issues, sample_updates, sample_users};
    use time::OffsetDateTime;

    #[test]
    fn fixture_team_rows_resolve_names_filter_and_default_oldest_first() {
        let issues = sample_issues();
        let events = sample_updates();
        let rows = team_ticket_rows(
            &issues,
            &events,
            &sample_users(),
            OffsetDateTime::now_utc(),
            TeamSort::default(),
        );
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|row| !row.assignee.is_empty()));
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].updated_at <= pair[1].updated_at)
        );
    }

    #[test]
    fn ticket_sort_is_stable_and_directional() {
        let issues = sample_issues();
        let mut rows = team_ticket_rows(
            &issues,
            &sample_updates(),
            &sample_users(),
            OffsetDateTime::now_utc(),
            TeamSort::default(),
        );
        sort_team_rows(
            &mut rows,
            TeamSort {
                field: TeamSortField::Ticket,
                direction: TeamSortDirection::Ascending,
            },
        );
        assert!(rows.windows(2).all(|pair| pair[0].key <= pair[1].key));
    }

    #[test]
    fn age_sort_keeps_stable_issue_selection_in_both_directions() {
        let mut rows = team_ticket_rows(
            &sample_issues(),
            &sample_updates(),
            &sample_users(),
            OffsetDateTime::now_utc(),
            TeamSort::default(),
        );
        let selected = rows
            .first()
            .expect("fixture has team issues")
            .issue_id
            .clone();
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].age_seconds >= pair[1].age_seconds)
        );

        sort_team_rows(
            &mut rows,
            TeamSort {
                field: TeamSortField::Age,
                direction: TeamSortDirection::Ascending,
            },
        );
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].age_seconds <= pair[1].age_seconds)
        );
        assert!(rows.iter().any(|row| row.issue_id == selected));

        sort_team_rows(&mut rows, TeamSort::default());
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].age_seconds >= pair[1].age_seconds)
        );
        assert!(rows.iter().any(|row| row.issue_id == selected));
    }
}
