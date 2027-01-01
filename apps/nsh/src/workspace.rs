//! Shared application state for the NSH shell and its screens.
use std::{collections::HashMap, rc::Rc, sync::Arc};

use jira_domain::{EventId, IssueId, User};
use nsh_core::prelude::{Signal, SignalEquals, signal, signal_with};

use crate::{
    config::LiveSession,
    live_workspace::{CachedWorkspace, LiveWorkspace},
    local_data::LocalPreferences,
};

/// A one-shot callback run after a read-state action actually changes events.
pub type ReadStateSuccess = Box<dyn FnOnce()>;

/// The screen action for changing the local read state of selected events.
pub type MarkReadAction = Rc<dyn Fn(Vec<EventId>, bool, Option<ReadStateSuccess>)>;

/// Appearance preference selected by the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppearancePreference {
    /// Follow the operating system.
    System,
    /// Use the light palette.
    Light,
    /// Use the dark palette.
    Dark,
}

/// Result of applying a scope or team change and saving it on this device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SaveState {
    Idle,
    Saving,
    Saved,
    SessionOnly,
    Failed(&'static str),
}

/// Operations the app shell makes available to its screens.
#[derive(Clone)]
pub struct WorkspaceActions {
    /// Refresh the authenticated issue workspace.
    pub refresh: Rc<dyn Fn()>,
    /// Refresh the configured team workspace.
    pub refresh_team: Rc<dyn Fn()>,
    /// Open an issue by its Jira identifier.
    pub open_issue: Rc<dyn Fn(IssueId)>,
    /// Show Issues without changing the current selection.
    pub open_issues: Rc<dyn Fn()>,
    /// Save a Jira scope preference.
    pub save_scope: Rc<dyn Fn(Option<String>)>,
    /// Save the configured team member identifiers.
    pub save_team: Rc<dyn Fn(Vec<String>)>,
    /// Retry only the local write of preferences already applied to the session.
    pub retry_preferences: Rc<dyn Fn()>,
    /// Search Jira users for team configuration.
    pub search_users: Rc<dyn Fn(String)>,
    /// Mark all displayed update events as read.
    pub mark_all_read: Rc<dyn Fn()>,
    /// Set the read state for selected update events and invoke the optional
    /// one-shot callback only after a successful action changes local state.
    pub mark_read: MarkReadAction,
    /// Show a local desktop-notification diagnostic.
    pub test_notification: Rc<dyn Fn()>,
    /// Remove the remembered credential from the system keyring.
    pub forget_saved_login: Rc<dyn Fn()>,
    /// End the current session and return to onboarding.
    pub logout: Rc<dyn Fn()>,
    /// Change the app's appearance preference.
    pub set_appearance: Rc<dyn Fn(AppearancePreference)>,
    /// Navigate to the settings section.
    pub open_settings: Rc<dyn Fn()>,
    /// Navigate to Settings and select the Team editor.
    pub open_team_settings: Rc<dyn Fn()>,
}

impl Default for WorkspaceActions {
    fn default() -> Self {
        Self {
            refresh: Rc::new(|| {}),
            refresh_team: Rc::new(|| {}),
            open_issue: Rc::new(|_| {}),
            open_issues: Rc::new(|| {}),
            save_scope: Rc::new(|_| {}),
            save_team: Rc::new(|_| {}),
            retry_preferences: Rc::new(|| {}),
            search_users: Rc::new(|_| {}),
            mark_all_read: Rc::new(|| {}),
            mark_read: Rc::new(|_, _, _| {}),
            test_notification: Rc::new(|| {}),
            forget_saved_login: Rc::new(|| {}),
            logout: Rc::new(|| {}),
            set_appearance: Rc::new(|_| {}),
            open_settings: Rc::new(|| {}),
            open_team_settings: Rc::new(|| {}),
        }
    }
}

