//! Native Shell app root, sign-in flow, workspace services, and navigation.
mod commands;
mod preferences;
#[cfg(all(test, feature = "ui-automation"))]
mod shell_tests;

use std::{collections::HashSet, rc::Rc, sync::Arc};

use jira_application::{
    CancellationToken, DefaultPollingPolicy, ErrorKind, JiraCommentWritePort, JiraIssueEditPort,
    JiraIssueWatchPort, JiraReadPort,
};
use jira_domain::{AccountId, EventId, IssueId};
use nsh_base::{button, checkbox, input};
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

use crate::{
    config::{
        LiveSession, StartupSelection, live_session_from_manual_configuration,
        startup_from_environment,
    },
    credential_store::{
        DeleteOutcome, SavedCredentials, delete_saved_credentials, load_saved_credentials,
        save_credentials,
    },
    issues,
    layout::{ACCENT_TEXT, HAIRLINE, PANEL, SECONDARY_TEXT, SELECTED, SIDEBAR, SUBTLE},
    live_workspace::{CachedWorkspace, LiveWorkspace},
    local_data::{
        PersistedTeamMember, load_preferences, normalize_issue_jql_scope, normalize_team_members,
        save_preferences,
    },
    sample_data, secondary,
    workspace::{AppearancePreference, WorkspaceActions, WorkspaceContext},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Section {
    Issues,
    Updates,
    Team,
    Settings,
}

#[derive(Clone, Copy)]
enum ShellIcon {
    Issues,
    Activity,
    Team,
    Settings,
    Account,
    Search,
    Refresh,
    SidebarExpanded,
    SidebarCollapsed,
}

fn shell_icon(icon: ShellIcon) -> impl IntoElement {
    use nsh_core::canvas::LineCap;

    let stroke = nsh_core::SvgPaint::CurrentColor;
    let base = || {
        Painter::new()
            .line_width(1.5)
            .line_cap(LineCap::Round)
            .line_join(nsh_core::canvas::LineJoin::Round)
            .stroke_style_from_view(stroke)
    };
    let drawing = match icon {
        ShellIcon::Account => base()
            .begin_path()
            .move_to(6.0, 4.0)
            .line_to(10.0, 8.0)
            .line_to(6.0, 12.0)
            .stroke(),
        ShellIcon::Search => base()
            .begin_path()
            .arc(6.75, 6.75, 4.75, 0.0, std::f32::consts::TAU)
            .move_to(10.25, 10.25)
            .line_to(14.0, 14.0)
            .stroke(),
        ShellIcon::Refresh => base()
            .begin_path()
            .arc(8.0, 8.0, 5.5, 0.25, 5.8)
            .line_to(13.0, 1.75)
            .move_to(13.0, 5.45)
            .line_to(9.25, 5.45)
            .stroke(),
        ShellIcon::Issues => base()
            .begin_path()
            .round_rect(
                Bounds::from_corners(point(px(3.0), px(2.0)), point(px(13.0), px(14.0))),
                px(1.0),
            )
            .stroke()
            .begin_path()
            .move_to(5.0, 5.0)
            .line_to(11.0, 5.0)
            .move_to(5.0, 8.0)
            .line_to(11.0, 8.0)
            .move_to(5.0, 11.0)
            .line_to(9.0, 11.0)
            .stroke(),
        ShellIcon::Activity => base()
            .begin_path()
            .move_to(1.5, 8.5)
            .line_to(4.5, 8.5)
            .line_to(6.5, 4.0)
            .line_to(9.0, 12.0)
            .line_to(11.0, 7.0)
            .line_to(12.5, 8.5)
            .line_to(14.5, 8.5)
            .stroke(),
        ShellIcon::Team => base()
            .begin_path()
            .arc(5.2, 5.0, 2.0, 0.0, std::f32::consts::TAU)
            .stroke()
            .begin_path()
            .arc(10.8, 5.0, 2.0, 0.0, std::f32::consts::TAU)
            .stroke()
            .begin_path()
            .move_to(1.8, 13.5)
            .quadratic_curve_to(point(px(2.0), px(9.0)), point(px(5.2), px(9.0)))
            .quadratic_curve_to(point(px(8.4), px(9.0)), point(px(8.6), px(13.5)))
            .move_to(7.4, 13.5)
            .quadratic_curve_to(point(px(7.6), px(9.0)), point(px(10.8), px(9.0)))
            .quadratic_curve_to(point(px(14.0), px(9.0)), point(px(14.2), px(13.5)))
            .stroke(),
        ShellIcon::Settings => base()
            .begin_path()
            .arc(8.0, 8.0, 5.2, 0.0, std::f32::consts::TAU)
            .stroke()
            .begin_path()
            .arc(8.0, 8.0, 2.0, 0.0, std::f32::consts::TAU)
            .stroke()
            .begin_path()
            .move_to(8.0, 1.0)
            .line_to(8.0, 3.0)
            .move_to(8.0, 13.0)
            .line_to(8.0, 15.0)
            .move_to(1.0, 8.0)
            .line_to(3.0, 8.0)
            .move_to(13.0, 8.0)
            .line_to(15.0, 8.0)
            .stroke(),
        ShellIcon::SidebarExpanded | ShellIcon::SidebarCollapsed => {
            let mut painter = base()
                .begin_path()
                .round_rect(
                    Bounds::from_corners(point(px(1.5), px(2.0)), point(px(14.5), px(14.0))),
                    px(1.2),
                )
                .stroke()
                .begin_path()
                .move_to(5.0, 2.0)
                .line_to(5.0, 14.0);
            if matches!(icon, ShellIcon::SidebarExpanded) {
                painter = painter
                    .move_to(11.0, 6.0)
                    .line_to(9.0, 8.0)
                    .line_to(11.0, 10.0);
            } else {
                painter = painter
                    .move_to(9.0, 6.0)
                    .line_to(11.0, 8.0)
                    .line_to(9.0, 10.0);
            }
            painter.stroke()
        }
    };
    canvas(drawing)
        .w(px(16.0))
        .h(px(16.0))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

fn app_mark(size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(include_str!(
        "../../../assets/app-icon/dev.jiradesk.JiraDesk.svg"
    )))
    .test_id("jira-desk-mark")
    .w(px(size))
    .h(px(size))
    .flex_shrink_0()
    .accessibility_elements_hidden(true)
}

#[component]
pub fn App() -> impl IntoElement {
    app_with_fixture(fixture_argument(), fixture_data_argument())
}

pub(crate) fn app_with_fixture(
    fixture: Option<String>,
    requested_fixture_data: Option<sample_data::FixtureData>,
) -> impl IntoElement {
    let context = WorkspaceContext::new();
    let owner = Owner::current();
    let section = signal(Section::Issues);
    let desktop_rail = signal(true);
    let sidebar_collapsed = signal(false);
    let base_url = signal(String::new());
    let email = signal(String::new());
    let api_token = signal(String::new());
    let remember_credentials = signal(true);
    let onboarding_busy = signal(false);
    let onboarding_error = signal(String::new());
    let fixture_data = signal(requested_fixture_data.unwrap_or_default());

    let fixture_mode = cfg!(feature = "ui-automation") && fixture.is_some();
    let actions = make_actions(context, owner, section, fixture_mode);
    context.actions.set(actions);
    if !fixture_mode {
        crate::desktop::install(context);
        preferences::install(context, sidebar_collapsed);
        start_automatic_refresh(context, owner);
    }

    if fixture_mode
        && matches!(
            fixture.as_deref(),
            Some("workspace" | "workspace-compact" | "workspace-wide")
        )
    {
        load_workspace_fixture(context, fixture_data.get());
    } else if !fixture_mode {
        match startup_from_environment() {
            StartupSelection::Live(session) => {
                context
                    .status
                    .set("Opening cached Jira workspace…".to_owned());
                start_session(context, owner, session);
            }
            StartupSelection::ConfigurationError(error) => {
                onboarding_error.set(format!(
                    "{error}. Check your configuration or sign in below."
                ));
            }
            StartupSelection::Preview => {
                check_saved_login(context, owner, onboarding_busy, onboarding_error);
            }
        }
    }

    let connect = Rc::new({
        move || {
            if fixture_mode {
                return;
            }
            if onboarding_busy.get() {
                return;
            }
            let base = base_url.get().trim().to_owned();
            let account_email = email.get().trim().to_owned();
            let token = api_token.get();
            onboarding_busy.set(true);
            onboarding_error.set(String::new());
            api_token.set(String::new());
            context
                .status
                .set("Verifying Jira credentials and configuring your connection…".to_owned());
            let remember = remember_credentials.get();
            let saved = remember
                .then(|| SavedCredentials::new(base.clone(), account_email.clone(), token.clone()));
            spawn_owned(owner, async move {
                match live_session_from_manual_configuration(base, account_email, token).await {
                    Ok(session) => match open_session(session, context, owner).await {
                        Ok(()) => {
                            onboarding_busy.set(false);
                            if let Some(saved) = saved {
                                match saved {
                                    Ok(saved) => {
                                        if let Err(error) = save_credentials(saved).await {
                                            context.status.set(format!("Connected. Could not save your Jira login securely ({error}); sign in again next time."));
                                        }
                                    }
                                    Err(error) => context.status.set(format!("Connected. Could not save your Jira login securely ({error}); sign in again next time.")),
                                }
                            }
                        }
                        Err(copy) => {
                            context.status.set(copy.clone());
                            onboarding_error.set(copy);
                            onboarding_busy.set(false);
                        }
                    },
                    Err(error) => {
                        onboarding_error.set(format!(
                            "{error} Re-enter your scoped API token and try again."
                        ));
                        context.status.set(String::new());
                        onboarding_busy.set(false);
                    }
                }
            });
        }
    });

    let content = dynamic(move || {
        if context.configured.get() {
            workspace_shell(
                context,
                section,
                desktop_rail,
                sidebar_collapsed,
                (requested_fixture_data.is_some() && fixture_mode).then_some(fixture_data),
            )
            .into_element()
        } else {
            onboarding(
                context,
                base_url,
                email,
                api_token,
                remember_credentials,
                onboarding_busy,
                onboarding_error,
                connect.clone(),
                !fixture_mode,
            )
            .into_element()
        }
    });

    view()
        .test_id("jira-desk-root")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .bg(move || nsh_base::theme().background)
        .text_color(move || nsh_base::theme().foreground)
        .on_layout(move |bounds: &Bounds<Points>| {
            let next = bounds.size.width.0 >= 1020.0;
            if desktop_rail.get_untracked() != next {
                desktop_rail.set(next);
            }
        })
        .child(content)
}

fn fixture_argument() -> Option<String> {
    if !cfg!(feature = "ui-automation") {
        return None;
    }
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--fixture" {
            return args.next();
        }
        if let Some(value) = arg.strip_prefix("--fixture=") {
            return Some(value.to_owned());
        }
    }
    None
}

