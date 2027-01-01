//! Updates, team, and settings screens.

mod activity_view;
mod team;
mod team_view;
mod updates;

use nsh_base::{button, input, tab, tabs};
use nsh_core::prelude::*;

use crate::{
    layout::{ACCENT_TEXT, HAIRLINE, PANEL, SECONDARY_TEXT, SELECTED, SUBTLE},
    local_data::{MAX_TEAM_MEMBERS, normalize_issue_jql_scope},
    workspace::{AppearancePreference, SaveState, WorkspaceContext},
};

const DANGER_TEXT: AdaptiveColor = AdaptiveColor::rgb(0xa82a26, 0xffada8);

pub(crate) use activity_view::{activity_header, render_updates};
pub(crate) use team::in_progress;
pub(crate) use team_view::{render_team, team_header};

fn compact_header(
    desktop_rail: Signal<bool>,
    header: impl Fn() -> AnyElement + 'static,
) -> AnyElement {
    dynamic(move || {
        (!desktop_rail.get()).then(|| {
            view()
                .px_4()
                .py_2()
                .bg(PANEL)
                .border_b_1()
                .border_color(HAIRLINE)
                .child(header())
        })
    })
}

fn field() -> nsh_base::Input {
    input()
        .min_w(px(0.0))
        .min_h(px(32.0))
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(crate::layout::CONTROL_OUTLINE)
        .bg(PANEL)
        .text_color(move || nsh_base::theme().foreground)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
}

fn control(label: &'static str, id: &'static str) -> nsh_base::ButtonElement {
    button()
        .test_id(id)
        .accessibility_label(label)
        .min_h(px(30.0))
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(HAIRLINE)
        .bg(PANEL)
        .items_center()
        .justify_center()
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .disabled_style(|style| style.opacity(0.55))
        .child(text(label).text_size(px(13.0)).font_weight(FontWeight(500)))
}

fn primary_control(label: &'static str, id: &'static str) -> nsh_base::ButtonElement {
    control(label, id)
        .bg(ACCENT_TEXT)
        .border_color(ACCENT_TEXT)
        .text_color(AdaptiveColor::rgb(0xffffff, 0x101620))
        .app_class(
            "hover:opacity-90 active:opacity-80 focus-visible:ring-2 focus-visible:ring-primary",
        )
}

fn toolbar_action(
    label: &'static str,
    id: &'static str,
    action: impl Fn() + 'static,
) -> AnyElement {
    control(label, id)
        .px_2()
        .bg(AdaptiveColor::TRANSPARENT)
        .border_color(AdaptiveColor::TRANSPARENT)
        .text_color(SECONDARY_TEXT)
        .on_press(move |_: &()| action())
        .into_element()
}

fn action_button(label: &'static str, id: &'static str, action: impl Fn() + 'static) -> AnyElement {
    control(label, id)
        .on_press(move |_: &()| action())
        .into_element()
}

fn detail_pair(label: &'static str, value: String) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_x_3()
        .gap_y_1()
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(SECONDARY_TEXT)
                .w(|| px(100.0 * nsh_core::element::font_scale()))
                .max_w(relative(1.0))
                .flex_shrink_0(),
        )
        .child(
            text(value)
                .text_size(px(13.0))
                .w(|| px(120.0 * nsh_core::element::font_scale()))
                .max_w(relative(1.0))
                .flex_grow(1.0),
        )
        .into_element()
}

/// Preferences, notification diagnostics, account details, and logout.
fn settings_group(
    title: &'static str,
    description: &'static str,
    content: AnyElement,
) -> AnyElement {
    view()
        .role(AccessibilityRole::Group)
        .label(title)
        .test_id("settings-group")
        .flex_col()
        .gap_4()
        .p_5()
        .rounded_lg()
        .border_1()
        .border_color(HAIRLINE)
        .bg(PANEL)
        .child(
            view()
                .gap_1()
                .child(text(title).text_size(px(15.0)).font_weight(FontWeight(600)))
                .child(
                    text(description)
                        .text_size(px(13.0))
                        .text_color(SECONDARY_TEXT),
                ),
        )
        .child(content)
        .into_element()
}

fn save_feedback(
    context: WorkspaceContext,
    state: Signal<SaveState>,
    id: &'static str,
    edited: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    dynamic(move || {
        let (message, error, retry) = match state.get() {
            SaveState::Idle => return None,
            SaveState::Saving => ("Saving…", false, false),
            SaveState::Saved if edited() => return None,
            SaveState::Saved => ("Saved on this device.", false, false),
            SaveState::SessionOnly if edited() => (
                "The previous change applies only to this session. Save your edits to keep them.",
                true,
                false,
            ),
            SaveState::SessionOnly => (
                "Applied for this session only. Check disk space and write access, then retry.",
                true,
                true,
            ),
            SaveState::Failed(message) => (message, true, false),
        };
        Some(
            view()
                .flex_col()
                .gap_2()
                .child(
                    text(message)
                        .test_id(id)
                        .role(if error {
                            AccessibilityRole::Alert
                        } else {
                            AccessibilityRole::Summary
                        })
                        .text_size(px(13.0))
                        .text_color(if error { DANGER_TEXT } else { SECONDARY_TEXT }),
                )
                .child(retry.then(|| {
                    control("Retry local save", "settings-retry-local-save")
                        .self_start()
                        .disabled(move || context.is_syncing.get())
                        .on_press(move |_: &()| (context.actions.get().retry_preferences)())
                })),
        )
    })
}

