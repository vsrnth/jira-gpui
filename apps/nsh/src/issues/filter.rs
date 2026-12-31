//! Issue list filtering and exact Jira key lookup rules.

use std::rc::Rc;

use jira_domain::{Issue, IssueId, IssueKey};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StatusFilter(u8);

impl StatusFilter {
    pub const ALL: Self = Self(0);
    pub const TO_DO: Self = Self(1);
    pub const IN_PROGRESS: Self = Self(2);
    pub const DONE: Self = Self(4);
    pub const UNCATEGORIZED: Self = Self(8);

    pub fn toggle(self, value: Self) -> Self {
        if value == Self::ALL {
            return Self::ALL;
        }
        Self(self.0 ^ value.0)
    }

    pub fn is_selected(self, value: Self) -> bool {
        if value == Self::ALL {
            self == Self::ALL
        } else {
            self.0 & value.0 != 0
        }
    }

    pub fn matches(self, category: Option<&str>) -> bool {
        if self.0 == 0 {
            return true;
        }
        let Some(category) = category.map(str::trim) else {
            return self.0 & Self::UNCATEGORIZED.0 != 0;
        };
        let value = if category.eq_ignore_ascii_case("to do") {
            Self::TO_DO
        } else if category.eq_ignore_ascii_case("in progress") {
            Self::IN_PROGRESS
        } else if category.eq_ignore_ascii_case("done") {
            Self::DONE
        } else if category.is_empty() {
            Self::UNCATEGORIZED
        } else {
            return false;
        };
        self.0 & value.0 != 0
    }
}

/// Jira keys are only looked up remotely when the whole query is a valid key.
pub fn normalized_issue_key(query: &str) -> Option<IssueKey> {
    IssueKey::new(query.trim().to_ascii_uppercase()).ok()
}

/// Fold searchable text once per cache update. The live cache retains the
/// issue itself, including descriptions, relationships and other large fields.
#[derive(PartialEq)]
pub(super) struct SearchEntry {
    pub id: Rc<IssueId>,
    key: String,
    summary: String,
    category: Option<String>,
}

impl From<&Issue> for SearchEntry {
    fn from(issue: &Issue) -> Self {
        Self {
            id: Rc::new(issue.id.clone()),
            key: issue.key.as_str().to_ascii_lowercase(),
            summary: issue.summary.to_ascii_lowercase(),
            category: issue.status.category.clone(),
        }
    }
}

/// Return source indices in cache order. Each keystroke allocates one query
/// and one index vector, without cloning any issue records.
pub(super) fn filter_issues(
    index: &[SearchEntry],
    filter: StatusFilter,
    query: &str,
) -> Vec<usize> {
    let query = query.trim().to_ascii_lowercase();
    let mut matches = Vec::with_capacity(index.len());
    for (i, entry) in index.iter().enumerate() {
        if filter.matches(entry.category.as_deref())
            && (query.is_empty() || entry.key.contains(&query) || entry.summary.contains(&query))
        {
            matches.push(i);
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_lookup_normalizes_case_and_whitespace_but_rejects_summary_text() {
        assert_eq!(
            normalized_issue_key("  desk-179 ")
                .expect("normalized issue key is valid")
                .as_str(),
            "DESK-179"
        );
        assert!(normalized_issue_key("Fix the dashboard bug").is_none());
        assert!(normalized_issue_key("DESK-179 extra").is_none());
    }

    #[test]
    fn status_filters_are_case_insensitive_and_cover_uncategorized_issues() {
        assert!(StatusFilter::IN_PROGRESS.matches(Some(" in PROGRESS ")));
        assert!(StatusFilter::UNCATEGORIZED.matches(None));
        assert!(StatusFilter::UNCATEGORIZED.matches(Some("  ")));
        assert!(!StatusFilter::DONE.matches(None));
    }

    #[test]
    fn selected_statuses_are_or_combined_and_toggle_independently() {
        let selection = StatusFilter::ALL
            .toggle(StatusFilter::TO_DO)
            .toggle(StatusFilter::DONE);
        assert!(selection.matches(Some("To Do")));
        assert!(selection.matches(Some("Done")));
        assert!(!selection.matches(Some("In Progress")));
        assert!(!selection.toggle(StatusFilter::TO_DO).matches(Some("To Do")));
    }
}
