use std::rc::Rc;

use jira_domain::{Issue, IssueId, Timestamp};
use nsh_base::{
    DataTableClasses, DataTableColumn, DataTableRows, DataTableSelection, DataTableSort,
    DataTableSortDirection, button, data_table,
};
use nsh_core::prelude::*;

use crate::{
    layout::{ACCENT_TEXT, HAIRLINE, PANEL, SECONDARY_TEXT, SELECTED, SUBTLE},
    workspace::WorkspaceContext,
};

use super::team::{TeamSort, TeamSortDirection, TeamSortField, TeamTicketRow, team_ticket_rows};
use super::{action_button, compact_header, detail_pair};

const TEAM_ROW_HEIGHT: f32 = 44.0;
const CELL_INSET: f32 = 6.0;

fn team_now() -> Timestamp {
    if nsh_core::time::manual() {
        let millis = nsh_core::time::unix_ms() as i128;
        return Timestamp::from_unix_timestamp_nanos(millis * 1_000_000)
            .expect("NSH test clock is in the supported date range");
    }
    Timestamp::now_utc()
}

/// Sortable in-progress issues with a read-only local detail pane.
pub(crate) fn render_team(context: WorkspaceContext, desktop_rail: Signal<bool>) -> AnyElement {
    let sort = signal(TeamSort::default());
    let table_width = context.team_width;
    let cached = context.team_cached;
    let selected = context.team_selected_issue;
    let actions = context.actions.get();

    view()
        .test_id("team-screen")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .bg(PANEL)
        .child(compact_header(desktop_rail, move || team_header(context)))
        .child(dynamic(move || {
            let rows = cached.with(|cache| {
                context.users.with(|users| {
                    team_ticket_rows(&cache.issues, &cache.events, users, team_now(), sort.get())
                })
            });
            let configured = !context.team_members.get().is_empty()
                || !context.preferences.get().team_members.is_empty();
            let member_count = context
                .team_members
                .get()
                .len()
                .max(context.preferences.get().team_members.len());
            let compact = crate::layout::compact(context.window_width.get());
            if selected.get().is_none()
                && !compact
                && let Some(first) = rows.first()
            {
                selected.set(Some(first.issue_id.clone()));
            }
            let selected_id = selected.get();
            let detail = selected_id.as_ref().and_then(|id| {
                cached.with(|cache| {
                    let issue = cache.issues.iter().find(|issue| &issue.id == id)?;
                    Some(match rows.iter().find(|row| &row.issue_id == id) {
                        Some(row) => team_issue_detail(issue, row, actions.clone()),
                        None => empty_team_detail(configured),
                    })
                })
            });

            if compact {
                if let Some(detail) = detail {
                    compact_team_detail(detail, selected)
                } else {
                    compact_team_list(rows, selected, configured)
                }
            } else {
                let detail = detail.unwrap_or_else(|| empty_team_detail(configured));
                let ticket_count = rows.len();
                let table = team_table_pane(
                    &rows,
                    selected,
                    sort,
                    table_width,
                    context.window_width,
                    ticket_count,
                    member_count,
                );
                crate::layout::split_panes_body(
                    table,
                    detail,
                    table_width,
                    context.window_width,
                    "team-detail-divider",
                )
            }
            .into_element()
        }))
        .into_element()
}

pub(crate) fn team_header(context: WorkspaceContext) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_4()
        .child(
            text("Team tracker")
                .role(AccessibilityRole::Header)
                .test_id("team-title")
                .text_size(px(16.0))
                .font_weight(FontWeight(600)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .max_w(relative(1.0))
                .gap_1()
                .child(super::toolbar_action(
                    "Configure team",
                    "team-configure",
                    move || (context.actions.get().open_team_settings)(),
                ))
                .child(super::toolbar_action(
                    "Refresh",
                    "team-refresh",
                    move || (context.actions.get().refresh_team)(),
                )),
        )
        .into_element()
}

#[cfg(all(test, feature = "ui-automation"))]
mod compact_header_geometry_tests {
    use super::*;
    use crate::{live_workspace::CachedWorkspace, sample_data::sample_users};
    use nsh_engine::{EngineConfig, Root};

    #[test]
    fn team_ages_follow_the_active_clock() {
        use nsh_core::time::Clock;
        use time::macros::datetime;

        let _system = Clock::system().enter();
        let start = datetime!(2026-08-17 12:00 UTC);
        let clock = Clock::manual(start.into());
        {
            let _manual = clock.enter();
            assert_eq!(team_now(), start);
            clock.advance_to(clock.now() + std::time::Duration::from_secs(86_400));
            assert_eq!(team_now(), datetime!(2026-08-18 12:00 UTC));
        }
        let before = Timestamp::now_utc();
        let now = team_now();
        assert!((before..=Timestamp::now_utc()).contains(&now));
    }