fn team_preferences_editor(
    context: WorkspaceContext,
    members_input: Signal<String>,
    search: Signal<String>,
) -> AnyElement {
    let actions = context.actions.get();
    view()
        .test_id("settings-team-editor")
        .flex_col()
        .gap_3()
        .child(
            view()
                .flex_row()
                .gap_2()
                .items_center()
                .child(
                    field()
                        .test_id("settings-team-search")
                        .label("Search Jira users by name or email")
                        .placeholder("Find a teammate")
                        .value(move || search.get())
                        .on_change(move |value: &str| {
                            context.invalidate_team_search();
                            search.set(value.to_owned());
                        })
                        .on_submit(move |_: &str| {
                            (context.actions.get().search_users)(search.get())
                        })
                        .flex_1(),
                )
                .child(action_button(
                    "Search Jira",
                    "settings-team-search-submit",
                    {
                        let actions = actions.clone();
                        move || (actions.search_users)(search.get())
                    },
                )),
        )
        .child(dynamic(move || {
            context.is_searching_users.get().then(|| {
                text("Searching Jira users…")
                    .text_size(px(13.0))
                    .text_color(SECONDARY_TEXT)
            })
        }))
        .child(dynamic(move || {
            context.team_search_feedback.get().map(|message| {
                text(message)
                    .test_id("team-search-feedback")
                    .role(AccessibilityRole::Summary)
                    .text_size(px(13.0))
                    .text_color(SECONDARY_TEXT)
            })
        }))
        .child(dynamic(move || {
            // Jira can match private email addresses that aren't in the returned
            // display name. Keep its ranking and filter only inactive accounts.
            let matches = context
                .team_search_results
                .get()
                .into_iter()
                .filter(|user| user.active)
                .collect::<Vec<_>>();
            view().flex_col().children(matches.into_iter().map(|user| {
                let identifier = user.account_id.to_string();
                let name = user.display_name.clone();
                let add_identifier = identifier.clone();
                let disabled_identifier = identifier.clone();
                let members = members_input;
                let disabled = members_input;
                view()
                    .test_id("settings-team-search-result")
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .py_1()
                    .child(text(name).flex_1().min_w(px(0.0)))
                    .child(
                        control("Add", "settings-team-add")
                            .disabled(move || {
                                context.team_save.get() == SaveState::Saving
                                    || configured_member_count(&disabled) >= MAX_TEAM_MEMBERS
                                    || disabled
                                        .get()
                                        .lines()
                                        .any(|line| line.trim() == disabled_identifier)
                            })
                            .on_press(move |_: &()| {
                                if configured_member_count(&members) >= MAX_TEAM_MEMBERS {
                                    return;
                                }
                                context.users.update(|users| {
                                    if !users
                                        .iter()
                                        .any(|known| known.account_id == user.account_id)
                                    {
                                        users.push(user.clone());
                                    }
                                });
                                members.update(|current| {
                                    if !current.lines().any(|line| line.trim() == add_identifier) {
                                        if !current.is_empty() && !current.ends_with('\n') {
                                            current.push('\n');
                                        }
                                        current.push_str(&add_identifier);
                                    }
                                });
                            }),
                    )
            }))
        }))
        .child(
            text("Configured teammates")
                .text_size(px(13.0))
                .font_weight(FontWeight(600)),
        )
        .child(dynamic(move || {
            let current = members_input.get();
            let saved = context.preferences.get().team_members;
            let users = context.users.get();
            let configured = current
                .lines()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            view()
                .test_id("settings-team-members")
                .flex_col()
                .children(configured.into_iter().map(|identifier| {
                    let saved_member = saved.iter().find(|member| member.account_id == identifier);
                    let user = users
                        .iter()
                        .find(|user| user.account_id.as_str() == identifier);
                    let display_name = saved_member
                        .map(|member| member.display_name.clone())
                        .or_else(|| user.map(|user| user.display_name.clone()))
                        .unwrap_or_else(|| "Saved Jira account".to_owned());
                    let remove = identifier.clone();
                    let members = members_input;
                    view()
                        .test_id("settings-team-member")
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .py_2()
                        .border_b_1()
                        .border_color(move || nsh_base::theme().border)
                        .child(
                            text(display_name)
                                .test_id("settings-team-member-name")
                                .flex_1()
                                .min_w(px(0.0)),
                        )
                        .child(
                            view().flex_shrink_0().child(
                                control("Remove", "settings-team-remove")
                                    .disabled(move || context.team_save.get() == SaveState::Saving)
                                    .on_press(move |_: &()| {
                                        members.update(|current| {
                                            *current = current
                                                .lines()
                                                .filter(|line| line.trim() != remove)
                                                .collect::<Vec<_>>()
                                                .join("\n");
                                        })
                                    }),
                            ),
                        )
                }))
        }))
        .child(
            text(move || {
                format!(
                    "{} configured · maximum {MAX_TEAM_MEMBERS}",
                    configured_member_count(&members_input)
                )
            })
            .tabular_nums()
            .text_size(px(12.0))
            .text_color(SECONDARY_TEXT),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    primary_control("Save team", "settings-team-save")
                        .disabled(move || {
                            !context.configured.get()
                                || context.is_syncing.get()
                                || configured_member_count(&members_input) > MAX_TEAM_MEMBERS
                        })
                        .on_press({
                            let actions = actions.clone();
                            move |_: &()| {
                                let members = members_input
                                    .get()
                                    .lines()
                                    .map(str::trim)
                                    .filter(|line| !line.is_empty())
                                    .map(str::to_owned)
                                    .collect();
                                (actions.save_team)(members);
                            }
                        }),
                )
                .child(
                    control("Refresh team", "settings-team-refresh")
                        .disabled(move || !context.configured.get() || context.is_syncing.get())
                        .on_press(move |_: &()| (actions.refresh_team)()),
                ),
        )
        .child(save_feedback(
            context,
            context.team_save,
            "team-settings-feedback",
            move || members_input.get() != context.team_members.get().join("\n"),
        ))
        .into_element()
}

