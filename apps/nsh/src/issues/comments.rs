//! Drafts and post receipts belong to the session and issue, independently
//! of whether its composer is currently mounted.
use std::rc::Rc;

use super::*;
use crate::presentation::CommentViewModel;

fn body_valid(body: &str) -> bool {
    let body = body.trim();
    !body.is_empty() && body.len() <= MAX_COMMENT_BYTES && body.chars().count() <= MAX_COMMENT_CHARS
}

fn character_count(body: &str) -> String {
    let count = body.trim().chars().count();
    match count.saturating_sub(MAX_COMMENT_CHARS) {
        0 => format!("{count} / {MAX_COMMENT_CHARS} characters"),
        1 => "1 character over the limit".to_owned(),
        excess => format!("{excess} characters over the limit"),
    }
}

/// Only an explicit write or reply action should move focus. A draft restored by
/// selecting an issue or by a refresh must leave keyboard navigation alone.
#[derive(Clone, Copy)]
pub(super) struct EditorFocus {
    panel: ElementRef,
    input: ElementRef,
    pending: Stored<bool>,
}

impl EditorFocus {
    pub(super) fn new() -> Self {
        Self {
            panel: element_ref(),
            input: element_ref(),
            pending: stored(false),
        }
    }

    pub(super) fn request(self) {
        if self.input.node().is_none() {
            self.pending.replace(true);
            return;
        }
        self.input.focus();
        self.panel.reveal(
            RevealOptions::default()
                .vertical(ScrollAlignment::Nearest)
                .animated(false),
        );
    }
}

fn snapshot<'a>(detail: &'a DetailState, id: &IssueId) -> Option<&'a IssueDetail> {
    detail.detail.as_ref().filter(|d| {
        detail.complete && detail.issue_id.as_ref() == Some(id) && &d.core.issue.id == id
    })
}

fn reply_root(detail: &DetailState, id: &IssueId, target: &str) -> Option<String> {
    crate::presentation::comment_thread_root(&snapshot(detail, id)?.comments, target)
}

// Never silently retarget a draft if an ancestor disappeared or changed.
fn valid_target(
    detail: &DetailState,
    id: &IssueId,
    parent_id: Option<&str>,
    thread_id: Option<&str>,
) -> bool {
    match (parent_id, thread_id) {
        (None, None) => snapshot(detail, id).is_some(),
        (Some(target), Some(root)) => reply_root(detail, id, target).as_deref() == Some(root),
        _ => false,
    }
}

pub(super) fn reply_action(
    state: IssueState,
    id: IssueId,
    focus: EditorFocus,
) -> Rc<dyn Fn(String)> {
    Rc::new(move |parent_id| {
        if state.selected.get().as_ref() != Some(&id)
            || state.post_state(&id) != CommentPostState::Idle
        {
            return;
        }
        let Some(root) = state
            .detail
            .with_untracked(|detail| reply_root(detail, &id, &parent_id))
        else {
            return;
        };
        let same_target = state.drafts.with(|drafts| {
            drafts
                .get(&id)
                .is_some_and(|draft| draft.parent_id.as_ref() == Some(&parent_id))
        });
        if same_target {
            focus.request();
        } else {
            // Changing the target remounts the editor and its bound confirmation.
            focus.pending.replace(true);
            state.activate_draft(&id, Some(parent_id), Some(root));
        }
    })
}

