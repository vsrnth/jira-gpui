//! Jira issue list, exact-key lookup, detail, comment and attachment UI.

mod assignee;
mod children;
mod comments;
mod confirmation;
mod filter;
mod list;
mod media;
mod rich_content;
mod state;
mod visuals;
mod writes;

use confirmation::confirm_action;
pub(crate) use state::IssueState;
pub(crate) use visuals::{issue_type as issue_type_label, search_mark};

use std::sync::Arc;

use jira_application::{
    CancellationToken, ErrorKind, IssueLocator, MAX_COMMENT_BYTES, MAX_COMMENT_CHARS,
};
use jira_domain::{Issue, IssueDetail, IssueId, User};
use nsh_base::{button, input};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::{
    layout::{ACCENT_TEXT, HAIRLINE, PANEL, SECONDARY_TEXT, SELECTED, SUBTLE},
    live_workspace::{CachedWorkspace, LiveWorkspace},
    workspace::WorkspaceContext,
};

use self::filter::{StatusFilter, filter_issues, normalized_issue_key};
use self::writes::{
    AssigneeState, TransitionState, WatchState, consume_watch, finish_assignee_recovery,
    finish_transition_recovery, recovery_guidance,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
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
        Ok(value) if &value.core.issue.id != issue_id => false,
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

/// A failed follow-up read must not obscure Jira's confirmation of the write.
fn finish_confirmed_edit(
    context: WorkspaceContext,
    issue_id: &IssueId,
    refreshed: Result<IssueDetail, jira_application::ApplicationError>,
    confirmation: &str,
) {
    let detail = context.issue_state.detail;
    if detail.with(|state| state.issue_id.as_ref() != Some(issue_id)) {
        return;
    }
    let message = if apply_issue_recovery_result(detail, issue_id, refreshed) {
        confirmation.to_owned()
    } else {
        format!("{confirmation} Refresh Jira to see the latest details.")
    };
    context.status.set(message);
}

fn issue_refresh_button(
    context: IssueRecoveryContext,
    issue_id: IssueId,
    accessibility_label: &'static str,
    on_start: impl Fn() + Clone + 'static,
    on_finish: impl Fn(bool) + Clone + 'static,
) -> impl IntoElement {
    issue_action(accessibility_label)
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
pub fn issues_screen(context: WorkspaceContext, desktop_rail: Signal<bool>) -> impl IntoElement {
    let state = context.issue_state;
    let query = state.query;
    let status_filter = state.filter;
    let selected = state.selected;
    let detail = state.detail;
    let lookup_state = state.lookup;
    let request_generation = state.generation;
    let request_cancellation = state.cancellation;
    let observed_refresh_epoch = signal(context.issue_detail_refresh_epoch.get_untracked());
    let screen_owner = state.owner;
    let download_busy = signal(false);
    let download_message = signal(String::new());
    let watch_state = state.watch;
    let transition_state = state.transitions;
    let assignee_state = state.assignee;
    let preview_images = state.images;
    let list_pane_width = context.issue_width;
    let compact_mode = computed(move || crate::layout::compact(context.window_width.get()));
    let compact_detail_visible = state.compact_detail;
    let attachments_open = signal(true);
    let children = children::ChildIssues::new(context);
    effect(move || {
        if let Some(id) = context.selected_issue.get() {
            context.selected_issue.set(None);
            untracked(|| open_issue_detail(id, context, screen_owner));
        }
    });
    effect(move || {
        if let Some(key) = context.pending_issue_key.get() {
            context.pending_issue_key.set(None);
            untracked(|| lookup_key(context, key));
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
    let refresh_comment = state;
    let refresh_images = preview_images;
    let refresh_cancellation = request_cancellation;
    effect(move || {
        let epoch = refresh_epoch.get();
        if epoch == observed_refresh_epoch.get() {
            return;
        }
        observed_refresh_epoch.set(epoch);
        if !can_refresh_issue_detail(
            refresh_watch,
            refresh_transition,
            refresh_assignee,
            refresh_comment,
        ) {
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
                    return;
                }
                if !can_refresh_issue_detail(
                    refresh_watch,
                    refresh_transition,
                    refresh_assignee,
                    refresh_comment,
                ) {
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
            })
        });
    });

    let issues_context = context;
    let issues_query = query;
    let issues_filter = status_filter;
    let issues_selected = selected;

    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap_0()
        .bg(SUBTLE)
        .child(dynamic(move || {
            if desktop_rail.get() || (compact_mode.get() && compact_detail_visible.get()) {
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
                            .text_size(px(18.0))
                            .font_weight(FontWeight(600)),
                    )
                    .into_element()
            }
        }))
        .child(dynamic(move || {
            let issues_context = issues_context;
            let issues_query = issues_query;
            let issues_filter = issues_filter;
            let issues_selected = issues_selected;
            let list_toolbar = view()
                .test_id("issues-list-toolbar")
                .role(AccessibilityRole::Group)
                .label("Issue search and filters")
                .flex_col()
                .gap_2()
                .px_4()
                .pt_3()
                .pb_2()
                .border_b_1()
                .border_color(HAIRLINE)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(search_field(issues_query, lookup_state)),
                        )
                        .child(exact_lookup_button(context)),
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
                .child(when(
                    move || !desktop_rail.get(),
                    move || crate::app::cached_issue_count(issues_context, false),
                ))
                .child(when(
                    move || lookup_state.with(|message| !message.is_empty()),
                    move || {
                        text(move || lookup_state.get())
                            .text_size(px(13.0))
                            .text_color(SECONDARY_TEXT)
                    },
                ));

            let list_pane = view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(5.0))
                .child(list_toolbar)
                .child(list::issue_list(
                    issues_context,
                    issues_query,
                    issues_filter,
                    issues_selected,
                    compact_mode,
                    move |id| open_issue_detail(id, issues_context, screen_owner),
                ));
            let detail_pane = move || {
                detail_panel(
                    context,
                    children,
                    compact_mode,
                    attachments_open,
                    download_busy,
                    download_message,
                )
                .into_element()
            };
            if compact_mode.get() {
                if compact_detail_visible.get() {
                    detail_pane()
                } else {
                    list_pane.into_element()
                }
            } else {
                let reader = when(
                    move || {
                        detail.with(|state| {
                            state.detail.is_none() && !state.loading && state.error.is_none()
                        })
                    },
                    move || visuals::empty_reader(context.cached),
                )
                .otherwise(detail_pane);
                crate::layout::split_panes_body(
                    list_pane,
                    reader,
                    list_pane_width,
                    context.window_width,
                    "issues-list-detail-divider",
                )
            }
        }))
}

fn exact_lookup_button(context: WorkspaceContext) -> impl IntoElement {
    button()
        .test_id("issue-find-key")
        .accessibility_label("Find exact Jira key")
        .px_2()
        .min_h(px(34.0))
        .items_center()
        .justify_center()
        .rounded_md()
        .text_color(SECONDARY_TEXT)
        .text_size(px(13.0))
        .font_weight(FontWeight(500))
        .hover(|style| style.bg(SELECTED))
        .app_class("active:bg-border focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(move || {
            if let Some(key) = normalized_issue_key(&context.issue_state.query.get()) {
                lookup_key(context, key);
            } else {
                context
                    .issue_state
                    .lookup
                    .set("Enter a valid Jira issue key.".to_owned());
            }
        })
        .child(text("Find key"))
}

fn lookup_key(context: WorkspaceContext, key: jira_domain::IssueKey) {
    let state = context.issue_state;
    let owner = state.owner;
    let Some(workspace) = context.workspace.get() else {
        let matched = context.cached.with_untracked(|cache| {
            cache
                .issues
                .iter()
                .find(|issue| issue.key == key)
                .map(|issue| issue.id.clone())
        });
        if let Some(id) = matched {
            open_issue_detail(id, context, owner);
            state
                .lookup
                .set("Showing the exact key from local cached data.".to_owned());
        } else {
            state
                .lookup
                .set("Connect to Jira to find an issue outside the local cache.".to_owned());
        }
        return;
    };
    state.cancel_request();
    state.select(None);
    state.compact_detail.set(true);
    let cancellation = CancellationToken::new();
    state.cancellation.set(Some(cancellation.clone()));
    let generation = state.generation.get();
    let session = context.generation.get();
    state.detail.set(DetailState {
        loading: true,
        ..DetailState::default()
    });
    state.lookup.set(format!("Looking up {key}…"));
    owner.run(|| {
        spawn(async move {
            let result = workspace.lookup_issue(key, &cancellation).await;
            if !owner.is_live()
                || state.generation.get() != generation
                || context.generation.get() != session
            {
                return;
            }
            let detail = match result {
                Ok(value) => DetailState {
                    issue_id: Some(value.core.issue.id.clone()),
                    detail: Some(value),
                    complete: true,
                    ..DetailState::default()
                },
                Err(error) => DetailState {
                    error: Some(lookup_error(error.kind()).to_owned()),
                    ..DetailState::default()
                },
            };
            publish_lookup(state, detail.clone());
            if let Some(value) = detail.detail {
                load_rich_images(
                    workspace,
                    value,
                    generation,
                    state.generation,
                    state.detail,
                    state.images,
                    cancellation,
                    owner,
                    context.generation,
                    session,
                );
            }
        })
    });
}