fn configured_member_count(members: &Signal<String>) -> usize {
    members
        .get()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .count()
}

/// Preferences, notification diagnostics, account details, and logout.
pub(crate) fn render_settings(context: WorkspaceContext, desktop_rail: Signal<bool>) -> AnyElement {
    // Read only when mounting. A save must not remount both editors or discard
    // in-progress edits on the other tab.
    let preferences = context.preferences.get_untracked();
    let initial_members = if preferences.team_members.is_empty() {
        context.team_members.get_untracked()
    } else {
        preferences
            .team_members
            .iter()
            .map(|member| member.account_id.clone())
            .collect()
    };
    let team_members = signal(initial_members.join("\n"));
    let team_search = context.team_search_query;
    let scope = signal(
        context
            .scope
            .get_untracked()
            .unwrap_or_else(|| jira_application::DEFAULT_JQL_SCOPE.to_owned()),
    );
    let category = context.settings_category;
    scroll()
        .bounces(|| !reduce_motion())
        .test_id("settings-screen")
        .bg(SUBTLE)
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .gap_4()
                .px_5()
                .py_4()
                .child(dynamic(move || (!desktop_rail.get()).then(|| text("Settings").role(AccessibilityRole::Header).text_size(px(16.0)).font_weight(FontWeight(600)))))
                .child(
                    tabs()
                        .test_id("settings-category-navigation")
                        .accessibility_label("Settings categories")
                        .flex_row()
                        .flex_wrap()
                        .gap_1()
                        .children([
                            ("Appearance", "appearance"),
                            ("Issue scope", "scope"),
                            ("Team tracker", "team"),
                            ("Desktop notifications", "notifications"),
                            ("Desktop", "desktop"),
                            ("Jira account", "account"),
                        ].into_iter().map(|(label, id)| settings_category_button(label, id, category))),
                )
                .child(dynamic(move || match category.get().as_str() {
                    "scope" => settings_group(
                        "Issue scope",
                        "Filter issues assigned to you or watched by you.",
                        scope_preferences(context, scope),
                    ),
                    "team" => settings_group(
                        "Team tracker",
                        "Find teammates by name and manage who appears in the in-progress tracker. Existing entries remain until you remove them.",
                        team_preferences_editor(context, team_members, team_search),
                    ),
                    "notifications" => settings_group(
                        "Desktop notifications",
                        "Local notification delivery for this device.",
                        notification_preferences(context),
                    ),
                    "desktop" => settings_group(
                        "Desktop",
                        "Manage startup, window behavior and application updates.",
                        crate::desktop::settings(context),
                    ),
                    "account" => settings_group(
                        "Jira account",
                        "Account and local credential controls.",
                        account_preferences(context),
                    ),
                    _ => settings_group(
                        "Appearance",
                        "Follow the system appearance or choose a fixed theme.",
                        appearance_preferences(context),
                    ),
                })),
        )
        .into_element()
}

