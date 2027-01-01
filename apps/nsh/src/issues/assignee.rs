//! A picker request lives only as long as its query and issue selection.
//! Changing the text replaces the results, never the native input.
use jira_domain::AccountId;
use std::time::Duration;

use super::*;

#[derive(Clone, PartialEq)]
enum Matches {
    Loading,
    Found(Vec<User>),
    Failed,
}

#[derive(Clone, Copy)]
struct Search {
    epoch: Signal<u64>,
    matches: Signal<Matches>,
}

impl Search {
    fn new() -> Self {
        Self {
            epoch: signal(0),
            matches: signal(Matches::Loading),
        }
    }

    fn start(self) -> u64 {
        let epoch = self.epoch.get_untracked().wrapping_add(1);
        self.epoch.set(epoch);
        self.matches.set(Matches::Loading);
        epoch
    }

    fn finish(self, epoch: u64, result: Matches) {
        if untracked(|| self.epoch.try_get()) == Some(epoch) {
            self.matches.set(result);
        }
    }
}

pub(super) fn picker(context: WorkspaceContext, issue: IssueId, key: String) -> AnyElement {
    let query = signal(String::new());
    let search = Search::new();
    let request_id = issue.clone();
    effect(move || {
        let raw = query.get();
        let value = raw.trim().to_owned();
        let epoch = search.start();
        let Some(workspace) = context.workspace.get() else {
            search.finish(epoch, Matches::Failed);
            return;
        };
        let id = request_id.clone();
        let generation = context.issue_state.generation.get();
        let cancellation = CancellationToken::new();
        let cancel = cancellation.clone();
        cleanup(move || cancel.cancel());
        spawn(async move {
            if !raw.is_empty() {
                timer(Duration::from_millis(200)).await;
            }
            if search.epoch.try_get() != Some(epoch) {
                return;
            }
            let result = workspace
                .search_assignable_users(IssueLocator::Id(id.clone()), value, 50, &cancellation)
                .await;
            if context.issue_state.generation.try_get() != Some(generation)
                || context.issue_state.selected.try_get() != Some(Some(id))
            {
                return;
            }
            search.finish(epoch, result.map_or(Matches::Failed, Matches::Found));
        });
    });
    picker_view(context, issue, key, query, search)
}

fn picker_view(
    context: WorkspaceContext,
    issue: IssueId,
    key: String,
    query: Signal<String>,
    search: Search,
) -> AnyElement {
    view()
        .test_id("issue-assignee-picker")
        .flex_col()
        .gap_2()
        .min_w(px(0.))
        .max_w(px(320.))
        .child(text(format!("Choose assignee for {key}")))
        .child(
            input()
                .test_id("issue-assignee-search")
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .label("Search assignable Jira users")
                .placeholder("Search assignees")
                .border_1()
                .border_color(crate::layout::CONTROL_OUTLINE)
                .rounded_md()
                .px_2()
                .py_1()
                .value(move || query.get())
                .on_change(move |value: &str| query.set(value.to_owned())),
        )
        .child(
            issue_action("Close assignee picker")
                .on_press(move || context.issue_state.assignee.set(AssigneeState::Idle))
                .child(text("Cancel")),
        )
        .child(dynamic(move || match search.matches.get() {
            Matches::Loading => text("Searching Jira…")
                .test_id("issue-assignee-loading")
                .into_element(),
            Matches::Failed => {
                text("Could not search assignable Jira users. Try another search.").into_element()
            }
            Matches::Found(users) => {
                let mut results = view().flex_col().items_start().gap_1().child(choice(
                    context,
                    &issue,
                    &key,
                    None,
                    "Unassigned".to_owned(),
                ));
                if users.is_empty() {
                    results = results.child(text("No matching assignees"));
                }
                scroll()
                    .bounces(|| !reduce_motion())
                    .max_h(px(240.))
                    .child(results.children(users.into_iter().map(|user| {
                        choice(
                            context,
                            &issue,
                            &key,
                            Some(user.account_id),
                            user.display_name,
                        )
                    })))
                    .into_element()
            }
        }))
        .into_element()
}

