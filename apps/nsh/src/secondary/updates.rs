//! Presentation helpers for the activity feed.

use std::collections::HashMap;

use jira_domain::Issue;

use crate::presentation::{
    IssueStatusFilter, UpdateFilter, UpdateGroupViewModel, filtered_update_group_indices,
};

/// Return feed groups matching the selected unread, text, and status filters.
///
/// Group order is inherited from the source feed, which is newest first. Missing
/// issues remain visible without a status filter so their activity can still be
/// read; a status filter excludes them because their current category is unknown.
pub(crate) fn visible_update_group_indices(
    groups: &[UpdateGroupViewModel],
    issues: &[Issue],
    update_filter: UpdateFilter,
    query: &str,
    status_filter: IssueStatusFilter,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let candidates = filtered_update_group_indices(groups, update_filter);
    if query.is_empty() && status_filter.is_all() {
        return candidates;
    }
    let issues_by_id = (!status_filter.is_all()).then(|| {
        issues
            .iter()
            .map(|issue| (&issue.id, issue))
            .collect::<HashMap<_, _>>()
    });

    candidates
        .into_iter()
        .filter(|index| {
            let group = &groups[*index];
            let matches_query = query.is_empty()
                || group.issue_key.to_lowercase().contains(&query)
                || group.issue_summary.to_lowercase().contains(&query)
                || group
                    .events
                    .iter()
                    .any(|event| event.change.to_lowercase().contains(&query));
            let matches_status = issues_by_id.as_ref().is_none_or(|issues| {
                issues
                    .get(&group.issue_id)
                    .is_some_and(|issue| status_filter.matches(&normalized_category(issue)))
            });
            matches_query && matches_status
        })
        .collect()
}

fn normalized_category(issue: &Issue) -> String {
    let category = issue
        .status
        .category
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(issue.status.name.as_str());
    if category.trim().eq_ignore_ascii_case("indeterminate") {
        "in progress".to_owned()
    } else {
        category.trim().to_ascii_lowercase()
    }
}

/// Sum unread events for the activity summary; filter badges count tickets.
pub(crate) fn unread_event_count(groups: &[UpdateGroupViewModel]) -> usize {
    groups.iter().map(|group| group.unread_count).sum()
}

/// Count issue groups with at least one unread event for the Unread filter.
pub(crate) fn unread_ticket_count(groups: &[UpdateGroupViewModel]) -> usize {
    groups.iter().filter(|group| group.unread).count()
}

#[cfg(test)]
mod tests {
    use super::{
        normalized_category, unread_event_count, unread_ticket_count, visible_update_group_indices,
    };
    use crate::{
        presentation::{IssueStatusFilter, UpdateFilter, update_groups_for_events},
        sample_data::{sample_issues, sample_updates, sample_users},
    };

    fn groups() -> (
        Vec<jira_domain::Issue>,
        Vec<crate::presentation::UpdateGroupViewModel>,
    ) {
        let issues = sample_issues();
        let updates = sample_updates();
        let groups = update_groups_for_events(&updates, &issues, &sample_users());
        (issues, groups)
    }

    #[test]
    fn unread_filter_preserves_newest_first_group_order() {
        let (issues, groups) = groups();
        let expected = groups
            .iter()
            .enumerate()
            .filter_map(|(index, group)| group.unread.then_some(index))
            .collect::<Vec<_>>();

        assert_eq!(
            visible_update_group_indices(
                &groups,
                &issues,
                UpdateFilter::Unread,
                "",
                IssueStatusFilter::All,
            ),
            expected
        );
    }

    #[test]
    fn query_matches_issue_key_summary_and_change_text_case_insensitively() {
        let (issues, groups) = groups();
        for query in ["desk-184", "notifications", "status"] {
            assert!(
                !visible_update_group_indices(
                    &groups,
                    &issues,
                    UpdateFilter::All,
                    query,
                    IssueStatusFilter::All,
                )
                .is_empty()
            );
        }
        assert!(
            visible_update_group_indices(
                &groups,
                &issues,
                UpdateFilter::All,
                "no matching activity",
                IssueStatusFilter::All,
            )
            .is_empty()
        );
    }

    #[test]
    fn status_filter_uses_issue_category_and_unread_count_counts_events() {
        let (issues, groups) = groups();
        let in_progress = visible_update_group_indices(
            &groups,
            &issues,
            UpdateFilter::All,
            "",
            IssueStatusFilter::InProgress,
        );
        assert!(in_progress.iter().all(|index| {
            let group = &groups[*index];
            issues.iter().any(|issue| {
                issue.id == group.issue_id
                    && IssueStatusFilter::InProgress.matches(&normalized_category(issue))
            })
        }));
        assert_eq!(
            unread_event_count(&groups),
            groups.iter().map(|g| g.unread_count).sum::<usize>()
        );
        assert_eq!(
            unread_ticket_count(&groups),
            groups.iter().filter(|group| group.unread).count()
        );
    }

    #[test]
    fn indeterminate_and_status_name_fallback_match_in_progress() {
        let (mut issues, groups) = groups();
        let issue_id = groups
            .first()
            .expect("sample data has groups")
            .issue_id
            .clone();
        let issue = issues
            .iter_mut()
            .find(|issue| issue.id == issue_id)
            .expect("group issue is cached");
        issue.status.category = Some("indeterminate".to_owned());
        let _ = issue;
        assert!(
            visible_update_group_indices(
                &groups,
                &issues,
                UpdateFilter::All,
                "",
                IssueStatusFilter::InProgress,
            )
            .contains(&0)
        );

        let issue = issues
            .iter_mut()
            .find(|issue| issue.id == issue_id)
            .expect("group issue is cached");
        issue.status.category = None;
        issue.status.name = "In Progress".to_owned();
        let _ = issue;
        assert!(
            visible_update_group_indices(
                &groups,
                &issues,
                UpdateFilter::All,
                "",
                IssueStatusFilter::InProgress,
            )
            .contains(&0)
        );
    }
}
