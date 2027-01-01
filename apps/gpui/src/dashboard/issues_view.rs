use std::rc::Rc;

use super::virtual_rows::{
    RowMeasureKey, cached_height, measured_row, retain_identities, revision_hash,
};
use super::*;

fn issue_row_accessible_label(
    key: &str,
    issue_type: &str,
    summary: &str,
    priority: &str,
) -> String {
    format!("Open {key} ({issue_type}): {summary} · Priority: {priority}")
}

pub(super) fn issue_count_label(visible: usize, total: usize, filtered: bool) -> String {
    if filtered {
        format!("{visible} of {total} Jira issues")
    } else {
        format!("{visible} Jira issues")
    }
}

fn issue_short_date(updated: &str) -> &str {
    updated.split_once(" · ").map_or(updated, |(date, _)| date)
}

fn issue_table_measure_key(issue: &IssueViewModel, layout: LayoutMode) -> RowMeasureKey {
    RowMeasureKey {
        identity: issue.key.clone(),
        revision: revision_hash((
            &issue.key,
            &issue.summary,
            &issue.status,
            &issue.status_category,
            &issue.assignee,
            &issue.updated,
        )),
        // Table rows and stacked cards have different geometry for the same issue.
        layout: layout as u8 + 10,
        expanded: false,
    }
}

/// Resolve a semantic issue-type tone through the active theme's contrast-aware base colors.
fn issue_type_color_for_theme(
    tone: IssueTypeTone,
    theme: &gpui_kit::component::Theme,
) -> gpui_kit::Hsla {
    match tone {
        IssueTypeTone::Red => theme.red,
        IssueTypeTone::Green => theme.green,
        IssueTypeTone::Blue => theme.blue,
        // gpui-component's magenta theme slot is purple-600 in light mode and purple-400 in
        // dark mode, keeping the Epic treatment vivid while retaining foreground contrast.
        IssueTypeTone::Purple => theme.magenta,
        IssueTypeTone::Neutral => theme.muted_foreground,
    }
}

impl Dashboard {
    pub(super) fn issue_key_label(
        &self,
        key: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .debug_selector(|| "update-key".to_owned())
            .flex_shrink_0()
            .text_xs()
            .font_semibold()
            .text_color(cx.theme().link)
            .child(key.into())
            .into_any_element()
    }

    pub(super) fn issue_type_label_with_icon(
        &self,
        label: impl Into<String>,
        id: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = label.into();
        let type_semantics = issue_type_semantics(&label);
        h_flex()
            .id(format!("issue-type-{}", id.into()))
            .min_w_0()
            .gap_1()
            .text_xs()
            .text_color(self.issue_type_color(type_semantics.tone, cx))
            .role(gpui_kit::accesskit::Role::TextRun)
            .aria_label(format!("Issue type: {label}"))
            .child(
                Icon::new(type_semantics.icon)
                    .size_4()
                    .flex_shrink_0()
                    .text_color(self.issue_type_color(type_semantics.tone, cx)),
            )
            .child(div().min_w_0().truncate().child(label))
            .into_any_element()
    }

    pub(super) fn priority_badge(
        &self,
        label: String,
        accessibility_id: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.priority_badge_with_role(
            label,
            accessibility_id,
            gpui_kit::accesskit::Role::TextRun,
            cx,
        )
    }

    pub(super) fn priority_badge_group(
        &self,
        label: String,
        accessibility_id: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.priority_badge_with_role(
            label,
            accessibility_id,
            gpui_kit::accesskit::Role::Group,
            cx,
        )
    }

    fn priority_badge_with_role(
        &self,
        label: String,
        accessibility_id: impl Into<String>,
        role: gpui_kit::accesskit::Role,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (icon, tone) = priority_semantics(&label);
        let color = self.priority_color(tone, cx);
        let accessibility_id = accessibility_id.into();
        h_flex()
            .id(accessibility_id.clone())
            .accessibility_id(accessibility_id)
            .debug_selector(|| "priority-badge".to_owned())
            .role(role)
            .aria_label(format!("Priority: {label}"))
            .min_w_0()
            .items_center()
            .gap_1()
            .child(Icon::new(icon).size_4().flex_shrink_0().text_color(color))
            .child(div().min_w_0().truncate().child(label))
            .into_any_element()
    }