    #[component]
    fn TeamHeaderFixtureRoot() -> impl IntoElement {
        let context = WorkspaceContext::new();
        context.team_cached.set(CachedWorkspace {
            issues: crate::sample_data::sample_issues(),
            events: crate::sample_data::sample_updates(),
        });
        context.users.set(sample_users());
        context.team_members.set(vec!["fixture-member".to_owned()]);
        context.configured.set(true);
        context
            .window_width
            .set(nsh_core::element::window().width.0);
        render_team(context, signal(false))
    }

    #[test]
    fn compact_team_header_keeps_title_and_actions_inside_viewport() {
        for (width, scale) in [
            (720.0, 1.0),
            (759.0, 1.0),
            (720.0, 2.0),
            (320.0, 1.0),
            (320.0, 2.0),
        ] {
            let mut config = EngineConfig::new(Root::of::<TeamHeaderFixtureRoot>());
            config.viewport = Size::new(px(width), px(760.0));
            config.environment.window = config.viewport;
            config.environment.font_scale = scale;
            let mut app =
                crate::ui_test::start(config).expect("fixture Team screen starts locally");
            app.wait_for("id:team-screen")
                .expect("Team tracker is visible");
            app.wait_for("id:team-configure")
                .expect("Configure team action is rendered");
            app.wait_for("id:team-refresh")
                .expect("Refresh action is rendered");
            app.wait_for("id:team-compact-list")
                .expect("compact Team ticket list is rendered");
            assert!(
                app.screen()
                    .matches("label:DESK-171: Read-only Jira desktop MVP")
                    .expect("fixture screen query succeeds")
            );

            let nodes = app.screen().layout_nodes();
            let bounds = |id| {
                nodes
                    .iter()
                    .find(|node| node.test_id.as_deref() == Some(id))
                    .expect("stable Team header geometry is recorded")
                    .bounds
            };
            assert!(
                app.screen()
                    .matches("text:Team tracker")
                    .expect("fixture screen query succeeds")
            );
            for (id, label) in [
                ("team-configure", "Configure team"),
                ("team-refresh", "Refresh"),
            ] {
                assert!(
                    app.screen()
                        .matches(&format!("id:{id}"))
                        .expect("fixture screen query succeeds")
                );
                assert!(
                    app.screen()
                        .matches(&format!("label:{label}"))
                        .expect("fixture screen query succeeds")
                );
                let rect = bounds(id);
                assert!(
                    rect.size.width.0 > 0.0,
                    "{id} has visible width at {width}pt"
                );
                assert!(
                    rect.origin.x.0 >= 0.0,
                    "{id} starts inside {width}pt viewport"
                );
                assert!(
                    rect.origin.x.0 + rect.size.width.0 <= width,
                    "{id} ends inside {width}pt viewport"
                );
            }
            let title = bounds("team-title");
            assert!(title.size.width.0 > 0.0);
            assert!(title.origin.x.0 + title.size.width.0 <= width);
            assert!(app.screen().texts().contains(&"DESK-171"));
            let updated = bounds("team-compact-updated");
            assert!(
                updated.origin.x.0 >= 0.0 && updated.origin.x.0 + updated.size.width.0 <= width
            );
        }
    }
}

fn team_table_pane(
    rows: &[TeamTicketRow],
    selected: Signal<Option<IssueId>>,
    sort: Signal<TeamSort>,
    table_width: Signal<f32>,
    window_width: Signal<f32>,
    ticket_count: usize,
    member_count: usize,
) -> AnyElement {
    let table = team_table(rows, selected, sort);
    view()
        .test_id("team-list-pane")
        .bg(SUBTLE)
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .gap_2()
        .px_4()
        .pt_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    view()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_1()
                        .child(
                            text(format!("In-progress issues: {ticket_count}"))
                                .tabular_nums()
                                .font_weight(FontWeight(600)),
                        )
                        .child(
                            text(format!("Configured members: {member_count}"))
                                .tabular_nums()
                                .text_size(px(13.0))
                                .text_color(SECONDARY_TEXT),
                        ),
                )
                .child(crate::layout::split_pane_controls(
                    table_width,
                    window_width,
                )),
        )
        .child(table)
        .into_element()
}