fn settings_category_button(
    label: &'static str,
    category: &'static str,
    current: Signal<String>,
) -> AnyElement {
    let id = match category {
        "scope" => "settings-category-scope",
        "team" => "settings-category-team",
        "notifications" => "settings-category-notifications",
        "desktop" => "settings-category-desktop",
        "account" => "settings-category-account",
        _ => "settings-category-appearance",
    };
    tab()
        .test_id(id)
        .accessibility_label(label)
        .max_w(relative(1.0))
        .selected(move || current.get() == category)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(move || {
            if current.get() == category {
                SELECTED
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .text_color(move || {
            if current.get() == category {
                ACCENT_TEXT
            } else {
                SECONDARY_TEXT
            }
        })
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .child(dynamic(move || {
            text(label)
                .max_w(relative(1.0))
                .text_size(px(13.0))
                .font_weight(if current.get() == category {
                    FontWeight(600)
                } else {
                    FontWeight(500)
                })
        }))
        .on_press(move |_: &()| current.set(category.to_owned()))
        .into_element()
}

fn appearance_preferences(context: WorkspaceContext) -> AnyElement {
    view()
        .flex_col()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(appearance_button(
                    "System",
                    AppearancePreference::System,
                    context.appearance,
                    context.actions,
                ))
                .child(appearance_button(
                    "Light",
                    AppearancePreference::Light,
                    context.appearance,
                    context.actions,
                ))
                .child(appearance_button(
                    "Dark",
                    AppearancePreference::Dark,
                    context.appearance,
                    context.actions,
                )),
        )
        .into_element()
}

fn scope_preferences(context: WorkspaceContext, scope: Signal<String>) -> AnyElement {
    let invalid = move || normalize_issue_jql_scope(Some(scope.get())).is_err();
    let live = context.configured;
    let syncing = context.is_syncing;
    let actions = context.actions.get();
    view().flex_col().gap_2()
        .child(text("Enter a JQL expression without ORDER BY. Jira Desk handles sorting and syncs recent changes.").text_size(px(12.0)))
        .child(field().test_id("settings-scope").label("JQL scope").multiline(true).value(move || scope.get()).disabled(move || context.scope_save.get() == SaveState::Saving).on_change(move |value: &str| scope.set(value.to_owned())).h(px(88.0)))
        .child(text(move || {
            let value = scope.get();
            let max = jira_application::MAX_JQL_SCOPE_LENGTH;
            if value.trim().len() > max {
                format!("Shorten the expression to {max} bytes or fewer.")
            } else if invalid() {
                "Enter a JQL expression without ORDER BY, or use the default scope.".to_string()
            } else {
                let characters = value.chars().count();
                let bytes = value.len();
                match (characters, bytes) {
                    (1, 1) => format!("1 character · 1 byte · maximum {max} bytes"),
                    (1, _) => format!("1 character · {bytes} bytes · maximum {max} bytes"),
                    _ => format!("{characters} characters · {bytes} bytes · maximum {max} bytes"),
                }
            }
        }).test_id("settings-scope-count").text_size(px(13.0)).tabular_nums().text_color(move || if invalid() { DANGER_TEXT } else { SECONDARY_TEXT }))
        .child(view().flex_row().flex_wrap().gap_2()
            .child(primary_control("Save and refresh", "settings-scope-save").disabled(move || !live.get() || syncing.get() || invalid())
                .on_press({ let actions = actions.clone(); move |_: &()| {
                    let value = scope.get();
                    (actions.save_scope)(if value.trim() == jira_application::DEFAULT_JQL_SCOPE { None } else { Some(value) });
                }}))
            .child(control("Use default scope", "settings-scope-reset").disabled(move || !live.get() || syncing.get())
                .on_press({ let actions = actions.clone(); move |_: &()| {
                    scope.set(jira_application::DEFAULT_JQL_SCOPE.to_owned());
                    (actions.save_scope)(None);
                }})))
        .child(save_feedback(context, context.scope_save, "scope-settings-feedback", move || {
            normalize_issue_jql_scope(Some(scope.get())) != Ok(context.scope.get())
        }))
        .into_element()
}

fn notification_preferences(context: WorkspaceContext) -> AnyElement {
    let actions = context.actions.get();
    view().flex_col().gap_2()
        .child(text("Send a test notification on this device. This won’t contact Jira or change your Activity history.").text_size(px(13.0)))
        .child(control("Send test notification", "notification-test").self_start().disabled(move || !context.configured.get() || context.is_testing_notification.get())
            .on_press(move |_: &()| (actions.test_notification)()))
        .child(dynamic(move || context.notification_feedback.get().map(|message| {
            text(message).test_id("notification-test-result").role(AccessibilityRole::Summary).text_size(px(13.0)).text_color(SECONDARY_TEXT)
        })))
        .into_element()
}

fn account_preferences(context: WorkspaceContext) -> AnyElement {
    let actions = context.actions.get();
    view().flex_col().gap_2()
        .child(text(move || context.authenticated_user.get().map(|user| user.display_name).unwrap_or_else(|| "No Jira account connected".to_owned())))
        .child(text(move || context.site_label.get()).text_size(px(13.0)).text_color(SECONDARY_TEXT))
        .child(text("Logging out ends this session. If you saved your login, Jira Desk will use it to sign you in next time. To stay signed out, choose Forget saved Jira login before logging out.").test_id("settings-login-guidance").text_size(px(12.0)).text_color(SECONDARY_TEXT))
        .child(view().flex_row().flex_wrap().gap_2()
            .child(action_button("Log out", "settings-logout", { let actions = actions.clone(); move || (actions.logout)() }))
            .child(control("Forget saved Jira login", "settings-forget-login").text_color(DANGER_TEXT).on_press(move |_: &()| (actions.forget_saved_login)())))
        .into_element()
}

// These miniature workspaces depict the target appearance even in the opposite theme.
fn appearance_preview(preference: AppearancePreference) -> impl IntoElement {
    let sidebar_dark = preference == AppearancePreference::Dark;
    let reader_dark = preference != AppearancePreference::Light;
    let line = |width, color| view().w(px(width)).h(px(4.0)).rounded_sm().bg(rgb(color));
    let ink = if reader_dark { 0x778699 } else { 0xbac7d8 };
    view()
        .accessibility_elements_hidden(true)
        .pointer_events(PointerEvents::None)
        .flex_row()
        .w(px(104.0))
        .h(px(58.0))
        .rounded_md()
        .overflow_hidden()
        .border_1()
        .border_color(HAIRLINE)
        .child(
            view()
                .w(px(32.0))
                .items_center()
                .justify_center()
                .gap_2()
                .bg(rgb(if sidebar_dark { 0x141416 } else { 0xf4f4f3 }))
                .child(line(20.0, 0x3382db))
                .child(line(20.0, if sidebar_dark { 0x566880 } else { 0xbac7d8 }))
                .child(line(20.0, if sidebar_dark { 0x566880 } else { 0xbac7d8 })),
        )
        .child(
            view()
                .flex_1()
                .px_2()
                .justify_center()
                .gap_2()
                .bg(rgb(if reader_dark { 0x1b1c1f } else { 0xffffff }))
                .child(line(36.0, if reader_dark { 0xe3eaf3 } else { 0x34455d }))
                .child(line(52.0, ink))
                .child(line(44.0, ink)),
        )
}

fn appearance_button(
    label: &'static str,
    preference: AppearancePreference,
    current: Signal<AppearancePreference>,
    actions: Signal<crate::workspace::WorkspaceActions>,
) -> impl IntoElement {
    let is_selected = move || current.get() == preference;
    button()
        .selected(move || current.get() == preference)
        .test_id(match preference {
            AppearancePreference::System => "appearance-system",
            AppearancePreference::Light => "appearance-light",
            AppearancePreference::Dark => "appearance-dark",
        })
        .selected_style(|style| style.border_2().border_color(ACCENT_TEXT).bg(SELECTED))
        .accessibility_label(label)
        .flex_col()
        .gap_2()
        .items_center()
        .border_2()
        .p_2()
        .rounded_lg()
        .border_color(AdaptiveColor::TRANSPARENT)
        .bg(SUBTLE)
        .app_class("hover:border-border focus-visible:ring-2 focus-visible:ring-primary")
        .child(appearance_preview(preference))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    text(move || if is_selected() { "✓" } else { " " })
                        .test_id(match preference {
                            AppearancePreference::System => "appearance-system-check",
                            AppearancePreference::Light => "appearance-light-check",
                            AppearancePreference::Dark => "appearance-dark-check",
                        })
                        .w(px(12.0))
                        .text_color(ACCENT_TEXT),
                )
                .child(text(label).text_size(px(13.0)).font_weight(FontWeight(500))),
        )
        .on_press(move |_: &()| (actions.get().set_appearance)(preference))
}