    fn priority_color(&self, tone: PriorityTone, cx: &mut Context<Self>) -> gpui_kit::Hsla {
        match tone {
            PriorityTone::Critical => cx.theme().danger,
            PriorityTone::Elevated => cx.theme().warning,
            PriorityTone::Neutral | PriorityTone::Unknown => cx.theme().muted_foreground,
            PriorityTone::Low | PriorityTone::Minimal => cx.theme().link,
        }
    }

    pub(super) fn issue_type_color(
        &self,
        tone: IssueTypeTone,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Hsla {
        issue_type_color_for_theme(tone, cx.theme())
    }

    pub(super) fn render_issues(&self, layout: LayoutMode, cx: &mut Context<Self>) -> AnyElement {
        let active_query = !self.search_query.trim().is_empty();
        let active_status = self.status_filter != IssueStatusFilter::All;
        let has_active_filters = active_query || active_status;
        let lookup_enabled =
            crate::presentation::normalized_issue_key(&self.search_query).is_some();
        let lookup_loading = matches!(self.remote_lookup, RemoteLookupState::Loading { .. });
        let remote_issue = self.remote_lookup_view();
        let mut ordered_issues = self.issues.iter().collect::<Vec<_>>();
        let timestamps = self
            .domain_issues
            .iter()
            .map(|issue| (issue.key.to_string(), issue.updated_at))
            .collect::<std::collections::HashMap<_, _>>();
        ordered_issues.sort_by(|left, right| {
            timestamps
                .get(&right.key)
                .cmp(&timestamps.get(&left.key))
                .then_with(|| left.key.cmp(&right.key))
        });
        let dark_surface = cx.theme().background.l < 0.5;
        let control_surface: gpui_kit::Hsla = if dark_surface {
            gpui_kit::rgb(0x181f25).into()
        } else {
            cx.theme().muted.opacity(0.10)
        };
        let retained_issue_ids = self.issues.iter().map(|issue| issue.key.clone()).collect();
        retain_identities(&self.issues_row_measurements, &retained_issue_ids);
        let mut body = v_flex()
            .id("issue-list")
            .accessibility_id("issue-list")
            .role(gpui_kit::accesskit::Role::ListBox)
            .aria_label("Jira issues")
            .min_h_0()
            .flex_1()
            .min_w_0()
            .px_2()
            .vertical_scrollbar(&self.issues_scroll_handle)
            .when(dark_surface, |this| this.bg(gpui_kit::rgb(0x0d1316)));
        if self.issues.is_empty() && remote_issue.is_none() {
            body = body.child(
                div()
                    .id("issues-empty")
                    .accessibility_id("issues-empty")
                    .role(gpui_kit::accesskit::Role::Status)
                    .aria_label(if self.domain_issues.is_empty() {
                        "No Jira issues loaded yet"
                    } else {
                        "No issues match the current search and status filters"
                    })
                    .child(
                        gpui_kit::component::empty::Empty::new().header(
                            gpui_kit::component::empty::EmptyHeader::new()
                                .title(gpui_kit::component::empty::EmptyTitle::new().child(
                                    if self.domain_issues.is_empty() {
                                        "No Jira issues loaded yet"
                                    } else {
                                        "No matching issues"
                                    },
                                ))
                                .description(
                                    gpui_kit::component::empty::EmptyDescription::new().child(
                                        if self.domain_issues.is_empty() {
                                            "Refresh to check your assigned or watched view."
                                        } else {
                                            "Try changing the search or status filters."
                                        },
                                    ),
                                ),
                        ),
                    ),
            );
        } else {
            let remote_count = usize::from(remote_issue.is_some());
            let remote_issue_for_rows = remote_issue.clone();
            let ordered_keys = ordered_issues
                .iter()
                .map(|issue| issue.key.clone())
                .collect::<Vec<_>>();
            let mut heights = Vec::with_capacity(ordered_issues.len() + remote_count);
            if let Some(issue) = remote_issue.as_ref() {
                let key = issue_table_measure_key(issue, layout);
                heights.push(gpui_kit::size(
                    gpui_kit::px(0.),
                    cached_height(&self.issues_row_measurements, &key, 36.),
                ));
            }
            heights.extend(ordered_issues.iter().map(|issue| {
                let key = issue_table_measure_key(issue, layout);
                gpui_kit::size(
                    gpui_kit::px(0.),
                    cached_height(&self.issues_row_measurements, &key, 36.),
                )
            }));
            let heights = Rc::new(heights);
            body = body.child(
                gpui_kit::component::v_virtual_list(
                    cx.entity(),
                    "issue-table-virtual",
                    heights,
                    move |this, range, _, cx| {
                        range
                            .map(|index| {
                                if let (0, Some(issue)) = (index, remote_issue_for_rows.as_ref()) {
                                    return measured_row(
                                        issue_table_measure_key(issue, layout),
                                        this.issues_row_measurements.clone(),
                                        cx.entity().downgrade(),
                                        this.issue_table_row(issue, layout, cx),
                                    );
                                }
                                let issue = this
                                    .issues
                                    .iter()
                                    .find(|issue| issue.key == ordered_keys[index - remote_count])
                                    .expect("ordered issue remains in filtered list");
                                measured_row(
                                    issue_table_measure_key(issue, layout),
                                    this.issues_row_measurements.clone(),
                                    cx.entity().downgrade(),
                                    this.issue_table_row(issue, layout, cx),
                                )
                            })
                            .collect::<Vec<_>>()
                    },
                )
                .track_scroll(&self.issues_scroll_handle),
            );
        }

        let table_header = h_flex()
            .id("issues-table-header")
            .accessibility_id("issue-list-summary")
            .debug_selector(|| "issue-list-summary".to_owned())
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label(issue_count_label(
                self.issues.len(),
                self.domain_issues.len(),
                has_active_filters,
            ))
            .min_w_0()
            .h(px(28.))
            .mx_2()
            .px_3()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_xs()
            .font_semibold()
            .text_color(cx.theme().muted_foreground)
            .child(self.issue_table_header_cell("issues-column-key", "Key", 108.))
            .child(self.issue_table_header_flex("issues-column-summary", "Summary"))
            .child(self.issue_table_header_cell("issues-column-status", "Status", 96.))
            .child(self.issue_table_header_cell("issues-column-assignee", "Assignee", 124.))
            .child(
                h_flex()
                    .id("issues-column-updated")
                    .accessibility_id("issues-column-updated")
                    .role(gpui_kit::accesskit::Role::Label)
                    .aria_label("Updated, descending")
                    .w(px(122.))
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .child("Updated")
                    .child(Icon::new(IconName::ArrowDown).size_3()),
            );

        let toolbar = h_flex()
            .id("issues-toolbar")
            .accessibility_id("issues-toolbar")
            .debug_selector(|| "issues-toolbar".to_owned())
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label("Issues search and status filters")
            .min_w_0()
            .h(px(48.))
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("issues-title")
                    .accessibility_id("issues-title")
                    .role(gpui_kit::accesskit::Role::Heading)
                    .aria_label("Issues")
                    .min_w(px(64.))
                    .flex_1()
                    .text_lg()
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .child("Issues"),
            )
            .when_some(self.search_input.clone(), |this, input| {
                this.child(
                    div()
                        .debug_selector(|| "issue-search".to_owned())
                        .w(px(if layout.is_rail() { 190. } else { 320. }))
                        .min_w(px(120.))
                        .flex_shrink_1()
                        .child(
                            Input::new(&input)
                                .cleanable(true)
                                .prefix(Icon::new(IconName::Search))
                                .accessibility_id("issue-search")
                                .aria_label("Search issue key or summary")
                                .w_full()
                                .min_w_0()
                                .bg(control_surface),
                        ),
                )
            })
            .when(lookup_enabled || lookup_loading, |this| {
                this.child(
                    Button::new("search-jira")
                        .compact()
                        .debug_selector(|| "issue-search-submit".to_owned())
                        .accessibility_id("issue-search-submit")
                        .label(if lookup_loading {
                            "Searching…"
                        } else {
                            "Find key"
                        })
                        .loading(lookup_loading)
                        .disabled(lookup_loading || !lookup_enabled)
                        .on_click(cx.listener(|this, _, _, cx| this.search_jira(cx))),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Filter"),
            )
            .child(
                h_flex()
                    .w(px(184.))
                    .flex_shrink_0()
                    .child(self.status_filter_dropdown()),
            )
            .when(has_active_filters, |this| {
                this.child(
                    Button::new("clear-issue-filters")
                        .compact()
                        .ghost()
                        .flex_shrink_0()
                        .debug_selector(|| "issue-filters-clear".to_owned())
                        .accessibility_id("issue-filters-clear")
                        .label("Clear")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_issue_filters(window, cx);
                        })),
                )
            });

