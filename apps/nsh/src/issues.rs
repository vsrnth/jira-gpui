//! Jira issue list, exact-key lookup, detail, comment and attachment UI.

mod filter;
mod media;
mod rich_content;
mod writes;

use std::sync::Arc;

use jira_application::{CancellationToken, IssueLocator, MAX_COMMENT_BYTES, MAX_COMMENT_CHARS};
use jira_domain::{Issue, IssueDetail, IssueId, User};
use nsh_base::{button, input};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::{
    live_workspace::{CachedWorkspace, LiveWorkspace},
    workspace::WorkspaceContext,
};

use self::filter::{StatusFilter, filter_issues, normalized_issue_key};
use self::writes::{
    AssigneeState, TransitionState, WatchState, consume_watch, finish_assignee_recovery,
    finish_transition_recovery,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct DetailState {
    issue_id: Option<IssueId>,
    detail: Option<IssueDetail>,
    /// `false` means only the issue list snapshot is available; comments and
    /// attachments must not be presented as authoritative empty collections.
    complete: bool,
    loading: bool,
    error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum CommentPostState {
    Idle,
    Confirming {
        issue_id: IssueId,
        issue_key: String,
        body: String,
        generation: u64,
        session_generation: u64,
    },
    Posting {
        issue_id: IssueId,
    },
    Error {
        issue_id: IssueId,
        message: String,
        unknown: bool,
    },
}

fn failed_comment_recovery_refresh(
    previous_detail: DetailState,
    issue_id: IssueId,
) -> (DetailState, CommentPostState) {
    debug_assert_eq!(previous_detail.issue_id.as_ref(), Some(&issue_id));
    let restored_detail = DetailState {
        loading: false,
        error: None,
        ..previous_detail
    };
    (
        restored_detail,
        CommentPostState::Error {
            issue_id,
            message:
                "Could not refresh the issue. Do not repeat the comment until its outcome is known."
                    .to_owned(),
            unknown: true,
        },
    )
}

fn comment_completion_is_current(
    current_generation: u64,
    write_generation: u64,
    current_session_generation: u64,
    write_session_generation: u64,
    selected_issue: Option<&IssueId>,
    write_issue: &IssueId,
) -> bool {
    current_generation == write_generation
        && current_session_generation == write_session_generation
        && selected_issue == Some(write_issue)
}

fn exact_lookup_selected_issue(state: &DetailState) -> Option<IssueId> {
    state
        .detail
        .as_ref()
        .map(|detail| detail.core.issue.id.clone())
}

fn issue_recovery_is_current(
    current_generation: u64,
    recovery_generation: u64,
    current_issue: Option<&IssueId>,
    recovery_issue: &IssueId,
) -> bool {
    current_generation == recovery_generation && current_issue == Some(recovery_issue)
}

async fn fetch_issue_for_recovery(
    workspace: Arc<LiveWorkspace>,
    issue_id: IssueId,
    generation: u64,
    detail: Signal<DetailState>,
    request_generation: Signal<u64>,
    owner: Owner,
) -> Option<Result<IssueDetail, jira_application::ApplicationError>> {
    let result = workspace
        .fetch_issue_detail(
            IssueLocator::Id(issue_id.clone()),
            &CancellationToken::new(),
        )
        .await;
    if !owner.is_live() {
        return None;
    }
    issue_recovery_is_current(
        request_generation.get(),
        generation,
        detail.get().issue_id.as_ref(),
        &issue_id,
    )
    .then_some(result)
}

#[derive(Clone, Copy)]
struct IssueRecoveryContext {
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    owner: Owner,
    request_generation: Signal<u64>,
}

fn apply_issue_recovery_result(
    detail: Signal<DetailState>,
    issue_id: &IssueId,
    result: Result<IssueDetail, jira_application::ApplicationError>,
) -> bool {
    match result {
        Ok(value) => {
            detail.set(DetailState {
                issue_id: Some(issue_id.clone()),
                detail: Some(value),
                complete: true,
                loading: false,
                error: None,
            });
            true
        }
        Err(error) => {
            if matches!(
                error.kind(),
                jira_application::ErrorKind::Authentication
                    | jira_application::ErrorKind::Authorization
                    | jira_application::ErrorKind::NotFound
            ) {
                detail.set(failed_detail_read_state(
                    detail.get(),
                    issue_id.clone(),
                    true,
                ));
            }
            false
        }
    }
}

fn issue_refresh_button(
    context: IssueRecoveryContext,
    issue_id: IssueId,
    accessibility_label: &'static str,
    on_start: impl Fn() + Clone + 'static,
    on_finish: impl Fn(bool) + Clone + 'static,
) -> impl IntoElement {
    button()
        .accessibility_label(accessibility_label)
        .on_press(move || {
            let Some(workspace) = context.workspace.get() else {
                return;
            };
            let generation = context.request_generation.get();
            on_start();
            let request_id = issue_id.clone();
            let finish = on_finish.clone();
            context.owner.run(|| {
                spawn(async move {
                    let Some(result) = fetch_issue_for_recovery(
                        workspace.clone(),
                        request_id.clone(),
                        generation,
                        context.detail,
                        context.request_generation,
                        context.owner,
                    )
                    .await
                    else {
                        return;
                    };
                    let refreshed =
                        apply_issue_recovery_result(context.detail, &request_id, result);
                    finish(refreshed && !workspace.issue_write_requires_refresh(&request_id));
                })
            });
        })
        .child(text("Refresh issue"))
}

/// The issue list and selected issue detail surface.
pub fn issues_screen(context: WorkspaceContext, desktop_rail: bool) -> impl IntoElement {
    let query = signal(String::new());
    let status_filter = signal(StatusFilter::ALL);
    let selected = signal(None::<IssueId>);
    let detail = signal(DetailState {
        issue_id: None,
        detail: None,
        complete: false,
        loading: false,
        error: None,
    });
    let lookup_state = signal(String::new());
    let request_generation = signal(0_u64);
    let request_cancellation = signal_with(None::<CancellationToken>, SignalEquals::Never);
    let observed_refresh_epoch = signal(context.issue_detail_refresh_epoch.get_untracked());
    let refresh_in_progress = signal(false);
    let screen_owner = Owner::current();
    let comment_text = signal(String::new());
    let comment_text_issue = signal(None::<IssueId>);
    let comment_state = signal(CommentPostState::Idle);
    let comment_message = signal(String::new());
    let download_busy = signal(false);
    let download_message = signal(String::new());
    let watch_state = signal_with(WatchState::Idle, SignalEquals::Never);
    let transition_state = signal_with(TransitionState::Idle, SignalEquals::Never);
    let assignee_state = signal_with(AssigneeState::Idle, SignalEquals::Never);
    let assignee_query = signal(String::new());
    let preview_images = signal_with(Vec::<(String, ImageSrc)>::new(), SignalEquals::Never);
    let list_pane_width = signal(354.0_f32);
    let compact_mode = computed(move || crate::layout::compact(context.window_width.get()));
    let compact_detail_visible = signal(false);
    let comments_open = signal(true);
    let attachments_open = signal(true);
    let comment_options_open = signal(false);
    let comment_composer_open = signal(false);
    // Secondary screens route issue opens through this shared signal. The local selection
    // remains authoritative for row clicks and clears the shared hand-off after consuming it.
    let handoff = context.selected_issue;
    let local_selected = selected;
    let handoff_detail = detail;
    let handoff_workspace = context.workspace;
    let handoff_owner = screen_owner;
    let handoff_generation = request_generation;
    let handoff_cancel = request_cancellation;
    effect(move || {
        if let Some(id) = handoff.get() {
            if local_selected.get().as_ref() != Some(&id) {
                open_issue_detail(
                    id.clone(),
                    local_selected,
                    handoff_detail,
                    handoff_workspace,
                    handoff_owner,
                    context.generation,
                    handoff_generation,
                    handoff_cancel,
                    context.cached,
                    context.fixture_details,
                    compact_detail_visible,
                    watch_state,
                    transition_state,
                    assignee_state,
                    comment_state,
                    preview_images,
                );
            }
            handoff.set(None);
        }
    });

    let refresh_epoch = context.issue_detail_refresh_epoch;
    let refresh_workspace = context.workspace;
    let refresh_detail = detail;
    let refresh_selected = selected;
    let refresh_session = context.generation;
    let refresh_generation = request_generation;
    let refresh_owner = screen_owner;
    let refresh_watch = watch_state;
    let refresh_transition = transition_state;
    let refresh_assignee = assignee_state;
    let refresh_comment = comment_state;
    let refresh_images = preview_images;
    let refresh_cancellation = request_cancellation;
    effect(move || {
        let epoch = refresh_epoch.get();
        if epoch == observed_refresh_epoch.get() {
            return;
        }
        observed_refresh_epoch.set(epoch);
        if refresh_in_progress.get()
            || !can_refresh_issue_detail(
                refresh_watch,
                refresh_transition,
                refresh_assignee,
                refresh_comment,
            )
        {
            return;
        }
        let Some(issue_id) = refresh_selected.get() else {
            return;
        };
        let Some(workspace) = refresh_workspace.get() else {
            return;
        };
        let previous = refresh_detail.get();
        if previous.issue_id.as_ref() != Some(&issue_id) || previous.loading {
            return;
        }
        let Some(cancellation) = refresh_cancellation.get() else {
            return;
        };
        refresh_in_progress.set(true);
        let session_at_start = refresh_session.get();
        let generation_at_start = refresh_generation.get();
        let pending = DetailState {
            loading: true,
            error: None,
            ..previous.clone()
        };
        refresh_detail.set(pending.clone());
        refresh_owner.run(|| {
            spawn(async move {
                let result = workspace
                    .fetch_issue_detail(IssueLocator::Id(issue_id.clone()), &cancellation)
                    .await;
                if !refresh_owner.is_live() {
                    return;
                }
                if refresh_session.get() != session_at_start
                    || refresh_generation.get() != generation_at_start
                    || refresh_selected.get().as_ref() != Some(&issue_id)
                    || refresh_detail.get() != pending
                {
                    refresh_in_progress.set(false);
                    return;
                }
                if !can_refresh_issue_detail(
                    refresh_watch,
                    refresh_transition,
                    refresh_assignee,
                    refresh_comment,
                ) {
                    refresh_in_progress.set(false);
                    refresh_detail.set(previous);
                    return;
                }
                match result {
                    Ok(value) => {
                        if refresh_session.get() == session_at_start
                            && refresh_generation.get() == generation_at_start
                            && refresh_selected.get().as_ref() == Some(&issue_id)
                        {
                            refresh_detail.set(DetailState {
                                issue_id: Some(issue_id),
                                detail: Some(value.clone()),
                                complete: true,
                                loading: false,
                                error: None,
                            });
                            load_rich_images(
                                workspace,
                                value,
                                generation_at_start,
                                refresh_generation,
                                refresh_detail,
                                refresh_images,
                                cancellation,
                                refresh_owner,
                                refresh_session,
                                session_at_start,
                            );
                        }
                    }
                    Err(error) => {
                        let denied = matches!(
                            error.kind(),
                            jira_application::ErrorKind::NotFound
                                | jira_application::ErrorKind::Authorization
                                | jira_application::ErrorKind::Authentication
                        );
                        refresh_detail.set(failed_detail_read_state(previous, issue_id, denied));
                    }
                }
                refresh_in_progress.set(false);
            })
        });
    });

    let issues_context = context;
    let issues_query = query;
    let issues_filter = status_filter;
    let issues_selected = selected;
    let issues_detail = detail;

    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap_0()
        .bg(AdaptiveColor::rgb(0xF7F9FC, 0x131923))
        .child(dynamic(move || {
            if desktop_rail || (compact_mode.get() && compact_detail_visible.get()) {
                view().into_element()
            } else {
                view()
                    .h(px(30.0))
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_start()
                    .px_4()
                    .child(
                        text("Issues")
                            .text_size(px(22.0))
                            .font_weight(FontWeight(700)),
                    )
                    .into_element()
            }
        }))
        .child(dynamic(move || {
            let issues_context = issues_context;
            let issues_query = issues_query;
            let issues_filter = issues_filter;
            let issues_selected = issues_selected;
            let issues_detail = issues_detail;
            let list_toolbar = view()
                .test_id("issues-list-toolbar")
                .role(AccessibilityRole::Group)
                .label("Issue search and filters")
                .flex_col()
                .gap_2()
                .px_4()
                .pt_4()
                .pb_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(view().flex_1().child(search_field(issues_query)))
                        .child(exact_lookup_button(
                            issues_query,
                            lookup_state,
                            issues_context.workspace,
                            issues_context.cached,
                            issues_context.fixture_details,
                            issues_selected,
                            issues_detail,
                            request_generation,
                            request_cancellation,
                            screen_owner,
                            context.generation,
                            compact_detail_visible,
                            comment_text,
                            comment_text_issue,
                            comment_composer_open,
                            comment_options_open,
                            watch_state,
                            transition_state,
                            assignee_state,
                            comment_state,
                            preview_images,
                        )),
                )
                .child(
                    view()
                        .test_id("issues-status-filters")
                        .role(AccessibilityRole::Group)
                        .label("Filter issues by status")
                        .flex_row()
                        .flex_wrap()
                        .gap_1()
                        .child(status_button("All", StatusFilter::ALL, status_filter))
                        .child(status_button("To do", StatusFilter::TO_DO, status_filter))
                        .child(status_button(
                            "In progress",
                            StatusFilter::IN_PROGRESS,
                            status_filter,
                        ))
                        .child(status_button("Done", StatusFilter::DONE, status_filter))
                        .child(status_button(
                            "Uncategorized",
                            StatusFilter::UNCATEGORIZED,
                            status_filter,
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(move || {
                                let count = issues_context.cached.get().issues.len();
                                format!("{count} cached issue{}", if count == 1 { "" } else { "s" })
                            })
                            .text_size(px(12.0))
                            .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .child(dynamic(move || {
                            if compact_mode.get() {
                                view().into_element()
                            } else {
                                crate::layout::split_pane_controls(
                                    list_pane_width,
                                    context.window_width,
                                )
                                .into_element()
                            }
                        })),
                )
                .child(dynamic(move || {
                    let message = lookup_state.get();
                    if message.is_empty() {
                        view().into_element()
                    } else {
                        text(message).text_size(px(11.0)).into_element()
                    }
                }));

            let list_pane = view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .child(list_toolbar)
                .child(dynamic(move || {
                    let query = issues_query.get();
                    let filter = issues_filter.get();
                    let cached = issues_context.cached.get();
                    let rows = Arc::new(
                        filter_issues(&cached.issues, filter, &query)
                            .into_iter()
                            .cloned()
                            .collect::<Vec<_>>(),
                    );
                    let row_items = rows.clone();
                    let row_keys = rows.clone();
                    if rows.is_empty() {
                        view()
                            .flex_1()
                            .min_h(px(0.0))
                            .items_center()
                            .justify_center()
                            .child(
                                text(if cached.issues.is_empty() {
                                    "No cached issues"
                                } else {
                                    "No matching issues"
                                })
                                .text_color(move || nsh_base::theme().muted_foreground),
                            )
                            .into_element()
                    } else {
                        view()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.0))
                            .child(
                                virtual_list(rows.len(), move |position| {
                                    let row_items = row_items.clone();
                                    dynamic(move || {
                                        issue_row(
                                            row_items[position.index()].clone(),
                                            issues_selected,
                                            issues_detail,
                                            issues_context.workspace,
                                            context.users,
                                            screen_owner,
                                            context.generation,
                                            request_generation,
                                            request_cancellation,
                                            watch_state,
                                            transition_state,
                                            assignee_state,
                                            comment_state,
                                            context.selected_issue,
                                            preview_images,
                                            issues_context.cached,
                                            issues_context.fixture_details,
                                            compact_detail_visible,
                                        )
                                        .into_element()
                                    })
                                })
                                .bounces(|| !reduce_motion())
                                .keys(move || {
                                    row_keys
                                        .iter()
                                        .map(|issue| issue.id.clone())
                                        .collect::<Vec<_>>()
                                })
                                .flex_1()
                                .min_h(px(0.0)),
                            )
                            .into_element()
                    }
                }));
            let detail_pane = detail_panel(
                detail,
                issues_context.workspace,
                screen_owner,
                comment_text,
                comment_text_issue,
                comment_state,
                comment_message,
                comments_open,
                comment_options_open,
                comment_composer_open,
                attachments_open,
                download_busy,
                download_message,
                watch_state,
                context.authenticated_user,
                transition_state,
                assignee_state,
                assignee_query,
                request_generation,
                preview_images,
                context.actions,
                selected,
                request_cancellation,
                compact_mode,
                compact_detail_visible,
                context.generation,
                context.users,
                context.window_width,
                list_pane_width,
            )
            .into_element();
            if compact_mode.get() {
                if compact_detail_visible.get() {
                    detail_pane
                } else {
                    list_pane.into_element()
                }
            } else {
                crate::layout::split_panes_body_with_second_max(
                    list_pane,
                    detail_pane,
                    list_pane_width,
                    context.window_width,
                    "issues-list-detail-divider",
                    None,
                )
            }
        }))
}

#[allow(clippy::too_many_arguments)]
fn exact_lookup_button(
    query: Signal<String>,
    lookup_state: Signal<String>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    cached: Signal<CachedWorkspace>,
    fixture_details: Signal<std::collections::HashMap<IssueId, IssueDetail>>,
    selected: Signal<Option<IssueId>>,
    detail: Signal<DetailState>,
    request_generation: Signal<u64>,
    request_cancellation: Signal<Option<CancellationToken>>,
    owner: Owner,
    session_generation: Signal<u64>,
    compact_detail_visible: Signal<bool>,
    comment_text: Signal<String>,
    comment_text_issue: Signal<Option<IssueId>>,
    comment_composer_open: Signal<bool>,
    comment_options_open: Signal<bool>,
    watch_state: Signal<WatchState>,
    transition_state: Signal<TransitionState>,
    assignee_state: Signal<AssigneeState>,
    comment_state: Signal<CommentPostState>,
    preview_images: Signal<Vec<(String, ImageSrc)>>,
) -> impl IntoElement {
    button()
        .test_id("issue-find-key")
        .accessibility_label("Find exact Jira key")
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(crate::layout::CONTROL_OUTLINE)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move || {
            let Some(key) = normalized_issue_key(&query.get()) else {
                lookup_state.set("Enter a valid Jira issue key.".to_owned());
                return;
            };
            let Some(workspace) = workspace.get() else {
                if let Some(previous) = request_cancellation.get() {
                    previous.cancel();
                }
                request_generation.update(|value| *value = value.wrapping_add(1));
                watch_state.set(WatchState::Idle);
                transition_state.set(TransitionState::Idle);
                assignee_state.set(AssigneeState::Idle);
                comment_state.set(CommentPostState::Idle);
                preview_images.set(Vec::new());
                let cached_snapshot = cached.get();
                if let Some(issue) = cached_snapshot
                    .issues
                    .iter()
                    .find(|issue| issue.key == key)
                    .cloned()
                {
                    let issue_id = issue.id.clone();
                    let local_detail = cached_detail_for_issue(&issue_id, cached, fixture_details)
                        .unwrap_or_else(|| {
                            IssueDetail::new(
                                jira_domain::IssueDetailCore::new(issue, Vec::new()),
                                Vec::new(),
                            )
                        });
                    selected.set(Some(issue_id.clone()));
                    compact_detail_visible.set(true);
                    comment_text.set(String::new());
                    comment_text_issue.set(Some(issue_id.clone()));
                    comment_composer_open.set(false);
                    comment_options_open.set(false);
                    detail.set(DetailState {
                        issue_id: Some(issue_id.clone()),
                        detail: Some(local_detail),
                        complete: fixture_details.get().contains_key(&issue_id),
                        loading: false,
                        error: None,
                    });
                    lookup_state.set("Showing the exact key from local cached data.".to_owned());
                } else {
                    lookup_state.set(
                        "Connect to Jira to find an issue outside the local cache.".to_owned(),
                    );
                }
                return;
            };
            if let Some(previous) = request_cancellation.get() {
                previous.cancel();
            }
            let cancellation = CancellationToken::new();
            request_cancellation.set(Some(cancellation.clone()));
            let generation = request_generation.get().wrapping_add(1);
            request_generation.set(generation);
            let session_at_start = session_generation.get();
            compact_detail_visible.set(true);
            watch_state.set(WatchState::Idle);
            transition_state.set(TransitionState::Idle);
            assignee_state.set(AssigneeState::Idle);
            comment_state.set(CommentPostState::Idle);
            preview_images.set(Vec::new());
            selected.set(None);
            detail.set(DetailState {
                issue_id: None,
                detail: None,
                complete: false,
                loading: true,
                error: None,
            });
            lookup_state.set(format!("Looking up {key}…"));
            owner.run(|| {
                spawn(async move {
                    let result = workspace.lookup_issue(key, &cancellation).await;
                    if request_generation.get() != generation
                        || session_generation.get() != session_at_start
                    {
                        return;
                    }
                    let state = match result {
                        Ok(value) => DetailState {
                            issue_id: Some(value.core.issue.id.clone()),
                            detail: Some(value),
                            complete: true,
                            loading: false,
                            error: None,
                        },
                        Err(_) => DetailState {
                            issue_id: None,
                            detail: None,
                            complete: false,
                            loading: false,
                            error: Some("Jira could not find that issue.".to_owned()),
                        },
                    };
                    if let Some(issue_id) = exact_lookup_selected_issue(&state) {
                        selected.set(Some(issue_id));
                    }
                    detail.set(state.clone());
                    if let Some(issue_detail) = state.detail {
                        load_rich_images(
                            workspace,
                            issue_detail,
                            generation,
                            request_generation,
                            detail,
                            preview_images,
                            cancellation,
                            owner,
                            session_generation,
                            session_at_start,
                        );
                    }
                    lookup_state.set(String::new());
                })
            });
        })
        .child(text("Find key"))
}

