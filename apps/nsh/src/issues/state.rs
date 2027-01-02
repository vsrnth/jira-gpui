//! Account-scoped issue navigation and write recovery. The workspace owner
//! survives a change of section, unlike the currently mounted detail view.
use std::collections::{HashMap, HashSet};

use super::*;

#[derive(Clone, Default, Eq, PartialEq)]
pub(super) struct CommentDraft {
    pub(super) body: String,
    /// The row the user selected and the Jira root at the time of selection.
    pub(super) parent_id: Option<String>,
    pub(super) thread_id: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct IssueState {
    pub(super) owner: Owner,
    pub(super) query: Signal<String>,
    pub(super) filter: Signal<StatusFilter>,
    pub(super) selected: Signal<Option<IssueId>>,
    pub(super) detail: Signal<DetailState>,
    pub(super) lookup: Signal<String>,
    pub(super) generation: Signal<u64>,
    pub(super) cancellation: Signal<Option<CancellationToken>>,
    pub(super) watch: Signal<WatchState>,
    pub(super) transitions: Signal<TransitionState>,
    pub(super) assignee: Signal<AssigneeState>,
    pub(super) images: Signal<Vec<(String, ImageSrc)>>,
    pub(super) compact_detail: Signal<bool>,
    pub(super) composer: Signal<bool>,
    pub(super) comment_options: Signal<bool>,
    pub(super) comments_open: Signal<bool>,
    pub(super) drafts: Signal<HashMap<IssueId, CommentDraft>>,
    pub(super) parked: Signal<HashMap<IssueId, Vec<CommentDraft>>>,
    pub(super) posts: Signal<HashMap<IssueId, CommentPostState>>,
    pub(super) pending_watch: Signal<HashSet<IssueId>>,
}

impl IssueState {
    pub(crate) fn new() -> Self {
        Self {
            owner: Owner::current(),
            query: signal(String::new()),
            filter: signal(StatusFilter::ALL),
            selected: signal(None),
            detail: signal(DetailState::default()),
            lookup: signal(String::new()),
            generation: signal(0),
            cancellation: signal_with(None, SignalEquals::Never),
            watch: signal(WatchState::Idle),
            transitions: signal(TransitionState::Idle),
            assignee: signal(AssigneeState::Idle),
            images: signal_with(Vec::new(), SignalEquals::Never),
            compact_detail: signal(false),
            composer: signal(false),
            comment_options: signal(false),
            comments_open: signal(true),
            drafts: signal(HashMap::new()),
            parked: signal(HashMap::new()),
            posts: signal(HashMap::new()),
            pending_watch: signal(HashSet::new()),
        }
    }

    pub(crate) fn has_drafts(&self) -> bool {
        self.parked.with_untracked(|parked| !parked.is_empty())
            || self
                .drafts
                .with_untracked(|drafts| drafts.values().any(|draft| !draft.body.is_empty()))
    }

    pub(crate) fn clear(&self) {
        self.cancel_request();
        self.query.set(String::new());
        self.filter.set(StatusFilter::ALL);
        self.drafts.set(HashMap::new());
        self.parked.set(HashMap::new());
        self.posts.set(HashMap::new());
        self.pending_watch.set(HashSet::new());
        self.comments_open.set(true);
        self.select(None);
        self.detail.set(DetailState::default());
    }

    pub(super) fn cancel_request(self) {
        if let Some(cancel) = self.cancellation.get_untracked() {
            cancel.cancel();
        }
        self.cancellation.set(None);
        self.generation
            .update(|value| *value = value.wrapping_add(1));
        self.lookup.set(String::new());
    }

    pub(super) fn select(self, id: Option<IssueId>) {
        self.watch.set(WatchState::Idle);
        self.transitions.set(TransitionState::Idle);
        self.assignee.set(AssigneeState::Idle);
        self.images.set(Vec::new());
        self.comment_options.set(false);
        let has_draft = id.as_ref().is_some_and(|id| {
            self.drafts.with_untracked(|drafts| drafts.contains_key(id))
                || self.posts.with_untracked(|posts| posts.contains_key(id))
        });
        self.composer.set(has_draft);
        if has_draft {
            self.comments_open.set(true);
        }
        self.compact_detail.set(id.is_some());
        self.selected.set(id);
    }

    pub(super) fn reply_target(self, id: IssueId) -> Memo<Option<String>> {
        computed(move || {
            self.drafts
                .with(|drafts| drafts.get(&id).and_then(|draft| draft.parent_id.clone()))
        })
    }

    pub(super) fn edit_draft(self, id: &IssueId, edit: impl FnOnce(&mut CommentDraft)) {
        self.drafts.update(|drafts| {
            let draft = drafts.entry(id.clone()).or_default();
            edit(draft);
            if draft.body.is_empty() && draft.parent_id.is_none() {
                drafts.remove(id);
            }
        });
    }

    pub(super) fn clear_draft(self, id: &IssueId) {
        self.drafts.update(|drafts| {
            drafts.remove(id);
        });
    }

    /// Only the active editor participates in confirmation and post recovery.
    /// Keep other unsent text bound to its original row until explicitly resumed.
    pub(super) fn close_composer(self, id: &IssueId) {
        if let Some(draft) = self.drafts.with_untracked(|map| map.get(id).cloned())
            && !draft.body.is_empty()
        {
            self.parked
                .update(|map| map.entry(id.clone()).or_default().push(draft));
        }
        self.clear_draft(id);
        self.composer.set(false);
    }

    pub(super) fn open_composer(self, id: &IssueId) {
        if !self.composer.get_untracked() {
            self.activate_draft(id, None, None);
        }
    }

    pub(super) fn activate_draft(
        self,
        id: &IssueId,
        parent_id: Option<String>,
        thread_id: Option<String>,
    ) {
        if self.composer.get_untracked() {
            self.close_composer(id);
        }
        let mut restored = None;
        self.parked.update(|map| {
            if let Some(saved) = map.get_mut(id)
                && let Some(index) = saved.iter().position(|d| d.parent_id == parent_id)
            {
                restored = Some(saved.remove(index));
                if saved.is_empty() {
                    map.remove(id);
                }
            }
        });
        self.edit_draft(id, |draft| {
            *draft = restored.unwrap_or_else(|| CommentDraft {
                parent_id,
                thread_id,
                ..Default::default()
            });
        });
        self.composer.set(true);
    }

    pub(super) fn post_state(self, id: &IssueId) -> CommentPostState {
        self.posts
            .with(|posts| posts.get(id).cloned().unwrap_or(CommentPostState::Idle))
    }

    pub(super) fn set_post(self, id: &IssueId, state: CommentPostState) {
        self.posts.update(|posts| {
            if state == CommentPostState::Idle {
                posts.remove(id);
            } else {
                posts.insert(id.clone(), state);
            }
        });
    }
}