fn fixture_data_argument() -> Option<sample_data::FixtureData> {
    if !cfg!(feature = "ui-automation") {
        return None;
    }
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--fixture-data" {
            return args
                .next()
                .as_deref()
                .and_then(sample_data::FixtureData::parse);
        }
        if let Some(value) = arg.strip_prefix("--fixture-data=") {
            return sample_data::FixtureData::parse(value);
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionField {
    Site,
    Email,
    Token,
}

impl ConnectionField {
    fn valid(self, value: &str) -> bool {
        match self {
            Self::Site => {
                jira_http::JiraBaseUrl::parse(crate::config::normalize_manual_base_url(value))
                    .is_ok()
            }
            Self::Email => value.trim().split_once('@').is_some_and(|(local, domain)| {
                !local.is_empty()
                    && !local.chars().any(char::is_whitespace)
                    && !domain.contains('@')
                    && !domain.chars().any(char::is_whitespace)
                    && domain.contains('.')
                    && domain.split('.').all(|part| !part.is_empty())
            }),
            Self::Token => !value.is_empty() && !value.chars().any(char::is_whitespace),
        }
    }

    fn guidance(self) -> &'static str {
        match self {
            Self::Site => "Enter your Jira site, such as your-team.atlassian.net.",
            Self::Email => "Enter your Atlassian email, such as you@example.com.",
            Self::Token => "Enter a scoped API token without spaces or line breaks.",
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn onboarding(
    context: WorkspaceContext,
    base_url: Signal<String>,
    email: Signal<String>,
    api_token: Signal<String>,
    remember: Signal<bool>,
    busy: Signal<bool>,
    error: Signal<String>,
    connect: Rc<dyn Fn()>,
    connection_enabled: bool,
) -> impl IntoElement {
    let site_field = element_ref();
    let email_field = element_ref();
    let token_field = element_ref();
    let invalid = signal(None::<ConnectionField>);
    let connect = Rc::new(move || {
        if busy.get() || !connection_enabled {
            return;
        }
        for (kind, value, field) in [
            (ConnectionField::Site, base_url, site_field),
            (ConnectionField::Email, email, email_field),
            (ConnectionField::Token, api_token, token_field),
        ] {
            if !value.with(|value| kind.valid(value)) {
                error.set(String::new());
                context.status.set(String::new());
                invalid.set(Some(kind));
                field.focus();
                return;
            }
        }
        invalid.set(None);
        connect();
    });
    let submit_token = connect.clone();
    let busy_copy = move || {
        if busy.get() {
            "Connecting to Jira…"
        } else {
            "Connect to Jira"
        }
    };
    let field =
        |kind: ConnectionField, label: &'static str, value: Signal<String>, field: Input| {
            let rejected = move || invalid.get() == Some(kind);
            let danger = AdaptiveColor::rgb(0x9f1d16, 0xff8a80);
            view()
                .flex_col()
                .gap_1()
                .child(text(label).text_size(px(13.0)).font_weight(FontWeight(600)))
                .child(
                    field
                        .label(label)
                        .value(move || value.get())
                        .on_change(move |input: &str| {
                            value.set(input.to_owned());
                            if rejected() && kind.valid(input) {
                                invalid.set(None);
                            }
                        })
                        .accessibility_state(move || AccessibilityState {
                            invalid: rejected(),
                            ..Default::default()
                        })
                        .accessibility_description(
                            move || if rejected() { kind.guidance() } else { "" },
                        )
                        .w_full()
                        .min_h(px(38.0))
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .border_1()
                        .border_color(move || {
                            if rejected() {
                                danger
                            } else {
                                crate::layout::CONTROL_OUTLINE
                            }
                        })
                        .bg(SUBTLE)
                        .text_color(move || nsh_base::theme().foreground)
                        .app_class("focus-visible:ring-2 focus-visible:ring-primary"),
                )
                .child(when(rejected, move || {
                    text(kind.guidance())
                        .test_id("onboarding-field-error")
                        .role(AccessibilityRole::Alert)
                        .text_color(danger)
                        .text_size(px(13.0))
                }))
        };
    let form = view()
        .test_id("onboarding-card")
        .flex_col()
        .gap_4()
        .w_full()
        .max_w(px(480.0))
        .p_6()
        .rounded(px(16.0))
        .border_1()
        .border_color(HAIRLINE)
        .bg(PANEL)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(app_mark(40.0))
                .child(text("Jira Desk").role(AccessibilityRole::Header).text_size(px(24.0)).font_weight(FontWeight::BOLD)),
        )
        .child(
            text("Connect your Jira Cloud account to follow assigned and watched issues and track your team’s work.")
                .text_color(SECONDARY_TEXT)
                .text_size(px(14.0)),
        )
        .child(field(ConnectionField::Site, "Jira site", base_url, input()
            .element_ref(&site_field)
            .test_id("onboarding-site")
            .placeholder("your-team.atlassian.net")
            .on_submit(move |_: &str| { email_field.focus(); })))
        .child(field(ConnectionField::Email, "Atlassian email", email, input()
            .element_ref(&email_field)
            .test_id("onboarding-email")
            .placeholder("you@example.com")
            .on_submit(move |_: &str| { token_field.focus(); })))
        .child(field(ConnectionField::Token, "Scoped API token", api_token, input()
            .element_ref(&token_field)
            .test_id("onboarding-token")
            .placeholder("Paste your API token")
            .masked(true)
            .on_submit(move |_: &str| submit_token()))
            .child(text("Include read:jira-user, read:jira-work and write:jira-work scopes.")
                .text_size(px(12.0))
                .text_color(SECONDARY_TEXT)))
        .child(
            checkbox()
                .test_id("remember-credentials")
                .accessibility_label("Remember login in the system keyring")
                .flex_row()
                .items_center()
                .gap_2()
                .min_h(px(28.0))
                .indicator_class(Some(
                    "h-4 w-4 rounded-sm border border-slate-500 bg-background checked:bg-blue-700 checked:border-blue-700 flex items-center justify-center".into(),
                ))
                .indicator(
                    text(move || if remember.get() { "✓" } else { "" })
                        .text_size(px(12.0))
                        .font_weight(FontWeight(700))
                        .accessibility_elements_hidden(true)
                        .text_color(rgb(0xffffff)),
                )
                .checked(move || remember.get())
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .child(text("Remember login in the system keyring").flex_1().min_w(px(0.0)).text_size(px(13.0)))
                .on_change(move |checked: &bool| remember.set(*checked)),
        )
        .child(button()
            .test_id("connect-to-jira")
            .disabled(move || busy.get() || !connection_enabled)
            .disabled_style(|style| style.bg(AdaptiveColor::rgb(0xdde6f3, 0x2b3a52)).text_color(SECONDARY_TEXT))
            .w_full()
            .min_h(px(40.0))
            .px_4()
            .py_2()
            .rounded_md()
            .bg(rgb(0x155fbd))
            .text_color(rgb(0xffffff))
            .items_center()
            .justify_center()
            .app_class("hover:bg-blue-700 active:bg-blue-800 focus-visible:ring-2 focus-visible:ring-primary")
            .child(text(busy_copy).font_weight(FontWeight(600)))
            .on_press(move |_: &()| connect()))
        .child(text("You’ll confirm each change before it’s sent to Jira.")
            .text_color(SECONDARY_TEXT)
            .text_size(px(12.0)))
        .child(dynamic(move || {
            let message = error.get();
            let status = context.status.get();
            if message.is_empty() && status.is_empty() {
                return None;
            }
            let mut feedback = view().flex_col().gap_2();
            if !message.is_empty() {
                feedback = feedback.child(view().test_id("onboarding-error-region")
                    .child(text(message.clone()).test_id("onboarding-error").role(AccessibilityRole::Alert)
                    .text_color(AdaptiveColor::rgb(0x9f1d16, 0xff8a80))));
            }
            if !status.is_empty() && status != message {
                feedback = feedback.child(view().test_id("onboarding-status-region")
                    .child(text(status).test_id("onboarding-status").text_size(px(13.0)).text_color(SECONDARY_TEXT)));
            }
            Some(feedback)
        }));
    view()
        .test_id("onboarding-screen")
        .flex_1()
        .min_h(px(0.0))
        .bg(SIDEBAR)
        .child(
            scroll().bounces(|| !reduce_motion()).flex_1().child(
                view()
                    .flex_col()
                    .items_center()
                    .p_4()
                    .pt(move || px((nsh_core::element::window().height.0 * 0.12).clamp(24.0, 112.0)))
                    .child(form),
            ),
        )
}

pub(crate) fn cached_issue_count(context: WorkspaceContext, desktop: bool) -> impl IntoElement {
    let count = computed(move || context.cached.with(|cache| cache.issues.len()));
    dynamic(move || {
        let count = count.get();
        let label = format!("{count} cached issue{}", if count == 1 { "" } else { "s" });
        text(if desktop {
            format!("{count} cached")
        } else {
            label.clone()
        })
        .test_id("cached-issue-count")
        .label(label)
        .text_size(px(12.0))
        .tabular_nums()
        .text_color(SECONDARY_TEXT)
    })
}

fn desktop_issue_header(context: WorkspaceContext) -> AnyElement {
    let split = computed(move || !crate::layout::compact(context.window_width.get()));
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text("Issues")
                .test_id("issues-workspace-title")
                .role(AccessibilityRole::Header)
                .text_size(px(16.0))
                .font_weight(FontWeight(600)),
        )
        .child(cached_issue_count(context, true))
        .child(dynamic(move || {
            split.get().then(|| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(view().w(px(1.0)).h(px(14.0)).bg(HAIRLINE))
                    .child(crate::layout::split_pane_controls(
                        context.issue_width,
                        context.window_width,
                    ))
            })
        }))
        .into_element()
}