fn lookup_error(kind: jira_application::ErrorKind) -> &'static str {
    use jira_application::ErrorKind::*;
    match kind {
        Authentication => "Jira rejected your login. Sign in again, then use Find key.",
        Authorization | NotFound | InvalidInput => {
            "Jira couldn’t open this issue. Check the key and your access, then use Find key again."
        }
        Offline => "Jira is unreachable. Check your connection, then use Find key again.",
        RateLimited => "Jira’s request limit was reached. Wait a moment, then use Find key again.",
        _ => "Jira couldn’t load the issue. Try Find key again in a moment.",
    }
}

fn publish_lookup(state: IssueState, detail: DetailState) {
    state.select(exact_lookup_selected_issue(&detail));
    state.compact_detail.set(true);
    state.detail.set(detail);
    state.lookup.set(String::new());
}

fn search_field(query: Signal<String>, lookup: Signal<String>) -> impl IntoElement {
    view()
        .relative()
        .w_full()
        .child(
            input()
                .test_id("issues-search")
                .placeholder("Search issues")
                .value(move || query.get())
                .label("Issue key or summary")
                .w_full()
                .min_h(px(34.0))
                .pl_8()
                .pr_2()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(crate::layout::CONTROL_OUTLINE)
                .bg(PANEL)
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .on_change(move |value: &str| {
                    lookup.set(String::new());
                    query.set(value.to_owned());
                }),
        )
        .child(search_mark())
}

