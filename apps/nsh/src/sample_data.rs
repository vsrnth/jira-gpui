#![allow(dead_code, unused_imports)]

//! A deterministic desktop preview until Jira credentials are configured.
//!
//! This is deliberately isolated from the view. Replacing it with application
//! services does not change the dashboard or its presentation model.

use jira_domain::{
    AccountId, ChangeValue, EventId, Issue, IssueId, IssueKey, IssueType, JiraSiteId, LinkedIssue,
    ParentIssue, Priority, Project, RichBlock, RichInline, RichListItem, RichTextDocument, Status,
    UpdateEvent, UpdateKind, User, UserSetId,
};
use time::macros::{date, datetime};

pub fn sample_users() -> Vec<User> {
    vec![
        user("amina", "Amina Yusuf"),
        user("devon", "Devon Park"),
        user("marco", "Marco Silva"),
    ]
}

fn comment(
    id: &str,
    parent: Option<&str>,
    account: &str,
    body: &str,
    created: jira_domain::Timestamp,
) -> jira_domain::IssueComment {
    use jira_domain::{IssueComment, IssueCommentAuthor};

    let author = IssueCommentAuthor::new(
        AccountId::new(account).expect("fixture author"),
        None::<String>,
    )
    .expect("fixture comment author");
    let mut item =
        IssueComment::new(id, Some(author), body, created, None, vec![]).expect("fixture comment");
    item.parent_id = parent.map(str::to_owned);
    item
}

pub fn reconciliation_comments() -> Vec<jira_domain::IssueComment> {
    vec![
        comment(
            "10007",
            None,
            "marco",
            "Can we check the next sync?",
            datetime!(2026-08-15 18:04 UTC),
        ),
        comment(
            "10006",
            Some("10005"),
            "amina",
            "The update history is still available.",
            datetime!(2026-08-15 17:32 UTC),
        ),
    ]
}

/// The comments endpoint sends newest first, interleaving separate conversations.
pub fn package_comments() -> Vec<jira_domain::IssueComment> {
    vec![
        comment(
            "10004",
            Some("10001"),
            "amina",
            "The AppImage also starts on Fedora without any extra packages.",
            datetime!(2026-08-16 09:18 UTC),
        ),
        comment(
            "10003",
            None,
            "amina",
            "I added the build steps to the release notes.",
            datetime!(2026-08-16 09:04 UTC),
        ),
        comment(
            "10002",
            Some("10001"),
            "marco",
            "Tested on Ubuntu. The window opens and keyboard navigation works.",
            datetime!(2026-08-16 08:47 UTC),
        ),
        comment(
            "10001",
            None,
            "devon",
            "Can we test the AppImage on a clean Wayland session?",
            datetime!(2026-08-16 08:12 UTC),
        ),
    ]
}

