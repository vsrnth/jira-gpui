//! Confirmation state for Jira's narrowly permitted issue writes.

use jira_application::{ErrorKind, IssueTransition};
use jira_domain::IssueId;

/// Only show safe recovery instructions, never Jira's raw error or a request body.
/// An uncertain write has its own refresh-only path in each control.
pub(super) fn recovery_guidance(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Authentication => "Sign in again with a valid API token.",
        ErrorKind::Authorization => "Check your Jira permissions and API token scopes.",
        ErrorKind::Offline => "Check your connection and try again.",
        ErrorKind::RateLimited => "Jira’s request limit was reached. Wait a moment and try again.",
        ErrorKind::NotFound => "Check the issue key and your access in Jira.",
        ErrorKind::InvalidInput => "Refresh the issue and check the available options.",
        ErrorKind::Storage => "Check disk space and write access, then try again.",
        ErrorKind::UnknownOutcome => {
            "Refresh the issue and check the result before making another change."
        }
        ErrorKind::Cancelled
        | ErrorKind::Upstream
        | ErrorKind::Notification
        | ErrorKind::Internal => "Try again in a moment.",
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum WatchState {
    Idle,
    Loading {
        issue_id: IssueId,
    },
    Ready {
        issue_id: IssueId,
        issue_key: String,
        watching: bool,
    },
    Submitting {
        issue_id: IssueId,
        target: bool,
    },
    Error {
        issue_id: IssueId,
        message: String,
        unknown: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum TransitionState {
    Idle,
    Loading {
        issue_id: IssueId,
    },
    Ready {
        issue_id: IssueId,
        items: Vec<IssueTransition>,
    },
    Submitting {
        issue_id: IssueId,
        transition_id: String,
    },
    Error {
        issue_id: IssueId,
        message: String,
        unknown: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum AssigneeState {
    Idle,
    Loading {
        issue_id: IssueId,
    },
    Choosing {
        issue_id: IssueId,
    },
    Submitting {
        issue_id: IssueId,
        display_name: String,
    },
    Error {
        issue_id: IssueId,
        message: String,
        unknown: bool,
    },
}

/// Consumes one matching explicit confirmation before a write task is started.
pub(super) fn consume_watch(state: &mut WatchState, issue_id: &IssueId) -> Option<(IssueId, bool)> {
    let WatchState::Ready {
        issue_id: target,
        watching,
        ..
    } = state
    else {
        return None;
    };
    if target != issue_id {
        return None;
    }
    let target = target.clone();
    let watching = !*watching;
    *state = WatchState::Submitting {
        issue_id: target.clone(),
        target: watching,
    };
    Some((target, watching))
}

pub(super) fn finish_transition_recovery(
    state: &mut TransitionState,
    issue_id: &IssueId,
    recovered: bool,
) -> bool {
    if !matches!(state, TransitionState::Loading { issue_id: loading_id } if loading_id == issue_id)
    {
        return false;
    }
    *state = if recovered {
        TransitionState::Idle
    } else {
        TransitionState::Error {
            issue_id: issue_id.clone(),
            message: "Could not refresh the issue. Status changes remain locked until a refresh succeeds.".to_owned(),
            unknown: true,
        }
    };
    true
}

pub(super) fn finish_assignee_recovery(
    state: &mut AssigneeState,
    issue_id: &IssueId,
    recovered: bool,
) -> bool {
    if !matches!(state, AssigneeState::Loading { issue_id: loading_id } if loading_id == issue_id) {
        return false;
    }
    *state = if recovered {
        AssigneeState::Idle
    } else {
        AssigneeState::Error {
            issue_id: issue_id.clone(),
            message: "Could not refresh the issue. Assignee changes remain locked until a refresh succeeds.".to_owned(),
            unknown: true,
        }
    };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmed_watch_write_can_only_be_consumed_once_and_for_its_issue() {
        let issue_id = IssueId::new("issue-1").expect("valid write test issue");
        let other = IssueId::new("issue-2").expect("valid write test issue");
        let mut state = WatchState::Ready {
            issue_id: issue_id.clone(),
            issue_key: "DESK-1".to_owned(),
            watching: false,
        };
        assert!(consume_watch(&mut state, &other).is_none());
        assert_eq!(
            consume_watch(&mut state, &issue_id),
            Some((issue_id.clone(), true))
        );
        assert!(consume_watch(&mut state, &issue_id).is_none());
    }

    #[test]
    fn unknown_transition_stays_locked_until_matching_recovery_succeeds() {
        let issue_id = IssueId::new("issue-1").expect("valid write test issue");
        let other = IssueId::new("issue-2").expect("valid write test issue");
        let mut state = TransitionState::Loading {
            issue_id: issue_id.clone(),
        };
        assert!(!finish_transition_recovery(&mut state, &other, true));
        assert!(finish_transition_recovery(&mut state, &issue_id, false));
        assert!(matches!(
            state,
            TransitionState::Error { unknown: true, .. }
        ));
        state = TransitionState::Loading {
            issue_id: issue_id.clone(),
        };
        assert!(finish_transition_recovery(&mut state, &issue_id, true));
        assert!(matches!(state, TransitionState::Idle));
    }

    #[test]
    fn unknown_assignment_stays_locked_until_matching_recovery_succeeds() {
        let issue_id = IssueId::new("issue-1").expect("valid write test issue");
        let mut state = AssigneeState::Loading {
            issue_id: issue_id.clone(),
        };
        assert!(finish_assignee_recovery(&mut state, &issue_id, false));
        assert!(matches!(state, AssigneeState::Error { unknown: true, .. }));
        state = AssigneeState::Loading {
            issue_id: issue_id.clone(),
        };
        assert!(finish_assignee_recovery(&mut state, &issue_id, true));
        assert!(matches!(state, AssigneeState::Idle));
    }

    #[test]
    fn fixture_confirmation_consumption_dispatches_at_most_once() {
        // This is the same synchronous consumption performed by the fixture UI's
        // Confirm button, with no LiveWorkspace and therefore no Jira access.
        let issue_id = IssueId::new("fixture-issue-42").expect("valid write test issue");
        let mut confirmation = WatchState::Ready {
            issue_id: issue_id.clone(),
            issue_key: "FIX-42".to_owned(),
            watching: true,
        };
        let first_dispatch = consume_watch(&mut confirmation, &issue_id);
        let second_dispatch = consume_watch(&mut confirmation, &issue_id);
        assert_eq!(first_dispatch, Some((issue_id, false)));
        assert_eq!(second_dispatch, None);
        assert!(matches!(confirmation, WatchState::Submitting { .. }));
    }
}