// A missing or ambiguous row no longer has an inline slot. Its text must
// remain recoverable above the comments, with posting disabled.
fn belongs_here(slot: Option<&str>, target: Option<&str>, comments: &[CommentViewModel]) -> bool {
    match (slot, target) {
        (Some(row), _) => Some(row) == target,
        (None, None) => true,
        (None, Some(row)) => !comments.iter().any(|c| c.id == row && c.can_reply()),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn composer(
    context: WorkspaceContext,
    id: IssueId,
    key: String,
    complete: bool,
    focus: EditorFocus,
    comments: Rc<Vec<CommentViewModel>>,
    reply_target: Memo<Option<String>>,
    slot: Option<String>,
) -> AnyElement {
    let state = context.issue_state;
    // A different issue finishing a post must not remount the active editor.
    let post_id = id.clone();
    let post_state = computed(move || state.post_state(&post_id));
    dynamic(move || {
        if !complete || !state.comments_open.get() {
            return view().into_element();
        }
        let mut panel = view().flex_col().min_w(px(0.));
        let panel = state.parked.with(|parked| {
            for draft in parked
                .get(&id)
                .into_iter()
                .flatten()
                .filter(|d| belongs_here(slot.as_deref(), d.parent_id.as_deref(), &comments))
            {
                let target = draft.parent_id.clone();
                let resume_id = id.clone();
                let label = if slot.is_none() && target.is_some() {
                    "Resume draft · Original comment unavailable"
                } else {
                    "Resume draft"
                };
                panel = panel.child(
                    issue_action(label)
                        .self_start()
                        .disabled(move || post_state.get() != CommentPostState::Idle)
                        .on_press(move || {
                            if state.post_state(&resume_id) == CommentPostState::Idle
                                && state.selected.get().as_ref() == Some(&resume_id)
                            {
                                focus.pending.replace(true);
                                state.activate_draft(&resume_id, target.clone(), None);
                            }
                        })
                        .child(text(label).text_color(ACCENT_TEXT)),
                );
            }
            panel
        });
        let parent_id = reply_target.get();
        if !state.composer.get() || !belongs_here(slot.as_deref(), parent_id.as_deref(), &comments)
        {
            return panel.into_element();
        }
        panel
            .child(match post_state.get() {
                CommentPostState::Posting { .. } => text("Posting comment…").into_element(),
                CommentPostState::Error {
                    message, unknown, ..
                } => {
                    let id = id.clone();
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text(message))
                        .child(if unknown {
                            issue_action("Refresh issue before comment retry")
                                .test_id("issue-comment-refresh")
                                .disabled(move || state.detail.with(|detail| detail.loading))
                                .on_press(move || recover(context, id.clone()))
                                .child(text("Refresh issue"))
                                .into_element()
                        } else {
                            issue_action("Edit comment after failure")
                                .on_press(move || state.set_post(&id, CommentPostState::Idle))
                                .child(text("Edit comment"))
                                .into_element()
                        })
                        .into_element()
                }
                CommentPostState::Idle => {
                    let thread_id = state
                        .drafts
                        .with_untracked(|drafts| drafts.get(&id).and_then(|d| d.thread_id.clone()));
                    let parent = parent_id
                        .as_ref()
                        .filter(|_| {
                            state.detail.with_untracked(|detail| {
                                valid_target(
                                    detail,
                                    &id,
                                    parent_id.as_deref(),
                                    thread_id.as_deref(),
                                )
                            })
                        })
                        .and_then(|target| {
                            comments.iter().find(|c| &c.id == target && c.can_reply())
                        });
                    let root = thread_id
                        .as_ref()
                        .and_then(|root| comments.iter().find(|c| &c.id == root));
                    editor(context, id.clone(), &key, focus, parent_id, parent, root)
                }
            })
            .into_element()
    })
    .into_element()
}

fn excerpt(value: &str) -> String {
    let mut chars = value.trim().chars();
    let mut preview: String = chars
        .by_ref()
        .take(90)
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
}

fn editor(
    context: WorkspaceContext,
    id: IssueId,
    key: &str,
    focus: EditorFocus,
    parent_id: Option<String>,
    parent: Option<&CommentViewModel>,
    root: Option<&CommentViewModel>,
) -> AnyElement {
    let state = context.issue_state;
    let draft_id = id.clone();
    let draft = computed(move || {
        state.drafts.with(|drafts| {
            drafts
                .get(&draft_id)
                .map(|draft| draft.body.clone())
                .unwrap_or_default()
        })
    });
    let edit_id = id.clone();
    let post_id = id.clone();
    let replying = parent_id.is_some();
    let target_available = !replying || parent.is_some();
    let review = if replying {
        "Review reply"
    } else {
        "Review comment"
    };
    let confirm = if replying {
        "Post reply"
    } else {
        "Post comment"
    };
    let (title, question) = match parent {
        Some(comment) => {
            let preview = excerpt(&comment.body);
            let author = excerpt(&comment.author);
            let location = root
                .filter(|r| r.id != comment.id)
                .map(|r| format!(" in {}’s thread", excerpt(&r.author)))
                .unwrap_or_default();
            (
                format!("Replying to {author}"),
                format!("Post reply to {author}{location} on {key}?\n“{preview}”"),
            )
        }
        None if replying => ("Original comment unavailable".to_owned(), String::new()),
        None => (
            "Add comment".to_owned(),
            format!("Post this comment to {key}?"),
        ),
    };
    let unavailable = (!target_available).then(|| {
        let can_convert = state.parked.with_untracked(|map| {
            !map.get(&id)
                .into_iter()
                .flatten()
                .any(|draft| draft.parent_id.is_none())
        });
        let convert_id = id.clone();
        if can_convert {
            issue_action("Use as new comment")
                .self_start()
                .on_press(move || {
                    focus.pending.replace(true);
                    state.edit_draft(&convert_id, |draft| {
                        draft.parent_id = None;
                        draft.thread_id = None;
                    });
                })
                .child(text("Use as new comment"))
                .into_element()
        } else {
            text("This reply can’t be posted. Copy the text to reuse it in another comment.")
                .text_size(px(13.))
                .text_color(SECONDARY_TEXT)
                .into_element()
        }
    });
    let close_id = id.clone();
    let close = move || {
        if state.selected.get().as_ref() == Some(&close_id)
            && state.post_state(&close_id) == CommentPostState::Idle
        {
            focus.pending.replace(false);
            state.close_composer(&close_id);
        }
    };
    let escape = close.clone();
    // An editor can remain mounted behind a dialog or when the user
    // moves to another pane. Leave Escape to the focused surface.
    let focused = signal(false);
    effect(move || {
        if !focused.get() {
            return;
        }
        let escape = escape.clone();
        on_key_with(
            "escape",
            KeyOptions {
                when: nsh_core::keymap::When::Always,
                ..Default::default()
            },
            move |_| escape(),
        );
    });
    let heading = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text(title)
                .min_w(px(0.))
                .flex_1()
                .font_weight(FontWeight(600))
                .text_size(px(13.))
                .text_color(ACCENT_TEXT),
        )
        .child(
            button()
                .min_w(px(28.))
                .min_h(px(28.))
                .items_center()
                .justify_center()
                .accessibility_label(if replying {
                    "Close reply"
                } else {
                    "Close comment"
                })
                .tooltip(crate::layout::hint("Close editor (Esc)"))
                .rounded_md()
                .app_class("hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary")
                .on_press(close)
                .child(text("×").text_color(SECONDARY_TEXT).text_size(px(18.))),
        );
    let heading = if replying {
        heading.test_id("issue-reply-context")
    } else {
        heading
    };
    view()
        .test_id("issue-comment-editor")
        .element_ref(&focus.panel)
        .on_layout(move |_: &Bounds<Points>| {
            if focus.pending.replace(false) {
                focus.request();
            }
        })
        .flex_col()
        .gap_2()
        .min_w(px(0.))
        .p_2()
        .rounded_md()
        .bg(SELECTED)
        .border_1()
        .border_color(HAIRLINE)
        .child(heading)
        .child(unavailable)
        .child(
            input()
                .test_id("issue-comment-text")
                .element_ref(&focus.input)
                .on_focus(move || focused.set(true))
                .on_blur(move || focused.set(false))
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .label("Comment text")
                .placeholder(if replying {
                    "Write a reply"
                } else {
                    "Write a Jira comment"
                })
                .multiline(true)
                .min_h(px(80.))
                .bg(PANEL)
                .border_1()
                .border_color(crate::layout::CONTROL_OUTLINE)
                .rounded_md()
                .p_2()
                .value(move || draft.get())
                .on_change(move |value: &str| {
                    state.edit_draft(&edit_id, |draft| value.clone_into(&mut draft.body))
                }),
        )
        .child(
            text(move || character_count(&draft.get()))
                .test_id("issue-comment-count")
                .tabular_nums()
                .text_size(px(12.))
                .text_color(move || nsh_base::theme().muted_foreground),
        )
        .child(
            view()
                .test_id("issue-comment-actions")
                .flex_row()
                .justify_end()
                .child(confirmation::confirm_button(
                    button()
                        .accessibility_label(review)
                        .rounded_md()
                        .min_h(px(30.))
                        .items_center()
                        .justify_center()
                        .px_2()
                        .bg(ACCENT_TEXT)
                        .text_color(PANEL)
                        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                        .child(text(review).text_size(px(12.)).font_weight(FontWeight(600))),
                    question,
                    confirm,
                    move || target_available && body_valid(&draft.get()),
                    move || draft.get().trim().to_owned(),
                    move |body| post(context, post_id.clone(), body, parent_id.clone()),
                )),
        )
        .into_element()
}