fn workspace_shell(
    context: WorkspaceContext,
    section: Signal<Section>,
    desktop_rail: Signal<bool>,
    sidebar_collapsed: Signal<bool>,
    fixture_data: Option<Signal<sample_data::FixtureData>>,
) -> impl IntoElement {
    let site_label = context.site_label;
    let user = context.authenticated_user;
    let nav_button =
        |label: &'static str,
         selected_section: Section,
         section: Signal<Section>,
         id: &'static str| {
            let selected = move || section.get() == selected_section;
            button()
            .test_id(id)
            .accessibility_label(label)
            .selected(selected)
            .min_h(px(44.0))
            .min_w(px(44.0))
            .items_center()
            .justify_center()
            .px(move || px(if nsh_core::element::window().width.0 < 360.0 { 4.0 } else { 8.0 }))
            .rounded_md()
            .bg(move || {
                if selected() {
                    SELECTED
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .text_color(move || {
                if selected() {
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
                    .text_size(px(13.0))
                    .font_weight(FontWeight(if selected() { 600 } else { 400 }))
            }))
            .on_press(move |_: &()| section.set(selected_section))
        };
    let palette_open = signal(false);
    on_key("mod+k", move |_| palette_open.set(true));
    view()
        .test_id("workspace-shell")
        .flex_row()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || {
            if desktop_rail.get() {
                navigation_rail(context, section, sidebar_collapsed).into_element()
            } else {
                view().into_element()
            }
        }))
        .child(
            view()
                .test_id("workspace-content")
                .bg(PANEL)
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .on_layout(move |bounds: &Bounds<Points>| {
                    context.window_width.set(bounds.size.width.0)
                })
                .child(
                    view()
                        .test_id("shell-header")
                        .h(move || px(if desktop_rail.get() { 48.0 } else { 52.0 }))
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .border_b_1()
                        .border_color(HAIRLINE)
                        .bg(PANEL)
                        .child(dynamic(move || {
                            if !desktop_rail.get() {
                                return view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(app_mark(24.0))
                                    .child(text("Jira Desk").font_weight(FontWeight::BOLD))
                                    .into_element();
                            }
                            match section.get() {
                                Section::Issues => desktop_issue_header(context),
                                Section::Updates => secondary::activity_header(context),
                                Section::Team => secondary::team_header(context),
                                Section::Settings => text("Settings")
                                    .role(AccessibilityRole::Header)
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight(600))
                                    .into_element(),
                            }
                        }))
                        .child(dynamic(move || {
                            if desktop_rail.get() {
                                return view().flex_1().into_element();
                            }
                            let identity = |id: &'static str, label: String| {
                                text(label.clone())
                                    .test_id(id)
                                    .label(label.clone())
                                    .tooltip(crate::layout::hint(label))
                                    .w_full()
                                    .truncate()
                                    .text_size(px(12.0))
                                    .text_color(SECONDARY_TEXT)
                            };
                            view()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(identity("shell-site", site_label.get()))
                                .child(identity(
                                    "shell-user",
                                    user.get().map(|user| user.display_name).unwrap_or_default(),
                                ))
                                .into_element()
                        }))
                        .child(dynamic(move || {
                            commands::trigger(palette_open, desktop_rail.get())
                        }))
                        .child(dynamic(move || {
                            let desktop = desktop_rail.get();
                            view()
                                .test_id("refresh-jira")
                                .role(AccessibilityRole::Button)
                                .focusable(true)
                                .label("Refresh Jira")
                                .tooltip(crate::layout::hint("Refresh Jira"))
                                .disabled(move || context.is_syncing.get())
                                .text_color(SECONDARY_TEXT)
                                .min_h(px(if desktop { 32.0 } else { 44.0 }))
                                .min_w(px(if desktop { 32.0 } else { 44.0 }))
                                .px_2()
                                .flex_row()
                                .gap_2()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .app_class("hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary")
                                .child(shell_icon(ShellIcon::Refresh))
                                .child(dynamic(move || {
                                    (desktop && context.is_syncing.get())
                                        .then(|| text("Syncing…").text_size(px(12.0)))
                                }))
                                .on_press(move |_: &()| (context.actions.get().refresh)())
                        })),
                )
                .child(dynamic(move || {
                    if !desktop_rail.get() {
                        view()
                            .test_id("shell-nav")
                            .role(AccessibilityRole::Navigation)
                            .label("Main navigation")
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(HAIRLINE)
                            .bg(PANEL)
                            .children([
                                nav_button("Issues", Section::Issues, section, "nav-issues")
                                    .into_element(),
                                nav_button("Activity", Section::Updates, section, "nav-updates")
                                    .into_element(),
                                nav_button("Team tracker", Section::Team, section, "nav-team")
                                    .into_element(),
                                nav_button("Settings", Section::Settings, section, "nav-settings")
                                    .into_element(),
                            ])
                            .into_element()
                    } else {
                        view().into_element()
                    }
                }))
                .child(dynamic(move || {
                    // Rebuild the active secondary screen when the fixture changes so local
                    // selections and edit state from the previous dataset cannot leak across.
                    if let Some(selection) = fixture_data {
                        let _ = selection.get();
                    }
                    view()
                        .test_id("workspace-active-screen")
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .child(match section.get() {
                            Section::Issues => {
                                issues::issues_screen(context, desktop_rail).into_element()
                            }
                            Section::Updates => secondary::render_updates(context, desktop_rail),
                            Section::Team => secondary::render_team(context, desktop_rail),
                            Section::Settings => secondary::render_settings(context, desktop_rail),
                        })
                }))
                .child(dynamic(move || {
                    let status = context.status.get();
                    if let Some(selection) = fixture_data {
                        let desktop = desktop_rail.get();
                        let footer = view()
                            .test_id("fixture-status-footer")
                            .border_t_1()
                            .border_color(HAIRLINE)
                            .bg(SUBTLE);
                        let switch = fixture_data_switch(context, selection);
                        if desktop {
                            return footer
                                .flex_row()
                                .items_center()
                                .child(view().flex_1().min_w(px(0.0)).child(workspace_status_region(status)))
                                .child(switch)
                                .into_element();
                        }
                        return footer.flex_col()
                            .child(workspace_status_region(status))
                            .child(switch.pb_2())
                            .into_element();
                    }
                    view().border_t_1().border_color(HAIRLINE).child(workspace_status_region(status)).into_element()
                })),
        )
        .child(commands::palette(context, section, palette_open))
}

fn workspace_status_region(status: String) -> impl IntoElement {
    scroll()
        .test_id("workspace-status-region")
        .bounces(|| !reduce_motion())
        .h(px(32.0))
        .min_h(px(32.0))
        .flex_none()
        .bg(SUBTLE)
        .child(
            text(status)
                .test_id("workspace-status")
                .text_size(px(12.0))
                .px_4()
                .py_2()
                .text_color(SECONDARY_TEXT),
        )
}

