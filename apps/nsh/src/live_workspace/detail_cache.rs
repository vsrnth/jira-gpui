use std::{collections::HashMap, time::Instant};

use jira_application::{DefaultPollingPolicy, IssueLocator};
use jira_domain::{IssueDetail, IssueId};

#[derive(Clone)]
struct Entry {
    detail: IssueDetail,
    stored_at: Instant,
    generation: u64,
}

#[derive(Default)]
struct State {
    entries: HashMap<IssueId, Entry>,
    latest_by_issue: HashMap<IssueId, u64>,
    writes: HashMap<IssueId, WriteState>,
    next_generation: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum WriteState {
    Pending,
    AwaitingRefresh,
}

pub(super) struct DetailResponseCache {
    state: std::sync::Mutex<State>,
    capacity: usize,
}

pub(super) struct RequestLease<'a> {
    cache: &'a DetailResponseCache,
    issue_id: IssueId,
    generation: u64,
}

impl Drop for RequestLease<'_> {
    fn drop(&mut self) {
        let mut state = self.cache.state.lock().expect("detail cache lock");
        if state.latest_by_issue.get(&self.issue_id) == Some(&self.generation) {
            state.latest_by_issue.remove(&self.issue_id);
        }
    }
}

impl RequestLease<'_> {
    fn generation(&self) -> u64 {
        self.generation
    }
    pub(super) fn store(&self, detail: IssueDetail) {
        self.cache
            .store_at(&self.issue_id, self.generation, detail, Instant::now());
    }

    pub(super) fn finish_error(&self, invalidate: bool) {
        self.cache
            .finish_error(&self.issue_id, self.generation, invalidate);
    }
}