fn post(context: WorkspaceContext, id: IssueId, body: String, parent_id: Option<String>) {
    let state = context.issue_state;
    let generation = state.generation.get();
    let session = context.generation.get();
    let thread_id = state
        .drafts
        .with_untracked(|drafts| drafts.get(&id).and_then(|d| d.thread_id.clone()));
    if !body_valid(&body)
        || state.selected.get().as_ref() != Some(&id)
        || !state
            .detail
            .with(|detail| valid_target(detail, &id, parent_id.as_deref(), thread_id.as_deref()))
        || !state.drafts.with(|drafts| {
            drafts
                .get(&id)
                .is_some_and(|draft| draft.body.trim() == body && draft.parent_id == parent_id)
        })
        || state.post_state(&id) != CommentPostState::Idle
    {
        return;
    }
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    if workspace.issue_write_requires_refresh(&id) {
        state.set_post(
            &id,
            CommentPostState::Error {
                issue_id: id.clone(),
                message: "Refresh the issue before posting a comment.".to_owned(),
                unknown: true,
            },
        );
        return;
    }
    state.set_post(
        &id,
        CommentPostState::Posting {
            issue_id: id.clone(),
        },
    );
    Owner::detached().run(|| {
        spawn(async move {
            let result = workspace
                .create_comment(id.clone(), body, thread_id, &CancellationToken::new())
                .await;
            if !finish_post(context, &id, session, result.map(|_| ())) {
                return;
            }
            let refreshed = workspace
                .fetch_issue_detail(IssueLocator::Id(id.clone()), &CancellationToken::new())
                .await;
            if state.owner.is_live()
                && comment_completion_is_current(
                    state.generation.get(),
                    generation,
                    context.generation.get(),
                    session,
                    state.selected.get().as_ref(),
                    &id,
                )
                && state
                    .detail
                    .with(|detail| detail.issue_id.as_ref() == Some(&id))
            {
                let refreshed = apply_issue_recovery_result(state.detail, &id, refreshed);
                context.status.set(
                    if refreshed {
                        "Comment posted."
                    } else {
                        "Comment posted. Refresh to see the latest comments."
                    }
                    .to_owned(),
                );
            }
        })
    });
}