fn team_table(
    rows: &[TeamTicketRow],
    selected: Signal<Option<IssueId>>,
    sort: Signal<TeamSort>,
) -> AnyElement {
    // NSH scales the text itself. Grow the table geometry separately and let
    // the table scroll horizontally when the enlarged columns need more room.
    let scale = nsh_core::element::font_scale().max(1.0);
    let row_height = px(TEAM_ROW_HEIGHT.max(20.0 * scale + 12.0));
    let columns = [
        ("ticket", "Issue", 86.0, 72.0),
        ("summary", "Summary", 166.0, 120.0),
        ("assignee", "Assignee", 128.0, 96.0),
        ("age", "Updated", 90.0, 82.0),
    ]
    .into_iter()
    .map(|(key, title, width, min_width)| {
        let mut column = DataTableColumn::default();
        column.key = key.into();
        column.title = Some(title.into());
        column.width = Some(px(width * scale));
        column.min_width = Some(px(min_width * scale));
        column.sortable = true;
        column.movable = Some(false);
        column
    })
    .collect::<Vec<_>>();
    let values = DataTableRows::new(rows.len())
        .texts("ticket", rows.iter().map(|row| row.key.as_str()))
        .texts("summary", rows.iter().map(|row| row.summary.as_str()))
        .texts("assignee", rows.iter().map(|row| row.assignee.as_str()))
        .texts("age", rows.iter().map(|row| row.age.as_str()));
    let selection_index = selected
        .get()
        .as_ref()
        .and_then(|id| rows.iter().position(|row| &row.issue_id == id));
    let selection = selection_index.map(|row| {
        let mut selection = DataTableSelection::default();
        selection.row = Some(row as u32);
        selection
    });
    let mut table_sort = DataTableSort::default();
    table_sort.key = match sort.get().field {
        TeamSortField::Ticket => "ticket",
        TeamSortField::Summary => "summary",
        TeamSortField::Assignee => "assignee",
        TeamSortField::Age => "age",
    }
    .into();
    table_sort.direction = match sort.get().direction {
        TeamSortDirection::Ascending => DataTableSortDirection::Ascending,
        TeamSortDirection::Descending => DataTableSortDirection::Descending,
    };
    let rows_for_select = rows
        .iter()
        .map(|row| row.issue_id.clone())
        .collect::<Vec<_>>();
    let table = data_table()
        .bounces(|| !reduce_motion())
        .test_id("team-ticket-table")
        .h_full()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .accessibility_label("In-progress team issues")
        .app_class("focus-within:ring-2 focus-within:ring-primary")
        .row_height(row_height)
        .render_header_cell(|cell| {
            view().pl(px(CELL_INSET)).child(
                text(cell.title.clone())
                    .number_of_lines(1)
                    .text_size(px(13.0))
                    .font_weight(FontWeight(600))
                    .text_color(SECONDARY_TEXT),
            )
        })
        .render_cell(move |cell| {
            let label = text(cell.text.clone())
                .number_of_lines(1)
                .w_full()
                .min_w(px(0.0));
            let label = match cell.key.as_ref() {
                "ticket" => label
                    .font_weight(FontWeight(600))
                    .text_color(if cell.selected {
                        ACCENT_TEXT
                    } else {
                        SECONDARY_TEXT
                    }),
                "summary" if cell.selected => label.font_weight(FontWeight(600)),
                "age" => label.tabular_nums().text_color(SECONDARY_TEXT),
                _ => label,
            };
            view()
                .w_full()
                .min_w(px(0.0))
                .h(row_height)
                .justify_center()
                .px(px(CELL_INSET))
                .bg(if cell.selected {
                    SELECTED
                } else {
                    AdaptiveColor::TRANSPARENT
                })
                .child(
                    label
                        .text_size(px(13.0))
                        .tooltip(crate::layout::hint(cell.text.to_string())),
                )
        })
        .columns(columns)
        .data(values)
        .classes(|| {
            let mut classes = DataTableClasses::default();
            classes.header = Some("border-b border-border".into());
            classes.row_hover = Some("bg-muted".into());
            classes.cell = Some("text-foreground".into());
            classes
        })
        .sort(Some(table_sort))
        .selection(selection)
        .on_selection_change(move |next: &Option<DataTableSelection>| {
            if let Some(row) = next.and_then(|selection| selection.row) {
                selected.set(rows_for_select.get(row as usize).cloned());
            }
        })
        .on_sort_change(move |next: &Option<DataTableSort>| {
            let Some(next) = next else {
                let current = sort.get();
                if current.field == TeamSortField::Age
                    && current.direction == TeamSortDirection::Descending
                {
                    sort.set(TeamSort {
                        field: TeamSortField::Age,
                        direction: TeamSortDirection::Ascending,
                    });
                } else {
                    sort.set(TeamSort::default());
                }
                return;
            };
            let field = match next.key.as_ref() {
                "ticket" => TeamSortField::Ticket,
                "summary" => TeamSortField::Summary,
                "assignee" => TeamSortField::Assignee,
                "age" => TeamSortField::Age,
                _ => return,
            };
            sort.set(TeamSort {
                field,
                direction: match next.direction {
                    DataTableSortDirection::Ascending => TeamSortDirection::Ascending,
                    DataTableSortDirection::Descending => TeamSortDirection::Descending,
                },
            });
        });
    table.into_element()
}