fn fixture_data_switch(
    context: WorkspaceContext,
    selection: Signal<sample_data::FixtureData>,
) -> View {
    view()
        .test_id("fixture-data-switch")
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1()
        .px_3()
        .children(sample_data::FixtureData::ALL.into_iter().map(|candidate| {
            let label = candidate.name();
            button()
                .test_id(candidate.control_id())
                .min_h(px(24.0))
                .app_class("focus-visible:ring-2 focus-visible:ring-primary")
                .accessibility_label(format!("Fixture data: {label}"))
                .selected(move || selection.get() == candidate)
                .px(px(6.0))
                .py_1()
                .rounded_md()
                .text_size(px(12.0))
                .bg(move || {
                    if selection.get() == candidate {
                        AdaptiveColor::rgb(0xe6e6e5, 0x343538)
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .text_color(SECONDARY_TEXT)
                .child(text(label))
                .on_press(move |_: &()| {
                    selection.set(candidate);
                    load_workspace_fixture(context, candidate);
                })
                .into_element()
        }))
}

fn navigation_rail(
    context: WorkspaceContext,
    section: Signal<Section>,
    collapsed: Signal<bool>,
) -> impl IntoElement {
    let nav_item =
        |label: &'static str, count: Rc<dyn Fn() -> String>, target: Section, id: &'static str| {
            let count_id = match id {
                "nav-updates" => "nav-updates-count",
                "nav-team" => "nav-team-count",
                _ => "nav-count",
            };
            let selected = move || section.get() == target;
            view()
            .role(AccessibilityRole::Button)
            .focusable(true)
            .test_id(id)
            .label(label)
            .tooltip(crate::layout::hint(label).disabled(move || !collapsed.get()))
            .accessibility_state(move || AccessibilityState {
                selected: selected(),
                ..Default::default()
            })
            .app_class(
                "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
            )
            .w_full()
            .min_h(px(33.0))
            .px(move || px(if collapsed.get() { 15.0 } else { 10.0 }))
            .py_1()
            .rounded_md()
            .flex_row()
            .items_center()
            .gap_2()
            .bg(move || {
                if selected() {
                    AdaptiveColor::rgb(0xe3e3e1, 0x303135)
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .text_color(SECONDARY_TEXT)
            .child(shell_icon(match target {
                Section::Issues => ShellIcon::Issues,
                Section::Updates => ShellIcon::Activity,
                Section::Team => ShellIcon::Team,
                Section::Settings => ShellIcon::Settings,
            }))
            .child(dynamic(move || {
                if collapsed.get() {
                    return None;
                }
                Some(
                    text(label)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .text_color(move || nsh_base::theme().sidebar_foreground)
                        .font_weight(FontWeight(if selected() { 600 } else { 400 })),
                )
            }))
            .child(dynamic(move || {
                if collapsed.get() {
                    return None;
                }
                let badge = count();
                if badge.is_empty() {
                    return None;
                }
                let noun = if badge == "1" { "issue" } else { "issues" };
                let description = match target {
                    Section::Updates => format!("{badge} unread {noun}"),
                    Section::Team => format!("{badge} {noun} in progress"),
                    _ => format!("{badge} {noun}"),
                };
                Some(
                    text(badge)
                        .test_id(count_id)
                        .label(description)
                        .tabular_nums()
                        .text_color(SECONDARY_TEXT)
                        .text_size(px(12.0)),
                )
            }))
            .on_press(move |_: &()| section.set(target))
        };
    let issue_count: Rc<dyn Fn() -> String> =
        Rc::new(move || context.cached.with(|cache| cache.issues.len().to_string()));
    let updates_count: Rc<dyn Fn() -> String> = Rc::new(move || {
        context.cached.with(|cached| {
            cached
                .events
                .iter()
                .filter(|event| event.read_state == jira_domain::UpdateReadState::Unread)
                .map(|event| &event.issue_id)
                .collect::<HashSet<_>>()
                .len()
                .to_string()
        })
    });
    let team_count: Rc<dyn Fn() -> String> = Rc::new(move || {
        context.team_cached.with(|cached| {
            cached
                .issues
                .iter()
                .filter(|issue| crate::secondary::in_progress(issue))
                .count()
                .to_string()
        })
    });
    view()
        .test_id("shell-sidebar")
        .role(AccessibilityRole::Navigation)
        .label("Main navigation")
        .flex_col()
        .w(move || {
            px(if collapsed.get() {
                64.0
            } else {
                context.sidebar_width.get()
            })
        })
        .flex_shrink_0()
        .min_h(px(0.0))
        .px_2()
        .py_2()
        .gap(px(2.0))
        .border_r_1()
        .border_color(HAIRLINE)
        .bg(SIDEBAR)
        .text_color(move || nsh_base::theme().sidebar_foreground)
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap_2()
                .pl_2()
                .pr_1()
                .child(dynamic(move || {
                    if collapsed.get() {
                        return None;
                    }
                    Some(view()
                        .flex_1()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(app_mark(22.0))
                        .child(text("Jira Desk").font_weight(FontWeight(600)).text_size(px(15.0))))
                }))
                .child(dynamic(move || {
                    let (label, icon) = if collapsed.get() {
                        ("Show navigation", ShellIcon::SidebarCollapsed)
                    } else {
                        ("Hide navigation", ShellIcon::SidebarExpanded)
                    };
                    view()
                        .role(AccessibilityRole::Button)
                        .focusable(true)
                        .test_id("toggle-sidebar")
                        .label(label)
                        .tooltip(crate::layout::hint(label))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_md()
                        .app_class("hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary")
                        .items_center()
                        .justify_center()
                        .text_color(SECONDARY_TEXT)
                        .child(shell_icon(icon))
                        .on_press(move |_: &()| collapsed.update(|value| *value = !*value))
                })),
        )
        .child(dynamic(move || {
            if collapsed.get() {
                return None;
            }
            let site = context.site_label.get();
            let domain = site.split_once(" · ").map_or(site.as_str(), |(domain, _)| domain);
            Some(text(domain.to_owned())
                .test_id("shell-site")
                .label(site.clone())
                .tooltip(crate::layout::hint(site))
                .px_2()
                .truncate()
                .pb_4()
                .text_size(px(12.0))
                .text_color(SECONDARY_TEXT))
        }))
        .child(nav_item(
            "Issues",
            issue_count,
            Section::Issues,
            "nav-issues",
        ))
        .child(nav_item(
            "Activity",
            updates_count,
            Section::Updates,
            "nav-updates",
        ))
        .child(nav_item(
            "Team tracker",
            team_count,
            Section::Team,
            "nav-team",
        ))
        .child(view().flex_1())
        .child(
            view()
                .flex_row()
                .items_center()
                .child(
                    view().flex_1().min_w(px(0.0)).child(nav_item(
                        "Settings",
                        Rc::new(String::new),
                        Section::Settings,
                        "nav-settings",
                    )),
                )
                .child(dynamic(move || {
                    (!collapsed.get()).then(|| preferences::sidebar_controls(context.sidebar_width))
                })),
        )
        .child(view().h(px(1.0)).bg(HAIRLINE).my_1())
        .child(dynamic(move || {
            let name = context.authenticated_user.with(|user| {
                user.as_ref().map(|user| user.display_name.clone())
                    .unwrap_or_else(|| "Account".to_owned())
            });
            let initials = crate::layout::initials(&name);
            let site = context.site_label.get();
            let mut account = view()
                .test_id("shell-account")
                .role(AccessibilityRole::Button)
                .focusable(true)
                .label(format!("Account · {name}"))
                .tooltip(crate::layout::hint(format!("Account · {name}\n{site}")))
                .flex_row()
                .items_center()
                .justify_center()
                .gap_2()
                .min_h(px(44.0))
                .rounded_md()
                .app_class("hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary")
                .child(
                    view()
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .bg(AdaptiveColor::rgb(0xdce5f5, 0x283957))
                        .text_color(ACCENT_TEXT)
                        .child(text(initials).text_size(px(12.0)).font_weight(FontWeight(600))),
                )
                .on_press(move |_: &()| {
                    context.settings_category.set("account".to_owned());
                    (context.actions.get().open_settings)();
                });
            if !collapsed.get() {
                account = account.px_2()
                    .child(view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_1()
                        .child(text(name).test_id("shell-user").truncate().font_weight(FontWeight(600)).text_size(px(13.0)))
                        .child(text(move || {
                            if context.is_syncing.get() {
                                "Syncing…"
                            } else if context.workspace.with(Option::is_some) {
                                "Connected"
                            } else {
                                "Local preview"
                            }
                        }).text_color(SECONDARY_TEXT).text_size(px(12.0))))
                    .child(shell_icon(ShellIcon::Account));
            }
            account
        }))
}

fn load_workspace_fixture(context: WorkspaceContext, data: sample_data::FixtureData) {
    context.issue_state.clear();
    context.selected_issue.set(None);
    context.team_selected_issue.set(None);
    // The reader builds copyable URLs from this host. Keep fixture notices in the shell.
    let site = match data {
        sample_data::FixtureData::Worst => "jira-enterprise-north-america-and-europe.atlassian.net",
        _ => "jira-desk-demo.atlassian.net",
    };
    context.site_label.set(site.to_owned());
    let users = sample_data::fixture_users(data);
    let issues = sample_data::fixture_issues(data);
    let events = sample_data::fixture_updates(data);
    context.fixture_details.set(
        issues
            .iter()
            .cloned()
            .map(|issue| {
                let id = issue.id.clone();
                let attachments = if data == sample_data::FixtureData::Worst
                    && issue.key.as_str() == "STRESS-1284"
                {
                    vec![jira_domain::AttachmentMetadata::new(
                        "fixture-attachment-stress-1",
                        "release-readiness-acceptance-matrix-with-accessibility-and-localization-verification-v12-final.pdf",
                        2_483_901,
                        Some("application/pdf"),
                    )
                    .expect("worst-case attachment metadata is valid")]
                } else {
                    Vec::new()
                };
                let detail = jira_domain::IssueDetail::new(
                    jira_domain::IssueDetailCore::new(issue, attachments),
                    Vec::new(),
                );
                (id, detail)
            })
            .collect(),
    );
    context.authenticated_user.set(users.first().cloned());
    context.users.set(users);
    context.team_cached.set(CachedWorkspace {
        issues: issues.clone(),
        events: events.clone(),
    });
    context.cached.set(CachedWorkspace { issues, events });
    let team_members = match data {
        sample_data::FixtureData::Demo
        | sample_data::FixtureData::Worst
        | sample_data::FixtureData::Wide => {
            vec!["amina".to_owned(), "marco".to_owned()]
        }
        sample_data::FixtureData::Empty => Vec::new(),
        sample_data::FixtureData::One => vec!["amina".to_owned()],
        sample_data::FixtureData::Large => {
            vec!["amina".to_owned(), "devon".to_owned(), "marco".to_owned()]
        }
    };
    context.team_members.set(team_members);
    context.configured.set(true);
    context
        .status
        .set("Local fixture · no network or credentials".to_owned());
}

fn check_saved_login(
    context: WorkspaceContext,
    owner: Owner,
    busy: Signal<bool>,
    error: Signal<String>,
) {
    spawn_owned(owner, async move {
        match load_saved_credentials().await {
            Ok(None) => context.status.set(String::new()),
            Ok(Some(saved)) => {
                busy.set(true);
                context.status.set("Verifying saved Jira login…".to_owned());
                let (site, email, token) = saved.into_parts();
                match live_session_from_manual_configuration(site, email, token).await {
                    Ok(session) => match open_session(session, context, owner).await {
                        Ok(()) => busy.set(false),
                        Err(copy) => {
                            error.set(copy.clone());
                            context.status.set(copy);
                            busy.set(false);
                        }
                    },
                    Err(problem) => {
                        error.set(format!("{problem} Enter your credentials to continue."));
                        context.status.set(String::new());
                        busy.set(false);
                    }
                }
            }
            Err(problem) => {
                context.status.set(format!(
                    "Saved Jira login unavailable: {problem}. Enter your credentials to continue."
                ));
            }
        }
    });
}

fn start_session(context: WorkspaceContext, owner: Owner, session: LiveSession) {
    spawn_owned(owner, async move {
        if let Err(copy) = open_session(session, context, owner).await {
            context.status.set(copy);
        }
    });
}

fn spawn_owned(owner: Owner, future: impl std::future::Future<Output = ()> + 'static) {
    owner.run(|| {
        spawn(future);
    });
}

async fn open_session(
    mut session: LiveSession,
    context: WorkspaceContext,
    owner: Owner,
) -> Result<(), String> {
    let generation = context.generation.get();
    let user = crate::config::ensure_authenticated_user(
        session.authenticated_user.take(),
        session.jira.as_ref(),
        &session.site_id,
    )
    .await
    .map_err(|error| error.to_string())?;
    session.authenticated_user = Some(user.clone());
    let preferences = load_preferences().unwrap_or_default();
    let scope = normalize_issue_jql_scope(preferences.issue_jql_scope.clone()).unwrap_or(None);
    let saved_team = normalize_team_members(preferences.team_members.clone()).unwrap_or_default();
    if context.generation.get() != generation {
        return Ok(());
    }
    let authenticated_account = Some(user.account_id.clone());
    let read: Arc<dyn JiraReadPort> = session.jira.clone();
    let comment: Arc<dyn JiraCommentWritePort> = session.jira.clone();
    let editor: Arc<dyn JiraIssueEditPort> = session.jira.clone();
    let watcher: Arc<dyn JiraIssueWatchPort> = session.jira.clone();
    let workspace = LiveWorkspace::initialize_with_writers_and_scope(
        session.site_id.clone(),
        authenticated_account,
        read,
        comment,
        editor,
        session.cache.clone(),
        scope,
    )
    .await
    .map_err(|_| {
        "Couldn’t open the local workspace. Check disk space and write access, then sign in again."
            .to_owned()
    })?;
    let workspace = Arc::new(workspace.with_watch_writer(watcher));
    let team_accounts = saved_team
        .iter()
        .filter_map(|member| AccountId::new(member.account_id.clone()).ok())
        .collect();
    workspace
        .configure_team_members(team_accounts)
        .await
        .map_err(|_| {
            "Couldn’t load team settings. Check your saved team configuration and sign in again."
                .to_owned()
        })?;
    let cached = workspace
        .load_cached_for_authenticated_account()
        .await
        .map_err(|_| {
            "Couldn’t load cached issues. Check local storage access and sign in again.".to_owned()
        })?;
    let team_cached = workspace.load_cached_team().await.map_err(|_| {
        "Couldn’t load cached team issues. Check local storage access and sign in again.".to_owned()
    })?;
    if context.generation.get() != generation {
        return Ok(());
    }
    context.preferences.set(preferences);
    context.scope.set(workspace.jql_scope());
    context.team_members.set(
        workspace
            .team_members()
            .into_iter()
            .map(|account| account.to_string())
            .collect(),
    );
    context.users.set(vec![user]);
    context.set_session(session, workspace, cached, team_cached);
    context
        .status
        .set("Connected · local cache ready".to_owned());
    // Reconciliation is scheduled only after the cache is visible in the shell.
    refresh_workspace(context, owner, false, false);
    Ok(())
}

fn make_actions(
    context: WorkspaceContext,
    owner: Owner,
    section: Signal<Section>,
    inert: bool,
) -> WorkspaceActions {
    let refresh_context = context;
    let refresh = Rc::new(move || refresh_workspace(refresh_context, owner, false, false));
    let team_context = context;
    let refresh_team = Rc::new(move || refresh_workspace(team_context, owner, true, false));
    let open_context = context;
    let open_issue = Rc::new(move |issue_id: IssueId| {
        open_context.selected_issue.set(Some(issue_id));
        section.set(Section::Issues);
    });
    let scope_context = context;
    let save_scope = Rc::new(move |scope: Option<String>| save_scope(scope_context, owner, scope));
    let team_context = context;
    let save_team =
        Rc::new(move |identifiers: Vec<String>| save_team(team_context, owner, identifiers));
    let search_context = context;
    let search_users = Rc::new(move |query: String| search_users(search_context, owner, query));
    let read_context = context;
    let mark_all_read: Rc<dyn Fn()> = if inert {
        Rc::new(move || {
            mark_fixture_read_state(read_context, None, true);
        })
    } else {
        Rc::new(move || update_read_state(read_context, owner, None, true, None))
    };
    let read_context = context;
    let mark_read: crate::workspace::MarkReadAction = if inert {
        Rc::new(
            move |ids: Vec<EventId>, read: bool, on_changed: Option<Box<dyn FnOnce()>>| {
                let changed = mark_fixture_read_state(read_context, Some(ids), read);
                if changed && let Some(on_changed) = on_changed {
                    on_changed();
                }
            },
        )
    } else {
        Rc::new(
            move |ids: Vec<EventId>, read: bool, on_changed: Option<Box<dyn FnOnce()>>| {
                update_read_state(read_context, owner, Some(ids), read, on_changed)
            },
        )
    };
    let notification_context = context;
    let test_notification = Rc::new(move || test_notification(notification_context, owner));
    let forget_context = context;
    let forget_saved_login = Rc::new(move || forget_saved_login(forget_context, owner));
    let logout_context = context;
    let logout = Rc::new(move || {
        if !logout_context.issue_state.has_drafts() {
            logout_context.clear_session();
            section.set(Section::Issues);
            return;
        }
        let generation = logout_context.generation.get();
        let answer = nsh_base::alert_dialog()
            .title("Discard unsent comments?")
            .description("Logging out will discard all unsent comments in this workspace.")
            .cancel("cancel", "Stay signed in")
            .destructive("logout", "Discard and log out")
            .close_on_escape(true)
            .show();
        spawn_owned(owner, async move {
            if let Ok(response) = answer.await
                && response.action.as_deref() == Some("logout")
                && logout_context.generation.get() == generation
            {
                logout_context.clear_session();
                section.set(Section::Issues);
            }
        });
    });
    let appearance_context = context;
    let set_appearance = Rc::new(move |preference| {
        preferences::apply_appearance(appearance_context, preference);
        if !inert {
            crate::desktop::save_appearance(preference);
        }
    });
    let settings_section = section;
    let open_settings = Rc::new(move || settings_section.set(Section::Settings));
    let settings_section = section;
    let settings_context = context;
    let open_team_settings = Rc::new(move || {
        settings_context.settings_category.set("team".to_owned());
        settings_section.set(Section::Settings);
    });

    let mut actions = WorkspaceActions {
        refresh,
        refresh_team,
        open_issue,
        open_issues: Rc::new(move || section.set(Section::Issues)),
        save_scope,
        save_team,
        search_users,
        mark_all_read,
        mark_read,
        test_notification,
        forget_saved_login,
        logout,
        set_appearance,
        open_settings,
        open_team_settings,
    };
    if inert {
        actions.refresh = Rc::new(|| {});
        actions.refresh_team = Rc::new(|| {});
        actions.save_scope = Rc::new(|_| {});
        actions.save_team = Rc::new(|_| {});
        actions.search_users = Rc::new(|_| {});
        // Fixture read actions update only the in-memory cached feed above.
        actions.test_notification = Rc::new(|| {});
        actions.forget_saved_login = Rc::new(|| {});
        // Logout clears only this in-memory context and still confirms drafts.
    }
    actions
}

/// Apply read-state changes to the isolated UI fixture without opening a live
/// workspace or writing preferences, cache data, or Jira state.
fn mark_fixture_read_state(
    context: WorkspaceContext,
    ids: Option<Vec<EventId>>,
    read: bool,
) -> bool {
    let mut cached = context.cached.get();
    let mut changed = false;
    for event in &mut cached.events {
        let selected = ids
            .as_ref()
            .is_none_or(|ids| ids.iter().any(|id| id == &event.id));
        if selected {
            if read {
                if event.read_state == jira_domain::UpdateReadState::Unread {
                    event.mark_read();
                    changed = true;
                }
            } else {
                if event.read_state == jira_domain::UpdateReadState::Read {
                    event.mark_unread();
                    changed = true;
                }
            }
        }
    }
    if changed {
        context.cached.set(cached);
    }
    changed
}

fn refresh_guidance(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Authentication => "Check your API token.",
        ErrorKind::Authorization => "Check your Jira permissions and token scopes.",
        ErrorKind::RateLimited => "Wait for Jira’s rate limit to reset.",
        ErrorKind::Offline => "Check your connection.",
        ErrorKind::InvalidInput => "Check your Jira filters in Settings.",
        ErrorKind::NotFound => "Check your Jira site.",
        ErrorKind::Storage => "Check disk space and write access.",
        _ => "Wait a few minutes.",
    }
}

fn finish_team_refresh(
    context: WorkspaceContext,
    generation: u64,
    result: Result<CachedWorkspace, ErrorKind>,
) {
    if context.generation.get() != generation {
        return;
    }
    match result {
        Ok(cache) => {
            context.team_cached.set(cache);
            context.status.set("Jira refresh complete".to_owned());
        }
        Err(kind) => context.status.set(format!(
            "Issues updated. Team refresh failed. {} Use Refresh in Team tracker.",
            refresh_guidance(kind)
        )),
    }
}

async fn finish_primary_refresh(
    context: WorkspaceContext,
    generation: u64,
    workspace: &LiveWorkspace,
    cached: CachedWorkspace,
    automatic: bool,
) {
    context.cached.set(cached);
    context
        .issue_detail_refresh_epoch
        .update(|epoch| *epoch = epoch.saturating_add(1));
    if workspace.team_members().is_empty() {
        context.status.set("Jira refresh complete".to_owned());
        return;
    }
    let cancellation = CancellationToken::new();
    let result = if automatic {
        workspace.refresh_team_automatically(&cancellation).await
    } else {
        workspace.refresh_team(&cancellation).await
    };
    finish_team_refresh(
        context,
        generation,
        result.map(|team| team.cached).map_err(|error| error.kind()),
    );
}

fn refresh_workspace(context: WorkspaceContext, owner: Owner, team: bool, automatic: bool) {
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    if context.is_syncing.get() {
        return;
    }
    context.is_syncing.set(true);
    context.status.set(
        if team {
            "Refreshing team issues…"
        } else {
            "Refreshing Jira issues…"
        }
        .to_owned(),
    );
    let generation = context.generation.get();
    spawn_owned(owner, async move {
        let cancellation = CancellationToken::new();
        let result = if team && automatic {
            workspace.refresh_team_automatically(&cancellation).await
        } else if team {
            workspace.refresh_team(&cancellation).await
        } else if automatic {
            workspace.refresh_automatically(&cancellation).await
        } else {
            workspace.refresh(&cancellation).await
        };
        if context.generation.get() != generation {
            return;
        }
        match result {
            Ok(result) => {
                if team {
                    context.team_cached.set(result.cached);
                    context.status.set("Team refresh complete".to_owned());
                } else {
                    finish_primary_refresh(
                        context,
                        generation,
                        &workspace,
                        result.cached,
                        automatic,
                    )
                    .await;
                }
                if context.generation.get() != generation {
                    return;
                }
            }
            Err(error) => {
                let source = if team { "Team" } else { "Jira" };
                let next = match error.kind() {
                    ErrorKind::Authentication | ErrorKind::NotFound => "Sign in again.",
                    _ => "Try refreshing again.",
                };
                context.status.set(format!(
                    "{source} refresh failed. {} {next}",
                    refresh_guidance(error.kind())
                ));
            }
        }
        context.is_syncing.set(false);
    });
}

fn save_scope(context: WorkspaceContext, owner: Owner, scope: Option<String>) {
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    let generation = context.generation.get();
    context
        .status
        .set("Saving scope and refreshing issues…".to_owned());
    spawn_owned(owner, async move {
        if !wait_for_refresh_slot(context, generation).await {
            return;
        }
        context.is_syncing.set(true);
        if workspace.set_jql_scope(scope.clone()).await.is_err() {
            if context.generation.get() == generation {
                context.is_syncing.set(false);
                context
                    .status
                    .set("Jira scope could not be saved".to_owned());
            }
            return;
        }
        let cached = workspace.load_cached_for_authenticated_account().await;
        if context.generation.get() != generation {
            return;
        }
        match cached {
            Ok(cached) => {
                context.scope.set(scope.clone());
                context.cached.set(cached);
                let mut preferences = context.preferences.get();
                preferences.issue_jql_scope = scope.clone();
                let _ = save_preferences(&preferences);
                context.preferences.set(preferences);
                context
                    .status
                    .set("Jira scope saved; refreshing its cached results…".to_owned());
                context.is_syncing.set(false);
                refresh_workspace(context, owner, false, false);
            }
            Err(_) => {
                context.is_syncing.set(false);
                context
                    .status
                    .set("Jira scope was saved, but cached issues could not be loaded".to_owned());
            }
        }
    });
}

async fn wait_for_refresh_slot(context: WorkspaceContext, generation: u64) -> bool {
    while context.is_syncing.get() {
        if context.generation.get() != generation {
            return false;
        }
        timer(std::time::Duration::from_millis(50)).await;
    }
    context.generation.get() == generation
}

fn search_users(context: WorkspaceContext, owner: Owner, query: String) {
    context.invalidate_team_search();
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    let query = query.trim().to_owned();
    if query.is_empty() {
        return;
    }
    context.is_searching_users.set(true);
    let generation = context.generation.get();
    let epoch = context.team_search_epoch.get();
    spawn_owned(owner, async move {
        let cancellation = CancellationToken::new();
        let result = workspace.search_users(query, 20, &cancellation).await;
        finish_user_search(context, generation, epoch, result.ok());
    });
}

fn finish_user_search(
    context: WorkspaceContext,
    generation: u64,
    epoch: u64,
    result: Option<Vec<jira_domain::User>>,
) {
    if context.generation.get() != generation || context.team_search_epoch.get() != epoch {
        return;
    }
    if let Some(users) = result {
        context.status.set(if users.iter().any(|user| user.active) {
            "Jira user search complete".to_owned()
        } else {
            "No active Jira users found".to_owned()
        });
        context.team_search_results.set(users);
    } else {
        context.status.set("Jira user search failed".to_owned());
    }
    context.is_searching_users.set(false);
}

fn save_team(context: WorkspaceContext, owner: Owner, identifiers: Vec<String>) {
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    let generation = context.generation.get();
    context.status.set("Saving team membership…".to_owned());
    spawn_owned(owner, async move {
        let mut members = Vec::new();
        for entry in identifiers {
            let identifier = entry.trim().to_owned();
            if identifier.is_empty() {
                continue;
            }
            let user = if identifier.contains('@') {
                match workspace
                    .search_users(identifier.clone(), 20, &CancellationToken::new())
                    .await
                {
                    Ok(users) => {
                        let active = users
                            .into_iter()
                            .filter(|user| user.active)
                            .collect::<Vec<_>>();
                        match active.as_slice() {
                            [user] => Some(user.clone()),
                            [] => {
                                if context.generation.get() == generation {
                                    context.status.set(format!(
                                        "No active Jira user matched {identifier:?}; team settings were not changed"
                                    ));
                                }
                                return;
                            }
                            _ => {
                                if context.generation.get() == generation {
                                    context.status.set(format!(
                                        "More than one active Jira user matched {identifier:?}; team settings were not changed"
                                    ));
                                }
                                return;
                            }
                        }
                    }
                    Err(_) => {
                        if context.generation.get() == generation {
                            context.status.set(format!(
                                "Jira user search failed for {identifier:?}; team settings were not changed"
                            ));
                        }
                        return;
                    }
                }
            } else {
                context
                    .team_search_results
                    .get()
                    .into_iter()
                    .chain(context.users.get())
                    .find(|user| user.account_id.as_str() == identifier && user.active)
            };
            let Some(user) = user else {
                if context.generation.get() == generation {
                    context.status.set(format!(
                        "Could not resolve {identifier:?} to an active Jira account ID; team settings were not changed"
                    ));
                }
                return;
            };
            members.push(PersistedTeamMember {
                identifier,
                account_id: user.account_id.to_string(),
                display_name: user.display_name,
            });
        }
        if context.generation.get() != generation {
            return;
        }
        if members.len() > crate::local_data::MAX_TEAM_MEMBERS {
            context
                .status
                .set("Team is too large; reduce it to the configured member limit".to_owned());
            return;
        }
        if !wait_for_refresh_slot(context, generation).await {
            return;
        }
        context.is_syncing.set(true);
        let accounts = members
            .iter()
            .filter_map(|member| AccountId::new(member.account_id.clone()).ok())
            .collect();
        if workspace.configure_team_members(accounts).await.is_err() {
            if context.generation.get() == generation {
                context.is_syncing.set(false);
                context
                    .status
                    .set("Team settings could not be saved".to_owned());
            }
            return;
        }
        if context.generation.get() != generation {
            return;
        }
        context.team_members.set(
            members
                .iter()
                .map(|member| member.account_id.clone())
                .collect(),
        );
        let mut preferences = context.preferences.get();
        preferences.team_members = members;
        let _ = save_preferences(&preferences);
        context.preferences.set(preferences);
        match workspace.load_cached_team().await {
            Ok(cached) => {
                context.team_cached.set(cached);
                context.status.set("Team membership saved".to_owned());
                context.is_syncing.set(false);
                refresh_workspace(context, owner, true, false);
            }
            Err(_) => {
                context.is_syncing.set(false);
                context
                    .status
                    .set("Team membership saved; team cache could not be loaded".to_owned());
            }
        }
    });
}

fn update_read_state(
    context: WorkspaceContext,
    owner: Owner,
    ids: Option<Vec<EventId>>,
    read: bool,
    on_changed: Option<crate::workspace::ReadStateSuccess>,
) {
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    let generation = context.generation.get();
    spawn_owned(owner, async move {
        let result = match ids {
            None => workspace.mark_all_read().await,
            Some(ids) => workspace.mark_read(&ids, read).await,
        };
        if context.generation.get() != generation {
            return;
        }
        match result {
            Ok(result) => {
                context.cached.set(result.cached);
                context.status.set("Update feed saved locally".to_owned());
                if result.changed > 0
                    && let Some(on_changed) = on_changed
                {
                    on_changed();
                }
            }
            Err(error) => context.status.set(match error.kind() {
                ErrorKind::Storage => "Couldn’t save read status. Check disk space and write access, then try again.",
                _ => "Couldn’t save read status. Refresh Jira and try again.",
            }.to_owned()),
        }
    });
}

fn test_notification(context: WorkspaceContext, owner: Owner) {
    let Some(workspace) = context.workspace.get() else {
        return;
    };
    context
        .status
        .set("Sending local desktop notification…".to_owned());
    let generation = context.generation.get();
    let diagnostics = crate::diagnostics::DiagnosticsSink::process_environment();
    diagnostics.desktop_notification_test_started();
    spawn_owned(owner, async move {
        let status = match workspace.test_desktop_notification().await {
            Ok(receipt) => {
                diagnostics.desktop_notification_test_result(
                    crate::diagnostics::DesktopNotificationTestResult::Accepted {
                        notification_id: receipt.notification_id(),
                    },
                );
                let acceptance = if cfg!(target_os = "linux") {
                    "Accepted by the desktop service · notification ID"
                } else {
                    "Accepted by Notification Center · local receipt"
                };
                format!("{acceptance} {}", receipt.notification_id())
            }
            Err(error) => {
                let kind = crate::diagnostics::DiagnosticErrorKind::from(error.kind());
                diagnostics.desktop_notification_test_result(
                    crate::diagnostics::DesktopNotificationTestResult::Failed(kind),
                );
                format!(
                    "Desktop notification failed · error category {}",
                    notification_error_category(kind)
                )
            }
        };
        if context.generation.get() != generation {
            return;
        }
        context.status.set(status);
    });
}

fn notification_error_category(error: crate::diagnostics::DiagnosticErrorKind) -> &'static str {
    use crate::diagnostics::DiagnosticErrorKind;
    match error {
        DiagnosticErrorKind::Authentication => "authentication",
        DiagnosticErrorKind::Authorization => "authorization",
        DiagnosticErrorKind::RateLimited => "rate_limited",
        DiagnosticErrorKind::Offline => "offline",
        DiagnosticErrorKind::Cancelled => "cancelled",
        DiagnosticErrorKind::InvalidInput => "invalid_input",
        DiagnosticErrorKind::NotFound => "not_found",
        DiagnosticErrorKind::Upstream => "upstream",
        DiagnosticErrorKind::Storage => "storage",
        DiagnosticErrorKind::Notification => "notification",
        DiagnosticErrorKind::Internal => "internal",
        DiagnosticErrorKind::UnknownOutcome => "unknown_outcome",
    }
}

fn forget_saved_login(context: WorkspaceContext, owner: Owner) {
    context.status.set("Removing saved Jira login…".to_owned());
    spawn_owned(owner, async move {
        let copy = match delete_saved_credentials().await {
            Ok(DeleteOutcome::Deleted) => "Saved Jira login removed".to_owned(),
            Ok(DeleteOutcome::Absent) => "No saved Jira login was present".to_owned(),
            Err(_) => "Couldn’t remove the saved login. Unlock the system keyring and try again."
                .to_owned(),
        };
        context.status.set(copy);
    });
}

// Refreshes quietly on an interval after the shell mounts. The operation is read-only and uses
// the local incremental cursor; Jira writes remain behind explicit user-confirmed actions.
fn start_automatic_refresh(context: WorkspaceContext, owner: Owner) {
    spawn_owned(owner, async move {
        let policy = DefaultPollingPolicy;
        let mut delay = policy.next_delay_after_success();
        let mut failures = 0_u32;
        let mut observed_generation = context.generation.get();
        let mut paused_generation = None;
        loop {
            timer(delay).await;
            let generation = context.generation.get();
            if generation != observed_generation {
                observed_generation = generation;
                paused_generation = None;
                failures = 0;
                delay = policy.next_delay_after_success();
            }
            if !context.configured.get() {
                delay = policy.next_delay_after_success();
                continue;
            }
            if paused_generation == Some(generation) {
                delay = policy.next_delay_after_success();
                continue;
            }
            let Some(workspace) = context.workspace.get() else {
                continue;
            };
            if context.is_syncing.get() {
                continue;
            }
            context.is_syncing.set(true);
            context.status.set("Automatic refresh…".to_owned());
            let result = workspace
                .refresh_automatically(&CancellationToken::new())
                .await;
            if context.generation.get() != generation {
                continue;
            }
            match result {
                Ok(result) => {
                    failures = 0;
                    finish_primary_refresh(context, generation, &workspace, result.cached, true)
                        .await;
                    if context.generation.get() != generation {
                        continue;
                    }
                    delay = policy.next_delay_after_success();
                }
                Err(error) => {
                    let Some(next) =
                        policy.next_delay_after_failure(&error, failures.saturating_add(1))
                    else {
                        context.status.set(format!(
                            "Automatic refresh paused. {} Log out and sign in to resume.",
                            refresh_guidance(error.kind())
                        ));
                        paused_generation = Some(generation);
                        delay = policy.next_delay_after_success();
                        context.is_syncing.set(false);
                        continue;
                    };
                    failures = failures.saturating_add(1);
                    delay = next;
                    context.status.set(format!(
                        "Automatic refresh failed. Jira Desk will try again in {} seconds.",
                        delay.as_secs()
                    ));
                }
            }
            context.is_syncing.set(false);
        }
    });
}

#[cfg(all(test, feature = "ui-automation"))]
#[component]
fn FixtureOnboardingRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    onboarding(
        context,
        signal(String::new()),
        signal(String::new()),
        signal(String::new()),
        signal(true),
        signal(false),
        signal(String::new()),
        Rc::new(|| {}),
        false,
    )
}

#[cfg(all(test, feature = "ui-automation"))]
#[component]
fn FixtureOnboardingErrorRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    let error = signal(String::new());
    let error_for_action = error;
    let status_for_action = context.status;
    view()
        .flex_col()
        .size_full()
        .child(
            button()
                .test_id("fixture-onboarding-error")
                .child(text("Show connection error"))
                .on_press(move |_: &()| {
                    let error = "The Jira connection could not be verified because the local network request timed out while checking the configured site. Confirm the site URL and network connection, then try again.";
                    let status = "The connection attempt is complete. Review the error above, confirm the Jira site and network connection, then retry with the same scoped credentials.";
                    error_for_action.set(std::iter::repeat_n(error, 8).collect::<Vec<_>>().join(" "));
                    status_for_action.set(std::iter::repeat_n(status, 8).collect::<Vec<_>>().join(" "));
                }),
        )
        .child(onboarding(
            context,
            signal(String::new()),
            signal(String::new()),
            signal(String::new()),
            signal(true),
            signal(false),
            error,
            Rc::new(|| {}),
            false,
        ))
}

#[cfg(all(test, feature = "ui-automation"))]
#[component]
fn FixtureWorkspaceRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    let owner = Owner::current();
    let section = signal(Section::Issues);
    context
        .actions
        .set(make_actions(context, owner, section, true));
    load_workspace_fixture(context, sample_data::FixtureData::Demo);
    workspace_shell(context, section, signal(true), signal(false), None)
}

