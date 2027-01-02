use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JiraBulkChangelogRequest {
    pub issue_ids_or_keys: Vec<String>,
    pub max_results: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// Jira Cloud's bulk changelog response. These transport records stay in the
/// adapter and are mapped to typed application changelog values below.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraBulkChangelogResponse {
    #[serde(default)]
    pub issue_change_logs: Vec<JiraIssueChangeLog>,
    #[serde(default)]
    pub next_page_token: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraIssueChangeLog {
    pub issue_id: String,
    #[serde(default)]
    pub change_histories: Vec<JiraChangeHistory>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraChangeHistory {
    pub id: String,
    /// Jira currently documents Unix seconds here, while some deployments
    /// return an ISO timestamp. Keep the transport representation lossless;
    /// the mapper accepts both forms.
    #[serde(deserialize_with = "deserialize_string_or_number")]
    pub created: String,
    #[serde(default)]
    pub items: Vec<JiraChangeItem>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraChangeItem {
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub field_id: Option<String>,
    #[serde(default)]
    pub from_string: Option<String>,
    #[serde(default)]
    pub to_string: Option<String>,
}

/// Request body for Jira Cloud's `POST /rest/api/3/search/jql` endpoint.
///
/// It intentionally exposes only read-only search parameters. Jira's API accepts a few more
/// optional knobs, which can be added when a product use case requires them.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnhancedSearchRequest {
    pub jql: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_results: Option<u16>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub fields: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub expand: Vec<String>,
}

impl EnhancedSearchRequest {
    pub fn assigned_issues(jql: String, next_page_token: Option<String>) -> Self {
        Self {
            jql,
            next_page_token,
            max_results: Some(100),
            fields: crate::ASSIGNED_ISSUE_FIELDS
                .iter()
                .map(ToString::to_string)
                .collect(),
            expand: Vec::new(),
        }
    }
}

/// A page returned by Jira Cloud's enhanced issue-search endpoint.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnhancedSearchPage {
    #[serde(default)]
    pub issues: Vec<JiraIssue>,
    #[serde(default)]
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub is_last: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct JiraIssue {
    pub id: String,
    pub key: String,
    pub fields: JiraIssueFields,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraIssueFields {
    pub summary: String,
    #[serde(default)]
    pub issuetype: Option<JiraNamedEntity>,
    #[serde(default)]
    pub project: Option<JiraProject>,
    #[serde(default)]
    pub status: Option<JiraNamedEntity>,
    #[serde(default)]
    pub priority: Option<JiraNamedEntity>,
    #[serde(default)]
    pub assignee: Option<JiraUser>,
    #[serde(default)]
    pub reporter: Option<JiraUser>,
    #[serde(default)]
    pub parent: Option<JiraParentIssue>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub updated: Option<String>,
    #[serde(default)]
    pub duedate: Option<String>,
    /// Preserved as ADF/JSON for a later read-only issue-detail mapper.
    #[serde(default)]
    pub description: Option<Value>,
    #[serde(default)]
    pub attachment: Vec<JiraAttachment>,
    #[serde(default, deserialize_with = "deserialize_issue_links")]
    pub issuelinks: Vec<JiraIssueLink>,
    #[serde(default)]
    pub resolution: Option<JiraNamedEntity>,
}

/// A Jira issue link. Jira returns either `inwardIssue` or `outwardIssue` for
/// each link, with sparse fields depending on the site's permissions.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraIssueLink {
    #[serde(default)]
    pub inward_issue: Option<JiraLinkedIssue>,
    #[serde(default)]
    pub outward_issue: Option<JiraLinkedIssue>,
    #[serde(rename = "type", default)]
    pub link_type: Option<JiraIssueLinkType>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraIssueLinkType {
    #[serde(default)]
    pub inward: Option<String>,
    #[serde(default)]
    pub outward: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraLinkedIssue {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub fields: Option<JiraLinkedIssueFields>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraLinkedIssueFields {
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub status: Option<JiraLinkedIssueStatus>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraLinkedIssueStatus {
    #[serde(default)]
    pub name: Option<String>,
}

/// Metadata returned in an issue's `attachment` field. Content URLs are intentionally not
/// represented: this client never follows or downloads attachment bytes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraAttachment {
    #[serde(deserialize_with = "deserialize_string_or_number")]
    pub id: String,
    pub filename: String,
    pub size: u64,
    #[serde(default)]
    pub mime_type: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraCommentPage {
    #[serde(default)]
    pub start_at: usize,
    #[serde(default)]
    pub max_results: usize,
    #[serde(default)]
    pub total: Option<usize>,
    #[serde(default, alias = "values")]
    pub comments: Vec<JiraComment>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraComment {
    #[serde(deserialize_with = "deserialize_string_or_number")]
    pub id: String,
    #[serde(default, deserialize_with = "deserialize_comment_parent")]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub author: Option<JiraUser>,
    #[serde(default)]
    pub body: Option<Value>,
    pub created: String,
    #[serde(default)]
    pub updated: Option<String>,
    /// Jira visibility is deliberately not carried into the domain until a policy is defined.
    #[serde(default)]
    pub visibility: Option<Value>,
}

// A missing or unusable optional thread link must not hide the comment or
// invalidate an entire page. Jira can send a number even when `id` is a string.
fn deserialize_comment_parent<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let id = match Value::deserialize(deserializer)? {
        Value::String(id) => jira_application::parse_comment_parent_id(&id),
        Value::Number(number) => number.as_u64().filter(|id| *id > 0),
        _ => None,
    };
    Ok(id.map(|id| id.to_string()))
}

fn deserialize_string_or_number<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrNumber {
        String(String),
        Number(u64),
    }

    match StringOrNumber::deserialize(deserializer)? {
        StringOrNumber::String(value) => Ok(value),
        StringOrNumber::Number(value) => Ok(value.to_string()),
    }
}

fn deserialize_issue_links<'de, D>(deserializer: D) -> Result<Vec<JiraIssueLink>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = Option::<Vec<Value>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraParentIssue {
    pub id: String,
    pub key: String,
    #[serde(default)]
    pub fields: Option<JiraParentFields>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraParentFields {
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub issuetype: Option<JiraNamedEntity>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraProject {
    pub id: String,
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraNamedEntity {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub hierarchy_level: Option<i32>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub status_category: Option<JiraStatusCategory>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct JiraStatusCategory {
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JiraUser {
    pub account_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub avatar_urls: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::JiraUser;

    #[test]
    fn deserializes_the_documented_top_level_jira_user_array() {
        let users: Vec<JiraUser> = serde_json::from_str(
            r#"[
                {
                    "accountId": "557058:abc-123",
                    "displayName": "Ada Lovelace",
                    "active": true,
                    "avatarUrls": {
                        "48x48": "https://example.test/avatar.png"
                    }
                }
            ]"#,
        )
        .unwrap();

        assert_eq!(users.len(), 1);
        assert_eq!(users[0].account_id, "557058:abc-123");
        assert_eq!(users[0].display_name, "Ada Lovelace");
        assert!(users[0].active);
        assert_eq!(
            users[0].avatar_urls.get("48x48").map(String::as_str),
            Some("https://example.test/avatar.png")
        );
    }
}
