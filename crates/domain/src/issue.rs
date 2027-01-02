use serde::{Deserialize, Serialize};
use time::Date;

use crate::{AccountId, IssueId, IssueKey, JiraSiteId, RichTextDocument, Timestamp};

/// A Jira project attached to an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub key: String,
    pub name: String,
}

/// A configurable Jira issue type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueType {
    pub id: String,
    pub name: String,
    pub icon_url: Option<String>,
}

/// A workflow status as it is currently named in Jira.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
}

/// A Jira priority. Both fields are optional in the upstream API for some sites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Priority {
    pub id: Option<String>,
    pub name: Option<String>,
    pub icon_url: Option<String>,
}

/// A generic parent link. The app does not assume that a parent is an Epic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentIssue {
    pub id: IssueId,
    pub key: IssueKey,
    pub summary: Option<String>,
}

/// A read-only issue relationship returned by Jira's issue links field.
///
/// `relationship` is the directional description supplied by Jira (for example,
/// `blocks` or `is blocked by`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedIssue {
    pub id: IssueId,
    pub key: IssueKey,
    pub summary: Option<String>,
    pub status: Option<String>,
    pub relationship: String,
}

/// Whether a cached issue is still part of the latest synchronized result set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IssueLifecycle {
    #[default]
    Present,
    RemovedFromView,
}

/// A read-only, normalized Jira issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    pub site_id: JiraSiteId,
    pub id: IssueId,
    pub key: IssueKey,
    pub project: Project,
    pub issue_type: IssueType,
    /// Jira's issue type hierarchy level, absent in older snapshots and some responses.
    #[serde(default)]
    pub hierarchy_level: Option<i32>,
    pub summary: String,
    pub status: Status,
    pub priority: Priority,
    pub assignee: Option<AccountId>,
    /// Optional display metadata retained from the Jira issue payload. The account ID remains
    /// authoritative for matching and persistence.
    #[serde(default)]
    pub assignee_display_name: Option<String>,
    pub reporter: Option<AccountId>,
    #[serde(default)]
    pub reporter_display_name: Option<String>,
    pub parent: Option<ParentIssue>,
    #[serde(default)]
    pub linked_issues: Vec<LinkedIssue>,
    pub labels: Vec<String>,
    /// Compatibility plain-text projection of the bounded structured description.
    /// Raw Jira ADF JSON is never stored in the domain model.
    pub description_text: Option<String>,
    /// Structured issue description; old cached snapshots may not contain it.
    #[serde(default)]
    pub rich_description: Option<RichTextDocument>,
    /// Whether this issue has been populated by a complete issue-detail fetch.
    ///
    /// Search snapshots leave this false, including when their description fields are empty.
    /// The default preserves compatibility with cached snapshots written before this marker
    /// existed; callers may still recognize those snapshots from their non-empty description
    /// payloads.
    #[serde(default)]
    pub detail_loaded: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub due_date: Option<Date>,
    pub resolution_name: Option<String>,
    pub lifecycle: IssueLifecycle,
}

impl Issue {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        site_id: JiraSiteId,
        id: IssueId,
        key: IssueKey,
        project: Project,
        issue_type: IssueType,
        summary: impl Into<String>,
        status: Status,
        priority: Priority,
        assignee: Option<AccountId>,
        reporter: Option<AccountId>,
        parent: Option<ParentIssue>,
        labels: Vec<String>,
        created_at: Timestamp,
        updated_at: Timestamp,
        due_date: Option<Date>,
    ) -> Self {
        Self {
            site_id,
            id,
            key,
            project,
            issue_type,
            hierarchy_level: None,
            summary: summary.into(),
            status,
            priority,
            assignee,
            assignee_display_name: None,
            reporter,
            reporter_display_name: None,
            parent,
            linked_issues: Vec::new(),
            labels,
            description_text: None,
            rich_description: None,
            detail_loaded: false,
            created_at,
            updated_at,
            due_date,
            resolution_name: None,
            lifecycle: IssueLifecycle::Present,
        }
    }

    pub fn is_assigned_to(&self, account_id: &AccountId) -> bool {
        self.assignee.as_ref() == Some(account_id)
    }

    /// Jira sites can rename the Epic type. Prefer its hierarchy level when available.
    pub fn is_epic(&self) -> bool {
        match self.hierarchy_level {
            Some(level) => level == 1,
            None => self.issue_type.name.trim().eq_ignore_ascii_case("epic"),
        }
    }
}

/// Fields whose changes are useful to surface in the local update feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueField {
    Summary,
    Status,
    Assignee,
    Priority,
    DueDate,
    Parent,
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn issue() -> Issue {
        Issue::new(
            JiraSiteId::new("site").unwrap(),
            IssueId::new("10001").unwrap(),
            IssueKey::new("APP-1").unwrap(),
            Project {
                id: "10".into(),
                key: "APP".into(),
                name: "App".into(),
            },
            IssueType {
                id: "1".into(),
                name: "Task".into(),
                icon_url: None,
            },
            "Write the application",
            Status {
                id: "1".into(),
                name: "To do".into(),
                category: None,
            },
            Priority {
                id: None,
                name: None,
                icon_url: None,
            },
            Some(AccountId::new("person").unwrap()),
            None,
            None,
            vec![],
            datetime!(2026-01-01 00:00 UTC),
            datetime!(2026-01-01 00:00 UTC),
            None,
        )
    }

    #[test]
    fn issue_assignment_is_based_on_stable_account_id() {
        assert!(issue().is_assigned_to(&AccountId::new("person").unwrap()));
        assert!(!issue().is_assigned_to(&AccountId::new("other-person").unwrap()));
    }

    #[test]
    fn epic_detection_prefers_hierarchy_and_falls_back_to_the_type_name() {
        let mut issue = issue();
        assert!(!issue.is_epic());
        issue.issue_type.name = " ePiC ".into();
        assert!(issue.is_epic());
        for level in [-1, 0, 2] {
            issue.hierarchy_level = Some(level);
            assert!(!issue.is_epic());
        }
        issue.issue_type.name = "Feature".into();
        issue.hierarchy_level = Some(1);
        assert!(issue.is_epic());
    }

    #[test]
    fn new_issue_is_not_detail_loaded_and_legacy_snapshots_default_safely() {
        let issue = issue();
        assert!(!issue.detail_loaded);

        let value = serde_json::to_value(issue).expect("issue serialization");
        let object = value.as_object().expect("issue object");
        let mut legacy = object.clone();
        legacy.remove("detail_loaded");
        legacy.remove("linked_issues");
        legacy.remove("hierarchy_level");
        let restored: Issue = serde_json::from_value(legacy.into()).expect("legacy issue");
        assert!(!restored.detail_loaded);
        assert!(restored.linked_issues.is_empty());
        assert_eq!(restored.hierarchy_level, None);
    }
}