pub fn sample_issues() -> Vec<Issue> {
    let mut issues = vec![
        issue(IssueSpec {
            id: "10184",
            key: "DESK-184",
            issue_type: "Story",
            summary: "Surface Jira update notifications in the desktop feed",
            status: "In Progress",
            status_category: "In progress",
            priority: "Lowest",
            assignee: "amina",
            labels: &["notifications", "phase-1"],
            updated_at: datetime!(2026-08-16 10:42 UTC),
            due_date: Some(date!(2026 - 08 - 22)),
            description: "Poll Jira incrementally and present meaningful status, assignee, priority, and due-date changes without modifying remote issues.",
            parent: Some(("DESK-150", "Read-only Jira desktop MVP")),
        }),
        issue(IssueSpec {
            id: "10179",
            key: "DESK-179",
            issue_type: "Task",
            summary: "Package the Wayland build as an AppImage",
            status: "To Do",
            status_category: "To do",
            priority: "Highest",
            assignee: "devon",
            labels: &["linux", "release"],
            updated_at: datetime!(2026-08-16 09:18 UTC),
            due_date: Some(date!(2026 - 08 - 25)),
            description: "Produce a repeatable AppImage build with the runtime libraries required by Native Shell's Wayland backend.",
            parent: Some(("DESK-150", "Read-only Jira desktop MVP")),
        }),
        issue(IssueSpec {
            id: "10176",
            key: "DESK-176",
            issue_type: "Bug",
            summary: "Reconcile issues removed from a saved user set",
            status: "In Review",
            status_category: "In progress",
            priority: "Low",
            assignee: "marco",
            labels: &["sync", "cache"],
            updated_at: datetime!(2026-08-15 18:04 UTC),
            due_date: None,
            description: "A full reconciliation should mark missing issues as removed from the current view while retaining their update history.",
            parent: Some(("DESK-150", "Read-only Jira desktop MVP")),
        }),
        issue(IssueSpec {
            id: "10171",
            key: "DESK-171",
            issue_type: "Epic",
            summary: "Read-only Jira desktop MVP",
            status: "In Progress",
            status_category: "In progress",
            priority: "High",
            assignee: "amina",
            labels: &["epic", "phase-1"],
            updated_at: datetime!(2026-08-15 14:31 UTC),
            due_date: Some(date!(2026 - 09 - 05)),
            description: "Deliver a fast Wayland-native Jira overview for an individual or a saved set of users.",
            parent: None,
        }),
        issue(IssueSpec {
            id: "10163",
            key: "DESK-163",
            issue_type: "Task",
            summary: "Model pagination cursors from enhanced search",
            status: "Done",
            status_category: "Done",
            priority: "Medium",
            assignee: "devon",
            labels: &["jira-api"],
            updated_at: datetime!(2026-08-14 16:22 UTC),
            due_date: None,
            description: "Keep Jira transport pagination details inside the adapter and expose stable application page cursors.",
            parent: Some(("DESK-150", "Read-only Jira desktop MVP")),
        }),
    ];

    // Keep relationship fixtures local and typed so the detail view exercises the same
    // breadcrumb and linked-row navigation path without network access.
    let parent = issues[3].clone();
    let blocked_issue = issues[1].clone();
    let related_issue = issues[2].clone();
    issues[0].parent = Some(ParentIssue {
        id: parent.id,
        key: parent.key,
        summary: Some(parent.summary),
    });
    issues[0].linked_issues = vec![
        LinkedIssue {
            id: blocked_issue.id,
            key: blocked_issue.key,
            summary: Some(blocked_issue.summary),
            status: Some(blocked_issue.status.name),
            relationship: "blocks".to_owned(),
        },
        LinkedIssue {
            id: related_issue.id,
            key: related_issue.key,
            summary: Some(related_issue.summary),
            status: Some(related_issue.status.name),
            relationship: "is blocked by".to_owned(),
        },
    ];
    issues
}

pub fn sample_updates() -> Vec<UpdateEvent> {
    vec![
        update(
            "update-1",
            "10184",
            "DESK-184",
            UpdateKind::StatusChanged {
                old: ChangeValue::Text("To Do".to_owned()),
                new: ChangeValue::Text("In Progress".to_owned()),
            },
            datetime!(2026-08-16 10:42 UTC),
        ),
        update(
            "update-2",
            "10179",
            "DESK-179",
            UpdateKind::PriorityChanged {
                old: ChangeValue::Text("High".to_owned()),
                new: ChangeValue::Text("Highest".to_owned()),
            },
            datetime!(2026-08-16 09:18 UTC),
        ),
        update(
            "update-3",
            "10176",
            "DESK-176",
            UpdateKind::CommentAdded {
                comment_id: "comment-88".to_owned(),
                author: Some(
                    AccountId::new("amina").expect("sample comment author ID must be valid"),
                ),
                excerpt: "The reconciliation test now covers pagination.".to_owned(),
            },
            datetime!(2026-08-15 18:04 UTC),
        ),
    ]
}

/// Local-only workspace datasets used by the native stress fixture.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FixtureData {
    #[default]
    Demo,
    Worst,
    Empty,
    One,
    Large,
    Wide,
}