fn search_field(query: Signal<String>) -> impl IntoElement {
    input()
        .test_id("issues-search")
        .placeholder("Search issues")
        .value(move || query.get())
        .label("Issue key or summary")
        .w_full()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(crate::layout::CONTROL_OUTLINE)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_change(move |value: &str| query.set(value.to_owned()))
}

fn cached_detail_for_issue(
    issue_id: &IssueId,
    cached: Signal<CachedWorkspace>,
    fixture_details: Signal<std::collections::HashMap<IssueId, IssueDetail>>,
) -> Option<IssueDetail> {
    fixture_details.get().get(issue_id).cloned().or_else(|| {
        cached
            .with_untracked(|snapshot| {
                snapshot
                    .issues
                    .iter()
                    .find(|issue| &issue.id == issue_id)
                    .cloned()
            })
            .map(|issue| {
                IssueDetail::new(
                    jira_domain::IssueDetailCore::new(issue, Vec::new()),
                    Vec::new(),
                )
            })
    })
}

fn initial_issue_detail_state(
    issue_id: IssueId,
    full_cache: Option<(IssueDetail, bool)>,
    local_snapshot: Option<IssueDetail>,
) -> (DetailState, bool) {
    let complete = full_cache.is_some();
    let fetch_required = !full_cache.as_ref().is_some_and(|(_, fresh)| *fresh);
    let detail = full_cache.map(|(detail, _)| detail).or(local_snapshot);
    (
        DetailState {
            issue_id: Some(issue_id),
            detail,
            complete,
            loading: fetch_required,
            error: None,
        },
        fetch_required,
    )
}

fn can_refresh_issue_detail(
    watch: Signal<WatchState>,
    transitions: Signal<TransitionState>,
    assignee: Signal<AssigneeState>,
    comment: Signal<CommentPostState>,
) -> bool {
    matches!(
        watch.get_untracked(),
        WatchState::Idle | WatchState::Ready { .. }
    ) && matches!(
        transitions.get_untracked(),
        TransitionState::Idle | TransitionState::Ready { .. }
    ) && matches!(
        assignee.get_untracked(),
        AssigneeState::Idle | AssigneeState::Choosing { .. }
    ) && matches!(comment.get_untracked(), CommentPostState::Idle)
}

fn failed_detail_read_state(previous: DetailState, issue_id: IssueId, denied: bool) -> DetailState {
    DetailState {
        issue_id: Some(issue_id),
        detail: if denied && previous.complete {
            None
        } else {
            previous.detail
        },
        complete: previous.complete && !denied,
        loading: false,
        error: Some(
            if denied {
                "Jira no longer allows access to this issue."
            } else {
                "Could not refresh issue details. Showing the last available issue data."
            }
            .to_owned(),
        ),
    }
}

fn status_button(
    label: &'static str,
    value: StatusFilter,
    state: Signal<StatusFilter>,
) -> impl IntoElement {
    let selected = state;
    button()
        .accessibility_label(format!("Filter issues: {label}"))
        .selected(move || selected.get().is_selected(value))
        .selected_style(|style| {
            style
                .bg(AdaptiveColor::rgb(0x1677D2, 0x0874D6))
                .text_color(AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF))
        })
        .px_3()
        .py_1()
        .rounded(px(6.0))
        .border_1()
        .border_color(move || {
            if selected.get().is_selected(value) {
                nsh_base::theme().primary
            } else {
                AdaptiveColor::rgb(0xC9D1DD, 0x526071)
            }
        })
        .bg(move || {
            if state.get().is_selected(value) {
                AdaptiveColor::rgb(0x1677D2, 0x0874D6)
            } else {
                AdaptiveColor::rgb(0xF7F9FC, 0x171F2B)
            }
        })
        .text_color(move || {
            if state.get().is_selected(value) {
                AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF)
            } else {
                nsh_base::theme().muted_foreground
            }
        })
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move || state.set(state.get().toggle(value)))
        .child(text(label))
}

#[allow(clippy::too_many_arguments)]
fn open_issue_detail(
    issue_id: IssueId,
    selected: Signal<Option<IssueId>>,
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    owner: Owner,
    session_generation: Signal<u64>,
    request_generation: Signal<u64>,
    request_cancellation: Signal<Option<CancellationToken>>,
    cached: Signal<CachedWorkspace>,
    fixture_details: Signal<std::collections::HashMap<IssueId, IssueDetail>>,
    compact_detail_visible: Signal<bool>,
    watch_state: Signal<WatchState>,
    transition_state: Signal<TransitionState>,
    assignee_state: Signal<AssigneeState>,
    comment_state: Signal<CommentPostState>,
    preview_images: Signal<Vec<(String, ImageSrc)>>,
) {
    if let Some(previous) = request_cancellation.get() {
        previous.cancel();
    }
    let cancellation = CancellationToken::new();
    request_cancellation.set(Some(cancellation.clone()));
    let generation = request_generation.get().wrapping_add(1);
    request_generation.set(generation);
    let session_at_start = session_generation.get();
    watch_state.set(WatchState::Idle);
    transition_state.set(TransitionState::Idle);
    assignee_state.set(AssigneeState::Idle);
    comment_state.set(CommentPostState::Idle);
    preview_images.set(Vec::new());
    selected.set(Some(issue_id.clone()));
    compact_detail_visible.set(true);
    let Some(workspace) = workspace.get() else {
        detail.set(
            match cached_detail_for_issue(&issue_id, cached, fixture_details) {
                Some(issue_detail) => DetailState {
                    issue_id: Some(issue_id.clone()),
                    detail: Some(issue_detail),
                    complete: fixture_details.get().contains_key(&issue_id),
                    loading: false,
                    error: None,
                },
                None => DetailState {
                    issue_id: Some(issue_id),
                    detail: None,
                    complete: false,
                    loading: false,
                    error: Some(
                        "No local detail is cached. Connect to Jira to load this issue.".to_owned(),
                    ),
                },
            },
        );
        return;
    };
    let full_cached = workspace.cached_issue_detail(&IssueLocator::Id(issue_id.clone()));
    let local_snapshot = full_cached
        .is_none()
        .then(|| cached_detail_for_issue(&issue_id, cached, fixture_details))
        .flatten();
    let (initial_state, fetch_required) =
        initial_issue_detail_state(issue_id.clone(), full_cached, local_snapshot);
    let complete = initial_state.complete;
    let initial_detail = initial_state.detail.clone();
    let pending_state = initial_state.clone();
    detail.set(initial_state);
    if complete && let Some(value) = initial_detail {
        load_rich_images(
            workspace.clone(),
            value,
            generation,
            request_generation,
            detail,
            preview_images,
            cancellation.clone(),
            owner,
            session_generation,
            session_at_start,
        );
    }
    if !fetch_required {
        return;
    }
    owner.run(|| {
        spawn(async move {
            let result = workspace
                .fetch_issue_detail(IssueLocator::Id(issue_id.clone()), &cancellation)
                .await;
            if !owner.is_live() {
                return;
            }
            if request_generation.get() != generation
                || session_generation.get() != session_at_start
                || detail.get() != pending_state
            {
                return;
            }
            if !can_refresh_issue_detail(
                watch_state,
                transition_state,
                assignee_state,
                comment_state,
            ) {
                detail.set(DetailState {
                    loading: false,
                    ..pending_state
                });
                return;
            }
            match result {
                Ok(value) => {
                    let preview_detail = value.clone();
                    let cached_issue = preview_detail.core.issue.clone();
                    let _ = workspace.cache_detail_issue(&cached_issue).await;
                    if !owner.is_live() {
                        return;
                    }
                    if request_generation.get() != generation
                        || session_generation.get() != session_at_start
                        || detail.get() != pending_state
                    {
                        return;
                    }
                    if !can_refresh_issue_detail(
                        watch_state,
                        transition_state,
                        assignee_state,
                        comment_state,
                    ) {
                        detail.set(DetailState {
                            loading: false,
                            ..pending_state
                        });
                        return;
                    }
                    detail.set(DetailState {
                        issue_id: Some(issue_id.clone()),
                        detail: Some(value),
                        complete: true,
                        loading: false,
                        error: None,
                    });
                    if !complete {
                        load_rich_images(
                            workspace.clone(),
                            preview_detail,
                            generation,
                            request_generation,
                            detail,
                            preview_images,
                            cancellation.clone(),
                            owner,
                            session_generation,
                            session_at_start,
                        );
                    }
                }
                Err(error) => {
                    let auth_or_missing = matches!(
                        error.kind(),
                        jira_application::ErrorKind::NotFound
                            | jira_application::ErrorKind::Authorization
                            | jira_application::ErrorKind::Authentication
                    );
                    detail.set(failed_detail_read_state(
                        pending_state,
                        issue_id,
                        auth_or_missing,
                    ));
                }
            }
        })
    });
}

