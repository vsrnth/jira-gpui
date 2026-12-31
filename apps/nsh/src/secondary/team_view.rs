use std::rc::Rc;

use jira_domain::{Issue, IssueId, Timestamp};
use nsh_base::{
    DataTableCellClass, DataTableClasses, DataTableColumn, DataTableRows, DataTableSelection,
    DataTableSort, DataTableSortDirection, DataTableStyles, button, data_table,
};
use nsh_core::{element::Style, prelude::*};

use crate::workspace::WorkspaceContext;

use super::detail_pair;
use super::team::{TeamSort, TeamSortDirection, TeamSortField, TeamTicketRow, team_ticket_rows};

const TEAM_ROW_HEIGHT: f32 = 44.0;

/// Sortable in-progress tickets with a read-only local detail pane.
pub(crate) fn render_team(context: WorkspaceContext) -> AnyElement {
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
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .justify_between()
                .gap_3()
                .px_5()
                .py_2()
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .child(
                    view().flex_col().gap_1().child(
                        text("Team tracker")
                            .test_id("team-title")
                            .text_size(px(20.0))
                            .font_weight(FontWeight(600)),
                    ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(team_action_button("Configure team", "team-configure", {
                            let actions = actions.clone();
                            move || (actions.open_team_settings)()
                        }))
                        .child(team_action_button("Refresh", "team-refresh", {
                            let actions = actions.clone();
                            move || (actions.refresh_team)()
                        })),
                ),
        )
        .child(dynamic(move || {
            let rows = cached.with(|cache| {
                context.users.with(|users| {
                    team_ticket_rows(
                        &cache.issues,
                        &cache.events,
                        users,
                        Timestamp::now_utc(),
                        sort.get(),
                    )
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

fn team_action_button(
    label: &'static str,
    id: &'static str,
    action: impl Fn() + 'static,
) -> AnyElement {
    button()
        .test_id(id)
        .accessibility_label(label)
        .rounded_md()
        .border_1()
        .border_color(move || nsh_base::theme().border)
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .px_3()
        .py_2()
        .child(text(label))
        .on_press(move |_: &()| action())
        .into_element()
}

#[cfg(all(test, feature = "ui-automation"))]
mod compact_header_geometry_tests {
    use super::*;
    use crate::{live_workspace::CachedWorkspace, sample_data::sample_users};
    use nsh_engine::{EngineConfig, Root};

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
        render_team(context)
    }

    #[test]
    fn compact_team_header_keeps_title_and_actions_inside_viewport() {
        for width in [390.0, 320.0] {
            let mut config = EngineConfig::new(Root::of::<TeamHeaderFixtureRoot>());
            config.viewport = Size::new(px(width), px(760.0));
            config.environment.window = config.viewport;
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
                        .gap_1()
                        .child(
                            text(format!("In-progress tickets: {ticket_count}"))
                                .font_weight(FontWeight(600)),
                        )
                        .child(
                            text(format!("Configured members: {member_count}"))
                                .text_size(px(12.0))
                                .text_color(move || nsh_base::theme().muted_foreground),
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
    let columns = [
        ("ticket", "Ticket", 86.0, 72.0),
        ("summary", "Summary", 198.0, 120.0),
        ("assignee", "Assignee", 128.0, 96.0),
        ("age", "Age", 58.0, 48.0),
    ]
    .into_iter()
    .map(|(key, title, width, min_width)| {
        let mut column = DataTableColumn::default();
        column.key = key.into();
        column.title = Some(title.into());
        column.width = Some(px(width));
        column.min_width = Some(px(min_width));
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
    let row_classes = rows
        .iter()
        .enumerate()
        .map(|(row, _)| {
            let mut class = String::from("border-b border-border");
            if Some(row) == selection_index {
                class.push_str(" bg-blue-100 dark:bg-blue-950 text-blue-950 dark:text-blue-50");
            }
            class.into()
        })
        .collect::<Vec<SharedString>>();
    let cell_classes = selection_index
        .map(|row| {
            (0..4)
                .map(|column| {
                    let mut cell = DataTableCellClass::default();
                    cell.row = row as u32;
                    cell.column = column;
                    cell.class =
                        "bg-blue-100 dark:bg-blue-950 text-blue-950 dark:text-blue-50".into();
                    cell
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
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
        .accessibility_label("In-progress team tickets")
        .app_class("focus-within:ring-2 focus-within:ring-primary")
        .row_height(px(TEAM_ROW_HEIGHT))
        .render_cell(|cell| {
            let label = text(cell.text.clone())
                .number_of_lines(1)
                .w_full()
                .min_w(px(0.0))
                .h(px(TEAM_ROW_HEIGHT))
                .line_height(nsh_core::LineHeight::from(px(TEAM_ROW_HEIGHT)));
            if cell.key.as_ref() == "age" {
                label
            } else {
                label.tooltip(crate::layout::hint(cell.text.to_string()))
            }
        })
        .columns(columns)
        .data(values)
        .classes(|| {
            let mut classes = DataTableClasses::default();
            classes.root = Some("border border-border rounded-md bg-background".into());
            classes.header = Some("bg-muted".into());
            classes.cell = Some("text-foreground".into());
            classes
        })
        .styles(|| {
            let mut styles = DataTableStyles::default();
            styles.row = Some(nsh_base::text_view::PartStyle(Style::from(
                nsh_core::element::StyleRefinement::default()
                    .border_b_1()
                    .border_color(AdaptiveColor::rgb(0xE4E7EB, 0x30363D)),
            )));
            styles.row_selected = Some(nsh_base::text_view::PartStyle(Style::from(
                nsh_core::element::StyleRefinement::default()
                    .bg(AdaptiveColor::rgb(0xE7F1FC, 0x1B3045))
                    .text_color(AdaptiveColor::rgb(0x172B4D, 0xEAF2FB)),
            )));
            styles.header_cell = Some(nsh_base::text_view::PartStyle(Style::from(
                nsh_core::element::StyleRefinement::default()
                    .px_2()
                    .py_1()
                    .text_color(AdaptiveColor::rgb(0x536075, 0xA1A1A1)),
            )));
            styles.cell = Some(nsh_base::text_view::PartStyle(Style::from(
                nsh_core::element::StyleRefinement::default().px_2(),
            )));
            styles
        })
        .row_classes(row_classes)
        .cell_classes(cell_classes)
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
        .gap_2()
        .child(
            text(if configured {
                "No in-progress tickets"
            } else {
                "Configure a team to get started"
            })
            .font_weight(FontWeight(600)),
        )
        .child(
            text(if configured {
                "Refresh after the team issue cache is available."
            } else {
                "Choose teammates in Settings to see their work."
            })
            .text_size(px(13.0)),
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
                    "Back to team tickets",
                    "Back to team tickets",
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
    virtual_list(rows.len(), move |position| {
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
            .border_color(move || nsh_base::theme().border)
            .app_class("focus-visible:ring-2 focus-visible:ring-primary")
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap_2()
                    .child(
                        text(move || row.with(|row| row.key.clone())).font_weight(FontWeight(600)),
                    )
                    .child(
                        text(move || row.with(|row| row.age.clone()))
                            .text_size(px(12.0))
                            .text_color(move || nsh_base::theme().muted_foreground),
                    ),
            )
            .child(dynamic(move || {
                text(row.with(|row| row.summary.clone()))
                    .tooltip(crate::layout::hint(label()))
                    .font_weight(FontWeight(500))
            }))
            .child(
                text(move || row.with(|row| format!("{} · {}", row.assignee, row.latest_update)))
                    .text_size(px(12.0))
                    .text_color(move || nsh_base::theme().muted_foreground),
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
                .items_center()
                .gap_2()
                .py_2()
                .border_b_1()
                .border_color(move || nsh_base::theme().border)
                .child(
                    text(linked.key.to_string())
                        .font_weight(FontWeight(600))
                        .text_color(move || nsh_base::theme().primary),
                )
                .child(
                    text(linked.relationship.clone())
                        .text_size(px(12.0))
                        .text_color(move || nsh_base::theme().muted_foreground),
                )
                .child(
                    text(linked.summary.clone().unwrap_or_default())
                        .flex_1()
                        .text_size(px(13.0)),
                )
                .child(
                    text(linked.status.clone().unwrap_or_default())
                        .text_size(px(12.0))
                        .text_color(move || nsh_base::theme().muted_foreground),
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
                                        .text_size(px(13.0))
                                        .text_color(move || nsh_base::theme().muted_foreground),
                                )
                                .child(
                                    text("/")
                                        .text_size(px(13.0))
                                        .text_color(move || nsh_base::theme().muted_foreground),
                                )
                                .child(text(key.clone()).text_size(px(13.0))),
                        )
                        .child(
                            text(issue.summary.clone())
                                .text_size(px(25.0))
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
                                .items_center()
                                .gap_2()
                                .child(crate::issues::status_badge(
                                    issue.status.name.clone(),
                                    category.as_str(),
                                    "team-status-badge",
                                ))
                                .child(
                                    text(issue.issue_type.name.clone())
                                        .text_size(px(13.0))
                                        .text_color(move || nsh_base::theme().muted_foreground),
                                )
                                .child(
                                    text(
                                        issue
                                            .priority
                                            .name
                                            .clone()
                                            .unwrap_or_else(|| "No priority".to_owned()),
                                    )
                                    .text_size(px(13.0))
                                    .text_color(move || nsh_base::theme().muted_foreground),
                                ),
                        )
                        .child(team_action_button(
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
                                .border_1()
                                .border_color(move || nsh_base::theme().border)
                                .child(text(row.latest_update.clone()).text_size(px(13.0)))
                                .child(
                                    text(format!("Updated {updated} · Age {}", row.age))
                                        .text_size(px(12.0))
                                        .text_color(move || nsh_base::theme().muted_foreground),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_2()
                        .child(text("Description").font_weight(FontWeight(600)))
                        .child(text(description).text_size(px(13.0))),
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
                                .gap_1()
                                .p_3()
                                .rounded_md()
                                .border_1()
                                .border_color(move || nsh_base::theme().border)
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