impl FixtureData {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "demo" => Some(Self::Demo),
            "worst" => Some(Self::Worst),
            "empty" => Some(Self::Empty),
            "one" => Some(Self::One),
            "large" => Some(Self::Large),
            "wide" => Some(Self::Wide),
            _ => None,
        }
    }

    pub const ALL: [Self; 6] = [
        Self::Demo,
        Self::Worst,
        Self::Empty,
        Self::One,
        Self::Large,
        Self::Wide,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Demo => "Demo",
            Self::Worst => "Worst case",
            Self::Empty => "Empty",
            Self::One => "One",
            Self::Large => "1,284 rows",
            Self::Wide => "Wide detail",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Worst => "worst",
            Self::Empty => "empty",
            Self::One => "one",
            Self::Large => "large",
            Self::Wide => "wide",
        }
    }

    pub const fn control_id(self) -> &'static str {
        match self {
            Self::Demo => "fixture-data-demo",
            Self::Worst => "fixture-data-worst",
            Self::Empty => "fixture-data-empty",
            Self::One => "fixture-data-one",
            Self::Large => "fixture-data-large",
            Self::Wide => "fixture-data-wide",
        }
    }
}

pub fn fixture_users(data: FixtureData) -> Vec<User> {
    match data {
        FixtureData::Demo | FixtureData::Large | FixtureData::Wide => sample_users(),
        FixtureData::Worst => vec![
            user("amina", "Aleksandra Wiśniewska-Kowalczyk"),
            user("devon", "Christopher Alexander Montgomery III"),
            user("marco", "J"),
            user("jo", "Jo"),
            user("dang", "Đặng Thị Ngọc Hân"),
        ],
        FixtureData::Empty => Vec::new(),
        FixtureData::One => vec![user("amina", "J")],
    }
}

pub fn fixture_issues(data: FixtureData) -> Vec<Issue> {
    match data {
        FixtureData::Demo => sample_issues(),
        FixtureData::Wide => {
            let mut issues = sample_issues();
            let paragraph = "This canonical Jira description contains enough ordinary prose to verify that the wide issue layout wraps long lines inside its left description column instead of clipping them or stretching across unused desktop space. ".repeat(5);
            let list_text = "Each list item also needs to wrap within the available description width while preserving its bullet and readable line spacing across the full content column. ".repeat(3);
            let inline = |text: String| RichInline::Text {
                text,
                marks: Vec::new(),
            };
            issues[0].description_text = Some(format!("{paragraph}\n{list_text}"));
            issues[0].rich_description = Some(RichTextDocument::new(
                vec![
                    RichBlock::Paragraph(vec![inline(paragraph)]),
                    RichBlock::BulletList(
                        (0..3)
                            .map(|_| RichListItem {
                                blocks: vec![RichBlock::Paragraph(vec![inline(list_text.clone())])],
                            })
                            .collect(),
                    ),
                ],
                false,
            ));
            issues
        }
        FixtureData::Worst => worst_issues(),
        FixtureData::Empty => Vec::new(),
        FixtureData::One => vec![one_issue()],
        FixtureData::Large => (0..1_284).map(large_issue).collect(),
    }
}

pub fn fixture_updates(data: FixtureData) -> Vec<UpdateEvent> {
    match data {
        FixtureData::Demo | FixtureData::Wide => sample_updates(),
        FixtureData::Worst => worst_updates(),
        FixtureData::Empty => Vec::new(),
        FixtureData::One => vec![update(
            "one-update-1",
            "one-issue-1",
            "ONCE-1",
            UpdateKind::IssueUpdated,
            datetime!(2026-08-16 10:42 UTC),
        )],
        FixtureData::Large => (0..3)
            .map(|index| {
                let number = index + 1;
                let key = format!("BULK-{number}");
                let id = format!("bulk-{number}");
                let event_id = format!("bulk-update-{number}");
                update(
                    &event_id,
                    &id,
                    &key,
                    UpdateKind::IssueUpdated,
                    datetime!(2026-08-16 10:42 UTC),
                )
            })
            .collect(),
    }
}