/// Resolve the account-scoped receipt independently of the current view.
/// The caller may refresh a confirmed success, never repeat a write.
fn finish_post(
    context: WorkspaceContext,
    id: &IssueId,
    session: u64,
    result: Result<(), jira_application::ApplicationError>,
) -> bool {
    let state = context.issue_state;
    if !state.owner.is_live()
        || context.generation.get() != session
        || !matches!(state.post_state(id), CommentPostState::Posting { issue_id } if &issue_id == id)
    {
        return false;
    }
    if let Err(error) = result {
        let message = match error.kind() {
            ErrorKind::UnknownOutcome => "Jira’s response was unclear. Refresh and check for your comment before posting again.".to_owned(),
            ErrorKind::Authentication => "Comment not posted. Copy your draft before signing in again with a valid API token.".to_owned(),
            ErrorKind::InvalidInput => "Comment not posted. Review your draft and edit the text before trying again.".to_owned(),
            kind => format!("Comment not posted. Your draft is still here. {}", recovery_guidance(kind)),
        };
        state.set_post(
            id,
            CommentPostState::Error {
                issue_id: id.clone(),
                message,
                unknown: error.kind() == ErrorKind::UnknownOutcome,
            },
        );
        return false;
    }
    state.clear_draft(id);
    state.set_post(id, CommentPostState::Idle);
    if state.selected.get().as_ref() == Some(id) {
        state.composer.set(false);
    }
    true
}

