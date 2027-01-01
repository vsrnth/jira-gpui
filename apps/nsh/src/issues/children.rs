//! Epic children are a separate read. Opening the reader and writing a
//! comment must not depend on the outcome of a paginated Jira search.

use nsh_core::element::{LinkedSignal, linked_signal};

use super::*;
use crate::presentation::IdentityDirectory;

const BATCH: usize = 25;

#[derive(Clone, PartialEq)]
struct Selection {
    id: IssueId,
    key: jira_domain::IssueKey,
    session: u64,
    generation: u64,
}

#[derive(Clone, Copy)]
pub(super) struct ChildIssues {
    selection: Memo<Option<Selection>>,
    results: Resource<(Selection, Vec<Issue>), ErrorKind>,
    visible: LinkedSignal<usize>,
}

impl ChildIssues {
    // Keep the query above the split/stacked layout so resizing the reader
    // neither repeats the search nor collapses rows the user has revealed.
    pub(super) fn new(context: WorkspaceContext) -> Self {
        let state = context.issue_state;
        let selection = computed(move || {
            let selected = state.selected.get()?;
            state.detail.with(|detail| {
                let issue = &detail.detail.as_ref()?.core.issue;
                (issue.id == selected && issue.is_epic()).then(|| Selection {
                    id: selected,
                    key: issue.key.clone(),
                    session: context.generation.get(),
                    generation: state.generation.get(),
                })
            })
        });
        let visible = linked_signal(move || {
            selection.with(|_| ());
            BATCH
        });
        let results = resource(
            move || {
                let target = selection.get()?;
                context.issue_detail_refresh_epoch.with(|_| ());
                let epic = state
                    .detail
                    .with_untracked(|d| Some(d.detail.as_ref()?.core.issue.clone()))?;
                let cancellation = CancellationToken::new();
                let cancel = cancellation.clone();
                cleanup(move || cancel.cancel());
                Some((target, epic, context.workspace.get(), cancellation))
            },
            move |(target, epic, workspace, cancellation), _| async move {
                if let Some(workspace) = workspace {
                    return workspace
                        .fetch_epic_children(&epic, &cancellation)
                        .await
                        .map(|issues| (target, issues))
                        .map_err(|e| e.kind());
                }
                // Local preview uses only relationships in the fixture.
                let issues = context.cached.with_untracked(|cache| {
                    cache
                        .issues
                        .iter()
                        .filter(|child| {
                            child.site_id == epic.site_id
                                && child.parent.as_ref().is_some_and(|p| p.id == epic.id)
                        })
                        .cloned()
                        .collect()
                });
                Ok((target, issues))
            },
        );
        Self {
            selection,
            results,
            visible,
        }
    }

    pub(super) fn section(self, context: WorkspaceContext) -> impl IntoElement {
        view()
            .test_id("issue-detail-children")
            .role(AccessibilityRole::Group)
            .label("Child issues")
            .flex_col()
            .min_w(px(0.0))
            .child(dynamic(move || {
                let section = view().flex_col().min_w(px(0.0));
                if !self.results.loading()
                    && let Some(kind) = self.results.error()
                {
                    return section
                        .child(section_heading("Child issues"))
                        .gap_2()
                        .items_start()
                        .child(
                            text(format!(
                                "Couldn’t load child issues. {}",
                                recovery_guidance(kind)
                            ))
                            .role(AccessibilityRole::Alert),
                        )
                        .child(
                            issue_action("Retry loading child issues")
                                .on_press(move || self.results.refetch())
                                .child(text("Retry")),
                        );
                }
                self.results.with(|result| {
                    // A resource retains its value during refresh. Only reuse a
                    // successful result for this exact selection and session.
                    let Some((_, rows)) = result.filter(|(target, _)| {
                        self.results.error().is_none()
                            && self.selection.get().as_ref() == Some(target)
                    }) else {
                        return section
                            .child(section_heading("Child issues"))
                            .child(text("Loading child issues…").text_color(SECONDARY_TEXT));
                    };
                    let mut section =
                        section.child(section_heading(format!("Child issues  {}", rows.len())));
                    if rows.is_empty() {
                        return section
                            .gap_2()
                            .child(text("No visible child issues.").text_color(SECONDARY_TEXT));
                    }
                    let limit = self.visible.get();
                    let mut names = context
                        .users
                        .with(|users| IdentityDirectory::from_users(users));
                    for issue in rows.iter().take(limit) {
                        names.include_issue(issue);
                        let assignee = names.display(issue.assignee.as_ref(), "Unassigned");
                        section = section.child(child_row(context, issue, assignee));
                    }
                    if rows.len() > limit {
                        section = section.child(
                            issue_action("Show more child issues")
                                .on_press(move || self.visible.update(|n| *n += BATCH))
                                .child(text(format!("Show more ({limit} of {})", rows.len()))),
                        );
                    }
                    section
                })
            }))
    }
}