#[cfg(test)]
mod tests {
    use super::in_progress;

    #[cfg(feature = "ui-automation")]
    use super::{render_settings, render_team, render_updates};

    #[cfg(feature = "ui-automation")]
    use super::*;

    #[cfg(feature = "ui-automation")]
    use crate::{
        live_workspace::CachedWorkspace,
        sample_data::{
            FixtureData, fixture_issues, fixture_updates, fixture_users, sample_issues,
            sample_updates, sample_users,
        },
    };

    #[test]
    fn team_category_accepts_jira_indeterminate_and_status_name_fallbacks() {
        let mut issue = crate::sample_data::sample_issues()
            .into_iter()
            .next()
            .expect("fixture has an issue");
        issue.status.category = Some("indeterminate".to_owned());
        assert!(in_progress(&issue));

        issue.status.category = None;
        issue.status.name = "In Progress".to_owned();
        assert!(in_progress(&issue));

        issue.status.category = Some("done".to_owned());
        assert!(!in_progress(&issue));
    }

    #[cfg(feature = "ui-automation")]
    #[component]
    fn ActivityFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let issues = sample_issues();
        let events = sample_updates();
        context.cached.set(CachedWorkspace { issues, events });
        context.users.set(sample_users());
        context.configured.set(true);
        context.window_width.set(720.0);
        render_updates(context, signal(false))
    }

    #[cfg(feature = "ui-automation")]
    #[component]
    fn TeamFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let issues = sample_issues();
        let events = sample_updates();
        context.team_cached.set(CachedWorkspace { issues, events });
        context.users.set(sample_users());
        context.team_members.set(vec!["fixture-member".to_owned()]);
        context.configured.set(true);
        context.window_width.set(1100.0);
        render_team(context, signal(false))
    }

    #[cfg(feature = "ui-automation")]
    #[component]
    fn TeamWorstFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let issues = fixture_issues(FixtureData::Worst);
        let first_issue_id = issues[0].id.clone();
        context.team_cached.set(CachedWorkspace {
            issues,
            events: fixture_updates(FixtureData::Worst),
        });
        context.users.set(fixture_users(FixtureData::Worst));
        context.team_members.set(vec!["amina".to_owned()]);
        context.team_selected_issue.set(Some(first_issue_id));
        context.configured.set(true);
        context.window_width.set(900.0);
        render_team(context, signal(false))
    }

    #[cfg(feature = "ui-automation")]
    #[component]
    fn TeamWorstMissingPriorityFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let issues = fixture_issues(FixtureData::Worst);
        let missing_priority_issue_id = issues[1].id.clone();
        context.team_cached.set(CachedWorkspace {
            issues,
            events: fixture_updates(FixtureData::Worst),
        });
        context.users.set(fixture_users(FixtureData::Worst));
        context.team_members.set(vec!["amina".to_owned()]);
        context
            .team_selected_issue
            .set(Some(missing_priority_issue_id));
        context.configured.set(true);
        context.window_width.set(900.0);
        render_team(context, signal(false))
    }

    #[cfg(feature = "ui-automation")]
    #[component]
    fn SettingsFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let users = sample_users();
        context.users.set(users);
        context.configured.set(true);
        let appearance = context.appearance;
        let actions = crate::workspace::WorkspaceActions {
            set_appearance: std::rc::Rc::new(move |preference| appearance.set(preference)),
            ..crate::workspace::WorkspaceActions::default()
        };
        context.actions.set(actions);
        render_settings(context, signal(false))
    }

    #[cfg(feature = "ui-automation")]
    #[component]
    fn SettingsWorstFixtureRoot() -> impl IntoElement {
        let context = crate::workspace::WorkspaceContext::new();
        let users = fixture_users(FixtureData::Worst);
        context.team_members.set(
            users
                .iter()
                .map(|user| user.account_id.to_string())
                .collect(),
        );
        context.users.set(users);
        context.configured.set(true);
        render_settings(context, signal(false))
    }

    #[cfg(feature = "ui-automation")]
    mod fixture_ui {
        use super::*;
        use nsh_engine::{EngineConfig, Root};
        use nsh_testing::windowed_root;

        #[test]
        fn settings_group_heading_sits_between_page_title_and_body() -> Result<(), String> {
            let mut config = EngineConfig::new(Root::of::<SettingsWorstFixtureRoot>());
            config.viewport = Size::new(px(720.0), px(900.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config).expect("local settings fixture");
            app.wait_for("role:tab[Team tracker]")?;
            app.press("role:tab[Team tracker]")?;
            app.wait_for("id:settings-group >> text:Team tracker")?;
            let screen = app.screen();
            let page = screen.span_style("text:Settings")?;
            let group = screen.span_style("id:settings-group >> text:Team tracker")?;
            let body = screen.span_style("text:Find teammates by name")?;
            assert!(page.font_size > group.font_size && group.font_size >= body.font_size);
            assert!(group.font_weight > body.font_weight);
            assert!(
                screen
                    .span_style("text:5 configured · maximum")?
                    .font_variant
                    .has(nsh_core::FontVariant::TABULAR_NUMS)
            );
            Ok(())
        }

        #[test]
        fn theme_previews_fit_the_group_and_preserve_selection_at_narrow_widths()
        -> Result<(), String> {
            for width in [720.0, 1200.0] {
                let mut config = EngineConfig::new(Root::of::<SettingsFixtureRoot>());
                config.viewport = Size::new(px(width), px(760.0));
                config.environment.window = config.viewport;
                let mut app = crate::ui_test::start(config).expect("settings fixture starts");
                app.wait_for("role:button[Dark]")?;
                let nodes = app.screen().layout_nodes();
                let bounds = |id| {
                    nodes
                        .iter()
                        .find(|node| node.test_id.as_deref() == Some(id) && !node.hidden)
                        .expect("visible appearance control")
                        .bounds
                };
                let group = bounds("settings-group");
                for id in ["appearance-system", "appearance-light", "appearance-dark"] {
                    let choice = bounds(id);
                    assert!(choice.size.width.0 >= 104.0 && choice.size.height.0 >= 58.0);
                    assert!(choice.origin.x.0 >= group.origin.x.0);
                    assert!(
                        choice.origin.x.0 + choice.size.width.0
                            <= width.min(group.origin.x.0 + group.size.width.0)
                    );
                    assert!(
                        choice.origin.y.0 + choice.size.height.0
                            <= group.origin.y.0 + group.size.height.0
                    );
                }
                app.press("role:button[Dark]")?;
                assert!(app.screen().selected("id:appearance-dark")?);
                assert!(!app.screen().selected("id:appearance-system")?);
            }
            Ok(())
        }

        #[test]
        fn activity_selection_opens_local_reader_and_back_restores_list() {
            let mut config = EngineConfig::new(Root::of::<ActivityFixtureRoot>());
            config.viewport = Size::new(px(720.0), px(900.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config)
                .expect("fixture activity screen starts without Jira access");
            app.wait_for("id:updates-screen")
                .expect("activity screen is visible");
            app.wait_for("id:update-group")
                .expect("fixture activity rows are rendered");
            assert!(
                app.screen()
                    .matches("label:Local Jira activity")
                    .expect("fixture screen query succeeds")
            );

            app.press("id:update-list >> id:update-select-issue >> nth=0")
                .expect("selecting a ticket opens the local reader");
            app.wait_for("id:update-mobile-reading")
                .expect("compact reading pane is shown");
            app.wait_for("id:update-reading-pane")
                .expect("cached issue detail is visible");
            app.press("id:update-open-in-issues")
                .expect("explicit Issues action is reachable");
            app.press("id:update-reading-back")
                .expect("Back returns to activity list");
            app.wait_for("id:update-list")
                .expect("activity list is restored");

            let screen = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("updates-screen"))
                .expect("activity screen has a stable layout id");
            assert!(screen.bounds.size.width.0 <= 720.0);
            assert!(!screen.hidden);
        }

        #[test]
        fn team_table_and_read_only_detail_share_the_desktop_viewport() {
            let mut config = EngineConfig::new(windowed_root::<TeamFixtureRoot>());
            config.environment.os = nsh_core::platform::Os::MacOs;
            config.environment.idiom = nsh_core::platform::Idiom::Desktop;
            config.viewport = Size::new(px(1370.0), px(900.0));
            config.environment.window = config.viewport;
            let mut app =
                crate::ui_test::start(config).expect("fixture team screen starts locally");
            app.wait_for("id:team-screen")
                .expect("team tracker is visible");
            app.wait_for("id:team-ticket-table")
                .expect("sortable table is mounted");
            app.wait_for("id:team-issue-detail")
                .expect("read-only local issue detail is mounted");
            assert!(
                app.screen()
                    .matches("label:In-progress team issues")
                    .expect("fixture screen query succeeds")
            );

            let initial_ticket_order = app
                .screen()
                .texts()
                .into_iter()
                .filter(|text| matches!(*text, "DESK-171" | "DESK-184"))
                .take(2)
                .collect::<Vec<_>>();
            assert_eq!(initial_ticket_order, ["DESK-171", "DESK-184"]);
            assert!(
                app.screen()
                    .matches("id:team-issue-detail >> text:Read-only Jira desktop MVP")
                    .expect("fixture screen query succeeds")
            );

            app.press("id:team-ticket-table >> id:sort:age")
                .expect("the default age sort can switch to ascending");
            let ascending_ticket_order = app
                .screen()
                .texts()
                .into_iter()
                .filter(|text| matches!(*text, "DESK-171" | "DESK-184"))
                .take(2)
                .collect::<Vec<_>>();
            assert_eq!(ascending_ticket_order, ["DESK-184", "DESK-171"]);
            assert!(
                app.screen()
                    .matches("id:team-issue-detail >> text:Read-only Jira desktop MVP")
                    .expect("fixture screen query succeeds")
            );

            app.press("id:team-open-in-issues")
                .expect("explicit Issues action is reachable");

            let nodes = app.screen().layout_nodes();
            let table = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("team-ticket-table"))
                .expect("table geometry is recorded");
            let detail = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("team-issue-detail"))
                .expect("detail geometry is recorded");
            let text_x = |label: &str| {
                nodes
                    .iter()
                    .filter(|node| {
                        !node.hidden
                            && node
                                .text
                                .as_ref()
                                .is_some_and(|text| text.text.text.as_str() == label)
                    })
                    .map(|node| node.bounds.origin.x.0)
                    .min_by(f32::total_cmp)
                    .expect("visible table text")
            };
            let ticket_header = text_x("Issue");
            assert!(ticket_header - table.bounds.origin.x.0 >= 5.0);
            assert!((ticket_header - text_x("DESK-184")).abs() < 2.0);
            assert!(table.bounds.size.width.0 >= 280.0);
            assert!(detail.bounds.size.width.0 >= 320.0);
            assert!(!table.hidden && !detail.hidden);
        }

        #[test]
        fn team_worst_case_detail_keeps_long_summary_and_open_action_in_narrow_split() {
            let mut config = EngineConfig::new(Root::of::<TeamWorstFixtureRoot>());
            config.viewport = Size::new(px(900.0), px(820.0));
            config.environment.window = config.viewport;
            let mut app =
                crate::ui_test::start(config).expect("worst-case Team fixture starts locally");
            app.wait_for("id:team-ticket-table")
                .expect("Team table is mounted");
            app.wait_for("id:team-issue-detail")
                .expect("worst-case issue detail is mounted");

            assert!(app.screen().matches("text:Aleksandra Wiśniewska-Kowalczyk — review the cross-platform synchronization behavior for https://docs.example.com/projects/enterprise-integration/release-candidates/2026/q4/acceptance-matrix-with-required-verification-steps").expect("fixture screen query succeeds"));
            assert!(
                app.screen()
                    .matches("text:Lowest")
                    .expect("fixture screen query succeeds")
            );
            let nodes = app.screen().layout_nodes();
            let detail = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("team-issue-detail"))
                .expect("detail pane geometry is recorded");
            let open_action = nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some("team-open-in-issues"))
                .expect("Open in Issues action geometry is recorded");
            assert!(detail.bounds.size.width.0 >= 320.0);
            assert!(!detail.hidden && !open_action.hidden);
            assert!(open_action.bounds.size.width.0 > 0.0);
            assert!(
                open_action.bounds.origin.x.0 + open_action.bounds.size.width.0 <= 900.0,
                "Open in Issues remains inside the narrow window"
            );
        }

        #[test]
        fn team_detail_shows_fallback_for_issue_without_priority() {
            let mut config = EngineConfig::new(Root::of::<TeamWorstMissingPriorityFixtureRoot>());
            config.viewport = Size::new(px(900.0), px(820.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config)
                .expect("missing-priority Team fixture starts locally");
            app.wait_for("id:team-ticket-table")
                .expect("Team table is mounted");
            app.wait_for("id:team-issue-detail")
                .expect("selected issue detail is mounted");

            assert!(
                app.screen()
                    .matches("text:Jo · optional fields are unavailable")
                    .expect("fixture screen query succeeds")
            );
            assert!(
                app.screen()
                    .matches("text:No priority")
                    .expect("fixture screen query succeeds")
            );
        }

        #[test]
        fn settings_exposes_name_search_and_removable_team_preferences() {
            let mut config = EngineConfig::new(windowed_root::<SettingsFixtureRoot>());
            config.viewport = Size::new(px(720.0), px(900.0));
            config.environment.window = config.viewport;
            config.environment.os = nsh_core::platform::Os::MacOs;
            config.environment.idiom = nsh_core::platform::Idiom::Desktop;
            let mut app =
                crate::ui_test::start(config).expect("fixture settings screen starts locally");
            app.wait_for("id:settings-screen")
                .expect("settings screen is visible");
            assert!(
                app.screen()
                    .matches("role:tablist[Settings categories]")
                    .expect("fixture screen query succeeds")
            );
            assert!(
                app.screen()
                    .matches("role:tab[Appearance]")
                    .expect("fixture screen query succeeds")
            );
            assert_eq!(
                app.screen().selected("id:settings-category-appearance"),
                Ok(true)
            );
            app.press_key("tab").expect("Tab enters the category list");
            app.press_key("right")
                .expect("Right selects the next category");
            assert_eq!(
                app.screen().selected("id:settings-category-scope"),
                Ok(true)
            );
            let scope = "label:JQL scope";
            let default = jira_application::DEFAULT_JQL_SCOPE;
            assert!(default.contains(r#"createdDate >= "-365d""#));
            assert_eq!(app.screen().input_text(scope), Ok(Some(default)));
            app.clear(scope).expect("clear the fixture scope");
            let recovery =
                "text:Enter a JQL expression without ORDER BY, or use the default scope.";
            assert!(app.screen().matches(recovery).expect("invalid scope hint"));
            for (query, count) in [
                ("a", "1 character · 1 byte"),
                ("é", "1 character · 2 bytes"),
            ] {
                app.type_text(scope, query)
                    .expect("enter a single character");
                assert!(
                    app.screen()
                        .texts()
                        .iter()
                        .any(|text| text.starts_with(count))
                );
                app.clear(scope).expect("clear the fixture scope");
            }
            let draft = "project = DESK AND status != Done AND assignee = currentUser()";
            app.type_text(scope, draft).expect("enter a custom scope");
            for width in [1440.0, 320.0, 720.0] {
                app.set_viewport(Size::new(px(width), px(900.0)))
                    .expect("resize settings");
                assert_eq!(app.screen().input_text(scope), Ok(Some(draft)));
                let editor = app
                    .screen()
                    .layout_nodes()
                    .into_iter()
                    .find(|node| node.test_id.as_deref() == Some("settings-scope") && !node.hidden)
                    .expect("visible JQL editor")
                    .bounds;
                // The page and group each have 20pt padding, plus the group's border.
                for inset in [editor.left().0, width - editor.right().0] {
                    assert!((40.0..=42.0).contains(&inset), "{width}pt: {editor:?}");
                }
            }
            assert!(!app.screen().matches(recovery).expect("corrected scope"));
            app.press("id:settings-scope-reset")
                .expect("restore the default scope locally");
            assert_eq!(app.screen().input_text(scope), Ok(Some(default)));

            app.press("id:settings-category-appearance")
                .expect("appearance category can be opened");
            app.wait_for("id:appearance-system")
                .expect("appearance choices are visible");
            assert_eq!(app.screen().selected("id:appearance-system"), Ok(true));
            assert!(
                app.screen()
                    .matches("id:appearance-system >> text:✓")
                    .expect("System appearance checkmark selector is valid")
            );
            app.press("id:appearance-light")
                .expect("appearance choice is operable");
            assert_eq!(app.screen().selected("id:appearance-light"), Ok(true));
            assert!(
                app.screen()
                    .matches("id:appearance-light >> text:✓")
                    .expect("Light appearance checkmark selector is valid")
            );
            assert!(
                !app.screen()
                    .matches("id:appearance-system >> text:✓")
                    .expect("deselected System appearance selector is valid")
            );

            app.press("id:settings-category-team")
                .expect("team preference tab is accessible");
            app.wait_for("id:settings-team-editor")
                .expect("team preferences are available in Settings");
            assert!(
                app.screen()
                    .matches("label:Search Jira users by name or email")
                    .expect("fixture screen query succeeds")
            );
            assert!(
                app.screen()
                    .matches("id:settings-team-save")
                    .expect("fixture screen query succeeds")
            );
        }

        #[test]
        fn settings_worst_case_names_keep_remove_actions_visible_in_narrow_pane() {
            let mut config = EngineConfig::new(windowed_root::<SettingsWorstFixtureRoot>());
            config.viewport = Size::new(px(520.0), px(820.0));
            config.environment.window = config.viewport;
            config.environment.os = nsh_core::platform::Os::MacOs;
            config.environment.idiom = nsh_core::platform::Idiom::Desktop;
            let mut app =
                crate::ui_test::start(config).expect("worst-case settings fixture starts locally");
            app.wait_for("id:settings-screen")
                .expect("settings screen is visible");
            app.press("id:settings-category-team")
                .expect("team preferences are available");
            app.wait_for("id:settings-team-members")
                .expect("worst-case configured members are rendered");

            assert!(
                app.screen()
                    .matches("text:Aleksandra Wiśniewska-Kowalczyk")
                    .expect("fixture screen query succeeds")
            );
            assert!(
                app.screen()
                    .matches("text:Christopher Alexander Montgomery III")
                    .expect("fixture screen query succeeds")
            );
            let nodes = app.screen().layout_nodes();
            let rows = nodes
                .iter()
                .filter(|node| node.test_id.as_deref() == Some("settings-team-member"))
                .collect::<Vec<_>>();
            let removes = nodes
                .iter()
                .filter(|node| node.test_id.as_deref() == Some("settings-team-remove"))
                .collect::<Vec<_>>();
            assert_eq!(
                rows.len(),
                5,
                "all configured fixture members remain visible"
            );
            assert_eq!(
                removes.len(),
                rows.len(),
                "each member keeps its Remove action"
            );
            assert!(
                rows.iter()
                    .all(|row| !row.hidden && row.bounds.size.width.0 > 0.0)
            );
            assert!(removes.iter().all(|remove| {
                !remove.hidden
                    && remove.bounds.size.width.0 > 0.0
                    && remove.bounds.origin.x.0 + remove.bounds.size.width.0 <= 520.0
            }));
        }
    }
}