#[allow(clippy::too_many_arguments)]
fn load_rich_images(
    workspace: Arc<LiveWorkspace>,
    detail: IssueDetail,
    generation: u64,
    current_generation: Signal<u64>,
    selected_detail: Signal<DetailState>,
    images: Signal<Vec<(String, ImageSrc)>>,
    cancellation: CancellationToken,
    owner: Owner,
    session_generation: Signal<u64>,
    session_at_start: u64,
) {
    use crate::diagnostics::{
        DiagnosticErrorKind, DiagnosticFlow, ImageFetchResult, ImageStateReason,
    };
    let diagnostics = crate::diagnostics::DiagnosticsSink::process_environment();
    let load_token = diagnostics.begin_image_load();
    let flow = DiagnosticFlow::SelectedDetail;
    let docs = std::iter::once(detail.core.issue.rich_description.as_ref())
        .chain(
            detail
                .comments
                .iter()
                .map(|comment| comment.rich_body.as_ref()),
        )
        .flatten()
        .collect::<Vec<_>>();
    let requests = rich_content::image_ids(&docs);
    let requested_ids = requests
        .iter()
        .map(|(attachment_id, ..)| attachment_id.clone())
        .collect::<std::collections::HashSet<_>>();
    let current_detail = selected_detail.get_untracked();
    let current_detail_ids = current_detail
        .detail
        .as_ref()
        .map(issue_image_ids)
        .unwrap_or_default();
    if current_detail_ids != requested_ids {
        return;
    }
    let current_images = images.get_untracked();
    let filtered_images = current_images
        .iter()
        .filter(|(attachment_id, _)| requested_ids.contains(attachment_id))
        .cloned()
        .collect::<Vec<_>>();
    if filtered_images.len() != current_images.len() {
        images.set(filtered_images.clone());
    }
    if requests.is_empty() {
        images.set(Vec::new());
        return;
    }
    let current_preview_ids = filtered_images
        .into_iter()
        .map(|(attachment_id, _)| attachment_id)
        .collect::<std::collections::HashSet<_>>();
    if requested_ids.is_subset(&current_preview_ids) {
        return;
    }
    owner.run(|| {
        spawn(async move {
            let mut resident_bytes = 0_usize;
            let mut resolved = Vec::new();
            for (candidate_index, (attachment_id, _filename, _alt_text, mime_type, source)) in
                requests.into_iter().enumerate()
            {
                if cancellation.is_cancelled() || session_generation.get() != session_at_start {
                    return;
                }
                let candidate_ordinal = candidate_index + 1;
                diagnostics.image_fetch_started(flow, load_token, candidate_ordinal, 0, source);
                let request = jira_application::AttachmentImageRequest {
                    site_id: workspace.site_id().clone(),
                    issue_id: detail.core.issue.id.clone(),
                    attachment_id: attachment_id.clone(),
                    width: media::inline_image_width(),
                    height: media::inline_image_height(),
                    max_bytes: media::inline_image_max_bytes(),
                };
                let cached_result = workspace
                    .cached_attachment_image(request.clone(), &cancellation)
                    .await;
                let image_result = match cached_result {
                    Ok(Some(image)) => Ok(image),
                    Ok(None) => {
                        workspace
                            .fetch_attachment_image(request, &cancellation)
                            .await
                    }
                    Err(cache_error)
                        if cache_error.kind() == jira_application::ErrorKind::Cancelled =>
                    {
                        Err(cache_error)
                    }
                    Err(cache_error) => {
                        if let Some(read_diagnostic) = cache_error.attachment_diagnostic() {
                            diagnostics.attachment_read_diagnostic(
                                flow,
                                load_token,
                                candidate_ordinal,
                                0,
                                source,
                                read_diagnostic,
                            );
                        }
                        workspace
                            .fetch_attachment_image(request, &cancellation)
                            .await
                    }
                };
                let image = match image_result {
                    Ok(image) => image,
                    Err(error) => {
                        if let Some(read_diagnostic) = error.attachment_diagnostic() {
                            diagnostics.attachment_read_diagnostic(
                                flow,
                                load_token,
                                candidate_ordinal,
                                0,
                                source,
                                read_diagnostic,
                            );
                        }
                        diagnostics.image_fetch_result(
                            flow,
                            load_token,
                            candidate_ordinal,
                            0,
                            source,
                            ImageFetchResult::Failed(DiagnosticErrorKind::from(error.kind())),
                        );
                        diagnostics.image_state(
                            flow,
                            load_token,
                            candidate_ordinal,
                            0,
                            source,
                            if error.kind() == jira_application::ErrorKind::Cancelled {
                                ImageStateReason::Cancelled
                            } else {
                                ImageStateReason::Failed
                            },
                        );
                        continue;
                    }
                };
                let (response_mime, signature, diagnostic_preflight, accepted) =
                    media::image_diagnostic(
                        &mime_type,
                        &image.mime_type,
                        &image.bytes,
                        resident_bytes,
                    );
                diagnostics.image_response(
                    flow,
                    load_token,
                    candidate_ordinal,
                    0,
                    source,
                    response_mime,
                    signature,
                    image.bytes.len(),
                    diagnostic_preflight,
                );
                if !accepted {
                    diagnostics.image_fetch_result(
                        flow,
                        load_token,
                        candidate_ordinal,
                        0,
                        source,
                        ImageFetchResult::Failed(DiagnosticErrorKind::InvalidInput),
                    );
                    diagnostics.image_state(
                        flow,
                        load_token,
                        candidate_ordinal,
                        0,
                        source,
                        ImageStateReason::Unsupported,
                    );
                    continue;
                }
                let Some((width, height, rgba)) =
                    media::safe_image_pixels(&mime_type, &image.mime_type, &image.bytes)
                else {
                    diagnostics.image_fetch_result(
                        flow,
                        load_token,
                        candidate_ordinal,
                        0,
                        source,
                        ImageFetchResult::Failed(DiagnosticErrorKind::InvalidInput),
                    );
                    diagnostics.image_state(
                        flow,
                        load_token,
                        candidate_ordinal,
                        0,
                        source,
                        ImageStateReason::Failed,
                    );
                    diagnostics.gpui_decode_fallback(
                        flow,
                        load_token,
                        candidate_ordinal,
                        0,
                        source,
                        crate::diagnostics::DecodeFallbackReason::DecodeFailed,
                    );
                    continue;
                };
                resident_bytes = resident_bytes.saturating_add(image.bytes.len());
                resolved.push((attachment_id, ImageSrc::rgba(width, height, rgba)));
                diagnostics.image_fetch_result(
                    flow,
                    load_token,
                    candidate_ordinal,
                    0,
                    source,
                    ImageFetchResult::Succeeded,
                );
                diagnostics.image_state(
                    flow,
                    load_token,
                    candidate_ordinal,
                    0,
                    source,
                    ImageStateReason::Ready,
                );
            }
            if owner.is_live()
                && session_generation.get() == session_at_start
                && current_generation.get() == generation
                && selected_detail.get().issue_id.as_ref() == Some(&detail.core.issue.id)
                && selected_detail
                    .get()
                    .detail
                    .as_ref()
                    .is_some_and(|current| issue_image_ids(current) == requested_ids)
            {
                images.set(resolved);
            }
        })
    });
}

fn issue_image_ids(detail: &IssueDetail) -> std::collections::HashSet<String> {
    let docs = std::iter::once(detail.core.issue.rich_description.as_ref())
        .chain(
            detail
                .comments
                .iter()
                .map(|comment| comment.rich_body.as_ref()),
        )
        .flatten()
        .collect::<Vec<_>>();
    rich_content::image_ids(&docs)
        .into_iter()
        .map(|(attachment_id, ..)| attachment_id)
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn issue_row(
    issue: Issue,
    selected: Signal<Option<IssueId>>,
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    users: Signal<Vec<User>>,
    screen_owner: Owner,
    session_generation: Signal<u64>,
    request_generation: Signal<u64>,
    request_cancellation: Signal<Option<CancellationToken>>,
    watch_state: Signal<WatchState>,
    transition_state: Signal<TransitionState>,
    assignee_state: Signal<AssigneeState>,
    comment_state: Signal<CommentPostState>,
    handoff: Signal<Option<IssueId>>,
    preview_images: Signal<Vec<(String, ImageSrc)>>,
    cached: Signal<CachedWorkspace>,
    fixture_details: Signal<std::collections::HashMap<IssueId, IssueDetail>>,
    compact_detail_visible: Signal<bool>,
) -> impl IntoElement {
    let issue_id = issue.id.clone();
    let issue_key = issue.key.to_string();
    let summary = issue.summary.clone();
    let status = issue.status.name.clone();
    let status_category = issue.status.category.clone().unwrap_or_default();
    let view_model = crate::presentation::IssueViewModel::from_domain(&issue, &users.get());
    let priority = view_model.priority.clone();
    let assignee = view_model.assignee.clone();
    let updated = view_model.updated.clone();
    let style_issue_id = issue_id.clone();
    let selected_for_semantics = selected;
    let selected_for_fill = selected;
    let selected_for_background = selected;
    let style_fill_id = style_issue_id.clone();
    let style_background_id = style_issue_id.clone();
    let style_issue_type_id = style_issue_id.clone();
    let style_assignee_id = style_issue_id.clone();
    let style_priority_id = style_issue_id.clone();
    let style_updated_id = style_issue_id.clone();
    button()
        .accessibility_label(format!("Open {issue_key}: {summary}"))
        .selected(move || selected_for_semantics.get().as_ref() == Some(&style_issue_id))
        .selected_style(|style| {
            style
                .bg(AdaptiveColor::rgb(0xE7F1FC, 0x17263B))
                .text_color(nsh_base::theme().foreground)
        })
        .w_full()
        .items_start()
        .pl_0()
        .pr_2()
        .py_3()
        .border_b_1()
        .border_color(move || nsh_base::theme().border)
        .border_l(px(4.0))
        .border_l_color(move || {
            if selected_for_fill.get().as_ref() == Some(&style_fill_id) {
                AdaptiveColor::rgb(0x1677D2, 0x42A5F5)
            } else {
                nsh_base::theme().background
            }
        })
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .bg(move || {
            if selected_for_background.get().as_ref() == Some(&style_background_id) {
                AdaptiveColor::rgb(0xE7F1FC, 0x17263B)
            } else {
                AdaptiveColor::rgb(0xF7F9FC, 0x131923)
            }
        })
        .text_color(move || nsh_base::theme().foreground)
        .on_press(move || {
            handoff.set(Some(issue_id.clone()));
            open_issue_detail(
                issue_id.clone(),
                selected,
                detail,
                workspace,
                screen_owner,
                session_generation,
                request_generation,
                request_cancellation,
                cached,
                fixture_details,
                compact_detail_visible,
                watch_state,
                transition_state,
                assignee_state,
                comment_state,
                preview_images,
            );
        })
        .child(
            view()
                .flex_col()
                .items_start()
                .flex_1()
                .w_full()
                .min_w(px(0.0))
                .gap_1()
                .pl_3()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .w_full()
                        .items_start()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap_2()
                                .child(
                                    text(issue_key)
                                        .text_color(move || AdaptiveColor::rgb(0x155A9C, 0x8DBEF0))
                                        .font_weight(FontWeight(700)),
                                )
                                .child(
                                    text(view_model.issue_type.clone())
                                        .min_w(px(0.0))
                                        .text_size(px(13.0))
                                        .text_color(move || {
                                            if selected_for_semantics.get().as_ref()
                                                == Some(&style_issue_type_id)
                                            {
                                                AdaptiveColor::rgb(0x536075, 0x8B96A8)
                                            } else {
                                                nsh_base::theme().muted_foreground
                                            }
                                        }),
                                ),
                        )
                        .child(status_badge(
                            status,
                            status_category.as_str(),
                            "issue-status-badge",
                        )),
                )
                .child(
                    text(summary)
                        .w_full()
                        .text_size(px(17.0))
                        .font_weight(FontWeight(600)),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(text(assignee).text_size(px(13.0)).text_color(move || {
                            if selected_for_semantics.get().as_ref() == Some(&style_assignee_id) {
                                AdaptiveColor::rgb(0x536075, 0x8B96A8)
                            } else {
                                nsh_base::theme().muted_foreground
                            }
                        }))
                        .child(text(priority).text_size(px(13.0)).text_color(move || {
                            if selected_for_semantics.get().as_ref() == Some(&style_priority_id) {
                                AdaptiveColor::rgb(0x536075, 0x8B96A8)
                            } else {
                                nsh_base::theme().muted_foreground
                            }
                        }))
                        .child(text(updated).text_size(px(13.0)).text_color(move || {
                            if selected_for_semantics.get().as_ref() == Some(&style_updated_id) {
                                AdaptiveColor::rgb(0x536075, 0x8B96A8)
                            } else {
                                nsh_base::theme().muted_foreground
                            }
                        })),
                ),
        )
}

fn status_colors(status: &str, category: &str) -> (AdaptiveColor, AdaptiveColor) {
    if status.eq_ignore_ascii_case("in review") {
        (
            AdaptiveColor::rgb(0xE9E0FF, 0x43309A),
            AdaptiveColor::rgb(0x5734B8, 0xE7DDFF),
        )
    } else if category.eq_ignore_ascii_case("done") || status.eq_ignore_ascii_case("done") {
        (
            AdaptiveColor::rgb(0xD8F3E8, 0x075B4B),
            AdaptiveColor::rgb(0x176748, 0xC8F7E3),
        )
    } else if category.trim().eq_ignore_ascii_case("indeterminate")
        || category.trim().eq_ignore_ascii_case("in progress")
        || status.eq_ignore_ascii_case("in progress")
    {
        (
            AdaptiveColor::rgb(0xDCEBFA, 0x0756A8),
            AdaptiveColor::rgb(0x155A9C, 0xFFFFFF),
        )
    } else {
        (
            AdaptiveColor::rgb(0xE4EAF2, 0x293548),
            AdaptiveColor::rgb(0x425168, 0xE2E8F1),
        )
    }
}

pub(crate) fn status_badge(
    status: impl Into<SharedString>,
    category: &str,
    test_id: &'static str,
) -> AnyElement {
    let status = status.into();
    let (background, foreground) = status_colors(status.as_ref(), category);
    text(status)
        .test_id(test_id)
        .flex_shrink_0()
        .max_w(relative(1.0))
        .px_2()
        .py_1()
        .rounded(px(6.0))
        .bg(move || background)
        .text_size(px(11.0))
        .font_weight(FontWeight(600))
        .text_color(move || foreground)
        .into_element()
}