fn child_row(
    context: WorkspaceContext,
    issue: &Issue,
    assignee: String,
) -> nsh_base::ButtonElement {
    let target = issue.id.clone();
    button()
        .test_id(&format!("issue-child-{}", issue.key))
        .accessibility_label(format!("Open child issue {}", issue.key))
        .w_full()
        .py_2()
        .border_b_1()
        .border_color(HAIRLINE)
        .hover(|style| style.bg(SELECTED))
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move || (context.actions.get().open_issue)(target.clone()))
        .child(
            view()
                .w_full()
                .flex_row()
                .gap_2()
                .items_start()
                .child(
                    text(issue.key.to_string())
                        .w(px(76.0))
                        .font_weight(FontWeight(600))
                        .text_size(px(13.0))
                        .text_color(ACCENT_TEXT),
                )
                .child(
                    view()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_1()
                        .child(text(issue.summary.clone()).text_size(px(13.0)))
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_x_3()
                                .gap_y_1()
                                .child(status_badge(
                                    issue.status.name.clone(),
                                    issue.status.category.as_deref().unwrap_or_default(),
                                    "issue-child-status",
                                ))
                                .child(
                                    text(assignee)
                                        .text_size(px(12.0))
                                        .text_color(SECONDARY_TEXT)
                                        .max_w(relative(1.0)),
                                ),
                        ),
                ),
        )
}

#[cfg(all(test, feature = "ui-automation"))]
mod tests {
    use super::*;
    use jira_domain::IssueKey;
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn ManyChildren() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let mut issues = crate::sample_data::sample_issues();
        let epic = issues[3].id.clone();
        let mut other = issues[3].clone();
        other.id = IssueId::new("10999").expect("fixture epic ID");
        other.key = IssueKey::new("DESK-999").expect("fixture epic key");
        let other_id = other.id.clone();
        issues.push(other);
        // DESK-184 already belongs to DESK-171.
        for i in 1..=BATCH {
            let mut child = issues[0].clone();
            child.id = IssueId::new(i.to_string()).expect("fixture child ID");
            child.key = IssueKey::new(format!("APP-{i}")).expect("fixture child key");
            child.assignee = None;
            issues.push(child);
        }
        context.cached.set(CachedWorkspace {
            issues,
            events: vec![],
        });
        let owner = Owner::current();
        open_issue_detail(epic.clone(), context, owner);
        let children = ChildIssues::new(context);
        view()
            .flex_col()
            .child(
                issue_action("Empty epic")
                    .on_press(move || open_issue_detail(other_id.clone(), context, owner))
                    .child(text("Empty epic")),
            )
            .child(
                issue_action("Full epic")
                    .on_press(move || open_issue_detail(epic.clone(), context, owner))
                    .child(text("Full epic")),
            )
            .child(children.section(context))
    }

    #[test]
    fn reveals_remaining_children_and_resets_when_switching_epics() -> Result<(), String> {
        let mut config = EngineConfig::new(Root::of::<ManyChildren>());
        config.viewport = Size::new(px(320.), px(3_000.));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config).map_err(|err| err.to_string())?;
        let last = format!("label:Open child issue APP-{BATCH}");
        let more = "label:Show more child issues";
        app.wait_for(more)?;
        assert!(app.screen().matches("text:Child issues  26")?);
        assert!(!app.screen().matches(&last)?);
        app.press(more)?;
        app.wait_for(&last)?;
        assert!(
            app.screen()
                .matches("id:issue-child-APP-25 >> text:Unassigned")?
        );
        assert!(!app.screen().matches(more)?);
        app.press("label:Empty epic")?;
        app.wait_for("text:No visible child issues.")?;
        assert!(!app.screen().matches(&last)?);
        app.press("label:Full epic")?;
        app.wait_for(more)?;
        assert!(!app.screen().matches(&last)?);
        Ok(())
    }

    #[component]
    fn FailedChildren() -> impl IntoElement {
        let issue = crate::sample_data::sample_issues().remove(3);
        let session = signal(0);
        let refreshing = signal(false);
        let selection = computed(move || {
            Some(Selection {
                id: issue.id.clone(),
                key: issue.key.clone(),
                session: session.get(),
                generation: 0,
            })
        });
        let results = resource(
            move || Some((selection.get()?, refreshing.get())),
            |(target, refreshing), info| async move {
                if refreshing {
                    return std::future::pending().await;
                }
                if info.refetching {
                    Ok((target, vec![crate::sample_data::sample_issues().remove(0)]))
                } else {
                    Err(ErrorKind::Offline)
                }
            },
        );
        let children = ChildIssues {
            selection,
            results,
            visible: linked_signal(|| BATCH),
        };
        view()
            .flex_col()
            .child(
                issue_action("Refresh")
                    .on_press(move || refreshing.set(true))
                    .child(text("Refresh")),
            )
            .child(
                issue_action("Switch session")
                    .on_press(move || session.set(1))
                    .child(text("Switch session")),
            )
            .child(children.section(WorkspaceContext::new()))
    }

    #[test]
    fn retry_recovers_and_refresh_keeps_rows_only_in_the_same_session() -> Result<(), String> {
        let mut config = EngineConfig::new(Root::of::<FailedChildren>());
        config.viewport = Size::new(px(320.), px(560.));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config).map_err(|err| err.to_string())?;
        let retry = "label:Retry loading child issues";
        let row = "label:Open child issue DESK-184";
        app.wait_for(retry)?;
        assert!(!app.screen().matches("text:No visible child issues.")?);
        app.press(retry)?;
        app.wait_for(row)?;
        assert!(!app.screen().matches(retry)?);
        app.press("label:Refresh")?;
        assert!(app.screen().matches(row)?);
        app.press("label:Switch session")?;
        app.wait_for("text:Loading child issues…")?;
        assert!(!app.screen().matches(row)?);
        Ok(())
    }
}