        let table_content = v_flex()
            .w_full()
            .min_w(px(760.))
            .h_full()
            .child(table_header)
            .child(body);
        let issue_table = v_flex()
            .id("issues-table")
            .accessibility_id("issues-table")
            .debug_selector(|| "issues-table".to_owned())
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label("Jira issues table")
            .size_full()
            .min_w_0()
            .when(dark_surface, |this| this.bg(gpui_kit::rgb(0x0d1316)))
            .child(
                v_flex()
                    .size_full()
                    .min_w_0()
                    .child(table_content)
                    .overflow_x_scrollbar(),
            );

        let content = if self.detail_open {
            let (list_min, list_max) = layout.issue_list_range();
            let detail = v_flex()
                .size_full()
                .min_w_0()
                .child(
                    h_flex()
                        .h(px(48.))
                        .px_3()
                        .flex_shrink_0()
                        .items_center()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(
                            Button::new("issue-detail-back")
                                .compact()
                                .ghost()
                                .accessibility_id("issue-detail-back")
                                .debug_selector(|| "issue-detail-back".to_owned())
                                .label("Back to issues")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.detail_open = false;
                                    cx.notify();
                                })),
                        ),
                )
                .child(self.issue_detail(layout, cx));
            h_resizable(layout.resizable_id())
                .child(
                    resizable_panel()
                        .size(px(layout.issue_list_width()))
                        .size_range(px(list_min)..px(list_max))
                        .flex_none()
                        .child(issue_table),
                )
                .child(
                    resizable_panel()
                        .size_range(px(layout.detail_min_width())..px(4_096.))
                        .child(detail),
                )
                .into_any_element()
        } else {
            issue_table.into_any_element()
        };

        v_flex()
            .size_full()
            .min_w_0()
            .child(toolbar)
            .child(v_flex().min_h_0().flex_1().child(content))
            .into_any_element()
    }

    fn issue_table_header_cell(
        &self,
        id: &'static str,
        label: &'static str,
        width: f32,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .accessibility_id(id)
            .debug_selector(move || id.to_owned())
            .role(gpui_kit::accesskit::Role::Label)
            .aria_label(label)
            .w(px(width))
            .flex_shrink_0()
            .child(label)
            .into_any_element()
    }

    fn issue_table_header_flex(&self, id: &'static str, label: &'static str) -> AnyElement {
        h_flex()
            .id(id)
            .accessibility_id(id)
            .debug_selector(move || id.to_owned())
            .role(gpui_kit::accesskit::Role::Label)
            .aria_label(label)
            .min_w_0()
            .flex_1()
            .child(label)
            .into_any_element()
    }

    fn issue_table_row(
        &self,
        issue: &IssueViewModel,
        _layout: LayoutMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_issue.as_ref() == Some(&issue.id)
            || matches!(&self.remote_lookup, RemoteLookupState::Loaded { issue: remote, .. } if remote.id == issue.id);
        let issue_id = issue.id.clone();
        let keyboard_issue_id = issue.id.clone();
        let is_remote_result = matches!(&self.remote_lookup, RemoteLookupState::Loaded { issue: remote, .. } if remote.id == issue.id);
        let is_keyboard_remote_result = is_remote_result;
        let key = issue.key.clone();
        let accessible_label = issue_row_accessible_label(
            &issue.key,
            &issue.issue_type,
            &issue.summary,
            &issue.priority,
        );
        let type_semantics = issue_type_semantics(&issue.issue_type);
        let type_color = self.issue_type_color(type_semantics.tone, cx);
        let dark_surface = cx.theme().background.l < 0.5;
        let selected_fill: gpui_kit::Hsla = if dark_surface {
            gpui_kit::rgb(0x142f53).into()
        } else {
            cx.theme().blue.opacity(0.16)
        };
        let status_is_done = issue.status_category.trim().eq_ignore_ascii_case("done");
        let status_is_active = issue.status.trim().eq_ignore_ascii_case("in progress");
        let (pill_color, pill_text) = if status_is_done {
            (cx.theme().green.opacity(0.16), cx.theme().green)
        } else if status_is_active {
            (cx.theme().blue.opacity(0.18), cx.theme().blue)
        } else {
            (cx.theme().muted, cx.theme().foreground)
        };
        let updated = issue_short_date(&issue.updated).to_owned();
        let cell_id = |column: &str| format!("issue-cell-{column}-{key}");
        let status_cell_id = cell_id("status");

        h_flex()
            .id(format!("issue-row-{}", issue.id))
            .debug_selector({
                let issue_id = issue.id.clone();
                move || format!("issue-row-{issue_id}")
            })
            .accessibility_id(format!("issue-row-{}", issue.key))
            .role(gpui_kit::accesskit::Role::ListBoxOption)
            .aria_label(accessible_label)
            .aria_selected(selected)
            .tab_index(0)
            .min_w_0()
            .w_full()
            .h(px(36.))
            .px_3()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(selected, |this| {
                this.bg(selected_fill).rounded(cx.theme().radius)
            })
            .when(!selected, |this| {
                this.hover(|style| style.bg(cx.theme().list_hover))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !is_remote_result {
                    this.clear_remote_lookup();
                    this.select_issue(issue_id.clone(), cx, false);
                }
                this.detail_open = true;
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, event, window, cx| {
                if is_activation_key(event) {
                    window.prevent_default();
                    if !is_keyboard_remote_result {
                        this.clear_remote_lookup();
                        this.select_issue(keyboard_issue_id.clone(), cx, false);
                    }
                    this.detail_open = true;
                    cx.notify();
                }
            }))
            .focus_visible(|style| style.border_1().border_color(cx.theme().ring))
            .child(
                h_flex()
                    .id(cell_id("key"))
                    .accessibility_id(cell_id("key"))
                    .role(gpui_kit::accesskit::Role::Label)
                    .aria_label(format!("Key: {}", issue.key))
                    .w(px(108.))
                    .flex_shrink_0()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(type_semantics.icon)
                            .size_4()
                            .flex_shrink_0()
                            .text_color(type_color),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(cx.theme().foreground)
                            .child(issue.key.clone()),
                    ),
            )
            .child(
                div()
                    .id(cell_id("summary"))
                    .accessibility_id(cell_id("summary"))
                    .role(gpui_kit::accesskit::Role::Label)
                    .aria_label(format!("Summary: {}", issue.summary))
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().foreground)
                    .child(issue.summary.clone()),
            )
            .child(
                div()
                    .id(status_cell_id.clone())
                    .debug_selector({
                        let status_cell_id = status_cell_id.clone();
                        move || status_cell_id.clone()
                    })
                    .accessibility_id(status_cell_id)
                    .role(gpui_kit::accesskit::Role::Label)
                    .aria_label(format!("Status: {}", issue.status))
                    .w(px(96.))
                    .flex_shrink_0()
                    .child(
                        h_flex().min_w_0().child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded_full()
                                .bg(pill_color)
                                .text_xs()
                                .text_color(pill_text)
                                .truncate()
                                .child(issue.status.clone()),
                        ),
                    ),
            )
            .child(
                div()
                    .id(cell_id("assignee"))
                    .accessibility_id(cell_id("assignee"))
                    .role(gpui_kit::accesskit::Role::Label)
                    .aria_label(format!("Assignee: {}", issue.assignee))
                    .w(px(124.))
                    .flex_shrink_0()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(cx.theme().foreground)
                    .child(issue.assignee.clone()),
            )
            .child(
                div()
                    .id(cell_id("updated"))
                    .accessibility_id(cell_id("updated"))
                    .role(gpui_kit::accesskit::Role::Label)
                    .aria_label(format!("Updated: {updated}"))
                    .w(px(122.))
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(updated),
            )
            .into_any_element()
    }

    fn status_filter_dropdown(&self) -> impl IntoElement {
        let state = self
            .status_combobox
            .as_ref()
            .expect("status combobox initialized before issue rendering");
        Combobox::new(state)
            .w_full()
            .cleanable(true)
            .footer(|_, cx| {
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Select one or more statuses"),
                    )
                    .child(
                        Button::new("status-filter-done")
                            .secondary()
                            .outline()
                            .compact()
                            .label("Done")
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(Cancel), cx);
                            }),
                    )
            })
            .render_trigger(|trigger, _, _| {
                let selection = IssueStatusSelection::from_values(
                    trigger.selection().iter().map(|(_, item)| *item.value()),
                );
                h_flex()
                    .id("issue-status-filter")
                    .accessibility_id("issue-status-filter")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(format!(
                        "Filter status: {}",
                        status_filter_trigger_label(selection)
                    ))
                    .min_w_0()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(status_filter_trigger_label(selection)),
                    )
                    .child(Icon::new(IconName::ChevronDown).size_3().flex_shrink_0())
            })
    }

    pub(super) fn remote_lookup_view(&self) -> Option<IssueViewModel> {
        match &self.remote_lookup {
            RemoteLookupState::Loaded { issue, .. } => {
                Some(IssueViewModel::from_domain(issue, &self.users))
            }
            RemoteLookupState::Idle
            | RemoteLookupState::Loading { .. }
            | RemoteLookupState::Error { .. } => None,
        }
    }

    pub(super) fn selected_issue_view(&self) -> Option<IssueViewModel> {
        selected_issue_view_from_sources(
            self.selected_issue.as_ref(),
            &self.issues,
            &self.domain_issues,
            &self.team_issues,
            self.selected_issue_core.as_ref(),
            &self.users,
        )
    }

    pub(super) fn comment_target_issue(&self) -> Option<&Issue> {
        match &self.remote_lookup {
            RemoteLookupState::Loaded { issue, .. } => Some(issue),
            RemoteLookupState::Idle
            | RemoteLookupState::Loading { .. }
            | RemoteLookupState::Error { .. } => self.selected_issue.as_ref().and_then(|id| {
                selected_issue_from_sources(
                    Some(id),
                    &self.domain_issues,
                    &self.team_issues,
                    self.selected_issue_core.as_ref(),
                )
            }),
        }
    }

    pub(super) fn issue_row(
        &self,
        issue: &IssueViewModel,
        layout: LayoutMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.issue_row_with_label(issue, "", layout, cx)
    }

    fn issue_row_with_label(
        &self,
        issue: &IssueViewModel,
        label: &str,
        _layout: LayoutMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_issue.as_ref() == Some(&issue.id)
            || matches!(
                    &self.remote_lookup,
                    RemoteLookupState::Loaded { issue: remote, .. } if remote.id == issue.id
            );
        let issue_id = issue.id.clone();
        let keyboard_issue_id = issue.id.clone();
        let debug_issue_id = issue.id.clone();
        let accessibility_issue_id = format!("issue-row-{}", issue.key);
        let is_remote_result = !label.is_empty();
        let accessible_label = issue_row_accessible_label(
            &issue.key,
            &issue.issue_type,
            &issue.summary,
            &issue.priority,
        );
        div()
            .id(format!("issue-row-{}", issue.id))
            .debug_selector(move || format!("issue-row-{debug_issue_id}"))
            .accessibility_id(accessibility_issue_id)
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(accessible_label)
            .aria_selected(selected)
            .tab_index(0)
            .px_4()
            .py_3()
            .items_start()
            .min_w_0()
            .w_full()
            .relative()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(selected, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_2()
                        .bottom_2()
                        .left_0()
                        .w(px(3.))
                        .rounded_full()
                        .bg(cx.theme().list_active_border),
                )
            })
            .when(!selected, |this| {
                this.hover(|style| style.bg(cx.theme().list_hover))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !is_remote_result {
                    this.clear_remote_lookup();
                    this.select_issue(issue_id.clone(), cx, false);
                }
                this.detail_open = true;
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, event, window, cx| {
                if is_activation_key(event) {
                    window.prevent_default();
                    if !is_remote_result {
                        this.clear_remote_lookup();
                        this.select_issue(keyboard_issue_id.clone(), cx, false);
                    }
                    this.detail_open = true;
                    cx.notify();
                }
            }))
            // Keep pointer selection quiet; reserve the full-row ring for keyboard focus.
            .focus_visible(|style| style.border_1().border_color(cx.theme().ring))
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .text_base()
                    .text_color(cx.theme().foreground)
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_2()
                            .child(self.issue_key_label(issue.key.clone(), cx))
                            .child(self.issue_type_label_with_icon(
                                issue.issue_type.clone(),
                                issue.key.clone(),
                                cx,
                            )),
                    )
                    .when(!label.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().link)
                                .child(label.to_owned()),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .w_full()
                            .whitespace_normal()
                            .line_clamp(2)
                            .text_sm()
                            .font_semibold()
                            .child(issue.summary.clone()),
                    )
                    .child(
                        h_flex()
                            .min_w_0()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                div()
                                    .id(format!("issue-status-{}", issue.key))
                                    .accessibility_id(format!("issue-status-{}", issue.key))
                                    .role(gpui_kit::accesskit::Role::TextRun)
                                    .aria_label(format!("Status: {}", issue.status))
                                    .flex_shrink_0()
                                    .child(issue.status.clone()),
                            )
                            .child(div().flex_shrink_0().child(issue.assignee.clone()))
                            .child(div().flex_shrink_0().child(self.priority_badge(
                                issue.priority.clone(),
                                format!("priority-badge-list-{}", issue.key),
                                cx,
                            )))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .child(issue_short_date(&issue.updated).to_owned()),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{issue_row_accessible_label, issue_short_date, issue_type_color_for_theme};
    use crate::semantic_icons::IssueTypeTone;

    #[test]
    fn issue_type_tones_resolve_to_theme_colors() {
        let theme = gpui_kit::component::Theme::default();
        assert_eq!(
            issue_type_color_for_theme(IssueTypeTone::Red, &theme),
            theme.red
        );
        assert_eq!(
            issue_type_color_for_theme(IssueTypeTone::Green, &theme),
            theme.green
        );
        assert_eq!(
            issue_type_color_for_theme(IssueTypeTone::Blue, &theme),
            theme.blue
        );
        assert_eq!(
            issue_type_color_for_theme(IssueTypeTone::Purple, &theme),
            theme.magenta
        );
        assert_eq!(
            issue_type_color_for_theme(IssueTypeTone::Neutral, &theme),
            theme.muted_foreground
        );
    }

    #[test]
    fn issue_row_accessible_label_retains_identity_and_priority() {
        assert_eq!(
            issue_row_accessible_label("DESK-179", "Task", "Improve caching", "Highest"),
            "Open DESK-179 (Task): Improve caching · Priority: Highest"
        );
    }

    #[test]
    fn issue_row_uses_an_honest_short_date_when_time_is_available() {
        assert_eq!(issue_short_date("Sep 23, 2026 · 14:05 UTC"), "Sep 23, 2026");
        assert_eq!(issue_short_date("Updated recently"), "Updated recently");
    }
}