fn worst_issues() -> Vec<Issue> {
    let mut issues = sample_issues();
    issues[0].id = IssueId::new("worst-7001").expect("fixture issue ID is valid");
    issues[0].key = IssueKey::new("STRESS-1284").expect("fixture issue key is valid");
    issues[0].summary = "Aleksandra Wiśniewska-Kowalczyk — review the cross-platform synchronization behavior for https://docs.example.com/projects/enterprise-integration/release-candidates/2026/q4/acceptance-matrix-with-required-verification-steps".to_owned();
    issues[0].status.name = "Waiting for security and accessibility review".to_owned();
    issues[0].status.category = Some("In progress".to_owned());
    issues[0].assignee = Some(AccountId::new("amina").expect("fixture account ID is valid"));
    issues[0].assignee_display_name = Some("Aleksandra Wiśniewska-Kowalczyk".to_owned());
    issues[0].labels = vec![
        "release-readiness".to_owned(),
        "needs-accessibility-review".to_owned(),
        "cross-platform-desktop-client".to_owned(),
    ];
    issues[0].description_text = Some("Validate the read-only Jira desktop experience for a long account identifier: bartholomew.fitzgerald@northwind-industries-holdings.example.com. The linked acceptance notes are at https://docs.example.com/enterprise/releases/2026-q4/acceptance-matrix-with-required-verification-steps. Confirm the precomposed names Wiśniewska and Đặng remain readable.".to_owned());
    if let Some(parent) = issues[0].parent.as_mut() {
        parent.id = IssueId::new("worst-7005").expect("fixture issue ID is valid");
        parent.key = IssueKey::new("STRESS-5").expect("fixture issue key is valid");
        parent.summary = Some("Enterprise desktop client readiness: accessibility, offline behavior, notifications, and multi-platform acceptance criteria".to_owned());
    }
    if let Some(linked) = issues[0].linked_issues.first_mut() {
        linked.id = IssueId::new("worst-7002").expect("fixture issue ID is valid");
        linked.key = IssueKey::new("STRESS-2").expect("fixture issue key is valid");
        linked.relationship =
            "is blocked by the cross-team accessibility and localization review".to_owned();
        linked.summary = Some("Confirm rendering for translated status names, long account identifiers, and attachment filenames across supported desktop layouts".to_owned());
        linked.status = Some("Waiting for sign-off from the release coordination group".to_owned());
    }
    issues[0].linked_issues.truncate(1);
    let mut optional = issues[2].clone();
    optional.id = IssueId::new("worst-7002").expect("fixture issue ID is valid");
    optional.key = IssueKey::new("STRESS-2").expect("fixture issue key is valid");
    optional.summary = "Jo · optional fields are unavailable".to_owned();
    optional.assignee = None;
    optional.assignee_display_name = None;
    optional.priority.name = None;
    optional.due_date = None;
    let mut short = issues[1].clone();
    short.id = IssueId::new("worst-7003").expect("fixture issue ID is valid");
    short.key = IssueKey::new("STRESS-3").expect("fixture issue key is valid");
    short.summary = "J".to_owned();
    short.assignee_display_name = Some("J".to_owned());
    let mut unicode = issues[4].clone();
    unicode.id = IssueId::new("worst-7004").expect("fixture issue ID is valid");
    unicode.key = IssueKey::new("STRESS-4").expect("fixture issue key is valid");
    unicode.summary = "Đặng Thị Ngọc Hân — cập nhật tài liệu và xác nhận dấu tiếng Việt".to_owned();
    let mut compound = issues[3].clone();
    compound.id = IssueId::new("worst-7005").expect("fixture issue ID is valid");
    compound.key = IssueKey::new("STRESS-5").expect("fixture issue key is valid");
    compound.summary =
        "Konstantin Oberhauser-Wettstein: compound names and the last actionable word".to_owned();
    vec![issues[0].clone(), optional, short, unicode, compound]
}

fn one_issue() -> Issue {
    let mut issue = sample_issues().remove(0);
    issue.id = IssueId::new("one-issue-1").expect("fixture issue ID is valid");
    issue.key = IssueKey::new("ONCE-1").expect("fixture issue key is valid");
    issue.summary = "J".to_owned();
    issue.parent = None;
    issue.linked_issues.clear();
    issue
}