fn recover(context: WorkspaceContext, id: IssueId) {
    let state = context.issue_state;
    let previous = state.detail.get();
    if previous.loading
        || previous.issue_id.as_ref() != Some(&id)
        || !matches!(
            state.post_state(&id),
            CommentPostState::Error { unknown: true, .. }
        )
    {
        return;
    }
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    let generation = state.generation.get();
    let cancellation = state.cancellation.get().unwrap_or_default();
    state.detail.set(DetailState {
        loading: true,
        error: None,
        ..previous.clone()
    });
    state.owner.run(|| {
        spawn(async move {
            let refreshed = workspace
                .fetch_issue_detail(IssueLocator::Id(id.clone()), &cancellation)
                .await;
            if !state.owner.is_live()
                || state.generation.get() != generation
                || state.selected.get().as_ref() != Some(&id)
            {
                return;
            }
            match refreshed {
                Ok(value)
                    if value.core.issue.id == id
                        && !workspace.issue_write_requires_refresh(&id) =>
                {
                    state.detail.set(DetailState {
                        issue_id: Some(id.clone()),
                        detail: Some(value),
                        complete: true,
                        ..DetailState::default()
                    });
                    // Keep the draft for comparison. Reposting still requires a new confirmation.
                    state.set_post(&id, CommentPostState::Idle);
                    context.status.set(
                        "Issue refreshed. Check the comments before posting again.".to_owned(),
                    );
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        jira_application::ErrorKind::Authorization
                            | jira_application::ErrorKind::Authentication
                            | jira_application::ErrorKind::NotFound
                    ) =>
                {
                    state
                        .detail
                        .set(failed_detail_read_state(previous, id, true));
                }
                _ => {
                    let (restored, locked) = failed_comment_recovery_refresh(previous, id.clone());
                    state.detail.set(restored);
                    state.set_post(&id, locked);
                }
            }
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_require_the_same_unambiguous_thread_on_the_current_issue() {
        let issue = crate::sample_data::sample_issues().remove(1);
        let id = issue.id.clone();
        let mut state = DetailState {
            issue_id: Some(id.clone()),
            complete: true,
            detail: Some(IssueDetail::new(
                jira_domain::IssueDetailCore::new(issue, vec![]),
                crate::sample_data::package_comments(),
            )),
            ..Default::default()
        };
        assert!(valid_target(&state, &id, Some("10001"), Some("10001")));
        assert!(valid_target(&state, &id, Some("10002"), Some("10001")));
        assert!(!valid_target(&state, &id, Some("10002"), Some("10003")));
        assert!(!valid_target(&state, &id, Some("10002"), None));
        assert!(!valid_target(&state, &id, Some("missing"), Some("10001")));
        assert!(!valid_target(
            &state,
            &IssueId::new("other").unwrap(),
            Some("10001"),
            Some("10001")
        ));
        let comments = &mut state.detail.as_mut().unwrap().comments;
        comments.extend(crate::sample_data::package_comments());
        assert!(!valid_target(&state, &id, Some("10002"), Some("10001")));
    }

    #[test]
    fn review_validates_the_trimmed_preview_in_unicode_characters() {
        assert!(!body_valid("\n\t "));
        assert!(body_valid(&"😀".repeat(MAX_COMMENT_CHARS)));
        assert!(!body_valid(&"a".repeat(MAX_COMMENT_CHARS + 1)));
        assert_eq!(
            character_count(&"😀".repeat(MAX_COMMENT_CHARS + 1)),
            "1 character over the limit"
        );
        assert_eq!(
            character_count(&"a".repeat(MAX_COMMENT_CHARS + 2)),
            "2 characters over the limit"
        );
    }
}

#[cfg(all(test, feature = "ui-automation"))]
mod fixtures {
    use super::*;
    use nsh_core::platform::{Idiom, Os};
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::windowed_root;

    #[component]
    fn PostFixture() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let state = context.issue_state;
        let mut issues = crate::sample_data::sample_issues();
        let first = issues.remove(0);
        let other = issues.remove(0);
        let id = first.id.clone();
        let key = first.key.to_string();
        let snapshot = IssueDetail::new(
            jira_domain::IssueDetailCore::new(first, Vec::new()),
            Vec::new(),
        );
        let (detail, fetch) = initial_issue_detail_state(id.clone(), Some((snapshot, true)), None);
        assert!(!fetch);
        let cached = detail.clone();
        publish_lookup(state, detail);
        state.edit_draft(&id, |draft| draft.body = "A draft".to_owned());
        state.composer.set(true);
        let start_id = id.clone();
        let done_id = id.clone();
        let failed_id = id.clone();
        let offline_id = id.clone();
        let reopen_id = id.clone();
        let identity = id.clone();
        view()
            .flex_col()
            .gap_2()
            .child(text(move || {
                if state.selected.get().as_ref() == Some(&identity) {
                    "Exact issue"
                } else {
                    "Another issue"
                }
            }))
            .child(
                button()
                    .test_id("begin")
                    .child(text("Begin post"))
                    .on_press(move || {
                        state.set_post(
                            &start_id,
                            CommentPostState::Posting {
                                issue_id: start_id.clone(),
                            },
                        );
                    }),
            )
            .child(
                button()
                    .test_id("success")
                    .child(text("Complete"))
                    .on_press(move || {
                        finish_post(context, &done_id, 0, Ok(()));
                    }),
            )
            .child(
                button()
                    .test_id("failure")
                    .child(text("Uncertain"))
                    .on_press(move || {
                        finish_post(
                            context,
                            &failed_id,
                            0,
                            Err(jira_application::ApplicationError::new(
                                jira_application::ErrorKind::UnknownOutcome,
                                "fixture response lost",
                            )),
                        );
                    }),
            )
            .child(
                button()
                    .test_id("offline")
                    .child(text("Offline"))
                    .on_press(move || {
                        finish_post(
                            context,
                            &offline_id,
                            0,
                            Err(jira_application::ApplicationError::new(
                                ErrorKind::Offline,
                                "fixture transport error",
                            )),
                        );
                    }),
            )
            .child(
                button()
                    .test_id("away")
                    .child(text("Other issue"))
                    .on_press(move || {
                        state.cancel_request();
                        state.select(Some(other.id.clone()));
                    }),
            )
            .child(
                button()
                    .test_id("reopen")
                    .child(text("Cached detail"))
                    .on_press(move || {
                        state.cancel_request();
                        state.select(Some(reopen_id.clone()));
                        state.detail.set(cached.clone());
                    }),
            )
            .child(
                button()
                    .test_id("logout")
                    .child(text("End session"))
                    .on_press(move || context.clear_session()),
            )
            .child(composer(
                context,
                id.clone(),
                key,
                true,
                EditorFocus::new(),
                Rc::new(Vec::new()),
                state.reply_target(id),
                None,
            ))
    }

    fn fixture(root: Root, os: Os) -> nsh_testing::Headless {
        let mut config = EngineConfig::new(root);
        config.environment.os = os;
        config.environment.idiom = Idiom::Desktop;
        config.viewport = Size::new(px(390.), px(680.));
        config.environment.window = config.viewport;
        crate::ui_test::start(config).expect("isolated issue fixture")
    }

    #[test]
    fn successful_exact_lookup_finishes_post_even_after_reselection() -> Result<(), String> {
        let mut app = fixture(windowed_root::<PostFixture>(), Os::MacOs);
        app.wait_for("text:Exact issue")?;
        app.press("id:begin")?;
        app.wait_for("text:Posting comment…")?;
        app.press("id:away")?;
        app.press("id:reopen")?;
        assert!(app.screen().matches("text:Posting comment…")?);
        app.press("id:success")?;
        app.wait_for_gone("text:Posting comment…", std::time::Duration::from_secs(2))?;
        assert!(!app.screen().matches("id:issue-comment-editor")?);
        Ok(())
    }

    #[test]
    fn definite_failure_explains_recovery_and_keeps_the_draft() -> Result<(), String> {
        let mut app = fixture(windowed_root::<PostFixture>(), Os::MacOs);
        app.wait_for("id:issue-comment-editor")?;
        app.press("id:begin")?;
        app.press("id:offline")?;
        app.wait_for("text:Comment not posted. Your draft is still here. Check your connection and try again.")?;
        assert!(!app.screen().matches("id:issue-comment-refresh")?);
        app.press("label:Edit comment after failure")?;
        assert_eq!(
            app.screen().input_text("id:issue-comment-text")?,
            Some("A draft")
        );
        Ok(())
    }

    #[test]
    fn uncertain_response_while_away_locks_reopened_fresh_cache() -> Result<(), String> {
        let mut app = fixture(windowed_root::<PostFixture>(), Os::Linux);
        app.wait_for("id:issue-comment-editor")?;
        app.press("id:begin")?;
        app.press("id:away")?;
        app.press("id:failure")?;
        app.press("id:reopen")?;
        app.wait_for("label:Refresh issue before comment retry")?;
        assert!(!app.screen().matches("label:Review comment")?);
        app.press("id:issue-comment-refresh")?;
        assert!(app.screen().matches("id:issue-comment-refresh")?);
        app.press("id:logout")?;
        app.press("id:reopen")?;
        assert!(!app.screen().matches("id:issue-comment-refresh")?);
        assert!(!app.screen().matches("id:issue-comment-editor")?);
        Ok(())
    }

    #[component]
    fn DialogFixture() -> impl IntoElement {
        let posts = signal(0);
        view()
            .flex_col()
            .child(confirm_action(
                "Review comment".to_owned(),
                "Review comment".to_owned(),
                "Post this comment to DESK-184?".to_owned(),
                "Post comment",
                || true,
                || "Please double-check.".to_owned(),
                move |_| posts.update(|count| *count += 1),
            ))
            .child(
                button()
                    .child(text("Outside dialog"))
                    .on_press(move || posts.set(99)),
            )
            .child(text(move || format!("Posted {}", posts.get())))
    }

    #[test]
    fn keyboard_focus_stays_in_review_and_returns_after_escape() -> Result<(), String> {
        for os in [Os::MacOs, Os::Linux] {
            let mut app = fixture(windowed_root::<DialogFixture>(), os);
            app.wait_for("label:Review comment")?;
            app.press_keys(&["tab", "return"])?;
            app.wait_for("id:issue-confirmation")?;
            assert!(
                app.screen()
                    .matches("label:Post this comment to DESK-184?")?
            );
            assert!(
                app.screen()
                    .matches("id:issue-confirmation >> text:Please double-check.")?
            );
            for node in app.screen().layout_nodes().iter().filter(|node| {
                matches!(
                    node.test_id.as_deref(),
                    Some("issue-confirmation" | "issue-confirmation-body" | "issue-confirm-accept")
                )
            }) {
                assert!(
                    node.bounds.size.height.0 > 0. && node.bounds.size.width.0 > 0.,
                    "{:?}",
                    node.bounds
                );
                assert!(
                    node.bounds.origin.x.0 >= 0.
                        && node.bounds.origin.x.0 + node.bounds.size.width.0 <= 390.5
                );
            }
            app.press_key("escape")?;
            app.wait_for_gone("id:issue-confirmation", std::time::Duration::from_secs(2))?;
            app.press_key("return")?;
            app.wait_for("id:issue-confirmation")?;
            // NSH focuses the first action on presentation. An immediate Return
            // must cancel, even if the user repeats the opener's activation.
            app.press_key("return")?;
            app.wait_for_gone("id:issue-confirmation", std::time::Duration::from_secs(2))?;
            assert!(app.screen().matches("text:Posted 0")?);
            app.press_key("return")?;
            app.wait_for("id:issue-confirmation")?;
            // Tab wraps from Post back to Cancel without reaching the outside control.
            app.press_keys(&["tab", "tab", "return"])?;
            app.wait_for_gone("id:issue-confirmation", std::time::Duration::from_secs(2))?;
            assert!(app.screen().matches("text:Posted 0")?);
            app.press_key("return")?;
            app.wait_for("id:issue-confirmation")?;
            app.press_key("tab")?;
            app.press_keys(&["return", "return"])?;
            app.wait_for("text:Posted 1")?;
        }
        Ok(())
    }
}