#[cfg(all(test, feature = "ui-automation"))]
#[component]
fn FixtureCompactWorkspaceRoot() -> impl IntoElement {
    let context = WorkspaceContext::new();
    let owner = Owner::current();
    let section = signal(Section::Issues);
    context
        .actions
        .set(make_actions(context, owner, section, true));
    load_workspace_fixture(context, sample_data::FixtureData::Worst);
    context.authenticated_user.update(|user| {
        if let Some(user) = user.as_mut() {
            user.display_name =
                "Bartholomew Fitzgerald-Wiśniewska Long Enterprise Account Name".to_owned();
        }
    });
    workspace_shell(context, section, signal(false), signal(false), None)
}

#[cfg(all(test, feature = "ui-automation"))]
#[component]
fn FixtureWorkspaceStatusRoot() -> impl IntoElement {
    workspace_status_fixture(true)
}

#[cfg(all(test, feature = "ui-automation"))]
#[component]
fn FixtureCompactWorkspaceStatusRoot() -> impl IntoElement {
    workspace_status_fixture(false)
}

#[cfg(all(test, feature = "ui-automation"))]
fn workspace_status_fixture(desktop_rail: bool) -> impl IntoElement {
    let context = WorkspaceContext::new();
    let owner = Owner::current();
    let section = signal(Section::Issues);
    context
        .actions
        .set(make_actions(context, owner, section, true));
    load_workspace_fixture(context, sample_data::FixtureData::Demo);
    context.status.set(String::new());
    let status = context.status;
    view()
        .flex_col()
        .size_full()
        .child(
            button()
                .test_id("fixture-long-status")
                .child(text("Show status"))
                .on_press(move |_: &()| {
                    status.set("Connected. Could not save your Jira login securely (The local system keyring returned a detailed diagnostic explaining that the requested credential operation could not be completed); sign in again next time.".to_owned());
                }),
        )
        .child(workspace_shell(
            context,
            section,
            signal(desktop_rail),
            signal(false),
            None,
        ))
}