fn linked_issue_section(
    issue: &Issue,
    actions: Signal<crate::workspace::WorkspaceActions>,
    window_width: Signal<f32>,
    list_pane_width: Signal<f32>,
    compact_mode: Memo<bool>,
    wide_detail_layout: Memo<bool>,
) -> AnyElement {
    if issue.parent.is_none() && issue.linked_issues.is_empty() {
        return view().into_element();
    }
    let section = view()
        .test_id("issue-detail-linked-issues")
        .role(AccessibilityRole::Group)
        .label("Linked issues")
        .flex_col()
        .gap_2()
        .child(
            text("Linked issues")
                .text_size(px(15.0))
                .font_weight(FontWeight(700)),
        );
    let mut rows = view()
        .flex_col()
        .rounded_md()
        .border_1()
        .border_color(move || AdaptiveColor::rgb(0xC9D1DD, 0x526071))
        .bg(AdaptiveColor::rgb(0xF7F9FC, 0x171F2B))
        .overflow_hidden();
    let detail_width = move || {
        if compact_mode.get() {
            (window_width.get() - 48.0).max(0.0)
        } else {
            (window_width.get()
                - crate::layout::clamp_split_width(list_pane_width.get(), window_width.get())
                - 49.0)
                .max(0.0)
        }
    };
    let key_column_width = move || {
        px(if wide_detail_layout.get() {
            88.0
        } else {
            (detail_width() * 0.18).clamp(55.0, 110.0)
        })
    };
    let relation_column_width = move || {
        px(if wide_detail_layout.get() {
            75.0
        } else {
            (detail_width() * 0.12).clamp(48.0, 72.0)
        })
    };
    if let Some(parent) = issue.parent.clone() {
        let target = parent.id.clone();
        let key = parent.key.to_string();
        let summary = parent.summary.unwrap_or_default();
        rows = rows.child(
            button()
                .accessibility_label(format!("Open parent issue {key}"))
                .w_full()
                .py_2()
                .px_3()
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .on_press(move || (actions.get().open_issue)(target.clone()))
                .child(
                    view()
                        .flex_row()
                        .gap_3()
                        .items_center()
                        .child(
                            text(key)
                                .w(key_column_width)
                                .font_weight(FontWeight(700))
                                .text_color(move || AdaptiveColor::rgb(0x155A9C, 0x8DBEF0)),
                        )
                        .child(
                            text("Parent")
                                .w(relation_column_width)
                                .text_size(px(11.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .child(text(summary).flex_1().min_w(px(0.0))),
                )
                .into_element(),
        );
    }
    for linked in issue.linked_issues.iter().cloned() {
        let target = linked.id.clone();
        let key = linked.key.to_string();
        let relationship = linked.relationship.clone();
        let summary = linked.summary.unwrap_or_default();
        rows = rows.child(
            button()
                .accessibility_label(format!("Open linked issue {key}"))
                .w_full()
                .py_2()
                .px_3()
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .on_press(move || (actions.get().open_issue)(target.clone()))
                .child(
                    view()
                        .flex_row()
                        .gap_3()
                        .items_center()
                        .child(
                            text(key)
                                .w(key_column_width)
                                .font_weight(FontWeight(700))
                                .text_color(move || AdaptiveColor::rgb(0x155A9C, 0x8DBEF0)),
                        )
                        .child(
                            text(relationship)
                                .w(relation_column_width)
                                .text_size(px(11.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
                        )
                        .child(text(summary).flex_1().min_w(px(0.0))),
                )
                .into_element(),
        );
    }
    section.child(rows).into_element()
}

fn issue_section_trigger(
    test_id: &'static str,
    label: &'static str,
    count: usize,
    expanded: Signal<bool>,
    full_width: bool,
    chevron_rotation: AnimatedValue,
) -> AnyElement {
    let trigger = view()
        .test_id(test_id)
        .role(AccessibilityRole::Button)
        .label(format!("{label}, {count}"))
        .focusable(true)
        .accessibility_state(move || nsh_core::AccessibilityState {
            expanded: Some(expanded.get()),
            ..nsh_core::AccessibilityState::default()
        })
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move |event: &PressEvent| {
            let open = !expanded.get();
            expanded.set(open);
            if event.clicks > 0 && !reduce_motion() {
                chevron_rotation.timing(
                    if open { 90.0 } else { 0.0 },
                    120.0,
                    crate::layout::UI_EASE_OUT,
                );
            } else {
                chevron_rotation.set(if open { 90.0 } else { 0.0 });
            }
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(text(format!("{label}  {count}")).font_weight(FontWeight(700)))
                .child(
                    view()
                        .w(px(12.0))
                        .h(px(16.0))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .accessibility_elements_hidden(true)
                        .child(
                            canvas(|| {
                                Painter::new()
                                    .line_width(1.5)
                                    .stroke_style_from_view(nsh_core::SvgPaint::CurrentColor)
                                    .begin_path()
                                    .move_to(5.0, 3.0)
                                    .line_to(9.0, 8.0)
                                    .line_to(5.0, 13.0)
                                    .stroke()
                            })
                            .w(px(12.0))
                            .h(px(16.0))
                            .bind_rotate(&chevron_rotation),
                        ),
                ),
        );
    let trigger = if full_width {
        trigger
            .w_full()
            .py_2()
            .border_t_1()
            .border_color(move || nsh_base::theme().border)
    } else {
        trigger
    };
    trigger.into_element()
}

fn issue_comment_options_toggle(open: Signal<bool>, progress: AnimatedValue) -> impl IntoElement {
    view()
        .test_id("issue-comment-options-toggle")
        .role(AccessibilityRole::Button)
        .label("Comment options")
        .focusable(true)
        .accessibility_state(move || nsh_core::AccessibilityState {
            expanded: Some(open.get()),
            ..nsh_core::AccessibilityState::default()
        })
        .w(px(32.0))
        .h(px(32.0))
        .mr_3()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move |event: &PressEvent| {
            let opening = !open.get();
            open.set(opening);
            if opening && event.clicks > 0 && !reduce_motion() {
                progress.set(0.0);
                progress.timing(1.0, 150.0, crate::layout::UI_EASE_OUT);
            } else {
                progress.set(1.0);
            }
        })
        .child(text("···"))
}

fn comment_options_row(
    label: &'static str,
    id: &'static str,
    enabled: bool,
    action: impl Fn() + 'static,
) -> AnyElement {
    button()
        .test_id(id)
        .accessibility_label(label)
        .disabled(!enabled)
        .w_full()
        .min_h(px(36.0))
        .px_3()
        .py_2()
        .rounded_md()
        .items_start()
        .justify_center()
        .text_color(move || {
            if enabled {
                nsh_base::theme().foreground
            } else {
                nsh_base::theme().muted_foreground
            }
        })
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-60",
        )
        .child(text(label))
        .on_press(move |_: &()| action())
        .into_element()
}

fn comment_options_menu(
    opacity: &impl Animated,
    scale: &impl Animated,
    view_label: &'static str,
    write_enabled: bool,
    view_action: impl Fn() + 'static,
    write_action: impl Fn() + 'static,
) -> AnyElement {
    view()
        .test_id("issue-comment-options-menu")
        .role(AccessibilityRole::Menu)
        .flex_col()
        .items_stretch()
        .self_end()
        .gap_1()
        .w(px(208.0))
        .max_w(relative(1.0))
        .p_1()
        .mr_3()
        .rounded_md()
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .bg(move || nsh_base::theme().background)
        .shadow_lg()
        .origin_top_right()
        .bind_opacity(opacity)
        .bind_scale(scale)
        .child(comment_options_row(
            view_label,
            "issue-comment-view",
            true,
            view_action,
        ))
        .child(comment_options_row(
            "Write comment",
            "issue-comment-write",
            write_enabled,
            write_action,
        ))
        .into_element()
}

#[allow(clippy::too_many_arguments)]
fn detail_panel(
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    owner: Owner,
    comment_text: Signal<String>,
    comment_text_issue: Signal<Option<IssueId>>,
    comment_state: Signal<CommentPostState>,
    comment_message: Signal<String>,
    comments_open: Signal<bool>,
    comment_options_open: Signal<bool>,
    comment_composer_open: Signal<bool>,
    attachments_open: Signal<bool>,
    download_busy: Signal<bool>,
    download_message: Signal<String>,
    watch_state: Signal<WatchState>,
    authenticated_user: Signal<Option<jira_domain::User>>,
    transitions: Signal<TransitionState>,
    assignee: Signal<AssigneeState>,
    assignee_query: Signal<String>,
    request_generation: Signal<u64>,
    preview_images: Signal<Vec<(String, ImageSrc)>>,
    actions: Signal<crate::workspace::WorkspaceActions>,
    selected: Signal<Option<IssueId>>,
    request_cancellation: Signal<Option<CancellationToken>>,
    compact_mode: Memo<bool>,
    compact_detail_visible: Signal<bool>,
    session_generation: Signal<u64>,
    users: Signal<Vec<User>>,
    window_width: Signal<f32>,
    list_pane_width: Signal<f32>,
) -> impl IntoElement {
    // These values outlive issue-detail rerenders so a pointer toggle retargets
    // from the current angle instead of rebuilding at the settled endpoint.
    let comments_chevron_rotation = animated_value(if comments_open.get_untracked() {
        90.0
    } else {
        0.0
    });
    let attachments_chevron_rotation = animated_value(if attachments_open.get_untracked() {
        90.0
    } else {
        0.0
    });
    let menu_progress = animated_value(1.0);
    let menu_opacity = menu_progress.interpolate(&[0.0, 1.0], &[0.85, 1.0]);
    let menu_scale = menu_progress.interpolate(&[0.0, 1.0], &[0.97, 1.0]);
    effect(move || {
        let reduce = reduce_motion();
        if reduce {
            comments_chevron_rotation.set(if comments_open.get() { 90.0 } else { 0.0 });
            attachments_chevron_rotation.set(if attachments_open.get() { 90.0 } else { 0.0 });
        }
        if reduce || !comment_options_open.get() {
            menu_progress.set(1.0);
        }
    });
    view().flex_col().flex_1().min_h(px(0.0)).gap_0().pl_8().pr_4().pt_4()
        .child(dynamic(move || {
            if !compact_mode.get() || !compact_detail_visible.get() { return view().into_element(); }
            view()
                .mb_3()
                .child(crate::layout::compact_back_button(
                    "Back to issues",
                    "Back to issue list",
                    "issues-detail-back",
                    move || {
                        if let Some(cancel) = request_cancellation.get() {
                            cancel.cancel();
                        }
                        request_generation.update(|value| *value = value.wrapping_add(1));
                        selected.set(None);
                        compact_detail_visible.set(false);
                        detail.set(DetailState {
                            issue_id: None,
                            detail: None,
                            complete: false,
                            loading: false,
                            error: None,
                        });
                    },
                ))
                .into_element()
        }))
        .child(scroll().bounces(|| !reduce_motion()).flex_1().child(dynamic(move || {
        let state = detail.get();
        let Some(issue_detail) = state.detail else {
            if state.loading {
                return text("Loading Jira issue details…").into_element();
            }
            if let Some(error) = state.error {
                if let Some(issue_id) = state.issue_id
                    && workspace
                        .get()
                        .is_some_and(|workspace| workspace.issue_write_requires_refresh(&issue_id))
                {
                    let start_transition = transitions;
                    let start_assignee = assignee;
                    let finish_transition = transitions;
                    let finish_assignee = assignee;
                    let start_id = issue_id.clone();
                    let finish_id = issue_id.clone();
                    return view()
                        .flex_col()
                        .gap_2()
                        .child(text(error))
                        .child(issue_refresh_button(
                            IssueRecoveryContext {
                                detail,
                                workspace,
                                owner,
                                request_generation,
                            },
                            issue_id,
                            "Refresh issue before another status or assignee change",
                            move || {
                                start_transition.set(TransitionState::Loading {
                                    issue_id: start_id.clone(),
                                });
                                start_assignee.set(AssigneeState::Loading {
                                    issue_id: start_id.clone(),
                                });
                            },
                            move |recovered| {
                                let mut transition = finish_transition.get();
                                if finish_transition_recovery(
                                    &mut transition,
                                    &finish_id,
                                    recovered,
                                ) {
                                    finish_transition.set(transition);
                                }
                                let mut assignee = finish_assignee.get();
                                if finish_assignee_recovery(&mut assignee, &finish_id, recovered) {
                                    finish_assignee.set(assignee);
                                }
                            },
                        ))
                        .into_element();
                }
                return text(error).into_element();
            }
            return text("Select an issue or find an exact Jira key.").into_element();
        };
        let issue = issue_detail.core.issue.clone();
        let issue_view = crate::presentation::IssueViewModel::from_domain(&issue, &users.get());
        let detail_view = crate::presentation::IssueDetailViewModel::from_domain(&issue_detail, &users.get());
        let markdown = issue.rich_description.as_ref().and_then(rich_content::legacy_markdown_source);
        let issue_key_for_breadcrumb = issue.key.to_string();
        let status_category = issue.status.category.clone().unwrap_or_else(|| "Uncategorized".to_owned());
        let show_distinct_category = !status_category.eq_ignore_ascii_case(&issue.status.name);
        let property_rows = [
            ("Assignee", issue_view.assignee.clone()),
            ("Reporter", issue_view.reporter.clone()),
            ("Created", issue_view.created.clone()),
            ("Updated", issue_view.updated.clone()),
            ("Due date", issue_view.due_date.clone()),
        ];
        let detail_width = move || {
            if compact_mode.get() {
                (window_width.get() - 48.0).max(0.0)
            } else {
                (window_width.get()
                    - crate::layout::clamp_split_width(list_pane_width.get(), window_width.get())
                    - 49.0)
                    .max(0.0)
            }
        };
        let wide_detail_layout = computed(move || detail_width() >= 1_034.0);
        let property_label_width = move || {
            let width = if wide_detail_layout.get() {
                360.0
            } else {
                detail_width()
            };
            px((width * 0.315).clamp(85.0, 190.0))
        };
        let issue_labels = issue.labels.clone();
        let property_table = move || view()
            .flex_col()
            .rounded_md()
            .border_1()
            .border_color(move || nsh_base::theme().border)
            .overflow_hidden()
            .child(view().flex_col().children(
                property_rows
                    .iter()
                    .enumerate()
                    .map(|(index, (name, value))| {
                        view()
                            .flex_row()
                            .gap_3()
                            .items_stretch()
                            .py_1()
                            .child(
                                text(*name)
                                    .w(property_label_width)
                                    .flex_shrink_0()
                                    .px_3()
                                    .text_size(px(13.0))
                                    .text_color(move || nsh_base::theme().muted_foreground)
                                    .border_r_1()
                                    .border_color(move || nsh_base::theme().border),
                            )
                            .child(text(value.clone()).flex_1().min_w(px(0.0)).px_3().text_size(px(13.0)))
                            .border_b_1()
                            .border_color(move || {
                                if index < 4 {
                                    nsh_base::theme().border
                                } else {
                                    AdaptiveColor::TRANSPARENT
                                }
                            })
                    }),
            ))
            .child(
                view()
                    .flex_row()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .border_t_1()
                    .border_color(move || nsh_base::theme().border)
                    .child(
                        text("Labels")
                            .w(property_label_width)
                            .flex_shrink_0()
                            .px_3()
                            .text_size(px(13.0))
                            .text_color(move || nsh_base::theme().muted_foreground)
                            .border_r_1()
                            .border_color(move || nsh_base::theme().border),
                    )
                    .children(issue_labels.iter().map(|label| {
                        view()
                            .px_2()
                            .py_1()
                            .rounded(px(10.0))
                            .bg(move || nsh_base::theme().muted)
                            .child(text(label.clone()).text_size(px(11.0)))
                    })),
            );
        let action_controls = if state.complete {
            view()
            .test_id("issue-detail-actions")
            .role(AccessibilityRole::Group)
            .label("Issue actions")
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .mt_2()
            .child(transition_control(detail, workspace, owner, transitions, request_generation))
            .child(assignee_control(detail, workspace, owner, assignee, assignee_query, request_generation))
            .child(watch_control(detail, workspace, owner, watch_state, authenticated_user, request_generation))
            .into_element()
        } else {
            view().into_element()
        };
        let image_docs = std::iter::once(issue.rich_description.as_ref())
            .chain(detail_view.comments.iter().map(|comment| comment.rich_body.as_ref()))
            .flatten()
            .collect::<Vec<_>>();
        let image_labels = rich_content::image_ids(&image_docs)
            .into_iter()
            .map(|(id, filename, alt_text, _, _)| {
                let label = alt_text
                    .as_deref()
                    .map(str::trim)
                    .filter(|alt| !alt.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        let filename = filename.trim();
                        if filename.is_empty() {
                            format!("Jira image {id}")
                        } else {
                            filename.to_owned()
                        }
                    });
                (id, label)
            })
            .collect();
        let rich_description = issue.rich_description.clone();
        let fallback_description = issue.description_text.clone();
        let description_section = move || {
            let body = if let Some(source) = markdown.clone() {
                rich_content::render_legacy_markdown(source, workspace).into_element()
            } else if let Some(document) = rich_description.as_ref() {
                rich_content::render_document(document, preview_images).into_element()
            } else {
                text(rich_content::document_text(None, fallback_description.as_deref())).into_element()
            };
            view()
                .test_id("issue-detail-description")
                .role(AccessibilityRole::Group)
                .label("Description")
                .flex_col()
                .min_w(px(0.0))
                .gap_2()
                .child(text("Description").text_size(px(16.0)).font_weight(FontWeight(700)))
                .child(body)
        };
        let details_section = move || {
            view()
                .test_id("issue-detail-properties")
                .role(AccessibilityRole::Group)
                .label("Issue details")
                .flex_col()
                .min_w(px(0.0))
                .gap_2()
                .child(text("Details").text_size(px(15.0)).font_weight(FontWeight(700)))
                .child(property_table())
                .into_element()
        };
        let section_issue = issue.clone();
        let issue_sections = dynamic(move || {
            if wide_detail_layout.get() {
                view()
                    .test_id("issue-detail-content-columns")
                    .flex_row()
                    .items_start()
                    .gap_6()
                    .child(view().test_id("issue-detail-description-column").flex_1().min_w(px(0.0)).child(description_section()))
                    .child(
                        view()
                            .test_id("issue-detail-metadata-column")
                            .w(px(360.0))
                            .flex_shrink_0()
                            .flex_col()
                            .gap_4()
                            .child(details_section())
                            .child(linked_issue_section(
                                &section_issue,
                                actions,
                                window_width,
                                list_pane_width,
                                compact_mode,
                                wide_detail_layout,
                            )),
                    )
                    .into_element()
            } else {
                view()
                    .test_id("issue-detail-content-stacked")
                    .flex_col()
                    .gap_4()
                    .child(view().test_id("issue-detail-description-column").child(description_section()))
                    .child(
                        view()
                            .test_id("issue-detail-metadata-column")
                            .flex_col()
                            .gap_4()
                            .child(details_section())
                            .child(linked_issue_section(
                                &section_issue,
                                actions,
                                window_width,
                                list_pane_width,
                                compact_mode,
                                wide_detail_layout,
                            )),
                    )
                    .into_element()
            }
        });
        let mut content = view()
            .flex_col()
            .gap_4()
            .child(view().flex_col().gap_1()
                .child(text(format!("{}  /  {}", issue.project.name, issue_key_for_breadcrumb)).text_size(px(12.0)).text_color(move || nsh_base::theme().muted_foreground))
                .child(text(issue.summary.clone()).test_id("issue-detail-heading").w_full().mt_1().text_size(px(28.0)).font_weight(FontWeight(700)))
                .child(view().flex_row().flex_wrap().items_center().gap_2().mt_1()
                    .child(status_badge(
                        issue.status.name.clone(),
                        status_category.as_str(),
                        "issue-detail-status-badge",
                    ))
                    .child(if show_distinct_category { text(status_category).text_size(px(11.0)).text_color(move || nsh_base::theme().muted_foreground).into_element() } else { view().into_element() })
                    .child(text(issue.issue_type.name.clone()).text_size(px(12.0)).text_color(move || nsh_base::theme().muted_foreground))
                    .child(text(issue_view.priority.clone()).text_size(px(12.0)).text_color(move || nsh_base::theme().muted_foreground)))
                .child(action_controls))
            .child(issue_sections)
            .child(if state.complete { view().flex_row().items_center().justify_between().border_t_1().border_color(move || nsh_base::theme().border).pt_3()
                .child(issue_section_trigger(
                    "issue-comments-toggle",
                    "Comments",
                    issue_detail.comments.len(),
                    comments_open,
                    false,
                    comments_chevron_rotation,
                ))
                .child(issue_comment_options_toggle(
                    comment_options_open,
                    menu_progress,
                )).into_element() } else { view().into_element() })
            .child(dynamic(move || {
                if !comment_options_open.get() { return view().into_element(); }
                comment_options_menu(
                    &menu_opacity,
                    &menu_scale,
                    if comments_open.get() {
                        "Hide comments and attachments"
                    } else {
                        "View comments"
                    },
                    workspace.get().is_some(),
                    move || {
                        let open = !comments_open.get();
                        comments_open.set(open);
                        attachments_open.set(open);
                        comments_chevron_rotation.set(if open { 90.0 } else { 0.0 });
                        attachments_chevron_rotation.set(if open { 90.0 } else { 0.0 });
                        comment_options_open.set(false);
                    },
                    move || {
                        if workspace.get().is_none() {
                            return;
                        }
                        comments_open.set(true);
                        comments_chevron_rotation.set(90.0);
                        comment_composer_open.set(true);
                        comment_options_open.set(false);
                    },
                )
            }))
            .child(dynamic({
                let comments = detail_view.comments.clone();
                move || if state.complete && comments_open.get() {
                view().flex_col().gap_2().children(comments.iter().map(|comment| {
                    let body = comment.rich_body.as_ref().map(|doc| rich_content::render_document(doc, preview_images).into_element())
                        .unwrap_or_else(|| text(comment.body.clone()).into_element());
                    view().flex_col().gap_1().p_2().border_b_1().border_color(move || nsh_base::theme().border).child(view().flex_row().items_center().justify_between()
                        .child(text(comment.author.clone()).font_weight(FontWeight(600)))
                        .child(text(comment.created.clone()).text_size(px(11.0))))
                        .child(body)
                        .child(if let Some(updated) = comment.updated.as_ref() { text(format!("Edited {updated}")).text_size(px(10.0)).into_element() } else { view().into_element() })
                })).into_element()
            } else { view().into_element() }
            }))
            .child(if state.complete { issue_section_trigger(
                "issue-attachments-toggle",
                "Attachments",
                issue_detail.core.attachments.len(),
                attachments_open,
                true,
                attachments_chevron_rotation,
            ) } else { view().into_element() })
            .child(dynamic({
                let attachments = issue_detail.core.attachments.clone();
                let attachment_issue_id = issue.id.clone();
                move || if state.complete && attachments_open.get() { view().flex_col().gap_2().children(attachments.iter().cloned().map(|attachment| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(text(format!("{} · {} bytes", attachment.filename, attachment.size_bytes)).flex_1().min_w(px(0.0)))
                    .child(media::download_button(
                        owner,
                        workspace,
                        attachment_issue_id.clone(),
                        attachment,
                        download_message,
                        download_busy,
                    ))
            })).into_element() } else { view().into_element() }
            }))
            .child(text(move || download_message.get()));
        let target_id = issue.id.clone();
        let target_key = issue.key.to_string();
        if comment_text_issue.get().as_ref() != Some(&target_id) {
            comment_text.set(String::new());
            comment_text_issue.set(Some(target_id.clone()));
            comment_composer_open.set(false);
            comment_options_open.set(false);
        }
        let state_now = comment_state.get();
        if comments_open.get() && comment_composer_open.get() {
        content = match state_now {
            CommentPostState::Confirming { issue_id, issue_key, body, .. } if issue_id == target_id => content
                .child(text(format!("Post this comment to {issue_key}? {} characters · {} bytes", body.chars().count(), body.len())))
                .child(button()
                    .accessibility_label("Confirm post comment")
                    .on_press(move || {
                        let current = comment_state.get();
                        let CommentPostState::Confirming { issue_id: confirmed_id, body, generation, session_generation: write_session_generation, .. } = current else { return; };
                        if confirmed_id != target_id || detail.get().issue_id != Some(confirmed_id.clone()) || request_generation.get() != generation || session_generation.get() != write_session_generation { return; }
                        // Consume confirmation before starting the task; duplicate activations cannot dispatch twice.
                        comment_state.set(CommentPostState::Posting { issue_id: confirmed_id.clone() });
                        let Some(workspace) = workspace.get() else {
                            comment_state.set(CommentPostState::Error { issue_id: confirmed_id, message: "Live Jira workspace is unavailable.".to_owned(), unknown: false });
                            return;
                        };
                        let current_session = session_generation;
                        Owner::detached().run(|| spawn(async move {
                            match workspace.create_comment(IssueLocator::Id(confirmed_id.clone()), body, &CancellationToken::new()).await {
                                Ok(_) => {
                                    if !owner.is_live() || request_generation.get() != generation || current_session.get() != write_session_generation {
                                        return;
                                    }
                                    let refreshed = workspace.fetch_issue_detail(IssueLocator::Id(confirmed_id.clone()), &CancellationToken::new()).await;
                                    if owner.is_live()
                                        && comment_completion_is_current(request_generation.get(), generation, current_session.get(), write_session_generation, selected.get().as_ref(), &confirmed_id)
                                        && detail.get().issue_id == Some(confirmed_id.clone()) {
                                        if let Ok(value) = refreshed {
                                            detail.set(DetailState { issue_id: Some(confirmed_id.clone()), detail: Some(value), complete: true, loading: false, error: None });
                                        }
                                        comment_text.set(String::new());
                                        comment_composer_open.set(false);
                                        comment_state.set(CommentPostState::Idle);
                                        comment_message.set("Comment posted.".to_owned());
                                    }
                                }
                                Err(error) => {
                                    let unknown = error.kind() == jira_application::ErrorKind::UnknownOutcome;
                                    if owner.is_live()
                                        && comment_completion_is_current(request_generation.get(), generation, current_session.get(), write_session_generation, selected.get().as_ref(), &confirmed_id) {
                                        comment_state.set(CommentPostState::Error {
                                            issue_id: confirmed_id,
                                            message: if unknown { "Jira's response was unclear. Refresh the issue before trying another comment.".to_owned() } else { "Jira could not post the comment.".to_owned() },
                                            unknown,
                                        });
                                    }
                                }
                            }
                        }));
                    })
                    .child(text("Post now")))
                .child(button().on_press(move || comment_state.set(CommentPostState::Idle)).child(text("Cancel"))),
            CommentPostState::Posting { issue_id } if issue_id == target_id => content.child(text("Posting comment…")),
            CommentPostState::Error { issue_id, message, unknown } if issue_id == target_id => {
                let mut error_view = view().flex_col().gap_2().child(text(message));
                if unknown {
                    error_view = error_view.child(button().accessibility_label("Refresh issue before comment retry").on_press(move || {
                        if detail.get().issue_id != Some(target_id.clone()) { return; }
                        let Some(workspace) = workspace.get() else { return; };
                        if let Some(previous) = request_cancellation.get() { previous.cancel(); }
                        let cancellation = CancellationToken::new();
                        request_cancellation.set(Some(cancellation.clone()));
                        let generation = request_generation.get().wrapping_add(1);
                        request_generation.set(generation);
                        let previous_detail = detail.get();
                        detail.set(DetailState { loading: true, error: None, ..previous_detail.clone() });
                        let task_issue_id = target_id.clone();
                        let task_previous_detail = previous_detail.clone();
                        let task_workspace = workspace.clone();
                        let task_cancellation = cancellation.clone();
                        owner.run(|| spawn(async move {
                            let refreshed = task_workspace.fetch_issue_detail(IssueLocator::Id(task_issue_id.clone()), &task_cancellation).await;
                            if !owner.is_live() || request_generation.get() != generation || detail.get().issue_id != Some(task_issue_id.clone()) { return; }
                            match refreshed {
                                Ok(value) => {
                                    detail.set(DetailState { issue_id: Some(task_issue_id), detail: Some(value), complete: true, loading: false, error: None });
                                    comment_text.set(String::new());
                                    comment_state.set(CommentPostState::Idle);
                                    comment_message.set("Issue refreshed. Review comments before drafting another comment.".to_owned());
                                }
                                Err(_) => {
                                    let (restored_detail, locked_comment) = failed_comment_recovery_refresh(task_previous_detail, task_issue_id);
                                    detail.set(restored_detail);
                                    comment_state.set(locked_comment);
                                }
                            }
                        }));
                    }).child(text("Refresh issue")));
                } else {
                    error_view = error_view.child(button().accessibility_label("Edit comment after failure").on_press(move || comment_state.set(CommentPostState::Idle)).child(text("Edit comment")));
                }
                content.child(error_view)
            }
            _ => content
                .child(text("Add comment").font_weight(FontWeight(700)))
                .child(input()
                    .label("Comment text")
                    .placeholder("Write a Jira comment")
                    .multiline(true)
                    .value(move || comment_text.get())
                    .on_change(move |value: &str| {
                        comment_text.set(value.to_owned());
                        if matches!(comment_state.get(), CommentPostState::Error { unknown: false, .. }) {
                            comment_state.set(CommentPostState::Idle);
                        }
                    }))
                .child(button()
                    .accessibility_label("Post comment")
                    .on_press(move || {
                        if detail.get().issue_id != Some(target_id.clone()) { return; }
                        let body = comment_text.get().trim().to_owned();
                        let chars = body.chars().count();
                        if body.is_empty() || chars > MAX_COMMENT_CHARS || body.len() > MAX_COMMENT_BYTES {
                            comment_message.set("Enter a comment within Jira's length limits.".to_owned());
                            return;
                        }
                        comment_state.set(CommentPostState::Confirming { issue_id: target_id.clone(), issue_key: target_key.clone(), body, generation: request_generation.get(), session_generation: session_generation.get() });
                        comment_message.set(String::new());
                    })
                    .child(text("Review comment")))
                .child(text(move || comment_message.get())),
        };
        }
        content
            .child(rich_content::render_gallery(preview_images, image_labels))
            .child(if state.loading {
                text(if state.complete { "Refreshing issue details…" } else { "Loading comments and attachments…" })
                    .test_id("issue-detail-refresh-status")
                    .text_size(px(12.0))
                    .text_color(move || nsh_base::theme().muted_foreground)
                    .into_element()
            } else if let Some(error) = state.error.as_ref() {
                text(error.clone())
                    .test_id("issue-detail-refresh-status")
                    .text_size(px(12.0))
                    .text_color(move || nsh_base::theme().muted_foreground)
                    .into_element()
            } else { view().into_element() })
            .into_element()
    })))
}

#[cfg(test)]
mod comment_recovery_tests {
    use super::*;

    #[test]
    fn failed_uncertain_comment_refresh_restores_detail_and_keeps_retry_locked() {
        let issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture issue");
        let issue_id = issue.id.clone();
        let detail_snapshot = IssueDetail::new(
            jira_domain::IssueDetailCore::new(issue, Vec::new()),
            Vec::new(),
        );
        let previous = DetailState {
            issue_id: Some(issue_id.clone()),
            detail: Some(detail_snapshot.clone()),
            complete: true,
            loading: false,
            error: None,
        };

        let (restored, comment) = failed_comment_recovery_refresh(previous, issue_id.clone());

        assert_eq!(restored.issue_id, Some(issue_id.clone()));
        assert_eq!(restored.detail, Some(detail_snapshot));
        assert!(!restored.loading);
        assert!(restored.error.is_none());
        assert!(matches!(
            comment,
            CommentPostState::Error {
                issue_id: locked_id,
                unknown: true,
                ..
            } if locked_id == issue_id
        ));
    }

    #[test]
    fn comment_completion_rejects_stale_generation_even_after_same_issue_reselection() {
        let issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture issue");
        let issue_id = issue.id.clone();
        assert!(!comment_completion_is_current(
            8,
            7,
            3,
            3,
            Some(&issue_id),
            &issue_id
        ));
        assert!(comment_completion_is_current(
            8,
            8,
            3,
            3,
            Some(&issue_id),
            &issue_id
        ));
        let lookup_state = DetailState {
            issue_id: Some(issue_id.clone()),
            detail: Some(IssueDetail::new(
                jira_domain::IssueDetailCore::new(issue, Vec::new()),
                Vec::new(),
            )),
            complete: true,
            loading: false,
            error: None,
        };
        let selected_after_exact_lookup = exact_lookup_selected_issue(&lookup_state);
        assert_eq!(selected_after_exact_lookup, Some(issue_id.clone()));
        assert!(comment_completion_is_current(
            8,
            8,
            3,
            3,
            selected_after_exact_lookup.as_ref(),
            &issue_id
        ));
        assert!(!comment_completion_is_current(
            8,
            8,
            4,
            3,
            Some(&issue_id),
            &issue_id
        ));
    }

    #[test]
    fn issue_recovery_accepts_only_live_matching_issue_generation() {
        let issue_id = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture issue")
            .id;
        let other_id = crate::sample_data::sample_issues()
            .into_iter()
            .nth(1)
            .expect("second fixture issue")
            .id;

        assert!(issue_recovery_is_current(
            12,
            12,
            Some(&issue_id),
            &issue_id
        ));
        assert!(!issue_recovery_is_current(
            13,
            12,
            Some(&issue_id),
            &issue_id
        ));
        assert!(!issue_recovery_is_current(
            12,
            12,
            Some(&other_id),
            &issue_id
        ));
    }
}

#[cfg(all(test, feature = "ui-automation"))]
mod accessibility_fixture_tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    fn issue_layout_fixture(detail_width: f32, window_width: f32) -> impl IntoElement {
        use jira_domain::{
            RichBlock, RichInline, RichListItem, RichMark, RichTaskItem, RichTaskState,
        };

        let mut issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture issue exists");
        let paragraph = format!(
            "{} {} {}",
            "Long issue text should wrap cleanly beside the fixed details column while remaining readable across the full available pane.".repeat(4),
            "Marked runs retain their inline position and wrap together with surrounding ADF paragraph content.".repeat(3),
            "Additional description copy keeps the paragraph long enough to exercise native line wrapping.".repeat(3),
        );
        let list_text = "A long checklist item should wrap beneath its text rather than beneath the list marker. ".repeat(8);
        issue.rich_description = Some(jira_domain::RichTextDocument::new(
            vec![
                RichBlock::Paragraph(vec![
                    RichInline::Text {
                        text: paragraph,
                        marks: vec![RichMark::Strong],
                    },
                    RichInline::Text {
                        text: " Read the acceptance notes".to_owned(),
                        marks: vec![RichMark::Link {
                            href: "https://example.com/acceptance".to_owned(),
                            title: None,
                        }],
                    },
                ]),
                RichBlock::BulletList(vec![RichListItem {
                    blocks: vec![RichBlock::Paragraph(vec![RichInline::Text {
                        text: list_text.clone(),
                        marks: Vec::new(),
                    }])],
                }]),
                RichBlock::TaskList(vec![RichTaskItem {
                    state: RichTaskState::Todo,
                    content: vec![RichBlock::Paragraph(vec![RichInline::Text {
                        text: list_text,
                        marks: Vec::new(),
                    }])],
                }]),
            ],
            false,
        ));
        let issue_id = issue.id.clone();
        let state = signal(DetailState {
            issue_id: Some(issue_id.clone()),
            detail: Some(IssueDetail::new(
                jira_domain::IssueDetailCore::new(issue, Vec::new()),
                Vec::new(),
            )),
            complete: true,
            loading: false,
            error: None,
        });
        let workspace = signal_with(None::<Arc<LiveWorkspace>>, SignalEquals::Never);
        let owner = Owner::current();
        let selected = signal(Some(issue_id));
        let comments_open = signal(false);
        let attachments_open = signal(false);
        view().w(px(detail_width)).flex_col().child(detail_panel(
            state,
            workspace,
            owner,
            signal(String::new()),
            signal(None::<IssueId>),
            signal(CommentPostState::Idle),
            signal(String::new()),
            comments_open,
            signal(false),
            signal(false),
            attachments_open,
            signal(false),
            signal(String::new()),
            signal_with(WatchState::Idle, SignalEquals::Never),
            signal(None::<User>),
            signal_with(TransitionState::Idle, SignalEquals::Never),
            signal_with(AssigneeState::Idle, SignalEquals::Never),
            signal(String::new()),
            signal(0_u64),
            signal_with(Vec::<(String, ImageSrc)>::new(), SignalEquals::Never),
            signal_with(
                crate::workspace::WorkspaceActions::default(),
                SignalEquals::Never,
            ),
            selected,
            signal_with(None::<CancellationToken>, SignalEquals::Never),
            computed(|| false),
            signal(false),
            signal(0_u64),
            signal(crate::sample_data::fixture_users(
                crate::sample_data::FixtureData::Demo,
            )),
            signal(window_width),
            signal(350.0),
        ))
    }

    #[component]
    fn WideIssueLayoutFixture() -> impl IntoElement {
        issue_layout_fixture(1_360.0, 1_710.0)
    }

    #[component]
    fn NarrowIssueLayoutFixture() -> impl IntoElement {
        issue_layout_fixture(620.0, 970.0)
    }

    #[test]
    fn issue_detail_columns_and_rich_text_wrap_at_wide_and_narrow_widths() {
        for (root, width, side_by_side) in [
            (Root::of::<WideIssueLayoutFixture>(), 1_360.0, true),
            (Root::of::<NarrowIssueLayoutFixture>(), 620.0, false),
        ] {
            let mut config = EngineConfig::new(root);
            config.viewport = Size::new(px(width), px(1_100.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config)
                .expect("issue detail fixture starts without Jira access");
            app.wait_for("id:issue-detail-description")
                .expect("description section is available");
            app.wait_for("text:Read the acceptance notes")
                .expect("inline ADF link text remains visible in its paragraph");
            assert!(
                app.screen()
                    .span_style("id:rich-content-link")
                    .expect("the ADF link retains its styled text span")
                    .decoration
                    .underline,
                "inline ADF link retains its visible underline affordance"
            );
            app.wait_for("id:issue-detail-properties")
                .expect("Details section is available");
            app.wait_for("id:issue-detail-linked-issues")
                .expect("linked issue section is available");

            let nodes = app.screen().layout_nodes();
            let bounds = |id: &str| {
                nodes
                    .iter()
                    .find(|node| node.test_id.as_deref() == Some(id))
                    .unwrap_or_else(|| panic!("fixture layout includes {id}"))
                    .bounds
            };
            let description = bounds("issue-detail-description-column");
            let metadata = bounds("issue-detail-metadata-column");
            let description_body = bounds("issue-detail-description");
            assert!(
                description_body.size.width.0 <= width - 48.0 + 1.0,
                "description remains inside the content pane at {width}pt"
            );
            if side_by_side {
                assert!(
                    (description.origin.y.0 - metadata.origin.y.0).abs() <= 1.0,
                    "wide panes place Details and Linked issues beside Description"
                );
                assert!(
                    metadata.origin.x.0 >= description.origin.x.0 + description.size.width.0 - 1.0,
                    "metadata column follows the Description column"
                );
            } else {
                assert!(
                    metadata.origin.y.0 >= description.origin.y.0 + description.size.height.0,
                    "narrow panes stack Details below Description"
                );
            }
            let paragraph_nodes = nodes
                .iter()
                .filter(|node| node.test_id.as_deref() == Some("rich-content-paragraph"))
                .collect::<Vec<_>>();
            assert!(
                paragraph_nodes.len() >= 3,
                "fixture renders the paragraph and two list rows"
            );
            assert!(
                paragraph_nodes.iter().all(|node| {
                    node.bounds.size.width.0 <= description.size.width.0 + 1.0
                        && node.bounds.size.height.0 > 20.0
                }),
                "long marked paragraph and list rows wrap within the Description column"
            );
        }
    }

    #[component]
    fn DelayedInlineImageFixture() -> impl IntoElement {
        let images = signal(Vec::<(String, ImageSrc)>::new());
        let image = jira_domain::RichImage {
            attachment_id: "delayed-image".to_owned(),
            filename: "local-fixture.png".to_owned(),
            mime_type: "image/png".to_owned(),
            alt_text: Some("Delayed fixture image".to_owned()),
            width: Some(4),
            height: Some(2),
        };
        let document = jira_domain::RichTextDocument::new(
            vec![
                jira_domain::RichBlock::Image(image),
                jira_domain::RichBlock::Paragraph(vec![jira_domain::RichInline::Text {
                    text: "Following content".to_owned(),
                    marks: Vec::new(),
                }]),
            ],
            false,
        );
        view()
            .w_full()
            .flex_col()
            .child(
                button()
                    .test_id("decode-local-fixture")
                    .on_press(move || {
                        images.set(vec![(
                            "delayed-image".to_owned(),
                            ImageSrc::rgba(4, 2, [80_u8, 100, 160, 255].repeat(8)),
                        )]);
                    })
                    .child(text("Decode local fixture")),
            )
            .child(rich_content::render_document(&document, images))
            .child(text("Following content").test_id("following-content"))
            .child(rich_content::render_gallery(
                images,
                std::collections::HashMap::from([(
                    "delayed-image".to_owned(),
                    "Delayed fixture image".to_owned(),
                )]),
            ))
    }

    #[test]
    fn delayed_local_image_decode_keeps_following_content_stationary_at_both_widths() {
        for width in [390.0, 1440.0] {
            let mut config = EngineConfig::new(Root::of::<DelayedInlineImageFixture>());
            config.viewport = Size::new(px(width), px(900.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config)
                .expect("delayed image fixture starts without Jira access");
            app.wait_for("label:Delayed fixture image (preview unavailable)")
                .expect("the initial pending image retains accessible fallback text");
            let bounds = |app: &Headless| {
                app.screen()
                    .layout_nodes()
                    .into_iter()
                    .find(|node| node.test_id.as_deref() == Some("following-content"))
                    .expect("following content is laid out")
                    .bounds
            };
            let before = bounds(&app);
            assert!(
                before.origin.y.0 <= if width > 1000.0 { 300.0 } else { 250.0 },
                "pending image slot remains bounded at {width}pt; following content begins at {}pt",
                before.origin.y.0
            );
            app.press("id:decode-local-fixture")
                .expect("fixture decode injects local RGBA bytes only");
            app.wait_for("label:Delayed fixture image")
                .expect("resolved image exposes authored alt text");
            let after = bounds(&app);
            eprintln!(
                "delayed image layout at {width}pt: following content y={}pt before, {}pt after; shift={}pt",
                before.origin.y.0,
                after.origin.y.0,
                after.origin.y.0 - before.origin.y.0
            );
            assert!(
                (after.origin.y.0 - before.origin.y.0).abs() <= 1.0,
                "following content moved after delayed image decode at {width}pt: before={}pt after={}pt",
                before.origin.y.0,
                after.origin.y.0
            );
            let images = app
                .screen()
                .layout_nodes()
                .into_iter()
                .filter(|node| node.kind == nsh_core::ViewKind::Image)
                .collect::<Vec<_>>();
            assert_eq!(images.len(), 2, "inline and gallery previews resolve");
            for image in &images {
                assert!(image.bounds.size.width.0 <= width.min(480.0) + 1.0);
            }
            let image = images.first().expect("the local RGBA image is rendered");
            assert!(
                (image.bounds.size.width.0 / image.bounds.size.height.0 - 2.0).abs() < 0.05,
                "resolved inline image should retain its 2:1 aspect ratio, got {}×{}pt",
                image.bounds.size.width.0,
                image.bounds.size.height.0
            );
        }
    }

    #[component]
    fn IssueRowAlignmentFixture() -> impl IntoElement {
        let selected = signal(None::<IssueId>);
        let detail = signal(DetailState {
            issue_id: None,
            detail: None,
            complete: false,
            loading: false,
            error: None,
        });
        let workspace = signal_with(None::<Arc<LiveWorkspace>>, SignalEquals::Never);
        let users = signal(crate::sample_data::fixture_users(
            crate::sample_data::FixtureData::Worst,
        ));
        let owner = Owner::current();
        let session_generation = signal(0_u64);
        let request_generation = signal(0_u64);
        let request_cancellation = signal_with(None::<CancellationToken>, SignalEquals::Never);
        let watch_state = signal(WatchState::Idle);
        let transition_state = signal(TransitionState::Idle);
        let assignee_state = signal(AssigneeState::Idle);
        let comment_state = signal(CommentPostState::Idle);
        let handoff = signal(None::<IssueId>);
        let preview_images = signal(Vec::<(String, ImageSrc)>::new());
        let cached = signal_with(
            CachedWorkspace {
                issues: Vec::new(),
                events: Vec::new(),
            },
            SignalEquals::Never,
        );
        let fixture_details = signal(std::collections::HashMap::new());
        let compact_detail_visible = signal(false);
        view()
            .test_id("issue-row-alignment-fixture")
            .w(px(720.0))
            .flex_col()
            .children(
                crate::sample_data::fixture_issues(crate::sample_data::FixtureData::Worst)
                    .into_iter()
                    .map(|issue| {
                        issue_row(
                            issue,
                            selected,
                            detail,
                            workspace,
                            users,
                            owner,
                            session_generation,
                            request_generation,
                            request_cancellation,
                            watch_state,
                            transition_state,
                            assignee_state,
                            comment_state,
                            handoff,
                            preview_images,
                            cached,
                            fixture_details,
                            compact_detail_visible,
                        )
                    }),
            )
    }

    #[component]
    fn IssueAccessibilityFixture() -> impl IntoElement {
        let comments_open = signal(false);
        let attachments_open = signal(false);
        let image = jira_domain::RichImage {
            attachment_id: "fixture-image-1".to_owned(),
            filename: "diagram.png".to_owned(),
            mime_type: "image/png".to_owned(),
            alt_text: Some("Authored diagram".to_owned()),
            width: Some(4),
            height: Some(2),
        };
        let document =
            jira_domain::RichTextDocument::new(vec![jira_domain::RichBlock::Image(image)], false);
        let images = signal(vec![(
            "fixture-image-1".to_owned(),
            ImageSrc::rgba(4, 2, [30_u8, 80, 160, 255].repeat(8)),
        )]);
        view()
            .child(issue_section_trigger(
                "issue-comments-toggle",
                "Comments",
                2,
                comments_open,
                false,
                animated_value(0.0),
            ))
            .child(issue_section_trigger(
                "issue-attachments-toggle",
                "Attachments",
                1,
                attachments_open,
                true,
                animated_value(0.0),
            ))
            .child(
                view()
                    .test_id("fixture-inline-image-width")
                    .w(px(272.0))
                    .child(rich_content::render_document(&document, images)),
            )
            .child(
                view()
                    .test_id("fixture-gallery-image-width")
                    .w(px(272.0))
                    .child(rich_content::render_gallery(
                        images,
                        std::collections::HashMap::from([(
                            "fixture-image-1".to_owned(),
                            "Authored diagram".to_owned(),
                        )]),
                    )),
            )
    }

    #[component]
    fn CommentOptionsFixture() -> impl IntoElement {
        let open = signal(false);
        let progress = animated_value(1.0);
        let opacity = progress.interpolate(&[0.0, 1.0], &[0.85, 1.0]);
        let scale = progress.interpolate(&[0.0, 1.0], &[0.97, 1.0]);
        view()
            .child(issue_comment_options_toggle(open, progress))
            .child(dynamic(move || {
                if !open.get() {
                    return view().into_element();
                }
                comment_options_menu(&opacity, &scale, "View comments", false, || {}, || {})
            }))
    }

    #[test]
    fn issue_status_badges_align_at_the_right_edge_of_worst_case_rows() {
        let mut config = EngineConfig::new(Root::of::<IssueRowAlignmentFixture>());
        config.viewport = Size::new(px(720.0), px(760.0));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config)
            .expect("local issue row fixture starts without Jira access");
        app.wait_for("id:issue-status-badge")
            .expect("worst-case issue status badge is rendered");
        for label in [
            "Open STRESS-1284: Aleksandra Wiśniewska-Kowalczyk — review the cross-platform synchronization behavior for https://docs.example.com/projects/enterprise-integration/release-candidates/2026/q4/acceptance-matrix-with-required-verification-steps",
            "Open STRESS-2: Jo · optional fields are unavailable",
            "Open STRESS-3: J",
            "Open STRESS-4: Đặng Thị Ngọc Hân — cập nhật tài liệu và xác nhận dấu tiếng Việt",
            "Open STRESS-5: Konstantin Oberhauser-Wettstein: compound names and the last actionable word",
        ] {
            assert!(
                app.screen()
                    .matches(&format!("label:{label}"))
                    .expect("issue row label selector is valid"),
                "issue rows retain accessible identity labels"
            );
        }

        let nodes = app.screen().layout_nodes();
        let statuses = nodes
            .iter()
            .filter(|node| node.test_id.as_deref() == Some("issue-status-badge"))
            .collect::<Vec<_>>();
        assert_eq!(statuses.len(), 5, "all worst-case issue rows are rendered");
        let status_right_edges = statuses
            .iter()
            .map(|status| {
                assert!(
                    status.bounds.size.width.0 < 720.0,
                    "long status text stays bounded by its issue row"
                );
                status.bounds.origin.x.0 + status.bounds.size.width.0
            })
            .collect::<Vec<_>>();
        assert!(
            status_right_edges
                .iter()
                .all(|right| (right - status_right_edges[0]).abs() <= 1.0),
            "status badges align to the same right edge across short and long rows: {status_right_edges:?}"
        );
    }

    #[test]
    fn disclosure_triggers_update_expanded_state_and_resolved_image_name_is_exposed() {
        let mut config = EngineConfig::new(Root::of::<IssueAccessibilityFixture>());
        config.viewport = Size::new(px(320.0), px(760.0));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config)
            .expect("local accessibility fixture starts without Jira access");
        app.wait_for("id:issue-comments-toggle")
            .expect("Comments trigger is rendered");
        app.wait_for("id:issue-attachments-toggle")
            .expect("Attachments trigger is rendered");
        app.wait_for("label:Authored diagram")
            .expect("resolved image exposes its authored alt text");

        let image_nodes = app
            .screen()
            .layout_nodes()
            .into_iter()
            .filter(|node| node.kind == nsh_core::ViewKind::Image)
            .collect::<Vec<_>>();
        assert_eq!(
            image_nodes.len(),
            2,
            "inline and gallery images are rendered"
        );
        assert!(
            image_nodes
                .iter()
                .all(|node| node.bounds.size.width.0 <= 272.0),
            "resolved images stay within the narrow fixture pane"
        );
        assert!(
            image_nodes
                .iter()
                .all(
                    |node| (node.bounds.size.width.0 / node.bounds.size.height.0 - 2.0).abs()
                        < 0.05
                ),
            "resized images retain their 2:1 source aspect ratio"
        );

        let expanded = |app: &Headless, id| {
            app.screen()
                .accessibility_state(id)
                .map(|state| state.expanded)
        };
        assert_eq!(expanded(&app, "id:issue-comments-toggle"), Ok(Some(false)));
        assert_eq!(
            expanded(&app, "id:issue-attachments-toggle"),
            Ok(Some(false))
        );
        assert!(
            app.screen()
                .matches("label:Comments, 2")
                .expect("comments label selector is valid")
        );
        assert!(
            app.screen()
                .matches("label:Attachments, 1")
                .expect("attachments label selector is valid")
        );

        app.press("id:issue-comments-toggle")
            .expect("Comments trigger activates locally");
        assert_eq!(expanded(&app, "id:issue-comments-toggle"), Ok(Some(true)));
        app.press("id:issue-attachments-toggle")
            .expect("Attachments trigger activates locally");
        assert_eq!(
            expanded(&app, "id:issue-attachments-toggle"),
            Ok(Some(true))
        );
        app.press("id:issue-comments-toggle")
            .expect("rapid disclosure reversal remains available");
        assert_eq!(expanded(&app, "id:issue-comments-toggle"), Ok(Some(false)));
        app.press("id:issue-comments-toggle")
            .expect("rapid disclosure reversal retargets immediately");
        assert_eq!(expanded(&app, "id:issue-comments-toggle"), Ok(Some(true)));
    }

    #[test]
    fn comment_options_pointer_press_mounts_menu_and_updates_expanded_state() {
        let mut config = EngineConfig::new(Root::of::<CommentOptionsFixture>());
        config.viewport = Size::new(px(320.0), px(240.0));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config)
            .expect("local comment options fixture starts without Jira access");
        app.wait_for("id:issue-comment-options-toggle")
            .expect("comment options trigger is rendered");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(false))
        );
        app.press("id:issue-comment-options-toggle")
            .expect("comment options trigger receives pointer press");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(true))
        );
        app.wait_for("id:issue-comment-options-menu")
            .expect("pointer press mounts the options menu");
        assert!(
            app.screen()
                .matches("label:View comments")
                .expect("View comments action is accessible")
        );
        assert!(
            app.screen()
                .matches("label:Write comment")
                .expect("Write comment action is accessible while disabled")
        );
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-write")
                .map(|state| state.disabled),
            Ok(true),
            "fixture write action is visibly and semantically disabled without a workspace"
        );
        let menu = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("issue-comment-options-menu"))
            .expect("menu has a stable layout node");
        assert!(menu.bounds.origin.x.0 >= 0.0);
        assert!(menu.bounds.origin.x.0 + menu.bounds.size.width.0 <= 320.0);
        for id in ["issue-comment-view", "issue-comment-write"] {
            let row = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some(id))
                .expect("menu action row has a stable layout node");
            assert!(row.bounds.origin.y.0 >= menu.bounds.origin.y.0);
            assert!(
                row.bounds.origin.y.0 + row.bounds.size.height.0
                    <= menu.bounds.origin.y.0 + menu.bounds.size.height.0
            );
        }
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(true))
        );
        app.press("id:issue-comment-options-toggle")
            .expect("pointer press closes the menu");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(false))
        );
        app.press("id:issue-comment-options-toggle")
            .expect("rapid pointer reopen retargets the menu entrance");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(true))
        );
        app.wait_for("id:issue-comment-options-menu")
            .expect("reopened menu is mounted");
    }

    #[test]
    fn comment_options_keyboard_and_reduced_motion_open_without_motion_delay() {
        let mut config = EngineConfig::new(Root::of::<CommentOptionsFixture>());
        config.environment.os = nsh_core::platform::Os::MacOs;
        config.environment.reduce_motion = false;
        let mut app = crate::ui_test::start(config)
            .expect("local macOS keyboard fixture starts without Jira access");
        app.wait_for("id:issue-comment-options-toggle")
            .expect("comment options trigger is rendered");
        app.press_key("tab")
            .expect("keyboard reaches comment options");
        app.press_key("return")
            .expect("keyboard opens comment options immediately");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(true))
        );
        app.wait_for("id:issue-comment-options-menu")
            .expect("keyboard activation mounts menu without an entrance animation");
    }

    #[test]
    fn comment_options_pointer_press_with_reduced_motion_mounts_immediately() {
        let mut config = EngineConfig::new(Root::of::<CommentOptionsFixture>());
        config.environment.reduce_motion = true;
        let mut app = crate::ui_test::start(config)
            .expect("local reduced-motion fixture starts without Jira access");
        app.wait_for("id:issue-comment-options-toggle")
            .expect("comment options trigger is rendered");
        app.press("id:issue-comment-options-toggle")
            .expect("pointer activates comment options with Reduce Motion enabled");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comment-options-toggle")
                .map(|state| state.expanded),
            Ok(Some(true))
        );
        app.wait_for("id:issue-comment-options-menu")
            .expect("reduced-motion pointer activation mounts the menu immediately");
    }

    #[test]
    fn disclosure_trigger_activates_from_keyboard_without_waiting_for_motion() {
        let mut config = EngineConfig::new(Root::of::<IssueAccessibilityFixture>());
        config.environment.os = nsh_core::platform::Os::MacOs;
        let mut app = crate::ui_test::start(config)
            .expect("local macOS accessibility fixture starts without Jira access");
        app.wait_for("id:issue-comments-toggle")
            .expect("Comments trigger is rendered");
        app.press_key("tab").expect("keyboard reaches a disclosure");
        app.press_key("return")
            .expect("keyboard activates disclosure immediately");
        assert_eq!(
            app.screen()
                .accessibility_state("id:issue-comments-toggle")
                .map(|state| state.expanded),
            Ok(Some(true))
        );
    }

    #[component]
    fn CachedIssueRefreshFixture() -> impl IntoElement {
        let mut issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("sample issue exists");
        let issue_id = issue.id.clone();
        issue.summary = "Cached detail remains visible while Jira refreshes".to_owned();
        let attachment = jira_domain::AttachmentMetadata::new(
            "cached-attachment",
            "cached-diagram.png",
            128,
            Some("image/png"),
        )
        .expect("fixture attachment is valid");
        let comment = jira_domain::IssueComment::new(
            "cached-comment",
            None,
            "Cached comment remains visible",
            time::OffsetDateTime::UNIX_EPOCH,
            None,
            Vec::new(),
        )
        .expect("fixture comment is valid");
        let initial = IssueDetail::new(
            jira_domain::IssueDetailCore::new(issue, vec![attachment]),
            vec![comment],
        );
        let (initial_state, fetch_required) =
            initial_issue_detail_state(issue_id, Some((initial, false)), None);
        assert!(
            fetch_required,
            "stale full cache remains visible while refreshing"
        );
        let state = signal(initial_state);
        let workspace = signal_with(None::<Arc<LiveWorkspace>>, SignalEquals::Never);
        let request_generation = signal(0_u64);
        let request_cancellation = signal_with(None::<CancellationToken>, SignalEquals::Never);
        let selected = signal(None::<IssueId>);
        let owner = Owner::current();
        let comments_open = signal(true);
        let attachments_open = signal(true);
        view()
            .w(px(720.0))
            .flex_col()
            .child(
                button()
                    .test_id("fixture-refresh-failure")
                    .on_press(move || {
                        let current = state.get();
                        let issue_id = current
                            .issue_id
                            .clone()
                            .expect("fixture detail has a selected issue");
                        state.set(failed_detail_read_state(current, issue_id, false));
                    })
                    .child(text("Fail refresh")),
            )
            .child(detail_panel(
                state,
                workspace,
                owner,
                signal(String::new()),
                signal(None::<IssueId>),
                signal(CommentPostState::Idle),
                signal(String::new()),
                comments_open,
                signal(false),
                signal(false),
                attachments_open,
                signal(false),
                signal(String::new()),
                signal_with(WatchState::Idle, SignalEquals::Never),
                signal(None::<User>),
                signal_with(TransitionState::Idle, SignalEquals::Never),
                signal_with(AssigneeState::Idle, SignalEquals::Never),
                signal(String::new()),
                request_generation,
                signal_with(Vec::<(String, ImageSrc)>::new(), SignalEquals::Never),
                signal_with(
                    crate::workspace::WorkspaceActions::default(),
                    SignalEquals::Never,
                ),
                selected,
                request_cancellation,
                computed(|| false),
                signal(false),
                signal(0_u64),
                signal(Vec::new()),
                signal(720.0),
                signal(354.0),
            ))
    }

    #[test]
    fn cached_detail_survives_pending_and_failed_refresh_without_geometry_shift() {
        let mut config = EngineConfig::new(Root::of::<CachedIssueRefreshFixture>());
        config.viewport = Size::new(px(720.0), px(900.0));
        config.environment.window = config.viewport;
        config.environment.os = nsh_core::platform::Os::MacOs;
        let mut app = crate::ui_test::start(config)
            .expect("cached issue refresh fixture starts without Jira access");
        app.wait_for("id:issue-detail-heading")
            .expect("cached summary is immediately visible during refresh");
        app.wait_for("id:issue-detail-refresh-status")
            .expect("pending detail refresh is reported");
        assert!(
            app.screen()
                .matches("label:Comments, 1")
                .expect("comments count query is valid")
        );
        assert!(
            app.screen()
                .matches("label:Attachments, 1")
                .expect("attachments count query is valid")
        );
        assert!(
            app.screen()
                .matches("text:Cached comment remains visible")
                .expect("comment text query is valid")
        );
        let heading_bounds = |app: &Headless| {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("issue-detail-heading"))
                .expect("cached heading remains laid out")
                .bounds
        };
        let pending = heading_bounds(&app);
        app.press("id:fixture-refresh-failure")
            .expect("fixture switches to the transient refresh failure state");
        app.wait_for(
            "text:Could not refresh issue details. Showing the last available issue data.",
        )
        .expect("failure is shown inline while cached content remains visible");
        assert!(
            app.screen()
                .matches("label:Comments, 1")
                .expect("comments count query is valid")
        );
        assert!(
            app.screen()
                .matches("label:Attachments, 1")
                .expect("attachments count query is valid")
        );
        assert!(
            app.screen()
                .matches("text:Cached comment remains visible")
                .expect("comment text query is valid")
        );
        let failed = heading_bounds(&app);
        assert_eq!(
            pending.origin, failed.origin,
            "refresh status below the content must not move the issue heading"
        );
    }

    #[test]
    fn fresh_full_detail_skips_fetch_and_missing_full_detail_uses_local_snapshot() {
        let issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture issue exists");
        let issue_id = issue.id.clone();
        let full = IssueDetail::new(
            jira_domain::IssueDetailCore::new(issue.clone(), Vec::new()),
            Vec::new(),
        );
        let (fresh, should_fetch) =
            initial_issue_detail_state(issue_id.clone(), Some((full.clone(), true)), None);
        assert!(!should_fetch);
        assert!(fresh.complete);
        assert!(!fresh.loading);
        assert_eq!(fresh.detail, Some(full));

        let local = IssueDetail::new(
            jira_domain::IssueDetailCore::new(issue, Vec::new()),
            Vec::new(),
        );
        let (cold, should_fetch) =
            initial_issue_detail_state(issue_id.clone(), None, Some(local.clone()));
        assert!(should_fetch);
        assert!(!cold.complete);
        assert!(cold.loading);
        assert_eq!(cold.detail, Some(local));

        let denied = failed_detail_read_state(fresh, issue_id, true);
        assert!(
            denied.detail.is_none(),
            "authorization failures must not expose cached full detail"
        );
        assert!(!denied.complete);
    }
}