fn large_issue(index: usize) -> Issue {
    let number = index + 1;
    let key = format!("BULK-{number}");
    let id = format!("bulk-{number}");
    let summary = match index % 4 {
        0 => format!("Review desktop synchronization checkpoint {number}"),
        1 => format!("Update localization acceptance notes for checkpoint {number}"),
        2 => format!("Resolve offline cache reconciliation case {number}"),
        _ => format!("Verify release checklist item {number}"),
    };
    issue(IssueSpec {
        id: &id,
        key: &key,
        issue_type: if index.is_multiple_of(5) {
            "Bug"
        } else {
            "Task"
        },
        summary: &summary,
        status: ["To Do", "In Progress", "In Review", "Done"][index % 4],
        status_category: ["To do", "In progress", "In progress", "Done"][index % 4],
        priority: ["Highest", "High", "Medium", "Low", "Lowest"][index % 5],
        assignee: ["amina", "devon", "marco"][index % 3],
        labels: &["fixture", "bulk"],
        updated_at: datetime!(2026-08-16 10:42 UTC),
        due_date: None,
        description: "Deterministic local large-list fixture.",
        parent: None,
    })
}

fn worst_updates() -> Vec<UpdateEvent> {
    vec![
        update("worst-update-1", "worst-7001", "STRESS-1284", UpdateKind::StatusChanged {
            old: ChangeValue::Text("In Progress".to_owned()),
            new: ChangeValue::Text("Waiting for security and accessibility review".to_owned()),
        }, datetime!(2026-08-16 10:42 UTC)),
        update("worst-update-2", "worst-7002", "STRESS-2", UpdateKind::AssigneeChanged {
            old: ChangeValue::Account(AccountId::new("amina").expect("fixture account ID")),
            new: ChangeValue::Empty,
        }, datetime!(2026-08-16 09:18 UTC)),
        update("worst-update-3", "worst-7001", "STRESS-1284", UpdateKind::CommentAdded {
            comment_id: "fixture-comment-88".to_owned(),
            author: Some(AccountId::new("devon").expect("fixture account ID")),
            excerpt: "Please review https://docs.example.com/projects/enterprise-integration/release-candidates/2026/q4/acceptance-matrix-with-required-verification-steps before the next release handoff.".to_owned(),
        }, datetime!(2026-08-15 18:04 UTC)),
    ]
}

fn user(account_id: &str, display_name: &str) -> User {
    User::new(
        site_id(),
        AccountId::new(account_id).expect("sample account ID must be valid"),
        display_name,
        None,
        true,
    )
}

struct IssueSpec<'a> {
    id: &'a str,
    key: &'a str,
    issue_type: &'a str,
    summary: &'a str,
    status: &'a str,
    status_category: &'a str,
    priority: &'a str,
    assignee: &'a str,
    labels: &'a [&'a str],
    updated_at: jira_domain::Timestamp,
    due_date: Option<time::Date>,
    description: &'a str,
    parent: Option<(&'a str, &'a str)>,
}

fn issue(spec: IssueSpec<'_>) -> Issue {
    let mut issue = Issue::new(
        site_id(),
        IssueId::new(spec.id).expect("sample issue ID must be valid"),
        IssueKey::new(spec.key).expect("sample issue key must be valid"),
        Project {
            id: "10000".to_owned(),
            key: "DESK".to_owned(),
            name: "Developer Experience".to_owned(),
        },
        IssueType {
            id: spec.issue_type.to_lowercase(),
            name: spec.issue_type.to_owned(),
            icon_url: None,
        },
        spec.summary,
        Status {
            id: spec.status.to_lowercase().replace(' ', "-"),
            name: spec.status.to_owned(),
            category: Some(spec.status_category.to_owned()),
        },
        Priority {
            id: None,
            name: Some(spec.priority.to_owned()),
            icon_url: None,
        },
        Some(AccountId::new(spec.assignee).expect("sample assignee ID must be valid")),
        Some(AccountId::new("marco").expect("sample reporter ID must be valid")),
        spec.parent.map(|(key, summary)| ParentIssue {
            id: IssueId::new(format!("parent-{key}"))
                .expect("sample parent issue ID must be valid"),
            key: IssueKey::new(key).expect("sample parent issue key must be valid"),
            summary: Some(summary.to_owned()),
        }),
        spec.labels.iter().map(ToString::to_string).collect(),
        datetime!(2026-07-28 08:00 UTC),
        spec.updated_at,
        spec.due_date,
    );
    issue.description_text = Some(spec.description.to_owned());
    issue
}

