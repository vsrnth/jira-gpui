use std::{cmp::Reverse, collections::HashMap};

use jira_domain::{
    Issue, IssueComment, IssueDetail, IssueKey, LinkedIssue, ParentIssue, RichTextDocument, User,
};

use super::{format, identity::IdentityDirectory};

/// A compact, presentation-only selection of Jira status categories.
///
/// The empty selection means all statuses. Non-empty selections are ORed, which makes this type
/// directly usable as the value of a multi-select Combobox. Bit masks also make duplicate values
/// harmless and preserve a deterministic category order for trigger rendering.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct IssueStatusSelection(u8);

/// Compatibility name retained while callers migrate from the former single-value contract.
pub type IssueStatusFilter = IssueStatusSelection;

#[allow(non_upper_case_globals)]
impl IssueStatusSelection {
    const TO_DO_MASK: u8 = 1 << 0;
    const IN_PROGRESS_MASK: u8 = 1 << 1;
    const DONE_MASK: u8 = 1 << 2;
    const UNCATEGORIZED_MASK: u8 = 1 << 3;
    const KNOWN_MASK: u8 =
        Self::TO_DO_MASK | Self::IN_PROGRESS_MASK | Self::DONE_MASK | Self::UNCATEGORIZED_MASK;

    /// Empty selection: no status restriction.
    pub const All: Self = Self(0);
    pub const ToDo: Self = Self(Self::TO_DO_MASK);
    pub const InProgress: Self = Self(Self::IN_PROGRESS_MASK);
    pub const Done: Self = Self(Self::DONE_MASK);
    pub const Uncategorized: Self = Self(Self::UNCATEGORIZED_MASK);

    /// Combines Combobox values into one normalized selection.
    pub fn from_values(values: impl IntoIterator<Item = Self>) -> Self {
        let mask = values.into_iter().fold(0, |mask, value| mask | value.0) & Self::KNOWN_MASK;
        Self(mask)
    }

    /// Returns selected singleton values in stable presentation order.
    pub fn values(self) -> Vec<Self> {
        [
            Self::ToDo,
            Self::InProgress,
            Self::Done,
            Self::Uncategorized,
        ]
        .into_iter()
        .filter(|value| self.0 & value.0 != 0)
        .collect()
    }

    pub fn is_all(self) -> bool {
        self.0 == 0
    }

    pub fn label(self) -> &'static str {
        match self.0 {
            0 => "All statuses",
            Self::TO_DO_MASK => "To do",
            Self::IN_PROGRESS_MASK => "In progress",
            Self::DONE_MASK => "Done",
            Self::UNCATEGORIZED_MASK => "Uncategorized",
            _ => "Multiple statuses",
        }
    }

    pub fn matches(self, category: &str) -> bool {
        if self.is_all() {
            return true;
        }
        let category = category.trim().to_ascii_lowercase();
        let value = match category.as_str() {
            "to do" => Self::ToDo,
            "in progress" => Self::InProgress,
            "done" => Self::Done,
            "" => Self::Uncategorized,
            _ => return false,
        };
        self.0 & value.0 != 0
    }
}

#[allow(dead_code)]
pub fn issue_views_for_filter(
    issues: &[Issue],
    users: &[User],
    filter: IssueStatusFilter,
    search: &str,
) -> Vec<IssueViewModel> {
    issue_views_for_filter_with_offset(issues, users, filter, search, None)
}

/// Builds issue views with an optional presentation offset. Fixture callers inject UTC while
/// normal callers retain the host-local display contract through `None`.
pub(crate) fn issue_views_for_filter_with_offset(
    issues: &[Issue],
    users: &[User],
    filter: IssueStatusFilter,
    search: &str,
    offset: Option<time::UtcOffset>,
) -> Vec<IssueViewModel> {
    let filter = IssueStatusSelection::from_values(filter.values());
    let search = search.trim().to_ascii_lowercase();
    let mut identities = IdentityDirectory::from_users(users);
    for issue in issues {
        identities.include_issue(issue);
    }
    issues
        .iter()
        .filter(|issue| filter.matches(issue.status.category.as_deref().unwrap_or_default()))
        .filter(|issue| {
            search.is_empty()
                || issue.key.to_string().to_ascii_lowercase().contains(&search)
                || issue.summary.to_ascii_lowercase().contains(&search)
        })
        .map(|issue| {
            IssueViewModel::from_domain_with_directory_and_offset(issue, &identities, offset)
        })
        .collect()
}

