//! Persist already-applied workspace settings without repeating Jira operations.
use crate::{
    local_data::{LocalDataError, LocalPreferences, PersistedTeamMember, normalize_team_members},
    workspace::{SaveState, WorkspaceContext},
};

type WritePreferences = fn(&LocalPreferences) -> Result<(), LocalDataError>;

pub(super) fn apply_scope(
    context: WorkspaceContext,
    scope: Option<String>,
    write: WritePreferences,
) {
    context.scope.set(scope.clone());
    context
        .preferences
        .update(|prefs| prefs.issue_jql_scope = scope);
    persist(context, Some(context.scope_save), write);
}

pub(super) fn apply_team(
    context: WorkspaceContext,
    members: Vec<PersistedTeamMember>,
    write: WritePreferences,
) {
    context.team_members.set(
        members
            .iter()
            .map(|member| member.account_id.clone())
            .collect(),
    );
    context
        .preferences
        .update(|prefs| prefs.team_members = members);
    persist(context, Some(context.team_save), write);
}

pub(super) fn retry(context: WorkspaceContext, write: WritePreferences) {
    if !context.is_syncing.get()
        && [context.scope_save, context.team_save]
            .iter()
            .any(|state| state.get() == SaveState::SessionOnly)
    {
        persist(context, None, write);
    }
}

// Both editors share one atomic file. A successful write also persists any
// changes from the other editor that were previously session-only.
fn persist(
    context: WorkspaceContext,
    applied: Option<nsh_core::prelude::Signal<SaveState>>,
    write: WritePreferences,
) {
    let saved = write(&context.preferences.get()).is_ok();
    for state in [context.scope_save, context.team_save] {
        if Some(state) == applied || state.get() == SaveState::SessionOnly {
            state.set(if saved {
                SaveState::Saved
            } else {
                SaveState::SessionOnly
            });
        }
    }
}

// The editor adds active accounts from Jira search and keeps their stable IDs.
// A saved member need not appear in this session's search results.
pub(super) fn resolve_team_members(
    identifiers: Vec<String>,
    saved: &[PersistedTeamMember],
    users: &[jira_domain::User],
) -> Result<Vec<PersistedTeamMember>, &'static str> {
    if identifiers.len() > crate::local_data::MAX_TEAM_MEMBERS {
        return Err("Remove teammates to stay within the member limit, then save again.");
    }
    let mut members = Vec::with_capacity(identifiers.len());
    for identifier in identifiers {
        if let Some(member) = saved.iter().find(|member| member.account_id == identifier) {
            members.push(member.clone());
            continue;
        }
        let user = users.iter().find(|user| user.account_id.as_str() == identifier && user.active)
            .ok_or("A teammate is unavailable. Remove the entry and use Search Jira to add an active account.")?;
        members.push(PersistedTeamMember {
            identifier,
            account_id: user.account_id.to_string(),
            display_name: user.display_name.clone(),
        });
    }
    normalize_team_members(members)
        .map_err(|_| "Invalid team entry. Remove it and use Search Jira to add the teammate again.")
}

#[cfg(all(test, feature = "ui-automation"))]
mod tests {
    use super::*;
    use crate::{sample_data::sample_users, secondary, workspace::WorkspaceActions};
    use nsh_core::{
        Size,
        platform::{Idiom, Os},
        prelude::*,
    };
    use nsh_engine::EngineConfig;
    use nsh_testing::windowed_root;
    use std::rc::Rc;

    fn saved_member() -> PersistedTeamMember {
        PersistedTeamMember {
            identifier: "devon@example.test".into(),
            account_id: "devon".into(),
            display_name: "Devon Park".into(),
        }
    }

    #[test]
    fn restarted_team_keeps_stable_ids_and_requires_active_new_accounts() {
        let mut users = sample_users();
        let mut saved = saved_member();
        saved.identifier = saved.account_id.clone();
        let saved = [saved];
        let members =
            resolve_team_members(vec!["devon".into(), "amina".into()], &saved, &users[..1])
                .expect("saved and active team accounts resolve");
        assert_eq!(members[0], saved[0]);
        assert_eq!(members[1].display_name, "Amina Yusuf");
        users[0].active = false;
        let error = resolve_team_members(vec!["amina".into()], &saved, &users)
            .expect_err("new inactive accounts are rejected");
        assert!(!error.contains("amina"));
        assert!(error.contains("Search Jira"));
    }