fn empty_team_detail(configured: bool) -> AnyElement {
    view()
        .test_id("team-detail-empty")
        .role(AccessibilityRole::Summary)
        .label(if configured {
            "No in-progress team issues are available"
        } else {
            "Team tracker is not configured"
        })
        .flex_1()
        .justify_center()
        .items_center()
        .p_4()
        .gap_2()
        .child(
            text(if configured {
                "No in-progress issues"
            } else {
                "Configure a team to get started"
            })
            .font_weight(FontWeight(600)),
        )
        .child(
            text(if configured {
                "Refresh to check for new team issues."
            } else {
                "Choose teammates in Settings to see their work."
            })
            .text_size(px(13.0))
            .text_color(SECONDARY_TEXT),
        )
        .into_element()
}

fn compact_team_detail(detail: AnyElement, selected: Signal<Option<IssueId>>) -> AnyElement {
    view()
        .test_id("team-mobile-detail")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .px_4()
                .pt_3()
                .child(crate::layout::compact_back_button(
                    "Back to team issues",
                    "Back to team issues",
                    "team-detail-back",
                    move || selected.set(None),
                )),
        )
        .child(detail)
        .into_element()
}

fn compact_team_list(
    rows: Vec<TeamTicketRow>,
    selected: Signal<Option<IssueId>>,
    configured: bool,
) -> AnyElement {
    if rows.is_empty() {
        return empty_team_detail(configured);
    }
    let rows = Rc::new(rows);
    let keys = rows.clone();
    list(rows.len(), move |position| {
        // Rebind the existing button as NSH recycles its cell. The handler reads
        // the same current ticket as the visible label and selection binding.
        let rows = rows.clone();
        let row = computed(move || rows[position.index()].clone());
        let label = move || row.with(|row| format!("{}: {}", row.key, row.summary));
        button()
            .test_id("team-ticket-select")
            .accessibility_label(move || Some(label().into()))
            .selected(move || {
                row.with(|row| selected.with(|id| id.as_ref() == Some(&row.issue_id)))
            })
            .flex_col()
            .items_start()
            .gap_1()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(HAIRLINE)
            .app_class(
                "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap_2()
                    .child(
                        text(move || row.with(|row| row.key.clone()))
                            .font_weight(FontWeight(600))
                            .text_color(ACCENT_TEXT),
                    )
                    .child(
                        text(move || row.with(|row| format!("Updated {}", row.age)))
                            .test_id("team-compact-updated")
                            .tabular_nums()
                            .text_size(px(13.0))
                            .text_color(SECONDARY_TEXT),
                    ),
            )
            .child(dynamic(move || {
                text(row.with(|row| row.summary.clone()))
                    .tooltip(crate::layout::hint(label()))
                    .font_weight(FontWeight(600))
                    .text_size(px(15.0))
            }))
            .child(
                text(move || row.with(|row| format!("{} · {}", row.assignee, row.latest_update)))
                    .text_size(px(13.0))
                    .text_color(SECONDARY_TEXT),
            )
            .on_press(move |_: &()| selected.set(Some(row.with(|row| row.issue_id.clone()))))
    })
    .keys(move || {
        keys.iter()
            .map(|row| row.issue_id.clone())
            .collect::<Vec<_>>()
    })
    .estimated_item_size(px(96.0))
    .bounces(|| !reduce_motion())
    .test_id("team-compact-list")
    .bg(SUBTLE)
    .flex_1()
    .min_h(px(0.0))
    .into_element()
}