fn choice(
    context: WorkspaceContext,
    id: &IssueId,
    key: &str,
    account: Option<AccountId>,
    name: String,
) -> AnyElement {
    let id = id.clone();
    confirm_action(
        name.clone(),
        format!("Assign to {name}"),
        format!("Assign {key} to {name}?"),
        "Confirm assignee change",
        || true,
        String::new,
        move |_| assign(context, id.clone(), account.clone(), name.clone()),
    )
}

fn assign(context: WorkspaceContext, id: IssueId, account: Option<AccountId>, name: String) {
    let state = context.issue_state;
    let generation = state.generation.get();
    if state.selected.get().as_ref() != Some(&id)
        || !matches!(state.assignee.get(), AssigneeState::Choosing { issue_id } if issue_id == id)
    {
        return;
    }
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    state.assignee.set(AssigneeState::Submitting {
        issue_id: id.clone(),
        display_name: name.clone(),
    });
    Owner::detached().run(|| spawn(async move {
        let result = workspace.assign_issue(IssueLocator::Id(id.clone()), account, &CancellationToken::new()).await;
        if !state.owner.is_live() || state.generation.get() != generation {
            return;
        }
        if let Err(error) = result {
            let unknown = error.kind() == jira_application::ErrorKind::UnknownOutcome;
            state.assignee.set(AssigneeState::Error {
                issue_id: id,
                message: if unknown {
                    format!("Jira's assignment to {name} may have completed. Refresh the issue before another change.")
                } else { "Jira could not change the assignee.".to_owned() },
                unknown,
            });
            return;
        }
        let refreshed = workspace.fetch_issue_detail(IssueLocator::Id(id.clone()), &CancellationToken::new()).await;
        if state.owner.is_live() && state.generation.get() == generation {
            apply_issue_recovery_result(state.detail, &id, refreshed);
            state.assignee.set(AssigneeState::Idle);
        }
    }));
}

#[cfg(all(test, feature = "ui-automation"))]
mod fixtures {
    use super::*;
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn AssigneeFixture() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let issue = crate::sample_data::sample_issues().remove(0);
        let query = signal(String::new());
        let search = Search::new();
        let stale = search.start();
        effect(move || {
            let value = query.get();
            if value.is_empty() {
                return;
            }
            let current = search.start();
            if value == "outside@example.test" {
                search.finish(
                    current,
                    Matches::Found(vec![crate::sample_data::sample_users().remove(0)]),
                );
            }
        });
        view()
            .flex_col()
            .child(
                button()
                    .test_id("stale-search")
                    .child(text("Old result"))
                    .on_press(move || search.finish(stale, Matches::Failed)),
            )
            .child(picker_view(
                context,
                issue.id,
                issue.key.to_string(),
                query,
                search,
            ))
    }

    #[test]
    fn picker_keeps_server_email_matches_and_ignores_late_errors() -> Result<(), String> {
        let mut config = EngineConfig::new(Root::of::<AssigneeFixture>());
        config.viewport = Size::new(px(320.), px(560.));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config).map_err(|err| err.to_string())?;
        app.wait_for("id:issue-assignee-loading")?;
        app.type_text("label:Search assignable Jira users", "outside@example.test")?;
        app.wait_for("label:Assign to Amina Yusuf")?;
        app.press("id:stale-search")?;
        assert!(app.screen().matches("label:Assign to Amina Yusuf")?);
        assert_eq!(
            app.screen().input_text("id:issue-assignee-search")?,
            Some("outside@example.test")
        );
        let picker = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("issue-assignee-picker"))
            .expect("bounded picker");
        assert!(picker.bounds.origin.x.0 >= 0. && picker.bounds.size.width.0 <= 320.);
        app.press("label:Assign to Amina Yusuf")?;
        app.wait_for("label:Confirm assignee change")?;
        app.press("id:issue-confirm-cancel")?;
        assert!(app.screen().matches("label:Assign to Amina Yusuf")?);
        Ok(())
    }
}
