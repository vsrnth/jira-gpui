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
    let issues_by_id = issues
        .iter()
        .map(|issue| (issue.id.clone(), issue))
        .collect::<HashMap<_, _>>();

    filtered_update_group_indices(groups, update_filter)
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
            let matches_status = status_filter.is_all()
                || issues_by_id.get(&group.issue_id).is_some_and(|issue| {
                    status_filter.matches(issue.status.category.as_deref().unwrap_or_default())
                });
            matches_query && matches_status
        })
        .collect()
}

/// Sum unread events rather than unread tickets, matching the filter label.
pub(crate) fn unread_event_count(groups: &[UpdateGroupViewModel]) -> usize {
    groups.iter().map(|group| group.unread_count).sum()
}

#[cfg(test)]
mod tests {
    use super::{unread_event_count, visible_update_group_indices};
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
                    && IssueStatusFilter::InProgress
                        .matches(issue.status.category.as_deref().unwrap_or_default())
            })
        }));
        assert_eq!(
            unread_event_count(&groups),
            groups.iter().map(|g| g.unread_count).sum::<usize>()
        );
    }
}