/// Reactive state shared by the shell, onboarding, and workspace screens.
#[derive(Clone, Copy)]
pub struct WorkspaceContext {
    /// Current live workspace, absent until sign-in succeeds.
    pub workspace: Signal<Option<Arc<LiveWorkspace>>>,
    /// Cached primary issues and update feed.
    pub cached: Signal<CachedWorkspace>,
    /// Safe, local-only complete issue details for UI fixtures.
    pub fixture_details: Signal<HashMap<IssueId, jira_domain::IssueDetail>>,
    /// Cached team issues and update feed.
    pub team_cached: Signal<CachedWorkspace>,
    /// Authenticated Jira account, when signed in.
    pub authenticated_user: Signal<Option<User>>,
    /// Jira users available to team and assignment screens.
    pub users: Signal<Vec<User>>,
    /// User search results for team configuration.
    pub team_search_results: Signal<Vec<User>>,
    /// Keep the query paired with its server results across Settings remounts.
    pub team_search_query: Signal<String>,
    /// Invalidate older responses even when the same query is submitted again.
    pub team_search_epoch: Signal<u64>,
    /// Whether a Jira user search is in progress.
    pub is_searching_users: Signal<bool>,
    /// Issue currently opened from another section, if any.
    pub selected_issue: Signal<Option<IssueId>>,
    /// A validated external key to consume when Issues is ready.
    pub pending_issue_key: Signal<Option<jira_domain::IssueKey>>,
    /// Session-scoped navigation, drafts and write guards.
    pub issue_state: crate::issues::IssueState,
    /// Issue selected in the team tracker detail pane.
    pub team_selected_issue: Signal<Option<IssueId>>,
    /// Width of the content viewport after the shell navigation rail.
    pub window_width: Signal<f32>,
    /// Preferred expanded navigation and list widths, in logical points.
    pub sidebar_width: Signal<f32>,
    pub issue_width: Signal<f32>,
    pub team_width: Signal<f32>,
    pub activity_width: Signal<f32>,
    /// Session generation, used to discard stale async completions.
    pub generation: Signal<u64>,
    /// Successful primary issue refreshes, used to refresh visible issue details.
    pub issue_detail_refresh_epoch: Signal<u64>,
    /// Whether a primary or team synchronization is in progress.
    pub is_syncing: Signal<bool>,
    /// Whether the shell has an active Jira session or local fixture workspace.
    pub configured: Signal<bool>,
    /// Status or error copy shown by the shell.
    pub status: Signal<String>,
    /// Local preferences used by Settings.
    pub preferences: Signal<LocalPreferences>,
    /// Keep operation-specific feedback separate from the background sync status.
    pub scope_save: Signal<SaveState>,
    pub team_save: Signal<SaveState>,
    pub team_search_feedback: Signal<Option<String>>,
    pub notification_feedback: Signal<Option<String>>,
    pub is_testing_notification: Signal<bool>,
    /// Active issue JQL scope; `None` uses the default scope.
    pub scope: Signal<Option<String>>,
    /// Configured team account identifiers.
    pub team_members: Signal<Vec<String>>,
    /// Actions routed through the app shell.
    pub actions: Signal<WorkspaceActions>,
    /// Current workspace site label.
    pub site_label: Signal<String>,
    /// Current appearance preference.
    pub appearance: Signal<AppearancePreference>,
    /// Active Settings category, shared so other sections can deep-link.
    pub settings_category: Signal<String>,
}