fn watch_control(
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    owner: Owner,
    watch: Signal<WatchState>,
    authenticated_user: Signal<Option<jira_domain::User>>,
    request_generation: Signal<u64>,
) -> impl IntoElement {
    dynamic(move || {
        if authenticated_user.get().is_none() {
            return text("Sign in to manage watching for this issue.").into_element();
        }
        let Some(issue) = detail.get().detail.map(|detail| detail.core.issue) else {
            return view().into_element();
        };
        let issue_id = issue.id.clone();
        let issue_key = issue.key.to_string();
        match watch.get() {
            WatchState::Idle => {
                let label = "Load watch status";
                button()
                    .accessibility_label(label)
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(move || AdaptiveColor::rgb(0xC9D1DD, 0x687486))
                    .bg(AdaptiveColor::rgb(0xF7F9FC, 0x171D28))
                    .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                    .on_press(move || {
                        let Some(workspace) = workspace.get() else {
                            watch.set(WatchState::Error {
                                issue_id: issue_id.clone(),
                                message: "Live Jira workspace is unavailable.".to_owned(),
                                unknown: false,
                            });
                            return;
                        };
                        watch.set(WatchState::Loading {
                            issue_id: issue_id.clone(),
                        });
                        let request_id = issue_id.clone();
                        let request_key = issue_key.clone();
                        let generation = request_generation.get();
                        owner.run(|| {
                            spawn(async move {
                                let result = workspace
                                    .watch_state(
                                        IssueLocator::Id(request_id.clone()),
                                        &CancellationToken::new(),
                                    )
                                    .await;
                                if !owner.is_live()
                                    || detail.get().issue_id != Some(request_id.clone())
                                    || request_generation.get() != generation
                                {
                                    return;
                                }
                                watch.set(match result {
                                    Ok(watching) => WatchState::Ready {
                                        issue_id: request_id,
                                        issue_key: request_key,
                                        watching,
                                    },
                                    Err(_) => WatchState::Error {
                                        issue_id: request_id,
                                        message: "Could not load watcher status.".to_owned(),
                                        unknown: false,
                                    },
                                });
                            })
                        });
                    })
                    .child(text(label))
                    .into_element()
            }
            WatchState::Loading {
                issue_id: loading_id,
            } if loading_id == issue_id => text("Loading watch status…").into_element(),
            WatchState::Error {
                issue_id: error_id,
                message,
                unknown,
            } if error_id == issue_id => {
                let reload = button()
                    .accessibility_label("Reload watch status")
                    .on_press(move || {
                        let Some(workspace) = workspace.get() else {
                            return;
                        };
                        watch.set(WatchState::Loading {
                            issue_id: issue_id.clone(),
                        });
                        let request_id = issue_id.clone();
                        let request_key = issue_key.clone();
                        let generation = request_generation.get();
                        owner.run(|| {
                            spawn(async move {
                                let result = workspace
                                    .watch_state(
                                        IssueLocator::Id(request_id.clone()),
                                        &CancellationToken::new(),
                                    )
                                    .await;
                                if !owner.is_live()
                                    || detail.get().issue_id != Some(request_id.clone())
                                    || request_generation.get() != generation
                                {
                                    return;
                                }
                                watch.set(match result {
                                    Ok(watching) => WatchState::Ready {
                                        issue_id: request_id,
                                        issue_key: request_key,
                                        watching,
                                    },
                                    Err(_) => WatchState::Error {
                                        issue_id: request_id,
                                        message: "Could not reload watcher status.".to_owned(),
                                        unknown,
                                    },
                                });
                            })
                        });
                    })
                    .child(text("Reload watch status"));
                view()
                    .flex_col()
                    .gap_1()
                    .child(text(message))
                    .child(reload)
                    .into_element()
            }
            WatchState::Ready {
                issue_id: ready_id,
                issue_key: ready_key,
                watching,
            } if ready_id == issue_id => {
                let label = if watching {
                    "Unwatch issue"
                } else {
                    "Watch issue"
                };
                button()
                    .accessibility_label(label)
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(move || nsh_base::theme().border)
                    .bg(move || nsh_base::theme().background)
                    .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                    .on_press(move || {
                        watch.set(WatchState::Confirming {
                            issue_id: issue_id.clone(),
                            issue_key: ready_key.clone(),
                            target: !watching,
                        })
                    })
                    .child(text(label))
                    .into_element()
            }
            WatchState::Confirming {
                issue_id: confirm_id,
                issue_key: confirm_key,
                target,
            } if confirm_id == issue_id => {
                let prompt = format!(
                    "{} {confirm_key}?",
                    if target { "Watch" } else { "Unwatch" }
                );
                view()
                        .flex_row()
                        .gap_2()
                        .child(text(prompt))
                        .child(button().accessibility_label("Confirm watch change").on_press(move || {
                            let confirmed_key = confirm_key.clone();
                            let mut current = watch.get();
                            let Some((write_issue, write_target)) = consume_watch(&mut current, &issue_id) else { return; };
                            // The confirmation is consumed before dispatch, preventing repeated activation.
                            watch.set(current);
                            let Some(workspace) = workspace.get() else {
                                watch.set(WatchState::Error { issue_id: write_issue, message: "Live Jira workspace is unavailable.".to_owned(), unknown: false });
                                return;
                            };
                            let generation = request_generation.get();
                            Owner::detached().run(|| spawn(async move {
                                let result = workspace.set_issue_watching(
                                    IssueLocator::Id(write_issue.clone()),
                                    write_target,
                                    &CancellationToken::new(),
                                ).await;
                                if owner.is_live()
                                    && detail.get().issue_id == Some(write_issue.clone())
                                    && request_generation.get() == generation
                                {
                                    watch.set(match result {
                                        Ok(()) => WatchState::Ready { issue_id: write_issue, issue_key: confirmed_key, watching: write_target },
                                        Err(error) => WatchState::Error {
                                            issue_id: write_issue,
                                            message: if error.kind() == jira_application::ErrorKind::UnknownOutcome { "Jira's watch change outcome is unknown. Refresh the watch status before another change.".to_owned() } else { "Jira could not change watcher status.".to_owned() },
                                            unknown: error.kind() == jira_application::ErrorKind::UnknownOutcome,
                                        },
                                    });
                                }
                            }));
                        }).child(text("Confirm")))
                        .child(button().on_press(move || watch.set(WatchState::Idle)).child(text("Cancel")))
                        .into_element()
            }
            WatchState::Submitting {
                issue_id: posting_id,
                target,
            } if posting_id == issue_id => text(if target {
                "Adding watcher…"
            } else {
                "Removing watcher…"
            })
            .into_element(),
            _ => text(format!("Watch status for {issue_key} is being refreshed.")).into_element(),
        }
    })
}