fn cached_detail_for_issue(
    issue_id: &IssueId,
    cached: Signal<CachedWorkspace>,
    fixture_details: Signal<std::collections::HashMap<IssueId, IssueDetail>>,
) -> Option<IssueDetail> {
    fixture_details
        .with_untracked(|details| details.get(issue_id).cloned())
        .or_else(|| {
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
    state: IssueState,
) -> bool {
    matches!(
        watch.get_untracked(),
        WatchState::Idle | WatchState::Ready { .. }
    ) && matches!(
        transitions.get_untracked(),
        TransitionState::Idle | TransitionState::Ready { .. }
    ) && matches!(assignee.get_untracked(), AssigneeState::Idle)
        && !state.selected.get_untracked().is_some_and(|id| {
            state.posts.with_untracked(|posts| {
                matches!(posts.get(&id), Some(CommentPostState::Posting { .. }))
            })
        })
}

fn failed_detail_read_state(previous: DetailState, issue_id: IssueId, denied: bool) -> DetailState {
    let has_snapshot = previous.detail.is_some();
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
                "This issue is unavailable. Check the key and your Jira access, then reopen it."
            } else if has_snapshot {
                "Showing saved issue details. Check your connection and refresh Jira to try again."
            } else {
                "Couldn’t load issue details. Check your connection and reopen the issue."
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
    button()
        .accessibility_label(format!("Filter issues: {label}"))
        .selected(move || state.get().is_selected(value))
        .selected_style(|style| {
            style
                .bg(SELECTED)
                .text_color(ACCENT_TEXT)
                .font_weight(FontWeight(600))
        })
        .px(px(6.0))
        .min_h(px(26.0))
        .min_w(px(30.0))
        .justify_center()
        .items_center()
        .rounded_md()
        .text_color(SECONDARY_TEXT)
        .text_size(px(12.0))
        .font_weight(FontWeight(500))
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .on_press(move || state.set(state.get().toggle(value)))
        .child(text(label))
}

fn open_issue_detail(issue_id: IssueId, context: WorkspaceContext, owner: Owner) {
    let state = context.issue_state;
    let workspace = context.workspace;
    let cached = context.cached;
    let fixture_details = context.fixture_details;
    let detail = state.detail;
    let request_generation = state.generation;
    let session_generation = context.generation;
    let preview_images = state.images;
    let watch_state = state.watch;
    let transition_state = state.transitions;
    let assignee_state = state.assignee;
    state.cancel_request();
    let cancellation = CancellationToken::new();
    state.cancellation.set(Some(cancellation.clone()));
    let generation = request_generation.get();
    let session_at_start = session_generation.get();
    state.select(Some(issue_id.clone()));
    let Some(workspace) = workspace.get() else {
        detail.set(
            match cached_detail_for_issue(&issue_id, cached, fixture_details) {
                Some(issue_detail) => DetailState {
                    issue_id: Some(issue_id.clone()),
                    detail: Some(issue_detail),
                    complete: fixture_details
                        .with_untracked(|details| details.contains_key(&issue_id)),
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
            if complete
                && !can_refresh_issue_detail(watch_state, transition_state, assignee_state, state)
            {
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
                    if complete
                        && !can_refresh_issue_detail(
                            watch_state,
                            transition_state,
                            assignee_state,
                            state,
                        )
                    {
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

fn issue_row(
    issue: Issue,
    selected: Signal<Option<IssueId>>,
    users: Signal<Vec<User>>,
    open: impl Fn() + 'static,
) -> View {
    let view_model =
        users.with(|users| crate::presentation::IssueViewModel::from_domain(&issue, users));
    let issue_key = view_model.key;
    let summary = view_model.summary;
    let status = view_model.status;
    let status_category = issue.status.category.unwrap_or_default();
    let priority = view_model.priority;
    let assignee = view_model.assignee;
    let updated = view_model.updated;
    let date = updated
        .split_once(" · ")
        .map_or(updated.as_str(), |(date, _)| date)
        .to_owned();
    let updated_label = format!("Updated {updated}");
    let issue_id = issue.id;
    let is_selected = computed(move || selected.with(|id| id.as_ref() == Some(&issue_id)));
    view()
        .test_id(&format!("issue-row-{issue_key}"))
        .role(AccessibilityRole::Option)
        .focusable(false)
        .label(format!("Open {issue_key}: {summary}"))
        .accessibility_state(move || AccessibilityState {
            selected: is_selected.get(),
            ..AccessibilityState::default()
        })
        .w_full()
        .px_2()
        .py(px(2.0))
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(open)
        .child(
            view()
                .w_full()
                .items_start()
                .p_3()
                .gap(px(5.0))
                .rounded_lg()
                .border_1()
                .border_color(move || {
                    if is_selected.get() {
                        HAIRLINE
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .bg(move || {
                    if is_selected.get() {
                        SELECTED
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|style| style.bg(move || if is_selected.get() { SELECTED } else { PANEL }))
                .text_color(move || nsh_base::theme().foreground)
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            view()
                                .test_id("issue-row-identity")
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .flex_shrink_0()
                                .max_w(relative(1.0))
                                .gap_2()
                                .child(
                                    text(issue_key)
                                        .text_size(px(13.0))
                                        .text_color(SECONDARY_TEXT)
                                        .font_weight(FontWeight(500)),
                                )
                                .child(issue_type_label(view_model.issue_type)),
                        )
                        .child(status_badge(status, &status_category, "issue-status-badge")),
                )
                .child(
                    text(summary)
                        .w_full()
                        .number_of_lines(2u32)
                        .text_size(px(15.0))
                        .line_height(nsh_core::LineHeight::Multiple(1.4))
                        .font_weight(FontWeight(500)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .text_size(px(12.0))
                        .text_color(SECONDARY_TEXT)
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(text(assignee).max_w(relative(1.0)))
                                .child(visuals::priority(priority)),
                        )
                        .child(
                            text(date)
                                .test_id("issue-row-date")
                                .label(updated_label.clone())
                                .tooltip(crate::layout::hint(updated_label))
                                .tabular_nums()
                                .flex_shrink_0(),
                        ),
                ),
        )
}

pub(crate) fn status_badge(
    status: impl Into<SharedString>,
    category: &str,
    test_id: &'static str,
) -> AnyElement {
    let status = status.into();
    let dot = if status.eq_ignore_ascii_case("in review") {
        AdaptiveColor::rgb(0x8053c9, 0xbea2ff)
    } else if category.eq_ignore_ascii_case("done") || status.eq_ignore_ascii_case("done") {
        AdaptiveColor::rgb(0x23966c, 0x65cd9d)
    } else if category.trim().eq_ignore_ascii_case("indeterminate")
        || category.trim().eq_ignore_ascii_case("in progress")
        || status.eq_ignore_ascii_case("in progress")
    {
        AdaptiveColor::rgb(0x377bdf, 0x74afff)
    } else {
        AdaptiveColor::rgb(0x878c98, 0x989da9)
    };
    view()
        .test_id(test_id)
        .flex_row()
        .gap(px(6.0))
        .items_center()
        .flex_shrink_0()
        .max_w(relative(1.0))
        .child(
            view()
                .w(px(7.0))
                .h(px(7.0))
                .rounded_full()
                .flex_shrink_0()
                .bg(dot)
                .accessibility_elements_hidden(true),
        )
        .child(
            text(status)
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .text_size(px(12.0))
                .text_color(SECONDARY_TEXT)
                .font_weight(FontWeight(500)),
        )
        .into_element()
}

fn linked_issue_section(
    issue: &Issue,
    actions: Signal<crate::workspace::WorkspaceActions>,
    detail_width: Memo<f32>,
    wide_detail_layout: Memo<bool>,
) -> AnyElement {
    if issue.parent.is_none() && issue.linked_issues.is_empty() {
        return view().into_element();
    }
    let mut section = view()
        .test_id("issue-detail-linked-issues")
        .role(AccessibilityRole::Group)
        .label("Linked issues")
        .flex_col()
        .child(section_heading("Linked issues"));
    let key_column_width = move || {
        px(if wide_detail_layout.get() {
            76.0
        } else {
            (detail_width.get() * 0.18).clamp(55.0, 110.0)
        })
    };
    let relation_column_width = move || {
        px(if wide_detail_layout.get() {
            84.0
        } else {
            (detail_width.get() * 0.16).clamp(48.0, 84.0)
        })
    };
    let linked_row = |target: IssueId,
                      key: String,
                      relationship: String,
                      summary: Option<String>,
                      kind: &str| {
        button()
            .accessibility_label(format!("Open {kind} issue {key}"))
            .w_full()
            .py_2()
            .border_b_1()
            .border_color(HAIRLINE)
            .hover(|style| style.bg(SELECTED))
            .app_class("focus-visible:ring-2 focus-visible:ring-primary")
            .on_press(move || (actions.get().open_issue)(target.clone()))
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .items_center()
                    .child(
                        text(key)
                            .w(key_column_width)
                            .font_weight(FontWeight(600))
                            .text_size(px(13.0))
                            .text_color(ACCENT_TEXT),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_2()
                            .child(
                                text(relationship)
                                    .min_w(relation_column_width)
                                    .max_w(relative(1.0))
                                    .flex_shrink_0()
                                    .text_size(px(12.0))
                                    .text_color(SECONDARY_TEXT),
                            )
                            .child(
                                text(summary.unwrap_or_default())
                                    .flex_1()
                                    .min_w(px(100.0))
                                    .text_size(px(13.0)),
                            ),
                    ),
            )
    };
    if let Some(parent) = &issue.parent {
        section = section.child(linked_row(
            parent.id.clone(),
            parent.key.to_string(),
            "Parent".to_owned(),
            parent.summary.clone(),
            "parent",
        ));
    }
    for linked in &issue.linked_issues {
        section = section.child(linked_row(
            linked.id.clone(),
            linked.key.to_string(),
            linked.relationship.clone(),
            linked.summary.clone(),
            "linked",
        ));
    }
    section.into_element()
}

fn section_heading(name: impl IntoReactive<SharedString>) -> Text {
    text(name).text_size(px(18.0)).font_weight(FontWeight(600))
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
        .min_w(px(0.0))
        .flex_shrink(1.0)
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
                .child(
                    section_heading(format!("{label}  {count}"))
                        .tabular_nums()
                        .min_w(px(0.0))
                        .flex_shrink(1.0),
                )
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

fn comment_options_row(
    label: impl Fn() -> &'static str + Copy + 'static,
    id: &'static str,
    enabled: impl Fn() -> bool + Copy + 'static,
    action: impl Fn() + 'static,
) -> AnyElement {
    nsh_base::menu_item()
        .test_id(id)
        .accessibility_label(move || Some(label().into()))
        .disabled(move || !enabled())
        .w_full()
        .min_h(px(36.0))
        .px_3()
        .py_2()
        .rounded_md()
        .items_start()
        .justify_center()
        .text_color(move || {
            if enabled() {
                nsh_base::theme().foreground
            } else {
                nsh_base::theme().muted_foreground
            }
        })
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-60",
        )
        .child(text(label))
        .on_select(move || {
            if enabled() {
                action();
            }
        })
        .into_element()
}

fn comment_options_menu(
    open: Signal<bool>,
    comments_open: Signal<bool>,
    write_enabled: Memo<bool>,
    reply_target: Memo<Option<String>>,
    view_action: impl Fn() + 'static,
    write_action: impl Fn() + 'static,
) -> impl IntoElement {
    nsh_base::menu()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &nsh_base::MenuEvent| {
            if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .align(Align::End)
        .margin(px(8.0))
        .offset(px(4.0))
        // Concentric with the 6pt menu rows, 4pt padding and 1pt border.
        .popup_class(Some("rounded-[11px] border border-border bg-background shadow-lg".into()))
        .trigger(
            view()
                .test_id("issue-comment-options-toggle")
                .role(AccessibilityRole::Button)
                .label("Comment options")
                .tooltip(crate::layout::hint("Comment options").disabled(move || open.get()))
                .focusable(true)
                .min_w(px(32.0))
                .min_h(px(32.0))
                .mr_3()
                .items_center()
                .justify_center()
                .rounded_md()
                .app_class("hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary")
                .child(text("···")),
        )
        .child(
            view()
                .test_id("issue-comment-options-menu")
                .flex_col()
                .gap_1()
                .w(px(208.0))
                .p_1()
                .child(comment_options_row(
                    move || if comments_open.get() {
                        "Hide comments and attachments"
                    } else {
                        "Show comments and attachments"
                    },
                    "issue-comment-view",
                    || true,
                    view_action,
                ))
                .child(comment_options_row(
                    move || if reply_target.get().is_some() { "Resume reply" } else { "Write comment" },
                    "issue-comment-write",
                    move || write_enabled.get(),
                    write_action,
                )),
        )
}

fn detail_panel(
    context: WorkspaceContext,
    children: children::ChildIssues,
    compact_mode: Memo<bool>,
    attachments_open: Signal<bool>,
    download_busy: Signal<bool>,
    download_message: Signal<String>,
) -> impl IntoElement {
    let issue_state = context.issue_state;
    let workspace = context.workspace;
    let owner = issue_state.owner;
    let download_owner = Owner::current();
    let detail = issue_state.detail;
    let comments_open = issue_state.comments_open;
    let comment_options_open = issue_state.comment_options;
    let transitions = issue_state.transitions;
    let assignee = issue_state.assignee;
    let request_generation = issue_state.generation;
    let preview_images = issue_state.images;
    let actions = context.actions;
    let compact_detail_visible = issue_state.compact_detail;
    let session_generation = context.generation;
    let users = context.users;
    let window_width = context.window_width;
    let list_pane_width = context.issue_width;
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
    effect(move || {
        if reduce_motion() {
            comments_chevron_rotation.set(if comments_open.get() { 90.0 } else { 0.0 });
            attachments_chevron_rotation.set(if attachments_open.get() { 90.0 } else { 0.0 });
        }
    });
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap_0()
        .bg(PANEL)
        .px_6()
        .pt_5()
        .child(dynamic(move || {
            if !compact_mode.get() || !compact_detail_visible.get() {
                return view().into_element();
            }
            view()
                .mb_3()
                .child(crate::layout::compact_back_button(
                    "Back to issues",
                    "Back to issue list",
                    "issues-detail-back",
                    move || {
                        issue_state.cancel_request();
                        issue_state.select(None);
                        detail.set(DetailState::default());
                    },
                ))
                .into_element()
        }))
        .child(
            scroll()
                .bounces(|| !reduce_motion())
                .flex_1()
                .child(dynamic(move || {
                    let state = detail.get();
                    let Some(issue_detail) = state.detail else {
                        if state.loading {
                            return text("Loading Jira issue details…").into_element();
                        }
                        if let Some(error) = state.error {
                            if let Some(issue_id) = state.issue_id
                                && workspace.get().is_some_and(|workspace| {
                                    workspace.issue_write_requires_refresh(&issue_id)
                                })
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
                                    .child(text(error).role(AccessibilityRole::Alert))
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
                                            if finish_assignee_recovery(
                                                &mut assignee,
                                                &finish_id,
                                                recovered,
                                            ) {
                                                finish_assignee.set(assignee);
                                            }
                                        },
                                    ))
                                    .into_element();
                            }
                            return text(error).role(AccessibilityRole::Alert).into_element();
                        }
                        return text("Select an issue or find an exact Jira key.").into_element();
                    };
                    let issue = issue_detail.core.issue.clone();
                    let issue_view =
                        crate::presentation::IssueViewModel::from_domain(&issue, &users.get());
                    let detail_view = crate::presentation::IssueDetailViewModel::from_domain(
                        &issue_detail,
                        &users.get(),
                    );
                    let markdown = issue
                        .rich_description
                        .as_ref()
                        .and_then(rich_content::legacy_markdown_source);
                    let issue_key_for_breadcrumb = issue.key.to_string();
                    let status_category = issue
                        .status
                        .category
                        .clone()
                        .unwrap_or_else(|| "Uncategorized".to_owned());
                    let show_distinct_category =
                        !status_category.eq_ignore_ascii_case(&issue.status.name);
                    let assignee_name = issue_view.assignee.clone();
                    let reporter_name = issue_view.reporter.clone();
                    let property_rows = [
                        ("Created", issue_view.created.clone()),
                        ("Updated", issue_view.updated.clone()),
                        ("Due date", issue_view.due_date.clone()),
                    ];
                    let detail_width = computed(move || {
                        if compact_mode.get() {
                            (window_width.get() - 48.0).max(0.0)
                        } else {
                            (window_width.get()
                                - crate::layout::clamp_split_width(
                                    list_pane_width.get(),
                                    window_width.get(),
                                )
                                - 49.0)
                                .max(0.0)
                        }
                    });
                    // Allow room for a 400pt reading column, a 24pt gutter and the properties.
                    let wide_detail_layout = computed(move || detail_width.get() >= 728.0);
                    let issue_labels = issue.labels.clone();
                    let property_table =
                        move || {
                            let row = |name: &'static str, value: AnyElement| {
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(HAIRLINE)
                                    .gap_x_3()
                                    .gap_y_1()
                                    .child(
                                        text(name)
                                            .w(|| px(82.0 * nsh_core::element::font_scale()))
                                            .max_w(relative(1.0))
                                            .flex_shrink_0()
                                            .text_color(SECONDARY_TEXT),
                                    )
                                    .child(
                                        view()
                                            .w(|| px(120.0 * nsh_core::element::font_scale()))
                                            .max_w(relative(1.0))
                                            .flex_grow(1.0)
                                            .min_w(px(0.0))
                                            .child(value),
                                    )
                            };
                            let labels = view()
                                .flex_row()
                                .flex_wrap()
                                .gap_1()
                                .child(issue_labels.is_empty().then(|| text("None")))
                                .children(issue_labels.iter().map(|label| {
                                    text(label.clone())
                                        .max_w(relative(1.0))
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded_md()
                                        .bg(SUBTLE)
                                        .text_size(px(12.0))
                                }));
                            view()
                                .flex_col()
                                .text_size(px(13.0))
                                .child(row("Assignee", visuals::person(&assignee_name)))
                                .child(row("Reporter", visuals::person(&reporter_name)))
                                .children(property_rows.iter().map(|(name, value)| {
                                    row(name, text(value.clone()).into_element())
                                }))
                                .child(row("Labels", labels.into_element()))
                        };
                    let action_controls = if state.complete {
                        view()
                            .test_id("issue-detail-actions")
                            .role(AccessibilityRole::Group)
                            .label("Issue actions")
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .max_w(relative(1.0))
                            .child(transition_control(context))
                            .child(assignee_control(context))
                            .child(watch_control(context))
                            .into_element()
                    } else {
                        view().into_element()
                    };
                    let image_labels = rich_content::image_labels(&issue_detail);
                    let rich_description = issue.rich_description.clone();
                    let fallback_description = issue.description_text.clone();
                    let description_section = move || {
                        let body = if let Some(source) = markdown.clone() {
                            rich_content::render_legacy_markdown(source, workspace).into_element()
                        } else if let Some(document) = rich_description.as_ref() {
                            rich_content::render_document(document, preview_images).into_element()
                        } else {
                            text(rich_content::document_text(
                                None,
                                fallback_description.as_deref(),
                            ))
                            .select_text()
                            .w_full()
                            .min_w(px(0.0))
                            .into_element()
                        };
                        view()
                            .test_id("issue-detail-description")
                            .role(AccessibilityRole::Group)
                            .label("Description")
                            .flex_col()
                            .min_w(px(0.0))
                            .gap_2()
                            .child(section_heading("Description"))
                            .child(
                                view()
                                    .text_size(px(15.0))
                                    .line_height(nsh_core::LineHeight::Multiple(1.5))
                                    .child(body),
                            )
                    };
                    let details_section = move || {
                        view()
                            .test_id("issue-detail-properties")
                            .role(AccessibilityRole::Group)
                            .label("Issue details")
                            .flex_col()
                            .min_w(px(0.0))
                            .gap_1()
                            .child(section_heading("Details"))
                            .child(property_table())
                            .into_element()
                    };
                    let section_issue = issue.clone();
                    let issue_sections = dynamic(move || {
                        let links = linked_issue_section(
                            &section_issue,
                            actions,
                            detail_width,
                            wide_detail_layout,
                        );
                        let narrative = view()
                            .test_id("issue-detail-description-column")
                            .flex_col()
                            .min_w(px(0.0))
                            .gap_4()
                            .child(description_section())
                            .child(section_issue.is_epic().then(|| children.section(context)));
                        let properties = view()
                            .test_id("issue-detail-metadata-column")
                            .flex_col()
                            .gap_4()
                            .child(details_section());
                        if wide_detail_layout.get() {
                            view()
                                .test_id("issue-detail-content-columns")
                                .flex_row()
                                .items_start()
                                .gap_6()
                                .child(narrative.flex_1().child(links))
                                .child(
                                    properties
                                        .w(relative(0.4))
                                        .min_w(px(288.0))
                                        .max_w(px(360.0))
                                        .flex_shrink_0(),
                                )
                        } else {
                            view()
                                .test_id("issue-detail-content-stacked")
                                .flex_col()
                                .gap_4()
                                .child(narrative)
                                .child(properties.child(links))
                        }
                    });
                    let editor_focus = comments::EditorFocus::new();
                    let comment_issue_id = issue.id.clone();
                    let can_write = computed(move || {
                        (workspace.get().is_some() || cfg!(feature = "ui-automation"))
                            && issue_state.post_state(&comment_issue_id) == CommentPostState::Idle
                    });
                    let reply_target = issue_state.reply_target(issue.id.clone());
                    let comments = std::rc::Rc::new(detail_view.comments.clone());
                    let menu_issue_id = issue.id.clone();
                    let menu_comments = comments.clone();
                    let list_ref = element_ref();
                    let pending_row = stored(None);
                    let composer = {
                        let id = issue.id.clone();
                        let key = issue.key.to_string();
                        let comments = comments.clone();
                        move |slot| {
                            comments::composer(
                                context,
                                id.clone(),
                                key.clone(),
                                state.complete,
                                editor_focus,
                                comments.clone(),
                                reply_target,
                                slot,
                            )
                        }
                    };
                    let content = view()
                        .selectable(true)
                        .flex_col()
                        .gap_5()
                        .child(
                            view()
                                .flex_col()
                                .gap_3()
                                .pb_4()
                                .border_b_1()
                                .border_color(HAIRLINE)
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            text(format!(
                                                "{}  /  {}",
                                                issue.project.name, issue_key_for_breadcrumb
                                            ))
                                            .test_id("issue-detail-breadcrumb")
                                            .max_w(relative(1.0))
                                            .text_size(px(13.0))
                                            .text_color(SECONDARY_TEXT),
                                        )
                                        .child(rich_content::reader_tools(
                                            &issue_detail,
                                            preview_images,
                                            session_generation,
                                            context.site_label,
                                            &detail_view,
                                            &image_labels,
                                        )),
                                )
                                .child(
                                    text(issue.summary.clone())
                                        .test_id("issue-detail-heading")
                                        .w_full()
                                        .text_size(px(25.0))
                                        .line_height(nsh_core::LineHeight::Multiple(1.4))
                                        .font_weight(FontWeight(700)),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_wrap()
                                        .justify_between()
                                        .items_center()
                                        .gap_3()
                                        .child(
                                            view()
                                                .flex_row()
                                                .flex_wrap()
                                                .max_w(relative(1.0))
                                                .items_center()
                                                .gap_3()
                                                .child(status_badge(
                                                    issue.status.name.clone(),
                                                    status_category.as_str(),
                                                    "issue-detail-status-badge",
                                                ))
                                                .child(show_distinct_category.then(|| {
                                                    text(status_category)
                                                        .text_size(px(12.0))
                                                        .text_color(SECONDARY_TEXT)
                                                }))
                                                .child(issue_type_label(issue_view.issue_type))
                                                .child(visuals::priority(issue_view.priority)),
                                        )
                                        .child(action_controls),
                                ),
                        )
                        .child(issue_sections)
                        .child(if state.complete {
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .border_t_1()
                                .border_color(move || nsh_base::theme().border)
                                .pt_3()
                                .child(issue_section_trigger(
                                    "issue-comments-toggle",
                                    "Comments",
                                    issue_detail.comments.len(),
                                    comments_open,
                                    false,
                                    comments_chevron_rotation,
                                ))
                                .child(comment_options_menu(
                                    comment_options_open,
                                    comments_open,
                                    can_write,
                                    reply_target,
                                    move || {
                                        let open = !comments_open.get();
                                        comments_open.set(open);
                                        attachments_open.set(open);
                                        let angle = if open { 90.0 } else { 0.0 };
                                        comments_chevron_rotation.set(angle);
                                        attachments_chevron_rotation.set(angle);
                                    },
                                    move || {
                                        comments_open.set(true);
                                        comments_chevron_rotation.set(90.0);
                                        issue_state.open_composer(&menu_issue_id);
                                        // Resume can point to an unmounted row in a long thread.
                                        if let Some(target) = reply_target.get_untracked()
                                            && let Some(index) = menu_comments
                                                .iter()
                                                .position(|row| row.id == target && row.can_reply())
                                        {
                                            if list_ref.node().is_some() {
                                                list_ref.scroll_to_index(
                                                    index as u32,
                                                    Percentage(0.0),
                                                    px(0.),
                                                    false,
                                                );
                                            } else {
                                                pending_row.replace(Some(index as u32));
                                            }
                                        }
                                        editor_focus.request();
                                    },
                                ))
                                .into_element()
                        } else {
                            view().into_element()
                        })
                        .child(composer(None))
                        .child(dynamic({
                            let reply =
                                comments::reply_action(issue_state, issue.id.clone(), editor_focus);
                            let inline = std::rc::Rc::new(move |id| composer(Some(id)));
                            move || {
                                (state.complete && comments_open.get() && !comments.is_empty())
                                    .then(|| {
                                        rich_content::render_comments(
                                            comments.clone(),
                                            preview_images,
                                            Some(rich_content::ReplyControls {
                                                on_reply: can_write.get().then(|| reply.clone()),
                                                composer: inline.clone(),
                                                list_ref,
                                                pending_row,
                                            }),
                                        )
                                    })
                            }
                        }))
                        .child(if state.complete {
                            issue_section_trigger(
                                "issue-attachments-toggle",
                                "Attachments",
                                issue_detail.core.attachments.len(),
                                attachments_open,
                                true,
                                attachments_chevron_rotation,
                            )
                        } else {
                            view().into_element()
                        })
                        .child(dynamic({
                            let attachments = issue_detail.core.attachments.clone();
                            let attachment_issue_id = issue.id.clone();
                            move || {
                                if state.complete && attachments_open.get() {
                                    view()
                                        .flex_col()
                                        .gap_2()
                                        .children(attachments.iter().cloned().map(|attachment| {
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    text(format!(
                                                        "{} · {} bytes",
                                                        attachment.filename, attachment.size_bytes
                                                    ))
                                                    .flex_1()
                                                    .min_w(px(0.0)),
                                                )
                                                .child(media::download_button(
                                                    download_owner,
                                                    workspace,
                                                    attachment_issue_id.clone(),
                                                    attachment,
                                                    download_message,
                                                    download_busy,
                                                ))
                                        }))
                                        .into_element()
                                } else {
                                    view().into_element()
                                }
                            }
                        }))
                        .child(text(move || download_message.get()));
                    content
                        .child(rich_content::render_gallery(preview_images, image_labels))
                        .child(
                            (!state.complete && state.error.is_some() && workspace.get().is_some())
                                .then(|| {
                                    let id = issue.id.clone();
                                    issue_action("Retry loading issue details")
                                        .on_press(move || {
                                            open_issue_detail(id.clone(), context, owner)
                                        })
                                        .child(text("Refresh issue"))
                                }),
                        )
                        .child(if state.loading {
                            text(if state.complete {
                                "Refreshing issue details…"
                            } else {
                                "Loading comments and attachments…"
                            })
                            .test_id("issue-detail-refresh-status")
                            .text_size(px(12.0))
                            .text_color(move || nsh_base::theme().muted_foreground)
                            .into_element()
                        } else if let Some(error) = state.error.as_ref() {
                            text(error.clone())
                                .role(AccessibilityRole::Alert)
                                .test_id("issue-detail-refresh-status")
                                .text_size(px(12.0))
                                .text_color(move || nsh_base::theme().muted_foreground)
                                .into_element()
                        } else {
                            view().into_element()
                        })
                        .into_element()
                })),
        )
}

#[cfg(test)]
mod comment_recovery_tests {
    use super::*;

    #[test]
    fn lookup_failures_distinguish_connectivity_from_missing_issues() {
        use jira_application::ErrorKind;
        assert!(lookup_error(ErrorKind::Offline).contains("Check your connection"));
        assert!(lookup_error(ErrorKind::NotFound).contains("Check the key"));
        assert!(lookup_error(ErrorKind::Authentication).contains("Sign in again"));
        assert!(lookup_error(ErrorKind::RateLimited).contains("Wait a moment"));
    }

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
    use nsh_testing::{Headless, windowed_root};

    #[component]
    fn EditFeedbackFixture() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let state = context.issue_state;
        let issue = crate::sample_data::sample_issues().remove(0);
        let id = issue.id.clone();
        let key = issue.key.to_string();
        context
            .authenticated_user
            .set(Some(crate::sample_data::sample_users().remove(0)));
        let watch_id = id.clone();
        let watch = move |watching| WatchState::Ready {
            issue_id: watch_id.clone(),
            issue_key: key.clone(),
            watching,
        };
        state.watch.set(watch(false));
        let status_id = id.clone();
        state.transitions.set(TransitionState::Ready {
            issue_id: id.clone(),
            items: vec![jira_application::IssueTransition {
                id: "1".into(),
                name: "Resolve".into(),
                to: jira_domain::Status {
                    id: "2".into(),
                    name: "Done".into(),
                    category: Some("Done".into()),
                },
            }],
        });
        state.detail.set(DetailState {
            issue_id: Some(id.clone()),
            detail: Some(IssueDetail::new(
                jira_domain::IssueDetailCore::new(issue, Vec::new()),
                Vec::new(),
            )),
            complete: true,
            ..DetailState::default()
        });
        view()
            .flex_col()
            .child(watch_control(context))
            .child(transition_control(context))
            .child(
                button()
                    .test_id("fixture-watching")
                    .child(text("Watching"))
                    .on_press(move || {
                        state.watch.set(watch(true));
                    }),
            )
            .child(
                button()
                    .test_id("fixture-empty-options")
                    .child(text("No options"))
                    .on_press(move || {
                        state.transitions.set(TransitionState::Ready {
                            issue_id: status_id.clone(),
                            items: vec![],
                        });
                    }),
            )
            .child(
                button()
                    .test_id("fixture-stale-status")
                    .child(text("Failed refresh"))
                    .on_press(move || {
                        finish_confirmed_edit(
                            context,
                            &id,
                            Err(jira_application::ApplicationError::new(
                                ErrorKind::Offline,
                                "fixture",
                            )),
                            "Status changed.",
                        );
                    }),
            )
            .child(text(move || context.status.get()))
    }

    #[test]
    fn edit_actions_name_the_change_and_explain_empty_or_stale_results() -> Result<(), String> {
        let mut config = EngineConfig::new(Root::of::<EditFeedbackFixture>());
        config.viewport = Size::new(px(320.), px(600.));
        config.environment.window = config.viewport;
        let mut app = crate::ui_test::start(config).map_err(|err| err.to_string())?;
        app.wait_for("label:Watch issue")?;
        for (opener, title, accept) in [
            ("Watch issue", "Watch DESK-184?", "Watch issue"),
            ("Stop watching", "Stop watching DESK-184?", "Stop watching"),
            (
                "Choose status change Resolve → Done",
                "Move DESK-184 to Done?",
                "Change status",
            ),
        ] {
            app.press(&format!("label:{opener}"))?;
            app.wait_for(&format!("label:{title}"))?;
            assert!(
                app.screen()
                    .matches(&format!("id:issue-confirmation >> label:{accept}"))?
            );
            let bounds = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("issue-confirm-accept"))
                .expect("confirmation action")
                .bounds;
            assert!(
                bounds.size.width.0 > 0.
                    && bounds.origin.x.0 >= 0.
                    && bounds.origin.x.0 + bounds.size.width.0 <= 320.
            );
            app.press("id:issue-confirm-cancel")?;
            if opener == "Watch issue" {
                app.press("id:fixture-watching")?;
            }
        }
        app.press("id:fixture-empty-options")?;
        app.wait_for("text:No status changes are available for this issue. Check its workflow or your Jira permissions.")?;
        assert!(!app.screen().matches("text:Available status changes")?);
        app.press("label:Close status options")?;
        app.wait_for("label:Change status")?;
        app.press("id:fixture-stale-status")?;
        app.wait_for("text:Status changed. Refresh Jira to see the latest details.")?;
        Ok(())
    }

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
            "Die Benachrichtigungseinstellungen müssen nach einem Arbeitsplatzwechsel erhalten bleiben. ".repeat(3),
        );
        let list_text =
            "[!! Çħéçķ ţħé ñöţîƒîçåţîöñ šéţţîñĝš åƒţéŕ šŵîţçħîñĝ ŵöŕķšþåçéš. !!] ".repeat(8);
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
        let context = WorkspaceContext::new();
        context.issue_state.detail.set(DetailState {
            issue_id: Some(issue_id.clone()),
            detail: Some(IssueDetail::new(
                jira_domain::IssueDetailCore::new(issue, Vec::new()),
                Vec::new(),
            )),
            complete: true,
            loading: false,
            error: None,
        });
        context.issue_state.selected.set(Some(issue_id));
        context.issue_state.comments_open.set(false);
        context.users.set(crate::sample_data::fixture_users(
            crate::sample_data::FixtureData::Demo,
        ));
        context.window_width.set(window_width);
        context.issue_width.set(350.0);
        view()
            .w(px(detail_width))
            .h_full()
            .flex_col()
            .child(detail_panel(
                context,
                children::ChildIssues::new(context),
                computed(|| false),
                signal(false),
                signal(false),
                signal(String::new()),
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
            let breadcrumb = bounds("issue-detail-breadcrumb");
            let tools = bounds("issue-reader-tools");
            let heading = bounds("issue-detail-heading");
            assert!(
                tools.origin.x.0 >= breadcrumb.origin.x.0 + breadcrumb.size.width.0
                    && tools.origin.x.0 + tools.size.width.0 <= width - 23.0
                    && breadcrumb.origin.y.0 >= tools.origin.y.0
                    && breadcrumb.origin.y.0 + breadcrumb.size.height.0
                        <= tools.origin.y.0 + tools.size.height.0 + 1.0
                    && tools.origin.y.0 + tools.size.height.0 <= heading.origin.y.0,
                "reader tools share the breadcrumb row above the title at {width}pt"
            );
            let description = bounds("issue-detail-description-column");
            let metadata = bounds("issue-detail-metadata-column");
            let description_body = bounds("issue-detail-description");
            assert!(
                (description_body.size.width.0 - description.size.width.0).abs() <= 1.0
                    && description_body.size.width.0 <= width - 48.0 + 1.0,
                "description fills its column inside the content pane at {width}pt"
            );
            if side_by_side {
                let actions = bounds("issue-detail-actions");
                let status = bounds("issue-detail-status-badge");
                assert!(
                    actions.origin.x.0 >= status.origin.x.0 + status.size.width.0
                        && status.origin.y.0 >= actions.origin.y.0
                        && status.origin.y.0 + status.size.height.0
                            <= actions.origin.y.0 + actions.size.height.0 + 1.0,
                    "the status and Jira actions share a row on desktop"
                );
                let links = bounds("issue-detail-linked-issues");
                assert!((288.0..=361.0).contains(&metadata.size.width.0));
                assert!(
                    (links.origin.x.0 - description_body.origin.x.0).abs() <= 1.0
                        && links.origin.y.0
                            >= description_body.origin.y.0 + description_body.size.height.0
                        && links.origin.x.0 + links.size.width.0 <= metadata.origin.x.0,
                    "linked summaries use the reading column below the description"
                );
                assert!(
                    (description.origin.y.0 - metadata.origin.y.0).abs() <= 1.0,
                    "wide panes place Details beside Description"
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
            for (index, node) in paragraph_nodes.iter().enumerate() {
                let indent = node.bounds.left().0 - description.left().0;
                if index == 0 {
                    assert!(indent.abs() <= 1.0, "paragraph starts at the column edge");
                } else {
                    assert!(indent > 1.0, "list text leaves space for its marker");
                }
                assert!(
                    (node.bounds.right().0 - description.right().0).abs() <= 1.0
                        && node.bounds.size.height.0 > 23.0,
                    "paragraph {index} wraps at the column edge at {width}pt"
                );
            }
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
        let users = signal(crate::sample_data::fixture_users(
            crate::sample_data::FixtureData::Worst,
        ));
        view()
            .test_id("issue-row-alignment-fixture")
            .w_full()
            .flex_col()
            .children(
                crate::sample_data::fixture_issues(crate::sample_data::FixtureData::Worst)
                    .into_iter()
                    .map(|issue| issue_row(issue, selected, users, || {})),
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
        comment_options_menu(
            signal(false),
            signal(false),
            computed(|| false),
            computed(|| None),
            || {},
            || {},
        )
    }

    #[component]
    fn ReplyMenuFixture() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let state = context.issue_state;
        let issue = crate::sample_data::sample_issues().remove(1);
        let id = issue.id.clone();
        let snapshot = IssueDetail::new(
            jira_domain::IssueDetailCore::new(issue, vec![]),
            crate::sample_data::package_comments(),
        );
        state.edit_draft(&id, |draft| {
            draft.parent_id = Some("10001".into());
            draft.thread_id = Some("10001".into());
            draft.body = "Draft reply".into();
        });
        publish_lookup(
            state,
            initial_issue_detail_state(id.clone(), Some((snapshot, true)), None).0,
        );
        // Drive the receipt states with the fixture clock while the menu stays open.
        spawn(async move {
            let error = |unknown| CommentPostState::Error {
                issue_id: id.clone(),
                message: "Posting failed".into(),
                unknown,
            };
            for post in [
                CommentPostState::Posting {
                    issue_id: id.clone(),
                },
                error(false),
                error(true),
                CommentPostState::Idle,
            ] {
                timer(std::time::Duration::from_secs(1)).await;
                state.set_post(&id, post);
            }
        });
        detail_panel(
            context,
            children::ChildIssues::new(context),
            computed(|| false),
            signal(false),
            signal(false),
            signal(String::new()),
        )
    }

    #[test]
    fn comment_options_track_reply_availability_while_open() -> Result<(), String> {
        for os in [nsh_core::platform::Os::MacOs, nsh_core::platform::Os::Linux] {
            let mut config = EngineConfig::new(windowed_root::<ReplyMenuFixture>());
            config.environment.os = os;
            config.environment.idiom = nsh_core::platform::Idiom::Desktop;
            config.viewport = Size::new(px(720.), px(1100.));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config).expect("local reply fixture");
            app.wait_for("label:Comment options")?;
            app.press("label:Comment options")?;
            app.wait_for("label:Resume reply")?;
            assert!(app.screen().enabled("label:Resume reply")?);
            for status in [
                "text:Posting comment…",
                "label:Edit comment after failure",
                "id:issue-comment-refresh",
            ] {
                app.wait_for(status)?;
                assert!(!app.screen().enabled("label:Resume reply")?);
                assert!(app.press("label:Resume reply").is_err());
                assert!(app.screen().enabled("id:issue-comment-view")?);
                assert!(!app.screen().matches("id:issue-comment-reply-10001")?);
            }
            app.wait_for("id:issue-comment-reply-10001")?;
            assert!(app.screen().enabled("label:Resume reply")?);
            app.press("label:Resume reply")?;
            assert_eq!(
                app.screen().input_text("label:Comment text")?,
                Some("Draft reply")
            );
        }
        Ok(())
    }

    #[test]
    fn desktop_summary_clamps_only_the_preview_and_opens_the_full_title() -> Result<(), String> {
        let mut config = EngineConfig::new(windowed_root::<crate::fixtures::StressRoot>());
        config.viewport = Size::new(px(1536.0), px(960.0));
        config.environment.window = config.viewport;
        config.environment.os = nsh_core::platform::Os::MacOs;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let mut app = crate::ui_test::start(config).expect("isolated desktop fixture");
        let issue =
            crate::sample_data::fixture_issues(crate::sample_data::FixtureData::Worst).remove(0);
        let row = format!("label:Open {}: {}", issue.key, issue.summary);
        app.wait_for(&row)?;
        let nodes = app.screen().layout_nodes();
        let preview = nodes
            .iter()
            .filter_map(|node| node.text.as_ref())
            .find(|text| text.text.text == issue.summary)
            .expect("long preview");
        assert_eq!(preview.text.max_lines, 2);
        assert_eq!(preview.text.ellipsize, nsh_core::EllipsizeMode::Tail);
        assert!((21.0..=43.0).contains(&preview.content.size.height.0));
        let updated = crate::presentation::format_timestamp(issue.updated_at);
        let date = nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some("issue-row-date"))
            .expect("abbreviated local date");
        assert_eq!(
            date.text.as_ref().expect("date text").text.text,
            updated.split_once(" · ").expect("local timestamp").0
        );
        assert!(
            (date.bounds.origin.x.0 + date.bounds.size.width.0
                - preview.content.origin.x.0
                - preview.content.size.width.0)
                .abs()
                <= 1.0,
            "the date is aligned with the right edge of the preview"
        );
        let hint = format!("Updated {updated}");
        app.hover(&format!("{row} >> label:{hint}"))?;
        app.wait(std::time::Duration::from_millis(600))?;
        assert!(app.screen().shows(&hint));
        app.hover(&row)?;
        assert!(!app.screen().shows(&hint));
        app.press(&row)?;
        app.wait_for("id:issue-detail-heading")?;
        assert!(app.screen().matches("label:Open linked issue STRESS-2")?);
        let detail_nodes = app.screen().layout_nodes();
        let linked = &issue.linked_issues[0];
        let text_bounds = |label: &str| {
            detail_nodes
                .iter()
                .find(|node| node.text.as_ref().is_some_and(|t| t.text.text == label))
                .expect("linked issue text")
                .bounds
        };
        let relation = text_bounds(&linked.relationship);
        let summary = text_bounds(linked.summary.as_deref().expect("fixture link summary"));
        assert!(
            relation.size.height.0 <= 40.0
                && summary.origin.y.0 >= relation.origin.y.0 + relation.size.height.0
                && (summary.origin.x.0 - relation.origin.x.0).abs() <= 1.0,
            "long relationships wrap above the summary: {relation:?}, {summary:?}"
        );
        let title = detail_nodes
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("issue-detail-heading"))
            .and_then(|node| node.text)
            .expect("full issue title");
        assert_eq!(title.text.text, issue.summary);
        assert_eq!(title.text.max_lines, 0);
        let title_style = &title.text.spans[0].style;
        assert!(title_style.line_height >= title_style.font_size * 1.4);
        assert!(title.content.size.height.0 > preview.content.size.height.0);
        Ok(())
    }

    #[test]
    fn long_status_wraps_below_the_issue_identity_in_narrow_lists() -> Result<(), String> {
        for width in [280.0, 320.0, 355.0] {
            let mut config = EngineConfig::new(Root::of::<IssueRowAlignmentFixture>());
            config.viewport = Size::new(px(width), px(1_200.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config).expect("local stress fixture");
            app.wait_for("id:issue-row-STRESS-1284")?;
            assert!(
                app.screen()
                    .matches("id:issue-row-STRESS-2 >> text:No priority")?
            );
            let status_id = app.screen().id(
                "id:issue-row-STRESS-1284 >> text:Waiting for security and accessibility review",
            )?;
            let nodes = app.screen().layout_nodes();
            let bounds = |id: &str| {
                nodes
                    .iter()
                    .find(|node| node.test_id.as_deref() == Some(id) && !node.hidden)
                    .unwrap_or_else(|| panic!("visible {id}"))
                    .bounds
            };
            let identity = bounds("issue-row-identity");
            let badge = bounds("issue-status-badge");
            let status = nodes
                .iter()
                .find(|node| !node.hidden && node.id == status_id)
                .expect("long status text")
                .bounds;
            assert!(status.size.width.0 > 0.0 && status.origin.x.0 > badge.origin.x.0);
            assert!(
                status.origin.x.0 + status.size.width.0
                    <= badge.origin.x.0 + badge.size.width.0 + 0.5
            );
            assert!(status.size.height.0 <= badge.size.height.0 + 0.5);
            for label in ["STRESS-1284", "Story"] {
                let text = nodes
                    .iter()
                    .find(|node| {
                        !node.hidden && node.text.as_ref().is_some_and(|t| t.text.text == label)
                    })
                    .unwrap_or_else(|| panic!("visible {label}"))
                    .bounds;
                assert!(text.size.width.0 > 0.0 && text.origin.x.0 >= 0.0);
                assert!(text.origin.x.0 + text.size.width.0 <= width);
                assert!(text.origin.y.0 + text.size.height.0 <= badge.origin.y.0 + 1.0);
            }
            assert!(badge.origin.y.0 >= identity.origin.y.0 + identity.size.height.0 - 1.0);
            assert!(badge.origin.x.0 + badge.size.width.0 <= width && badge.size.height.0 > 0.0);
        }
        Ok(())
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
        let mut config = EngineConfig::new(windowed_root::<CommentOptionsFixture>());
        config.environment.os = nsh_core::platform::Os::MacOs;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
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
        app.hover("id:issue-comment-options-toggle")
            .expect("the icon has an accessible pointer target");
        app.wait(std::time::Duration::from_millis(600))
            .expect("manual clock advances to reveal tooltip");
        assert!(
            app.screen()
                .matches("text:Comment options")
                .expect("tooltip text")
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
                .matches("label:Show comments and attachments")
                .expect("the menu names both sections it opens")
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
        let popup = app
            .screen()
            .view_style("role:menu")
            .expect("menu style")
            .expect("popup");
        assert_eq!(popup.border_widths, [px(1.0); 4]);
        assert_eq!(popup.corner_radii, [px(11.0); 4]);
        for id in ["issue-comment-view", "issue-comment-write"] {
            let row = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some(id))
                .expect("menu action row has a stable layout node");
            assert_eq!(row.corners, [px(6.0); 4]);
            assert_eq!(row.bounds.left() - menu.bounds.left(), px(4.0));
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
            .expect("rapid pointer reopen still opens the menu");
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
        let mut config = EngineConfig::new(windowed_root::<CommentOptionsFixture>());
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
        let mut config = EngineConfig::new(windowed_root::<IssueAccessibilityFixture>());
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
        let context = WorkspaceContext::new();
        let state = context.issue_state.detail;
        state.set(initial_state);
        context.window_width.set(720.0);
        view()
            .w(px(720.0))
            .h_full()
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
                context,
                children::ChildIssues::new(context),
                computed(|| false),
                signal(true),
                signal(false),
                signal(String::new()),
            ))
    }

    #[test]
    fn cached_detail_survives_pending_and_failed_refresh_without_geometry_shift() {
        let mut config = EngineConfig::new(windowed_root::<CachedIssueRefreshFixture>());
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
            "text:Showing saved issue details. Check your connection and refresh Jira to try again.",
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

fn issue_action(label: impl Into<SharedString>) -> nsh_base::ButtonElement {
    button()
        .accessibility_label(Some(label.into()))
        .px_2()
        .min_h(px(30.0))
        .justify_center()
        .items_center()
        .rounded_md()
        .bg(SUBTLE)
        .text_size(px(13.0))
        .font_weight(FontWeight(500))
        .hover(|style| style.bg(SELECTED))
        .app_class("active:bg-border focus-visible:ring-2 focus-visible:ring-primary")
}

fn watch_control(context: WorkspaceContext) -> impl IntoElement {
    let state = context.issue_state;
    let watch = state.watch;
    let detail = state.detail;
    let owner = state.owner;
    let request_generation = state.generation;
    let workspace = context.workspace;
    let authenticated_user = context.authenticated_user;
    dynamic(move || {
        if authenticated_user.get().is_none() {
            return text("Sign in to manage watching for this issue.").into_element();
        }
        let Some(issue) = detail.get().detail.map(|detail| detail.core.issue) else {
            return view().into_element();
        };
        let issue_id = issue.id.clone();
        let issue_key = issue.key.to_string();
        if state
            .pending_watch
            .with(|pending| pending.contains(&issue_id))
        {
            return text("Updating watch status…").into_element();
        }
        match watch.get() {
            WatchState::Idle => {
                let label = "Load watch status";
                issue_action(label)
                    .on_press(move || {
                        let Some(workspace) = workspace.get() else {
                            watch.set(WatchState::Error {
                                issue_id: issue_id.clone(),
                                message: "Connect to Jira to load watch status.".to_owned(),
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
                                    Err(error) => WatchState::Error {
                                        issue_id: request_id,
                                        message: format!(
                                            "Couldn’t load watch status. {}",
                                            recovery_guidance(error.kind())
                                        ),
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
                let reload = issue_action("Reload watch status")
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
                                    Err(error) => WatchState::Error {
                                        issue_id: request_id,
                                        message: format!(
                                            "Couldn’t reload watch status. {}",
                                            recovery_guidance(error.kind())
                                        ),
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
                let (label, question) = if watching {
                    ("Stop watching", format!("Stop watching {ready_key}?"))
                } else {
                    ("Watch issue", format!("Watch {ready_key}?"))
                };
                confirm_action(
                    label.to_owned(),
                    label.to_owned(),
                    question,
                    label,
                    || true,
                    String::new,
                    move |_| {
                        if detail.with(|detail| detail.issue_id.as_ref() != Some(&issue_id)) {
                            return;
                        }
                        let confirmed_key = ready_key.clone();
                        let mut current = watch.get();
                        let Some((write_issue, write_target)) =
                            consume_watch(&mut current, &issue_id)
                        else {
                            return;
                        };
                        // The confirmation is consumed before dispatch, preventing repeated activation.
                        watch.set(current);
                        let Some(workspace) = workspace.get() else {
                            watch.set(WatchState::Error {
                                issue_id: write_issue,
                                message: "Connect to Jira to change watch status.".to_owned(),
                                unknown: false,
                            });
                            return;
                        };
                        let generation = request_generation.get();
                        let session = context.generation.get();
                        state.pending_watch.update(|pending| {
                            pending.insert(write_issue.clone());
                        });
                        Owner::detached().run(|| spawn(async move {
                                let result = workspace.set_issue_watching(
                                    IssueLocator::Id(write_issue.clone()),
                                    write_target,
                                    &CancellationToken::new(),
                                ).await;
                                if !owner.is_live() || context.generation.get() != session { return; }
                                state.pending_watch.update(|pending| { pending.remove(&write_issue); });
                                if detail.get().issue_id == Some(write_issue.clone())
                                    && request_generation.get() == generation
                                {
                                    watch.set(match result {
                                        Ok(()) => WatchState::Ready { issue_id: write_issue, issue_key: confirmed_key, watching: write_target },
                                        Err(error) => WatchState::Error {
                                            issue_id: write_issue,
                                            message: if error.kind() == ErrorKind::UnknownOutcome {
                                                "Jira may have changed your watch status. Reload watch status before another change.".to_owned()
                                            } else {
                                                format!("Watch status unchanged. {}", recovery_guidance(error.kind()))
                                            },
                                            unknown: error.kind() == ErrorKind::UnknownOutcome,
                                        },
                                    });
                                }
                            }));
                    },
                )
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

fn transition_control(context: WorkspaceContext) -> impl IntoElement {
    let issue_state = context.issue_state;
    let detail = issue_state.detail;
    let workspace = context.workspace;
    let owner = issue_state.owner;
    let state = issue_state.transitions;
    let request_generation = issue_state.generation;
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
                TransitionState::Idle | TransitionState::Ready { .. }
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
                issue_action(label)
                    .on_press(move || {
                        let Some(workspace) = workspace.get() else {
                            state.set(TransitionState::Error {
                                issue_id: issue_id.clone(),
                                message: "Connect to Jira to load status changes.".to_owned(),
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
                                    Err(error) => TransitionState::Error {
                                        issue_id: request_id,
                                        message: format!("Couldn’t load status changes. {}", recovery_guidance(error.kind())),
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
                    issue_action("Dismiss status error")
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
            TransitionState::Ready { issue_id: ready_id, items }
                if ready_id == issue_id && items.is_empty() => view()
                .flex_col()
                .gap_1()
                .child(text("No status changes are available for this issue. Check its workflow or your Jira permissions."))
                .child(issue_action("Close status options")
                    .on_press(move || state.set(TransitionState::Idle))
                    .child(text("Close")))
                .into_element(),
            TransitionState::Ready {
                issue_id: ready_id,
                items,
            } if ready_id == issue_id => view()
                .flex_col()
                .gap_1()
                .child(text("Available status changes").font_weight(FontWeight(600)))
                .children(items.into_iter().map(|transition| {
                    let label = format!("{} → {}", transition.name, transition.to.name);
                    let write_issue = issue_id.clone();
                    confirm_action(label.clone(), format!("Choose status change {label}"),
                        format!("Move {issue_key} to {}?", transition.to.name),
                        "Change status", || true, String::new, move |_| {
                        let write_id = write_issue.clone();
                        if detail.with(|detail| detail.issue_id.as_ref() != Some(&write_id))
                            || !matches!(state.get(), TransitionState::Ready { issue_id, items } if issue_id == write_id && items.contains(&transition)) {
                            return;
                        }
                        let transition_id = transition.id.clone();
                        state.set(TransitionState::Submitting { issue_id: write_id.clone(), transition_id: transition_id.clone() });
                        let Some(workspace) = workspace.get() else {
                            state.set(TransitionState::Error { issue_id: write_id, message: "Connect to Jira to change the status.".to_owned(), unknown: false });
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
                                        finish_confirmed_edit(context, &write_id, refreshed, "Status changed.");
                                        state.set(TransitionState::Idle);
                                    }
                                    Err(error) => {
                                        let unknown = error.kind() == ErrorKind::UnknownOutcome;
                                        state.set(TransitionState::Error {
                                            issue_id: write_id,
                                            message: if unknown {
                                                format!("Jira may have changed the status to {transition_name}. Refresh the issue before another change.")
                                            } else {
                                                format!("Status unchanged. {}", recovery_guidance(error.kind()))
                                            },
                                            unknown,
                                        });
                                    }
                                }
                            }
                        }));
                    })
                }))
                .into_element(),
            TransitionState::Submitting {
                issue_id: posting_id,
                ..
            } if posting_id == issue_id => text("Changing status…").into_element(),
            _ => text("Status controls are updating.").into_element(),
        }
    })
}

fn assignee_control(context: WorkspaceContext) -> impl IntoElement {
    let issue_state = context.issue_state;
    let detail = issue_state.detail;
    let owner = issue_state.owner;
    let request_generation = issue_state.generation;
    let workspace = context.workspace;
    let state = issue_state.assignee;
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
                AssigneeState::Idle | AssigneeState::Choosing { .. }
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
                issue_action(label)
                    .on_press(move || {
                        state.set(AssigneeState::Choosing {
                            issue_id: issue_id.clone(),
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
                    issue_action("Dismiss assignee error")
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
            } if choosing_id == issue_id => assignee::picker(context, issue_id, issue_key),
            AssigneeState::Submitting {
                issue_id: posting_id,
                ..
            } if posting_id == issue_id => text("Changing assignee…").into_element(),
            _ => text("Assignee controls are updating.").into_element(),
        }
    })
}