impl WorkspaceContext {
    /// Make an empty reactive workspace state for the app root component.
    pub fn new() -> Self {
        Self {
            workspace: signal_with(None, SignalEquals::Never),
            cached: signal_with(
                CachedWorkspace {
                    issues: Vec::new(),
                    events: Vec::new(),
                },
                SignalEquals::Never,
            ),
            fixture_details: signal_with(HashMap::new(), SignalEquals::Never),
            team_cached: signal_with(
                CachedWorkspace {
                    issues: Vec::new(),
                    events: Vec::new(),
                },
                SignalEquals::Never,
            ),
            authenticated_user: signal_with(None, SignalEquals::Never),
            users: signal_with(Vec::new(), SignalEquals::Never),
            team_search_results: signal_with(Vec::new(), SignalEquals::Never),
            team_search_query: signal(String::new()),
            team_search_epoch: signal(0),
            is_searching_users: signal(false),
            selected_issue: signal_with(None, SignalEquals::Never),
            pending_issue_key: signal(None),
            issue_state: crate::issues::IssueState::new(),
            team_selected_issue: signal_with(None, SignalEquals::Never),
            window_width: signal(1024.0),
            sidebar_width: signal(220.0),
            issue_width: signal(354.0),
            team_width: signal(510.0),
            activity_width: signal(410.0),
            generation: signal(0),
            issue_detail_refresh_epoch: signal(0),
            is_syncing: signal(false),
            configured: signal(false),
            status: signal(String::new()),
            preferences: signal_with(LocalPreferences::default(), SignalEquals::Never),
            scope_save: signal(SaveState::Idle),
            team_save: signal(SaveState::Idle),
            team_search_feedback: signal(None),
            notification_feedback: signal(None),
            is_testing_notification: signal(false),
            scope: signal_with(None, SignalEquals::Never),
            team_members: signal_with(Vec::new(), SignalEquals::Never),
            actions: signal_with(WorkspaceActions::default(), SignalEquals::Never),
            site_label: signal(String::new()),
            appearance: signal(AppearancePreference::System),
            settings_category: signal("appearance".to_owned()),
        }
    }

    /// Publish a configured session and its local cache into shared state.
    pub fn set_session(
        &self,
        session: LiveSession,
        workspace: Arc<LiveWorkspace>,
        cached: CachedWorkspace,
        team_cached: CachedWorkspace,
    ) {
        let site_label = session.site_label.clone();
        let account = session.authenticated_user.clone();
        self.site_label.set(site_label);
        self.authenticated_user.set(account);
        self.workspace.set(Some(workspace));
        self.cached.set(cached);
        self.team_cached.set(team_cached);
        self.configured.set(true);
    }

    /// Clear old choices immediately on editing, clearing, or resubmitting.
    pub fn invalidate_team_search(&self) {
        self.team_search_epoch
            .update(|epoch| *epoch = epoch.wrapping_add(1));
        self.team_search_results.set(Vec::new());
        self.team_search_feedback.set(None);
        self.is_searching_users.set(false);
    }

    /// Clear the active session and all account-scoped visible data.
    pub fn clear_session(&self) {
        self.workspace.set(None);
        self.cached.set(CachedWorkspace {
            issues: Vec::new(),
            events: Vec::new(),
        });
        self.fixture_details.set(HashMap::new());
        self.team_cached.set(CachedWorkspace {
            issues: Vec::new(),
            events: Vec::new(),
        });
        self.authenticated_user.set(None);
        self.users.set(Vec::new());
        self.team_search_query.set(String::new());
        self.invalidate_team_search();
        self.team_members.set(Vec::new());
        self.scope.set(None);
        self.preferences.set(LocalPreferences::default());
        self.scope_save.set(SaveState::Idle);
        self.team_save.set(SaveState::Idle);
        self.notification_feedback.set(None);
        self.is_testing_notification.set(false);
        self.site_label.set(String::new());
        self.selected_issue.set(None);
        self.pending_issue_key.set(None);
        self.issue_state.clear();
        self.team_selected_issue.set(None);
        self.settings_category.set("appearance".to_owned());
        self.is_syncing.set(false);
        self.configured.set(false);
        self.status.set(String::new());
        self.generation
            .update(|generation| *generation = generation.saturating_add(1));
    }
}

impl Default for WorkspaceContext {
    fn default() -> Self {
        Self::new()
    }
}