    #[component]
    fn SettingsRoot() -> impl IntoElement {
        let context = WorkspaceContext::new();
        let me = sample_users().remove(0);
        context.authenticated_user.set(Some(me.clone()));
        context.users.set(vec![me]);
        context
            .preferences
            .update(|prefs| prefs.team_members = vec![saved_member()]);
        context.team_members.set(vec!["devon".into()]);
        context.configured.set(true);
        context.settings_category.set("scope".into());
        context.status.set("Unrelated sync".into());
        context.actions.set(WorkspaceActions {
            save_scope: Rc::new(move |scope| {
                apply_scope(context, scope, |_| Err(LocalDataError));
                context.status.set("Jira refresh complete".into());
            }),
            save_team: Rc::new(move |ids| {
                let members = resolve_team_members(
                    ids,
                    &context.preferences.get().team_members,
                    &context.users.get(),
                )
                .expect("the saved teammate resolves offline");
                apply_team(context, members, |_| Err(LocalDataError));
            }),
            retry_preferences: Rc::new(move || {
                retry(context, |prefs| {
                    assert_eq!(prefs.issue_jql_scope.as_deref(), Some("project = DESK"));
                    assert_eq!(prefs.team_members, [saved_member()]);
                    Ok(())
                })
            }),
            test_notification: Rc::new(move || {
                context
                    .notification_feedback
                    .set(Some("Local receipt".into()));
                context.status.set("Refresh team".into());
            }),
            logout: Rc::new(move || context.clear_session()),
            ..Default::default()
        });
        secondary::render_settings(context, signal(true))
    }

    #[test]
    fn failed_preference_writes_keep_edits_and_retry_together_without_refresh() -> Result<(), String>
    {
        for os in [Os::MacOs, Os::Linux] {
            let mut config = EngineConfig::new(windowed_root::<SettingsRoot>());
            config.viewport = Size::new(px(1366.), px(768.));
            config.environment.window = config.viewport;
            config.environment.os = os;
            config.environment.idiom = Idiom::Desktop;
            let mut app = crate::ui_test::start(config).expect("isolated settings");
            app.wait_for("label:JQL scope")?;
            app.clear("label:JQL scope")?;
            app.type_text("label:JQL scope", "project = DESK")?;
            app.press("id:settings-scope-save")?;
            app.wait_for("id:scope-settings-feedback")?;
            assert!(app.screen().matches("role:button[Retry local save]")?);
            assert!(!app.screen().matches("text:Saved on this device.")?);
            assert_eq!(
                app.screen().input_text("label:JQL scope")?,
                Some("project = DESK")
            );

            app.press("id:settings-category-team")?;
            app.wait_for("id:settings-team-members >> text:Devon Park")?;
            assert!(!app.screen().matches("id:team-settings-feedback")?);
            app.press("id:settings-team-save")?;
            app.wait_for("id:team-settings-feedback")?;
            assert!(!app.screen().matches("text:Saved on this device.")?);
            let retry = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("settings-retry-local-save"))
                .expect("a local retry action is mounted");
            assert!(!retry.hidden && retry.bounds.size.width.0 > 0.);
            assert!(retry.bounds.origin.y.0 + retry.bounds.size.height.0 <= 768.);
            app.press("role:button[Retry local save]")?;
            app.wait_for("text:Saved on this device.")?;
            app.press("id:settings-team-remove")?;
            assert!(!app.screen().matches("text:Saved on this device.")?);

            app.press("id:settings-category-scope")?;
            app.wait_for("text:Saved on this device.")?;
            assert!(!app.screen().matches("id:settings-retry-local-save")?);
            app.clear("label:JQL scope")?;
            assert!(!app.screen().matches("text:Saved on this device.")?);

            app.press("id:settings-category-notifications")?;
            assert!(!app.screen().matches("id:notification-test-result")?);
            app.press("id:notification-test")?;
            app.wait_for("id:notification-test-result")?;
            assert!(app.screen().matches("text:Local receipt")?);
            app.press("id:settings-category-account")?;
            app.wait_for("text:Amina Yusuf")?;
            assert!(
                !app.screen()
                    .texts()
                    .iter()
                    .any(|text| text.contains("amina"))
            );
            app.press("id:settings-logout")?;
            app.press("id:settings-category-notifications")?;
            assert!(!app.screen().matches("id:notification-test-result")?);
        }
        Ok(())
    }
}