fn update(
    event_id: &str,
    issue_id: &str,
    issue_key: &str,
    kind: UpdateKind,
    occurred_at: jira_domain::Timestamp,
) -> UpdateEvent {
    UpdateEvent::new(
        EventId::new(event_id).expect("sample event ID must be valid"),
        site_id(),
        IssueId::new(issue_id).expect("sample update issue ID must be valid"),
        IssueKey::new(issue_key).expect("sample update issue key must be valid"),
        kind,
        occurred_at,
        vec![UserSetId::new("team-platform").expect("sample user set ID must be valid")],
    )
}

fn site_id() -> JiraSiteId {
    JiraSiteId::new("sample-site").expect("sample Jira site ID must be valid")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{FixtureData, fixture_issues, fixture_updates, fixture_users, sample_issues};

    #[test]
    fn sample_issues_cover_each_jira_priority_once() {
        let issues = sample_issues();
        let priorities: BTreeSet<_> = issues
            .iter()
            .filter_map(|issue| issue.priority.name.as_deref())
            .collect();

        assert_eq!(issues.len(), 5);
        assert_eq!(
            priorities,
            BTreeSet::from(["Highest", "High", "Medium", "Low", "Lowest"])
        );
    }

    #[test]
    fn stress_fixtures_cover_empty_singleton_worst_and_bounded_large_shapes() {
        assert!(fixture_users(FixtureData::Empty).is_empty());
        assert!(fixture_issues(FixtureData::Empty).is_empty());
        assert!(fixture_updates(FixtureData::Empty).is_empty());

        let one_issues = fixture_issues(FixtureData::One);
        assert_eq!(one_issues.len(), 1);
        assert_eq!(one_issues[0].key.as_str(), "ONCE-1");
        assert_eq!(fixture_users(FixtureData::One).len(), 1);
        assert_eq!(fixture_updates(FixtureData::One).len(), 1);

        let worst = fixture_issues(FixtureData::Worst);
        assert_eq!(worst.len(), 5);
        assert_eq!(worst[0].id.as_str(), "worst-7001");
        assert_eq!(worst[0].key.as_str(), "STRESS-1284");
        assert!(worst[0].summary.contains("Wiśniewska-Kowalczyk"));
        assert_eq!(worst[0].status.category.as_deref(), Some("In progress"));
        assert_eq!(worst[0].linked_issues.len(), 1);
        assert_eq!(worst[0].linked_issues[0].key.as_str(), "STRESS-2");
        assert!(worst.iter().any(|issue| issue.assignee.is_none()));
        assert!(worst.iter().any(|issue| issue.summary == "J"));
        let updates = fixture_updates(FixtureData::Worst);
        assert_eq!(updates.len(), 3);
        assert!(
            fixture_users(FixtureData::Worst)
                .iter()
                .any(|user| user.display_name == "Đặng Thị Ngọc Hân")
        );

        let large = fixture_issues(FixtureData::Large);
        assert_eq!(large.len(), 1_284);
        assert_eq!(
            large
                .first()
                .expect("large fixture has a first issue")
                .key
                .as_str(),
            "BULK-1"
        );
        assert_eq!(
            large
                .last()
                .expect("large fixture has a last issue")
                .key
                .as_str(),
            "BULK-1284"
        );
        assert_eq!(fixture_updates(FixtureData::Large).len(), 3);
        assert!(
            fixture_updates(FixtureData::Large)
                .iter()
                .all(|event| event.issue_key.as_str().starts_with("BULK-"))
        );
    }

    #[test]
    fn fixture_data_argument_names_are_stable() {
        assert_eq!(FixtureData::parse("worst"), Some(FixtureData::Worst));
        assert_eq!(FixtureData::parse("empty"), Some(FixtureData::Empty));
        assert_eq!(FixtureData::parse("one"), Some(FixtureData::One));
        assert_eq!(FixtureData::parse("large"), Some(FixtureData::Large));
        assert_eq!(FixtureData::parse("unknown"), None);
    }
}