/// Normalize a user-entered exact-key lookup without allowing arbitrary text
/// to become a remote request. The transport lookup is intentionally owned by
/// the live workspace once its application locator contract is available.
pub fn normalized_issue_key(query: &str) -> Option<IssueKey> {
    let normalized = query.trim().to_ascii_uppercase();
    (!normalized.is_empty())
        .then(|| IssueKey::new(normalized).ok())
        .flatten()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssueViewModel {
    pub id: jira_domain::IssueId,
    pub key: String,
    pub summary: String,
    pub project: String,
    pub issue_type: String,
    pub status: String,
    pub status_category: String,
    pub priority: String,
    pub assignee: String,
    pub reporter: String,
    pub parent: Option<ParentIssue>,
    pub linked_issues: Vec<LinkedIssue>,
    pub labels: Vec<String>,
    pub description: String,
    pub rich_description: Option<RichTextDocument>,
    pub created: String,
    pub updated: String,
    pub due_date: String,
}

impl IssueViewModel {
    pub fn from_domain(issue: &Issue, users: &[User]) -> Self {
        let mut identities = IdentityDirectory::from_users(users);
        identities.include_issue(issue);
        Self::from_domain_with_directory_and_offset(issue, &identities, None)
    }

    fn from_domain_with_directory_and_offset(
        issue: &Issue,
        identities: &IdentityDirectory,
        offset: Option<time::UtcOffset>,
    ) -> Self {
        Self {
            id: issue.id.clone(),
            key: issue.key.to_string(),
            summary: issue.summary.clone(),
            project: issue.project.name.clone(),
            issue_type: issue.issue_type.name.clone(),
            status: issue.status.name.clone(),
            status_category: issue
                .status
                .category
                .clone()
                .unwrap_or_else(|| "No category".to_owned()),
            priority: issue
                .priority
                .name
                .clone()
                .unwrap_or_else(|| "No priority".to_owned()),
            assignee: identities.display(issue.assignee.as_ref(), "Unassigned"),
            reporter: identities.display(issue.reporter.as_ref(), "Unassigned"),
            parent: issue.parent.clone(),
            linked_issues: issue.linked_issues.clone(),
            labels: issue.labels.clone(),
            description: issue
                .description_text
                .clone()
                .unwrap_or_else(|| "No description supplied.".to_owned()),
            rich_description: issue.rich_description.clone(),
            created: format::format_timestamp_for(issue.created_at, offset),
            updated: format::format_timestamp_for(issue.updated_at, offset),
            due_date: issue
                .due_date
                .map(format::format_date)
                .unwrap_or_else(|| "Not set".to_owned()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssueDetailViewModel {
    pub description: String,
    pub rich_description: Option<RichTextDocument>,
    pub comments: Vec<CommentViewModel>,
    pub attachments: Vec<AttachmentViewModel>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommentViewModel {
    pub id: String,
    pub reply_context: Option<String>,
    /// Unresolved replies retain context but occupy a standalone row.
    pub is_attached_reply: bool,
    pub(crate) can_reply: bool,
    pub author: String,
    pub body: String,
    pub rich_body: Option<RichTextDocument>,
    pub created: String,
    pub updated: Option<String>,
}

impl CommentViewModel {
    pub fn can_reply(&self) -> bool {
        self.can_reply
    }
}

/// Missing and ambiguous IDs must never resolve to a Jira write destination.
fn comment_indices(comments: &[IssueComment]) -> HashMap<&str, Option<usize>> {
    let mut by_id = HashMap::with_capacity(comments.len());
    for (index, comment) in comments.iter().enumerate() {
        by_id
            .entry(comment.id.as_str())
            .and_modify(|entry| *entry = None)
            .or_insert(Some(index));
    }
    by_id
}

/// Recheck the selected row against the current snapshot before dispatch.
/// Stop at the snapshot length even for a cycle of otherwise valid IDs.
pub(crate) fn comment_thread_root(comments: &[IssueComment], target: &str) -> Option<String> {
    let by_id = comment_indices(comments);
    let mut id = target;
    for _ in 0..comments.len() {
        jira_application::parse_comment_parent_id(id)?;
        let comment = &comments[by_id.get(id).copied().flatten()?];
        match comment.parent_id.as_deref() {
            None => return Some(comment.id.clone()),
            Some(parent) => id = parent,
        }
    }
    None
}

/// Resolve the full snapshot once, before either reader virtualizes its rows.
/// Do not guess a relationship when two comments have the same ID.
fn thread_comments(
    comments: &[IssueComment],
    identities: &IdentityDirectory,
    offset: Option<time::UtcOffset>,
) -> Vec<CommentViewModel> {
    let by_id = comment_indices(comments);
    let mut children = vec![Vec::new(); comments.len()];
    for (index, comment) in comments.iter().enumerate() {
        if let Some(parent) = comment
            .parent_id
            .as_deref()
            .and_then(|id| by_id.get(id).copied().flatten())
        {
            children[parent].push(index);
        }
    }

    // Each row has at most one parent. Walking only from roots cannot enter a
    // cycle, and the explicit queue keeps even long chains off the call stack.
    let mut threads = Vec::new();
    let mut attached = vec![false; comments.len()];
    let mut can_reply = vec![false; comments.len()];
    for (root, comment) in comments.iter().enumerate() {
        if comment.parent_id.is_some() {
            continue;
        }
        let mut rows = vec![root];
        can_reply[root] = true;
        let mut latest = comment.created_at;
        let mut cursor = 0;
        while cursor < rows.len() {
            let index = rows[cursor];
            attached[index] = true;
            // A readable row can still have an invalid ancestor. Pass reply
            // eligibility down the queue without rewalking each parent chain.
            let id = comments[index].id.as_str();
            can_reply[index] &=
                by_id[id].is_some() && jira_application::parse_comment_parent_id(id).is_some();
            for &child in &children[index] {
                can_reply[child] = can_reply[index];
            }
            latest = latest.max(comments[index].created_at);
            rows.extend_from_slice(&children[index]);
            cursor += 1;
        }
        rows[1..].sort_by_key(|&index| comments[index].created_at);
        threads.push((latest, rows));
    }
    // Missing parents, ambiguous references and cycles remain readable once.
    for (index, comment) in comments.iter().enumerate() {
        if !attached[index] {
            threads.push((comment.created_at, vec![index]));
        }
    }
    threads.sort_by_key(|(latest, _)| Reverse(*latest));
    threads
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|index| {
            let comment = &comments[index];
            let reply_context = comment.parent_id.as_deref().map(|id| {
                if attached[index]
                    && let Some(&Some(parent)) = by_id.get(id)
                {
                    let author = identities.display_author(comments[parent].author.as_ref());
                    format!("In reply to {author}")
                } else {
                    "Reply · Original comment unavailable".to_owned()
                }
            });
            CommentViewModel {
                id: comment.id.clone(),
                reply_context,
                is_attached_reply: attached[index] && comment.parent_id.is_some(),
                can_reply: can_reply[index],
                author: identities.display_author(comment.author.as_ref()),
                body: comment.body.clone(),
                rich_body: comment.rich_body.clone(),
                created: format::format_timestamp_for(comment.created_at, offset),
                updated: comment
                    .updated_at
                    .map(|value| format::format_timestamp_for(value, offset)),
            }
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentViewModel {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub size: String,
}

impl IssueDetailViewModel {
    pub fn from_domain(detail: &IssueDetail, users: &[User]) -> Self {
        Self::from_domain_with_offset(detail, users, None)
    }

    pub(crate) fn from_domain_with_offset(
        detail: &IssueDetail,
        users: &[User],
        offset: Option<time::UtcOffset>,
    ) -> Self {
        let mut identities = IdentityDirectory::from_users(users);
        identities.include_issue(&detail.core.issue);
        for comment in &detail.comments {
            identities.include_comment_author(comment.author.as_ref());
        }
        let comments = thread_comments(&detail.comments, &identities, offset);
        let attachments = detail
            .core
            .attachments
            .iter()
            .map(|attachment| AttachmentViewModel {
                id: attachment.id.clone(),
                filename: attachment.filename.clone(),
                mime_type: attachment
                    .mime_type
                    .clone()
                    .unwrap_or_else(|| "Unknown type".to_owned()),
                size_bytes: attachment.size_bytes,
                size: format::format_bytes(attachment.size_bytes),
            })
            .collect();

        Self {
            description: detail
                .core
                .issue
                .description_text
                .clone()
                .unwrap_or_else(|| "No description supplied.".to_owned()),
            rich_description: detail.core.issue.rich_description.clone(),
            comments,
            attachments,
        }
    }
}