#[cfg(all(test, feature = "ui-automation"))]
mod ui_automation_tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    #[test]
    fn onboarding_scroll_bounces_follow_reduce_motion_environment() {
        use std::sync::{Arc, Mutex};

        use nsh_core::{ApproxTextEngine, MountBatch, MountItem, platform::Os};
        use nsh_engine::{LocalEngine, MountSink};

        #[derive(Clone, Default)]
        struct ScrollBehaviorSink(Arc<Mutex<Vec<(nsh_core::NodeId, bool, bool)>>>);

        impl MountSink for ScrollBehaviorSink {
            fn submit(&self, batch: MountBatch) {
                let mut seen = self.0.lock().expect("mount sink lock");
                for item in batch.items {
                    if let MountItem::ScrollBehavior { id, behavior } = item {
                        seen.push((id, behavior.enabled, behavior.bounces));
                    }
                }
            }
        }

        let mut config = EngineConfig::new(Root::of::<FixtureOnboardingRoot>());
        config.environment.os = Os::MacOs;
        config.environment.reduce_motion = false;
        let mut environment = config.environment;
        let sink = ScrollBehaviorSink::default();
        let mounted = sink.0.clone();
        let mut engine = LocalEngine::start(config, ApproxTextEngine, sink)
            .expect("local onboarding fixture starts on the MacOS target");

        let initial = mounted.lock().expect("mount sink lock").clone();
        assert_eq!(initial.len(), 1, "fixture has one app-declared scroll");
        let (scroll_id, enabled, bounces) = initial[0];
        assert!(enabled, "reduce motion leaves scrolling enabled");
        assert!(bounces, "ordinary scroll edges recoil by default");

        environment.reduce_motion = true;
        engine.control().set_environment(environment);
        engine.pump();
        let reduced = mounted.lock().expect("mount sink lock").clone();
        assert_eq!(reduced.last(), Some(&(scroll_id, true, false)));

        environment.reduce_motion = false;
        engine.control().set_environment(environment);
        engine.pump();
        let restored = mounted.lock().expect("mount sink lock").clone();
        assert_eq!(restored.last(), Some(&(scroll_id, true, true)));
    }

    #[test]
    fn onboarding_has_semantic_identity_and_fits_a_narrow_window() {
        let mut app = crate::ui_test::start(EngineConfig::new(Root::of::<FixtureOnboardingRoot>()))
            .expect("fixture app starts headlessly");
        app.wait_for("id:onboarding-screen")
            .expect("onboarding is visible");
        assert!(app.screen().texts().contains(&"Jira Desk"));
        for label in ["Jira site", "Atlassian email", "Scoped API token"] {
            assert!(
                app.screen().texts().contains(&label),
                "onboarding keeps the visible {label} label adjacent to its field"
            );
        }
        assert!(
            app.screen()
                .matches("label:Jira site")
                .expect("Jira site accessibility label selector is valid")
        );
        assert!(
            app.press("id:connect-to-jira").is_err(),
            "fixture connect stays disabled"
        );

        let card = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("onboarding-card"))
            .expect("onboarding card has a stable test id");
        assert!(
            card.bounds.size.width.0 <= 390.0,
            "card fits the headless phone width"
        );
        assert!(!card.hidden);
    }

    #[test]
    fn onboarding_token_is_the_only_secure_input() {
        use std::sync::{Arc, Mutex};

        use nsh_core::{ApproxTextEngine, MountBatch, MountItem};
        use nsh_engine::{LocalEngine, MountSink};

        type MountedInputs = (
            Vec<(nsh_core::NodeId, String)>,
            Vec<(nsh_core::NodeId, bool)>,
        );

        #[derive(Clone, Default)]
        struct InputSecuritySink(Arc<Mutex<MountedInputs>>);

        impl MountSink for InputSecuritySink {
            fn submit(&self, batch: MountBatch) {
                let mut recorded = self.0.lock().expect("input security mount lock");
                for item in batch.items {
                    match item {
                        MountItem::ViewProps { id, props } => {
                            if let Some(test_id) = props.test_id {
                                recorded.0.push((id, test_id.to_string()));
                            }
                        }
                        MountItem::Input { id, config } => {
                            recorded.1.push((id, config.secure));
                        }
                        _ => {}
                    }
                }
            }
        }

        let sink = InputSecuritySink::default();
        let recorded = sink.0.clone();
        let config = EngineConfig::new(Root::of::<FixtureOnboardingRoot>());
        let _engine = LocalEngine::start(config, ApproxTextEngine, sink)
            .expect("onboarding input fixture starts locally");

        let recorded = recorded.lock().expect("input security mount lock");
        let secure_for = |test_id: &str| {
            let id = recorded
                .0
                .iter()
                .find_map(|(id, mounted_test_id)| (mounted_test_id == test_id).then_some(*id))
                .unwrap_or_else(|| panic!("{test_id} has a mounted semantic identity"));
            recorded
                .1
                .iter()
                .find_map(|(input_id, secure)| (*input_id == id).then_some(*secure))
                .unwrap_or_else(|| panic!("{test_id} has a mounted input configuration"))
        };

        assert!(!secure_for("onboarding-site"), "Jira site is readable");
        assert!(!secure_for("onboarding-email"), "email is readable");
        assert!(secure_for("onboarding-token"), "API token is masked");
    }

    #[test]
    fn fixture_workspace_navigation_preserves_screen_identity_and_width() {
        let mut app = crate::ui_test::start(EngineConfig::new(Root::of::<FixtureWorkspaceRoot>()))
            .expect("fixture app starts headlessly");
        app.wait_for("id:workspace-shell")
            .expect("workspace shell is visible");
        assert!(
            app.screen()
                .matches("label:3 issues in progress")
                .expect("Team badge exposes its in-progress count"),
            "the fixture Team badge matches the three in-progress table rows"
        );
        assert!(
            app.screen()
                .matches("label:3 unread issues")
                .expect("Activity badge exposes its unique unread issue count"),
            "the regular fixture Activity badge counts its three unique unread issues"
        );
        app.press("id:nav-updates")
            .expect("activity navigation works");
        app.wait_for("id:updates-screen")
            .expect("activity screen is visible");
        assert!(
            app.screen()
                .matches("label:Search issues or activity")
                .expect("Activity search accessibility label selector is valid"),
            "Activity search retains its accessible name"
        );
        app.wait_for("id:updates-filter-unread")
            .expect("Activity unread count is visible");
        assert!(
            app.screen().texts().contains(&"Unread · 3"),
            "fixture starts with three unread events"
        );
        app.press("id:update-list >> id:update-select-issue >> nth=0")
            .expect("selecting an activity opens its cached issue reader");
        app.wait_for("id:update-reading-pane")
            .expect("selected activity reader is visible");
        app.press("id:update-pane-mark-read")
            .expect("selected activity can be marked read locally");
        app.press("id:update-reading-back")
            .expect("Back restores the Activity list");
        app.wait_for("id:update-list")
            .expect("Activity list is restored after reading");
        assert!(
            app.screen().texts().contains(&"Unread · 2"),
            "marking one selected event read changes the unread count from three to two"
        );
        app.press("id:updates-mark-all-read")
            .expect("all fixture events can be marked read locally");
        assert!(
            app.screen().texts().contains(&"Unread · 0"),
            "mark all read changes the unread count from two to zero"
        );
        app.press("id:nav-settings")
            .expect("settings navigation works");
        app.wait_for("id:settings-screen")
            .expect("settings screen is visible");

        let shell = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("workspace-shell"))
            .expect("workspace shell has a stable test id");
        assert!(
            shell.bounds.size.width.0 <= 390.0,
            "shell fits the headless phone width"
        );
        assert!(!shell.hidden);
    }

    #[test]
    fn compact_shell_keeps_navigation_targets_and_refresh_reachable() {
        use nsh_core::Size;

        for width in [390.0, 720.0] {
            let mut config = EngineConfig::new(Root::of::<FixtureCompactWorkspaceRoot>());
            config.viewport = Size::new(px(width), px(844.0));
            config.environment.window = config.viewport;
            let mut app = crate::ui_test::start(config)
                .expect("compact workspace stress fixture starts headlessly");
            app.wait_for("id:workspace-shell")
                .expect("compact shell is visible");

            assert!(
                app.screen()
                    .matches("label:Refresh Jira")
                    .expect("Refresh retains its explicit accessible name"),
                "Refresh remains an accessible action at {width}pt"
            );
            assert!(
                app.screen()
                    .texts()
                    .contains(&"jira-enterprise-north-america-and-europe.atlassian.net")
            );
            assert!(
                app.screen()
                    .texts()
                    .contains(&"Bartholomew Fitzgerald-Wiśniewska Long Enterprise Account Name")
            );
            assert_eq!(app.screen().selected("id:nav-issues"), Ok(true));
            let nodes = app.screen().layout_nodes();
            let bounds = |id: &str| {
                nodes
                    .iter()
                    .find(|node| node.test_id.as_deref() == Some(id))
                    .unwrap_or_else(|| panic!("{id} has stable layout identity at {width}pt"))
                    .bounds
            };
            let nav = bounds("shell-nav");
            let header = bounds("shell-header");
            let refresh = bounds("refresh-jira");
            let palette = bounds("open-command-palette");
            for id in ["shell-site", "shell-user"] {
                let identity = bounds(id);
                assert!(identity.size.width.0 > 16.0 && identity.size.height.0 > 0.0);
                assert!(identity.origin.x.0 + identity.size.width.0 <= palette.origin.x.0 + 0.5);
                assert!(
                    identity.origin.y.0 + identity.size.height.0
                        <= header.origin.y.0 + header.size.height.0 + 0.5
                );
            }
            assert_eq!(
                header.size.height.0, 52.0,
                "header remains fixed at {width}pt"
            );
            assert!(refresh.size.width.0 > 0.0 && refresh.size.height.0 >= 43.5);
            assert!(refresh.origin.x.0 >= header.origin.x.0);
            assert!(
                refresh.origin.x.0 + refresh.size.width.0
                    <= header.origin.x.0 + header.size.width.0 + 0.5,
                "Refresh remains inside the compact header at {width}pt"
            );
            assert!(
                nav.size.height.0 >= 44.0,
                "navigation is at least 44pt high"
            );
            for id in ["nav-issues", "nav-updates", "nav-team", "nav-settings"] {
                let target = bounds(id);
                assert!(
                    target.size.height.0 >= 43.5,
                    "{id} has a usable target at {width}pt"
                );
                assert!(target.origin.y.0 >= nav.origin.y.0);
                assert!(
                    target.origin.y.0 + target.size.height.0
                        <= nav.origin.y.0 + nav.size.height.0 + 0.5,
                    "{id} stays within the compact navigation at {width}pt"
                );
            }
            app.press("id:refresh-jira")
                .expect("Refresh is an available fixture action");
            let after_refresh = app
                .screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("shell-header"))
                .expect("header remains present after Refresh")
                .bounds;
            assert_eq!(
                header.size.height, after_refresh.size.height,
                "refresh feedback does not resize the compact header at {width}pt"
            );
        }
    }

    #[test]
    fn workspace_status_arrival_bounds() {
        use nsh_core::Size;

        fn pane_bounds(app: &Headless) -> Bounds<Points> {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("workspace-active-screen"))
                .expect("active workspace screen has stable identity")
                .bounds
        }

        for (width, height, root) in [
            (
                390.0,
                844.0,
                Root::of::<FixtureCompactWorkspaceStatusRoot>(),
            ),
            (1440.0, 900.0, Root::of::<FixtureWorkspaceStatusRoot>()),
        ] {
            let mut config = EngineConfig::new(root);
            config.viewport = Size::new(px(width), px(height));
            config.environment.window = config.viewport;
            let mut app =
                crate::ui_test::start(config).expect("workspace status fixture starts headlessly");
            app.wait_for("id:workspace-shell")
                .expect("workspace shell is visible");
            let before = pane_bounds(&app);
            app.press("id:fixture-long-status")
                .expect("long status can be shown locally");
            let after = pane_bounds(&app);
            eprintln!(
                "workspace active screen bounds at {width}pt: before={:?}, after={:?}",
                before, after
            );
            assert_eq!(
                before.size.height, after.size.height,
                "status arrival keeps the active workspace screen height stable at {width}pt"
            );
            assert!(
                app.screen().texts().contains(&"Connected. Could not save your Jira login securely (The local system keyring returned a detailed diagnostic explaining that the requested credential operation could not be completed); sign in again next time."),
                "the complete connection warning remains available to assistive technology"
            );
            if width < 500.0 {
                app.scroll("id:workspace-status-region", px(24.0))
                    .expect("long status remains reachable by scrolling its reserved region");
            }
        }
    }

    #[test]
    fn onboarding_error_arrival_bounds() {
        use nsh_core::Size;

        fn field_bounds(app: &Headless, test_id: &str) -> Bounds<Points> {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some(test_id))
                .unwrap_or_else(|| panic!("onboarding field {test_id} has stable identity"))
                .bounds
        }

        for (width, height) in [(390.0, 844.0), (1440.0, 900.0)] {
            let mut config = EngineConfig::new(Root::of::<FixtureOnboardingErrorRoot>());
            config.viewport = Size::new(px(width), px(height));
            config.environment.window = config.viewport;
            let mut app =
                crate::ui_test::start(config).expect("onboarding fixture starts headlessly");
            app.wait_for("id:onboarding-screen")
                .expect("onboarding is visible");
            let ids = [
                "onboarding-site",
                "onboarding-email",
                "onboarding-token",
                "connect-to-jira",
            ];
            let expected_error = std::iter::repeat_n(
                "The Jira connection could not be verified because the local network request timed out while checking the configured site. Confirm the site URL and network connection, then try again.",
                8,
            )
            .collect::<Vec<_>>()
            .join(" ");
            let expected_status = std::iter::repeat_n(
                "The connection attempt is complete. Review the error above, confirm the Jira site and network connection, then retry with the same scoped credentials.",
                8,
            )
            .collect::<Vec<_>>()
            .join(" ");
            let before: Vec<_> = ids.iter().map(|id| field_bounds(&app, id)).collect();
            app.press("id:fixture-onboarding-error")
                .expect("connection error can be shown locally");
            let after: Vec<_> = ids.iter().map(|id| field_bounds(&app, id)).collect();
            eprintln!("onboarding field bounds at {width}pt: before={before:?}, after={after:?}");
            assert_eq!(
                before, after,
                "connection feedback keeps onboarding fields and Connect fixed at {width}pt"
            );
            assert!(
                app.screen().texts().contains(&expected_error.as_str()),
                "the complete connection error remains available to assistive technology"
            );
            assert!(
                app.screen().texts().contains(&expected_status.as_str()),
                "the complete connection status remains available to assistive technology"
            );
            if width < 500.0 {
                app.scroll("id:onboarding-error", px(24.0)).expect(
                    "long connection feedback remains reachable through the onboarding scroll",
                );
            }
        }
    }
}