impl DetailResponseCache {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            state: std::sync::Mutex::new(State::default()),
            capacity: capacity.max(1),
        }
    }

    pub(super) fn begin(&self, id: &IssueId) -> RequestLease<'_> {
        let mut state = self.state.lock().expect("detail cache lock");
        state.next_generation = state.next_generation.wrapping_add(1).max(1);
        let generation = state.next_generation;
        state.latest_by_issue.insert(id.clone(), generation);
        RequestLease {
            cache: self,
            issue_id: id.clone(),
            generation,
        }
    }

    fn store_at(
        &self,
        request_id: &IssueId,
        generation: u64,
        detail: IssueDetail,
        stored_at: Instant,
    ) {
        let mut state = self.state.lock().expect("detail cache lock");
        if state.latest_by_issue.get(request_id) != Some(&generation)
            || &detail.core.issue.id != request_id
            || state.writes.get(request_id) == Some(&WriteState::Pending)
        {
            return;
        }
        state.entries.insert(
            request_id.clone(),
            Entry {
                detail,
                stored_at,
                generation,
            },
        );
        if state.writes.get(request_id) == Some(&WriteState::AwaitingRefresh) {
            state.writes.remove(request_id);
        }
        state.latest_by_issue.remove(request_id);
        while state.entries.len() > self.capacity {
            let oldest = state
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.generation)
                .map(|(id, _)| id.clone());
            if let Some(id) = oldest {
                state.entries.remove(&id);
            } else {
                break;
            }
        }
    }

    pub(super) fn get(&self, locator: &IssueLocator, now: Instant) -> Option<(IssueDetail, bool)> {
        let state = self.state.lock().expect("detail cache lock");
        let entry = match locator {
            IssueLocator::Id(id) => state.entries.get(id),
            IssueLocator::Key(_) => None,
        }?;
        Some((
            entry.detail.clone(),
            now.saturating_duration_since(entry.stored_at)
                < DefaultPollingPolicy.next_delay_after_success(),
        ))
    }

    pub(super) fn issue_write_requires_refresh(&self, id: &IssueId) -> bool {
        self.state
            .lock()
            .expect("detail cache lock")
            .writes
            .contains_key(id)
    }

    pub(super) fn begin_write(&self, id: &IssueId) -> bool {
        let mut state = self.state.lock().expect("detail cache lock");
        if state.writes.contains_key(id) {
            return false;
        }
        state.writes.insert(id.clone(), WriteState::Pending);
        state.entries.remove(id);
        state.latest_by_issue.remove(id);
        true
    }

    pub(super) fn finish_write(&self, id: &IssueId, awaiting_refresh: bool) {
        let mut state = self.state.lock().expect("detail cache lock");
        if awaiting_refresh {
            state.writes.insert(id.clone(), WriteState::AwaitingRefresh);
        } else {
            state.writes.remove(id);
        }
        state.entries.remove(id);
        state.latest_by_issue.remove(id);
    }

    fn finish_error(&self, id: &IssueId, generation: u64, invalidate: bool) {
        let mut state = self.state.lock().expect("detail cache lock");
        let is_current = state.latest_by_issue.get(id) == Some(&generation);
        if is_current {
            state.latest_by_issue.remove(id);
        }
        if !invalidate || !is_current {
            return;
        }
        if state
            .entries
            .get(id)
            .is_some_and(|entry| entry.generation <= generation)
        {
            state.entries.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jira_domain::{
        Issue, IssueDetailCore, IssueKey, IssueType, JiraSiteId, Priority, Project, Status,
    };
    use std::time::Duration;
    use time::macros::datetime;

    fn snapshot(id: &str, key: &str, summary: &str) -> IssueDetail {
        let issue = Issue::new(
            JiraSiteId::new("site").expect("valid cache test fixture"),
            IssueId::new(id).expect("valid cache test fixture"),
            IssueKey::new(key).expect("valid cache test fixture"),
            Project {
                id: "1".into(),
                key: "APP".into(),
                name: "App".into(),
            },
            IssueType {
                id: "1".into(),
                name: "Task".into(),
                icon_url: None,
            },
            summary,
            Status {
                id: "1".into(),
                name: "Open".into(),
                category: None,
            },
            Priority {
                id: None,
                name: None,
                icon_url: None,
            },
            None,
            None,
            None,
            Vec::new(),
            datetime!(2026-01-01 00:00 UTC),
            datetime!(2026-01-02 00:00 UTC),
            None,
        );
        IssueDetail::new(IssueDetailCore::new(issue, Vec::new()), Vec::new())
    }

    fn id(value: &str) -> IssueLocator {
        IssueLocator::Id(IssueId::new(value).expect("valid cache test fixture"))
    }
    fn key(value: &str) -> IssueLocator {
        IssueLocator::Key(IssueKey::new(value).expect("valid cache test fixture"))
    }

    #[test]
    fn returns_complete_snapshot_by_id_with_freshness() {
        let cache = DetailResponseCache::new(4);
        let locator = id("1");
        let issue_id = IssueId::new("1").expect("valid cache test fixture");
        let generation = cache.begin(&issue_id);
        let base = Instant::now();
        cache.store_at(
            &issue_id,
            generation.generation(),
            snapshot("1", "APP-1", "full response"),
            base,
        );
        let (detail, fresh) = cache
            .get(&locator, base + Duration::from_secs(299))
            .expect("valid cache test fixture");
        assert!(fresh);
        assert_eq!(detail.core.issue.summary, "full response");
        assert!(cache.get(&key("APP-1"), base).is_none());
        assert!(cache.get(&key("APP-2"), base).is_none());
        assert!(
            !cache
                .get(&locator, base + Duration::from_secs(300))
                .expect("valid cache test fixture")
                .1
        );
    }

    #[test]
    fn latest_response_wins_and_capacity_is_bounded() {
        let cache = DetailResponseCache::new(1);
        let issue_id = IssueId::new("1").expect("valid cache test fixture");
        let old_generation = cache.begin(&issue_id);
        let current_generation = cache.begin(&issue_id);
        cache.store_at(
            &issue_id,
            current_generation.generation(),
            snapshot("1", "APP-1", "new"),
            Instant::now(),
        );
        cache.store_at(
            &issue_id,
            old_generation.generation(),
            snapshot("1", "APP-1", "old"),
            Instant::now(),
        );
        assert_eq!(
            cache
                .get(&id("1"), Instant::now())
                .expect("valid cache test fixture")
                .0
                .core
                .issue
                .summary,
            "new"
        );

        let second_id = IssueId::new("2").expect("valid cache test fixture");
        let second = cache.begin(&second_id);
        cache.store_at(
            &second_id,
            second.generation(),
            snapshot("2", "APP-2", "second"),
            Instant::now(),
        );
        assert!(cache.get(&id("1"), Instant::now()).is_none());
        assert!(cache.get(&id("2"), Instant::now()).is_some());
    }

    #[test]
    fn authorization_failure_invalidates_only_its_current_request() {
        let cache = DetailResponseCache::new(4);
        let locator = id("1");
        let issue_id = IssueId::new("1").expect("valid cache test fixture");
        let first = cache.begin(&issue_id);
        cache.store_at(
            &issue_id,
            first.generation(),
            snapshot("1", "APP-1", "cached"),
            Instant::now(),
        );
        let stale_error = cache.begin(&issue_id);
        let newer = cache.begin(&issue_id);
        cache.store_at(
            &issue_id,
            newer.generation(),
            snapshot("1", "APP-1", "updated"),
            Instant::now(),
        );
        stale_error.finish_error(true);
        assert_eq!(
            cache
                .get(&locator, Instant::now())
                .expect("valid cache test fixture")
                .0
                .core
                .issue
                .summary,
            "updated"
        );
        let denied = cache.begin(&issue_id);
        denied.finish_error(true);
        assert!(cache.get(&locator, Instant::now()).is_none());
    }

    #[test]
    fn completed_write_rejects_stale_reads_until_a_fresh_read_succeeds() {
        let cache = DetailResponseCache::new(4);
        let issue_id = IssueId::new("1").expect("valid cache test fixture");
        let locator = id("1");
        let stale = cache.begin(&issue_id);
        cache.store_at(
            &issue_id,
            stale.generation(),
            snapshot("1", "APP-1", "before write"),
            Instant::now(),
        );
        let older_read = cache.begin(&issue_id);
        assert!(cache.begin_write(&issue_id));
        cache.finish_write(&issue_id, true);
        assert!(cache.get(&locator, Instant::now()).is_none());
        older_read.store(snapshot("1", "APP-1", "stale read"));
        assert!(cache.get(&locator, Instant::now()).is_none());
        assert!(cache.issue_write_requires_refresh(&issue_id));
        let recovered = cache.begin(&issue_id);
        recovered.store(snapshot("1", "APP-1", "refreshed after write"));
        assert!(!cache.issue_write_requires_refresh(&issue_id));
        assert_eq!(
            cache
                .get(&locator, Instant::now())
                .expect("successful recovery is cached")
                .0
                .core
                .issue
                .summary,
            "refreshed after write"
        );
    }

    #[test]
    fn uncertain_post_requires_a_matching_read_started_after_completion() {
        let cache = DetailResponseCache::new(4);
        let issue = IssueId::new("1").expect("valid issue");
        cache.begin(&issue).store(snapshot("1", "APP-1", "before"));
        assert!(cache.begin_write(&issue));
        let early = cache.begin(&issue);
        early.store(snapshot("1", "APP-1", "in flight"));
        assert!(cache.get(&id("1"), Instant::now()).is_none());
        cache.finish_write(&issue, true);
        early.store(snapshot("1", "APP-1", "late"));
        cache
            .begin(&issue)
            .store(snapshot("2", "APP-2", "different"));
        assert!(cache.get(&id("1"), Instant::now()).is_none());
        assert!(!cache.begin_write(&issue));
        cache.begin(&issue).store(snapshot("1", "APP-1", "after"));
        assert!(cache.begin_write(&issue));
    }

    #[test]
    fn issue_write_barrier_survives_a_b_a_navigation_until_a_fresh_read() {
        let cache = DetailResponseCache::new(4);
        let issue_a = IssueId::new("1").expect("valid cache test fixture");
        let issue_b = IssueId::new("2").expect("valid cache test fixture");
        let a_read_started_before_write = cache.begin(&issue_a);
        assert!(cache.begin_write(&issue_a));
        assert!(!cache.begin_write(&issue_a));
        assert!(!cache.issue_write_requires_refresh(&issue_b));

        // Reopening A and fetching it while the write is still pending cannot unlock it.
        let a_read_during_write = cache.begin(&issue_a);
        a_read_during_write.store(snapshot("1", "APP-1", "pre-write"));
        assert!(cache.issue_write_requires_refresh(&issue_a));
        cache.finish_write(&issue_a, true);
        a_read_started_before_write.store(snapshot("1", "APP-1", "stale"));
        assert!(cache.issue_write_requires_refresh(&issue_a));

        let a_read_after_completion = cache.begin(&issue_a);
        a_read_after_completion.store(snapshot("1", "APP-1", "fresh"));
        assert!(!cache.issue_write_requires_refresh(&issue_a));
    }
}