fn transition_control(
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    owner: Owner,
    state: Signal<TransitionState>,
    request_generation: Signal<u64>,
) -> impl IntoElement {
    dynamic(move || {
        let current_detail = detail.get();
        let Some(issue) = current_detail.detail.map(|detail| detail.core.issue) else {
            return view().into_element();
        };
        let locked = workspace
            .get()
            .is_some_and(|workspace| workspace.issue_write_requires_refresh(&issue.id));
        if !current_detail.complete && !locked {
            return text("Refresh issue details before changing status.").into_element();
        }
        let issue_id = issue.id.clone();
        let issue_key = issue.key.to_string();
        let state_now = state.get();
        let state_now = if locked
            && matches!(
                &state_now,
                TransitionState::Idle
                    | TransitionState::Ready { .. }
                    | TransitionState::Confirming { .. }
            ) {
            TransitionState::Error {
                issue_id: issue_id.clone(),
                message: "Refresh the issue before another status change.".to_owned(),
                unknown: true,
            }
        } else {
            state_now
        };
        match state_now {
            TransitionState::Idle => {
                let label = "Change status";
                button()
                    .accessibility_label(label)
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(move || AdaptiveColor::rgb(0xC9D1DD, 0x687486))
                    .bg(AdaptiveColor::rgb(0xF7F9FC, 0x171D28))
                    .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                    .on_press(move || {
                        let Some(workspace) = workspace.get() else {
                            state.set(TransitionState::Error {
                                issue_id: issue_id.clone(),
                                message: "Live Jira workspace is unavailable.".to_owned(),
                                unknown: false,
                            });
                            return;
                        };
                        state.set(TransitionState::Loading {
                            issue_id: issue_id.clone(),
                        });
                        let request_id = issue_id.clone();
                        let generation = request_generation.get();
                        owner.run(|| {
                            spawn(async move {
                                let result = workspace
                                    .available_transitions(
                                        IssueLocator::Id(request_id.clone()),
                                        &CancellationToken::new(),
                                    )
                                    .await;
                                if detail.get().issue_id != Some(request_id.clone())
                                    || request_generation.get() != generation
                                {
                                    return;
                                }
                                state.set(match result {
                                    Ok(items) => TransitionState::Ready {
                                        issue_id: request_id,
                                        items,
                                    },
                                    Err(_) => TransitionState::Error {
                                        issue_id: request_id,
                                        message: "Could not load Jira status transitions."
                                            .to_owned(),
                                        unknown: false,
                                    },
                                });
                            })
                        });
                    })
                    .child(text(label))
                    .into_element()
            }
            TransitionState::Loading {
                issue_id: loading_id,
            } if loading_id == issue_id => text("Loading status options…").into_element(),
            TransitionState::Error {
                issue_id: error_id,
                message,
                unknown,
            } if error_id == issue_id => {
                let action = if unknown {
                    let start_state = state;
                    let finish_state = state;
                    let start_id = issue_id.clone();
                    let finish_id = issue_id.clone();
                    issue_refresh_button(
                        IssueRecoveryContext {
                            detail,
                            workspace,
                            owner,
                            request_generation,
                        },
                        issue_id.clone(),
                        "Refresh issue before another status change",
                        move || {
                            start_state.set(TransitionState::Loading {
                                issue_id: start_id.clone(),
                            })
                        },
                        move |recovered| {
                            let mut current = finish_state.get();
                            if finish_transition_recovery(&mut current, &finish_id, recovered) {
                                finish_state.set(current);
                            }
                        },
                    )
                    .into_element()
                } else {
                    button()
                        .accessibility_label("Dismiss status error")
                        .on_press(move || state.set(TransitionState::Idle))
                        .child(text("Dismiss"))
                        .into_element()
                };
                view()
                    .flex_col()
                    .gap_1()
                    .child(text(message))
                    .child(action)
                    .into_element()
            }
            TransitionState::Ready {
                issue_id: ready_id,
                items,
            } if ready_id == issue_id => view()
                .flex_col()
                .gap_1()
                .child(text("Available status changes").font_weight(FontWeight(600)))
                .children(items.into_iter().map(|transition| {
                    let label = format!("{} → {}", transition.name, transition.to.name);
                    let for_confirmation = transition.clone();
                    let row_issue_id = issue_id.clone();
                    button()
                        .accessibility_label(format!("Choose status change {label}"))
                        .on_press(move || {
                            state.set(TransitionState::Confirming {
                                issue_id: row_issue_id.clone(),
                                transition: for_confirmation.clone(),
                            })
                        })
                        .child(text(label))
                }))
                .into_element(),
            TransitionState::Confirming {
                issue_id: confirm_id,
                transition,
            } if confirm_id == issue_id => {
                let prompt = format!("Move {issue_key} to {}?", transition.to.name);
                view()
                    .flex_row()
                    .gap_2()
                    .child(text(prompt))
                    .child(button().accessibility_label("Confirm status transition").on_press(move || {
                        let TransitionState::Confirming { issue_id: write_id, transition } = state.get() else { return; };
                        if write_id != issue_id || detail.get().issue_id != Some(write_id.clone()) { return; }
                        let transition_id = transition.id.clone();
                        state.set(TransitionState::Submitting { issue_id: write_id.clone(), transition_id: transition_id.clone() });
                        let Some(workspace) = workspace.get() else {
                            state.set(TransitionState::Error { issue_id: write_id, message: "Live Jira workspace is unavailable.".to_owned(), unknown: false });
                            return;
                        };
                        let transition_name = transition.to.name.clone();
                        let generation = request_generation.get();
                        Owner::detached().run(|| spawn(async move {
                            let result = workspace.transition_issue(
                                IssueLocator::Id(write_id.clone()),
                                transition_id,
                                &CancellationToken::new(),
                            ).await;
                            if owner.is_live()
                                && detail.get().issue_id == Some(write_id.clone())
                                && request_generation.get() == generation
                            {
                                match result {
                                    Ok(()) => {
                                        let refreshed = workspace.fetch_issue_detail(IssueLocator::Id(write_id.clone()), &CancellationToken::new()).await;
                                        if !owner.is_live() || detail.get().issue_id != Some(write_id.clone()) || request_generation.get() != generation { return; }
                                        if let Ok(updated) = refreshed {
                                            detail.set(DetailState { issue_id: Some(write_id.clone()), detail: Some(updated), complete: true, loading: false, error: None });
                                        }
                                        state.set(TransitionState::Idle);
                                    }
                                    Err(error) => {
                                        let unknown = error.kind() == jira_application::ErrorKind::UnknownOutcome;
                                        state.set(TransitionState::Error {
                                            issue_id: write_id,
                                            message: if unknown { format!("Jira's transition to {transition_name} may have completed. Refresh the issue before another change.") } else { "Jira could not change the issue status.".to_owned() },
                                            unknown,
                                        });
                                    }
                                }
                            }
                        }));
                    }).child(text("Confirm")))
                    .child(button().on_press(move || state.set(TransitionState::Idle)).child(text("Cancel")))
                    .into_element()
            }
            TransitionState::Submitting {
                issue_id: posting_id,
                ..
            } if posting_id == issue_id => text("Changing status…").into_element(),
            _ => text("Status controls are updating.").into_element(),
        }
    })
}