fn team_issue_detail(
    issue: &Issue,
    row: &TeamTicketRow,
    actions: crate::workspace::WorkspaceActions,
) -> AnyElement {
    let key = issue.key.to_string();
    let id = issue.id.clone();
    let linked = issue
        .linked_issues
        .iter()
        .map(|linked| {
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .py_2()
                .border_b_1()
                .border_color(HAIRLINE)
                .child(
                    text(linked.key.to_string())
                        .max_w(relative(1.0))
                        .font_weight(FontWeight(600))
                        .text_color(ACCENT_TEXT),
                )
                .child(
                    text(linked.relationship.clone())
                        .max_w(relative(1.0))
                        .text_size(px(13.0))
                        .text_color(SECONDARY_TEXT),
                )
                .child(
                    text(linked.summary.clone().unwrap_or_default())
                        .flex_1()
                        .min_w(px(120.0))
                        .text_size(px(13.0)),
                )
                .child(
                    text(linked.status.clone().unwrap_or_default())
                        .max_w(relative(1.0))
                        .text_size(px(13.0))
                        .text_color(SECONDARY_TEXT),
                )
                .into_element()
        })
        .collect::<Vec<_>>();
    let created = crate::presentation::format_timestamp_for(issue.created_at, None);
    let updated = crate::presentation::format_timestamp_for(row.updated_at, None);
    let due = issue
        .due_date
        .map(|date| date.to_string())
        .unwrap_or_else(|| "No due date".to_owned());
    let assignee = row.assignee.clone();
    let reporter = issue
        .reporter_display_name
        .clone()
        .unwrap_or_else(|| "Reporter unavailable".to_owned());
    let description = issue
        .description_text
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "No cached description is available.".to_owned());
    let open_issue = actions.open_issue.clone();
    let category = issue
        .status
        .category
        .clone()
        .unwrap_or_else(|| "Uncategorized".to_owned());
    scroll()
        .bounces(|| !reduce_motion())
        .test_id("team-issue-detail")
        .bg(PANEL)
        .role(AccessibilityRole::Group)
        .label(format!("{key}: {}", issue.summary))
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(
            view()
                .flex_col()
                .gap_5()
                .px_5()
                .py_4()
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    text(issue.project.name.clone())
                                        .flex_shrink(1.0)
                                        .min_w(px(0.0))
                                        .text_size(px(13.0))
                                        .text_color(SECONDARY_TEXT),
                                )
                                .child(text("/").text_size(px(13.0)).text_color(SECONDARY_TEXT))
                                .child(text(key.clone()).max_w(relative(0.6)).text_size(px(13.0))),
                        )
                        .child(
                            text(issue.summary.clone())
                                .text_size(px(21.0))
                                .font_weight(FontWeight(600)),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .max_w(relative(1.0))
                                .items_center()
                                .gap_2()
                                .child(crate::issues::status_badge(
                                    issue.status.name.clone(),
                                    category.as_str(),
                                    "team-status-badge",
                                ))
                                .child(crate::issues::issue_type_label(
                                    issue.issue_type.name.clone(),
                                ))
                                .child(
                                    text(
                                        issue
                                            .priority
                                            .name
                                            .clone()
                                            .unwrap_or_else(|| "No priority".to_owned()),
                                    )
                                    .max_w(relative(1.0))
                                    .text_size(px(13.0))
                                    .text_color(SECONDARY_TEXT),
                                ),
                        )
                        .child(action_button(
                            "Open in Issues",
                            "team-open-in-issues",
                            move || (open_issue)(id.clone()),
                        )),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text("Latest activity").font_weight(FontWeight(600)))
                        .child(
                            view()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .rounded_md()
                                .bg(SUBTLE)
                                .child(text(row.latest_update.clone()).text_size(px(14.0)))
                                .child(
                                    text(format!("Last updated {} · {updated}", row.age))
                                        .tabular_nums()
                                        .text_size(px(13.0))
                                        .text_color(SECONDARY_TEXT),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text("Description").font_weight(FontWeight(600)))
                        .child(
                            text(description)
                                .text_size(px(14.0))
                                .w_full()
                                .min_w(px(0.0))
                                .line_height(nsh_core::LineHeight::Multiple(1.5)),
                        ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(text("Details").font_weight(FontWeight(600))),
                        )
                        .child(
                            view()
                                .flex_col()
                                .gap_2()
                                .child(detail_pair("Assignee", assignee))
                                .child(detail_pair("Reporter", reporter))
                                .child(detail_pair("Status category", category.clone()))
                                .child(detail_pair("Created", created))
                                .child(detail_pair("Updated", updated))
                                .child(detail_pair("Due date", due)),
                        ),
                )
                .children(if linked.is_empty() {
                    Vec::new()
                } else {
                    vec![
                        view()
                            .flex_col()
                            .gap_1()
                            .child(text("Linked issues").font_weight(FontWeight(600)))
                            .children(linked)
                            .into_element(),
                    ]
                }),
        )
        .into_element()
}