fn assignee_control(
    detail: Signal<DetailState>,
    workspace: Signal<Option<Arc<LiveWorkspace>>>,
    owner: Owner,
    state: Signal<AssigneeState>,
    query: Signal<String>,
    request_generation: Signal<u64>,
) -> impl IntoElement {
    dynamic(move || {
        let current_detail = detail.get();
        let Some(issue) = current_detail.detail.map(|detail| detail.core.issue) else {
            return view().into_element();
        };
        let locked = workspace
            .get()
            .is_some_and(|workspace| workspace.issue_write_requires_refresh(&issue.id));
        if !current_detail.complete && !locked {
            return text("Refresh issue details before changing the assignee.").into_element();
        }
        let issue_id = issue.id.clone();
        let issue_key = issue.key.to_string();
        let state_now = state.get();
        let state_now = if locked
            && matches!(
                &state_now,
                AssigneeState::Idle
                    | AssigneeState::Choosing { .. }
                    | AssigneeState::Confirming { .. }
            ) {
            AssigneeState::Error {
                issue_id: issue_id.clone(),
                message: "Refresh the issue before another assignee change.".to_owned(),
                unknown: true,
            }
        } else {
            state_now
        };
        match state_now {
            AssigneeState::Idle => {
                let label = "Change assignee";
                button()
                    .accessibility_label(label)
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(move || AdaptiveColor::rgb(0xC9D1DD, 0x687486))
                    .bg(AdaptiveColor::rgb(0xF7F9FC, 0x171D28))
                    .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                    .on_press(move || {
                        let Some(workspace) = workspace.get() else {
                            state.set(AssigneeState::Error {
                                issue_id: issue_id.clone(),
                                message: "Live Jira workspace is unavailable.".to_owned(),
                                unknown: false,
                            });
                            return;
                        };
                        state.set(AssigneeState::Loading {
                            issue_id: issue_id.clone(),
                        });
                        let request_id = issue_id.clone();
                        let request_key = issue_key.clone();
                        let generation = request_generation.get();
                        let query = query.get();
                        owner.run(|| {
                            spawn(async move {
                                let result = workspace
                                    .search_assignable_users(
                                        IssueLocator::Id(request_id.clone()),
                                        query,
                                        50,
                                        &CancellationToken::new(),
                                    )
                                    .await;
                                if detail.get().issue_id != Some(request_id.clone())
                                    || request_generation.get() != generation
                                {
                                    return;
                                }
                                state.set(match result {
                                    Ok(users) => AssigneeState::Choosing {
                                        issue_id: request_id,
                                        issue_key: request_key,
                                        users,
                                    },
                                    Err(_) => AssigneeState::Error {
                                        issue_id: request_id,
                                        message: "Could not load assignable Jira users.".to_owned(),
                                        unknown: false,
                                    },
                                });
                            })
                        });
                    })
                    .child(text(label))
                    .into_element()
            }
            AssigneeState::Loading {
                issue_id: loading_id,
            } if loading_id == issue_id => text("Loading assignable users…").into_element(),
            AssigneeState::Error {
                issue_id: error_id,
                message,
                unknown,
            } if error_id == issue_id => {
                let action = if unknown {
                    let start_state = state;
                    let finish_state = state;
                    let start_id = issue_id.clone();
                    let finish_id = issue_id.clone();
                    issue_refresh_button(
                        IssueRecoveryContext {
                            detail,
                            workspace,
                            owner,
                            request_generation,
                        },
                        issue_id.clone(),
                        "Refresh issue before another assignee change",
                        move || {
                            start_state.set(AssigneeState::Loading {
                                issue_id: start_id.clone(),
                            })
                        },
                        move |recovered| {
                            let mut current = finish_state.get();
                            if finish_assignee_recovery(&mut current, &finish_id, recovered) {
                                finish_state.set(current);
                            }
                        },
                    )
                    .into_element()
                } else {
                    button()
                        .accessibility_label("Dismiss assignee error")
                        .on_press(move || state.set(AssigneeState::Idle))
                        .child(text("Dismiss"))
                        .into_element()
                };
                view()
                    .flex_col()
                    .gap_1()
                    .child(text(message))
                    .child(action)
                    .into_element()
            }
            AssigneeState::Choosing {
                issue_id: choosing_id,
                issue_key: choosing_key,
                users,
            } if choosing_id == issue_id => {
                let search = input()
                    .label("Filter assignees")
                    .placeholder("Search assignees")
                    .value(move || query.get())
                    .on_change(move |value: &str| query.set(value.to_owned()));
                let query_now = query.get().trim().to_ascii_lowercase();
                let visible = users
                    .into_iter()
                    .filter(|user| user.display_name.to_ascii_lowercase().contains(&query_now))
                    .collect::<Vec<_>>();
                view()
                    .flex_col()
                    .gap_1()
                    .child(text(format!("Choose assignee for {choosing_key}")))
                    .child(search)
                    .child(
                        button()
                            .on_press({
                                let unassigned_issue_id = issue_id.clone();
                                let unassigned_key = choosing_key.clone();
                                move || {
                                    state.set(AssigneeState::Confirming {
                                        issue_id: unassigned_issue_id.clone(),
                                        issue_key: unassigned_key.clone(),
                                        account_id: None,
                                        display_name: "Unassigned".to_owned(),
                                    })
                                }
                            })
                            .child(text("Unassigned")),
                    )
                    .children(visible.into_iter().map(|user: User| {
                        let account_id = user.account_id.clone();
                        let display_name = user.display_name.clone();
                        let label = display_name.clone();
                        let candidate_issue_id = issue_id.clone();
                        let candidate_key = choosing_key.clone();
                        button()
                            .accessibility_label(format!("Assign to {label}"))
                            .on_press(move || {
                                state.set(AssigneeState::Confirming {
                                    issue_id: candidate_issue_id.clone(),
                                    issue_key: candidate_key.clone(),
                                    account_id: Some(account_id.clone()),
                                    display_name: display_name.clone(),
                                })
                            })
                            .child(text(label))
                    }))
                    .into_element()
            }
            AssigneeState::Confirming {
                issue_id: confirm_id,
                issue_key: confirm_key,
                display_name,
                ..
            } if confirm_id == issue_id => {
                let prompt = format!("Assign {confirm_key} to {display_name}?");
                view().flex_row().gap_2().child(text(prompt)).child(button().accessibility_label("Confirm assignee change").on_press(move || {
                    let AssigneeState::Confirming { issue_id: write_id, account_id, display_name, .. } = state.get() else { return; };
                    if write_id != issue_id || detail.get().issue_id != Some(write_id.clone()) { return; }
                    state.set(AssigneeState::Submitting { issue_id: write_id.clone(), display_name: display_name.clone() });
                    let Some(workspace) = workspace.get() else {
                        state.set(AssigneeState::Error { issue_id: write_id, message: "Live Jira workspace is unavailable.".to_owned(), unknown: false });
                        return;
                    };
                    let generation = request_generation.get();
                    Owner::detached().run(|| spawn(async move {
                        let result = workspace.assign_issue(IssueLocator::Id(write_id.clone()), account_id, &CancellationToken::new()).await;
                        if owner.is_live()
                            && detail.get().issue_id == Some(write_id.clone())
                            && request_generation.get() == generation
                        {
                            match result {
                                Ok(()) => {
                                    let refreshed = workspace.fetch_issue_detail(IssueLocator::Id(write_id.clone()), &CancellationToken::new()).await;
                                    if !owner.is_live() || detail.get().issue_id != Some(write_id.clone()) || request_generation.get() != generation { return; }
                                    if let Ok(updated) = refreshed {
                                        detail.set(DetailState { issue_id: Some(write_id.clone()), detail: Some(updated), complete: true, loading: false, error: None });
                                    }
                                    state.set(AssigneeState::Idle);
                                }
                                Err(error) => {
                                    let unknown = error.kind() == jira_application::ErrorKind::UnknownOutcome;
                                    state.set(AssigneeState::Error {
                                        issue_id: write_id,
                                        message: if unknown { format!("Jira's assignment to {display_name} may have completed. Refresh the issue before another change.") } else { "Jira could not change the assignee.".to_owned() },
                                        unknown,
                                    });
                                }
                            }
                        }
                    }));
                }).child(text("Confirm"))).child(button().on_press(move || state.set(AssigneeState::Idle)).child(text("Cancel"))).into_element()
            }
            AssigneeState::Submitting {
                issue_id: posting_id,
                ..
            } if posting_id == issue_id => text("Changing assignee…").into_element(),
            _ => text("Assignee controls are updating.").into_element(),
        }
    })
}
