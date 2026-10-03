use super::*;
use crate::rich_text_view::safe_browser_url;
use gpui_kit::component::{
    Sizable as _, Size,
    accordion::Accordion,
    alert::Alert,
    attachment::{
        Attachment, AttachmentActions, AttachmentContent, AttachmentDescription, AttachmentTitle,
    },
    button::ButtonCustomVariant,
    description_list::DescriptionList,
    list::List,
    popover::Popover,
    tag::Tag,
    text::TextView,
};
use gpui_kit::rems;
use jira_domain::{RichBlock, RichInline, RichTextDocument};

#[path = "assignee_list.rs"]
pub(super) mod assignee_list;

fn detail_metadata_value(value: String, selector: &'static str) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .accessibility_id(selector)
        .role(gpui_kit::accesskit::Role::Label)
        .aria_label(value.clone())
        .min_w_0()
        .text_sm()
        .child(value)
        .into_any_element()
}

pub(super) fn normalized_lookup_query(query: &str) -> String {
    crate::presentation::normalized_issue_key(query)
        .map(|key| key.to_string())
        .unwrap_or_else(|| query.trim().to_owned())
}

fn issue_detail_key_accessibility_id(key: &str) -> String {
    format!("issue-detail-key-{key}")
}

const MAX_DESCRIPTION_ACCESSIBLE_VALUE_BYTES: usize = 512;
const MAX_MARKDOWN_DESCRIPTION_BYTES: usize = 64 * 1024;
const MAX_MARKDOWN_DESCRIPTION_BLOCKS: usize = 256;

fn bounded_description_accessible_value(description: &str) -> String {
    let description = description.trim();
    let description = if description.is_empty() {
        "No description supplied."
    } else {
        description
    };
    if description.len() <= MAX_DESCRIPTION_ACCESSIBLE_VALUE_BYTES {
        return description.to_owned();
    }

    let ellipsis = '…';
    let mut end = MAX_DESCRIPTION_ACCESSIBLE_VALUE_BYTES.saturating_sub(ellipsis.len_utf8());
    while end > 0 && !description.is_char_boundary(end) {
        end -= 1;
    }
    let mut bounded = description[..end].to_owned();
    bounded.push(ellipsis);
    bounded
}

/// Returns a Markdown source only for the legacy Jira shape that stores a complete
/// Markdown document as text inside otherwise structureless ADF paragraphs.
///
/// Canonical ADF remains owned by the rich renderer: any non-text inline, mark,
/// media candidate, truncation, or non-paragraph block keeps this path disabled.
/// The syntax check requires an unmistakable block-level construct so ordinary
/// prose containing a hash or backtick is never reinterpreted as Markdown.
fn markdown_description_source(document: &RichTextDocument) -> Option<String> {
    if document.truncated
        || !document.fallback_images.is_empty()
        || document.blocks.is_empty()
        || document.blocks.len() > MAX_MARKDOWN_DESCRIPTION_BLOCKS
    {
        return None;
    }

    let mut source = String::new();
    for (index, block) in document.blocks.iter().enumerate() {
        let RichBlock::Paragraph(inlines) = block else {
            return None;
        };
        if index > 0 {
            source.push_str("\n\n");
        }
        for inline in inlines {
            match inline {
                RichInline::Text { text, marks } if marks.is_empty() => source.push_str(text),
                RichInline::HardBreak => source.push('\n'),
                _ => return None,
            }
            if source.len() > MAX_MARKDOWN_DESCRIPTION_BYTES {
                return None;
            }
        }
    }

    let source = source.trim().to_owned();
    if source.is_empty()
        || contains_markdown_image_syntax(&source)
        || !contains_strong_markdown_syntax(&source)
    {
        return None;
    }
    Some(source)
}

fn contains_markdown_image_syntax(source: &str) -> bool {
    source.contains("![") || source.to_ascii_lowercase().contains("<img")
}

fn contains_strong_markdown_syntax(source: &str) -> bool {
    for line in source.lines() {
        let trimmed = line.trim_start();
        let heading = trimmed
            .strip_prefix('#')
            .map(|rest| rest.trim_start_matches('#'))
            .is_some_and(|rest| rest.starts_with(' '));
        let list = ["- ", "* ", "+ "]
            .iter()
            .any(|marker| trimmed.starts_with(marker))
            || trimmed.split_once(". ").is_some_and(|(prefix, _)| {
                !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_digit())
            });
        let quote = trimmed.starts_with("> ");
        let rule = matches!(trimmed, "---" | "***" | "___");
        let fenced = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        if heading || list || quote || rule || fenced {
            return true;
        }
    }
    false
}

fn markdown_accessible_text(source: &str) -> String {
    let visible = source
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            let without_heading = trimmed
                .strip_prefix('#')
                .map(|rest| rest.trim_start_matches('#'))
                .filter(|rest| rest.starts_with(' '))
                .map(str::trim_start)
                .unwrap_or(trimmed);
            without_heading.replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n");
    bounded_description_accessible_value(&visible)
}

impl Dashboard {
    fn rich_text_palette(&self, cx: &mut Context<Self>) -> RichTextPalette {
        RichTextPalette {
            foreground: cx.theme().foreground,
            muted: cx.theme().muted_foreground,
            border: cx.theme().border,
            code_surface: cx.theme().muted.opacity(0.18),
            link: cx.theme().link,
            info: cx.theme().link,
            warning: cx.theme().warning,
            success: cx.theme().success,
            danger: cx.theme().danger,
        }
    }

    fn active_image_states(&self) -> &RichImageRenderStates {
        if matches!(self.remote_lookup, RemoteLookupState::Loaded { .. }) {
            &self.remote_image_states
        } else {
            &self.selected_image_states
        }
    }

    fn selected_issue_detail_view(&self) -> Option<IssueViewModel> {
        self.selected_issue_with_cached_detail(self.selected_issue.as_ref())
            .and_then(|issue| {
                crate::presentation::issue_views_for_filter_with_offset(
                    std::slice::from_ref(issue),
                    &self.users,
                    IssueStatusFilter::All,
                    "",
                    self.timestamp_offset,
                )
                .into_iter()
                .next()
            })
            .or_else(|| self.selected_issue_view())
    }

    #[cfg(feature = "ui-lab")]
    pub(crate) fn prepare_issue_detail_for_ui_lab(&mut self) {
        self.mobile_detail_open = true;
        self.issue_details_open = false;
        self.issue_overflow_open = false;
        self.comment_options_open = false;
        self.issue_comments_open = true;
        if let Some(issue) = self.selected_issue.as_ref().and_then(|selected| {
            self.domain_issues
                .iter()
                .find(|issue| &issue.id == selected)
        }) {
            self.detail_state = DetailState::Loaded(detail_view_from_issue(issue));
        }
    }

    fn issue_detail_status_surface(
        &self,
        detail_state: &DetailState,
        layout: LayoutMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status_surface = match detail_state {
            DetailState::RemoteLoading { query } => v_flex()
                .id("issue-detail-remote-loading")
                .role(gpui_kit::accesskit::Role::Status)
                .aria_label(format!(
                    "Jira lookup in progress for {}",
                    normalized_lookup_query(query)
                ))
                .gap_2()
                .child(div().text_base().font_semibold().child("Jira lookup"))
                .child(
                    h_flex().gap_2().child(Spinner::new()).child(
                        div()
                            .min_w_0()
                            .whitespace_normal()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "Looking up {}…",
                                normalized_lookup_query(query)
                            )),
                    ),
                ),
            DetailState::RemoteError { query, copy } => v_flex()
                .id("issue-detail-remote-error")
                .debug_selector(|| "issue-detail-remote-error".to_owned())
                .accessibility_id("issue-detail-remote-error")
                .role(gpui_kit::accesskit::Role::Group)
                .aria_label(format!(
                    "Jira lookup failed for {}: {}",
                    normalized_lookup_query(query),
                    copy.message()
                ))
                .child(
                    Alert::error("issue-detail-remote-error", copy.message().to_owned()).title(
                        format!("Jira lookup failed for {}", normalized_lookup_query(query)),
                    ),
                ),
            DetailState::Error { copy, .. } => v_flex()
                .id("issue-detail-error-surface")
                .debug_selector(|| "issue-detail-error-surface".to_owned())
                .accessibility_id("issue-detail-error-surface")
                .role(gpui_kit::accesskit::Role::Group)
                .aria_label(format!("Unable to load issue details: {}", copy.message()))
                .child(
                    Alert::error("issue-detail-error-surface", copy.message().to_owned())
                        .title("Unable to load issue details"),
                ),
            DetailState::Loading { .. } => v_flex()
                .id("issue-detail-loading-surface")
                .role(gpui_kit::accesskit::Role::Status)
                .aria_label("Loading issue details")
                .gap_2()
                .child(div().text_base().font_semibold().child("Loading issue details"))
                .child(h_flex().gap_2().child(Spinner::new())),
            DetailState::Empty | DetailState::Loaded(_) | DetailState::Refreshing { .. } => v_flex()
                .id("issue-detail-empty-surface")
                .gap_2()
                .child(div().text_base().font_semibold().child("Select an issue"))
                .child(
                    div()
                        .min_w_0()
                        .whitespace_normal()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Choose a Jira issue to view its description, fields, comments, and attachments."),
                ),
        };
        v_flex()
            .id("issue-detail")
            .debug_selector(|| "issue-detail".to_owned())
            .accessibility_id("issue-detail")
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label("Issue detail")
            .w_full()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .p(rems(layout.detail_padding() / 16.0))
            .child(
                status_surface
                    .debug_selector(|| "issue-detail-status".to_owned())
                    .w_full()
                    .max_w_full()
                    .min_w_0(),
            )
            .into_any_element()
    }

    fn issue_detail_content(&self) -> (Option<IssueViewModel>, DetailState) {
        let issue = match &self.remote_lookup {
            RemoteLookupState::Loaded { .. } => self.remote_lookup_view(),
            RemoteLookupState::Loading { .. } | RemoteLookupState::Error { .. } => None,
            RemoteLookupState::Idle => self.selected_issue_detail_view(),
        };
        let detail_state = match &self.remote_lookup {
            RemoteLookupState::Loaded { detail, .. } => DetailState::Loaded(detail.clone()),
            RemoteLookupState::Loading { query } => DetailState::RemoteLoading {
                query: query.clone(),
            },
            RemoteLookupState::Error { query, copy } => DetailState::RemoteError {
                query: query.clone(),
                copy: *copy,
            },
            RemoteLookupState::Idle => self.detail_state.clone(),
        };
        (issue, detail_state)
    }

    pub(super) fn issue_detail(&self, layout: LayoutMode, cx: &mut Context<Self>) -> AnyElement {
        let (issue, detail_state) = self.issue_detail_content();
        let Some(issue) = issue else {
            return self.issue_detail_status_surface(&detail_state, layout, cx);
        };
        self.render_issue_overview_content(issue, detail_state, layout, false, cx)
    }

    /// Render the shared issue overview used by issue details and read-only inbox previews.
    /// Read-only previews expose navigation controls that lead to the full Issues view while
    /// keeping Jira writes behind that view's explicit confirmation flows.
    pub(super) fn render_issue_overview(
        &self,
        issue: &IssueViewModel,
        detail: Option<&IssueDetailViewModel>,
        layout: LayoutMode,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail_state = detail
            .cloned()
            .map(DetailState::Loaded)
            .unwrap_or(DetailState::Empty);
        self.render_issue_overview_content(issue.clone(), detail_state, layout, readonly, cx)
    }

    fn render_issue_overview_content(
        &self,
        issue: IssueViewModel,
        detail_state: DetailState,
        layout: LayoutMode,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = issue.key.clone();
        let priority_badge_accessibility_id = format!("priority-badge-detail-{key}");
        let detail_key_accessibility_id = issue_detail_key_accessibility_id(&key);
        let detail_key_label = format!("Selected Jira issue {key}");
        let summary = issue.summary.clone();
        let header_status = issue.status.clone();
        let priority = issue.priority.clone();
        let description = match &detail_state {
            DetailState::Loaded(detail) | DetailState::Refreshing { detail, .. } => {
                detail.description.clone()
            }
            _ => issue.description.clone(),
        };
        let rich_description = match &detail_state {
            DetailState::Loaded(detail) | DetailState::Refreshing { detail, .. } => {
                detail.rich_description.clone()
            }
            _ => issue.rich_description.clone(),
        };
        let markdown_source = rich_description
            .as_ref()
            .and_then(markdown_description_source);
        let description_accessible_value = markdown_source
            .as_deref()
            .map(markdown_accessible_text)
            .unwrap_or_else(|| bounded_description_accessible_value(&description));
        let detail_issue_id = match &self.remote_lookup {
            RemoteLookupState::Loaded { issue, .. } => Some(issue.id.clone()),
            _ if matches!(
                &detail_state,
                DetailState::Loaded(_) | DetailState::Refreshing { .. }
            ) =>
            {
                self.selected_issue.clone()
            }
            _ => None,
        };
        let empty_image_states = RichImageRenderStates::default();
        let image_states = if detail_issue_id.as_ref() == Some(&issue.id) {
            self.active_image_states()
        } else {
            &empty_image_states
        };
        let inline_attachment_action =
            (!readonly)
                .then_some(detail_issue_id)
                .flatten()
                .map(|expected_issue_id| {
                    let dashboard = cx.entity().downgrade();
                    RichAttachmentCardAction::new(move |attachment_id, window, app| {
                        if let Some(dashboard) = dashboard.upgrade() {
                            let expected_issue_id = expected_issue_id.clone();
                            dashboard.update(app, |this, cx| {
                                this.download_inline_attachment(
                                    &expected_issue_id,
                                    attachment_id,
                                    window,
                                    cx,
                                );
                            });
                        }
                    })
                });
        let description_content = if let Some(markdown_source) = markdown_source {
            div()
                .id("issue-description-markdown")
                .accessibility_id("issue-description-markdown")
                .role(gpui_kit::accesskit::Role::Group)
                .aria_label("Markdown description")
                .min_w_0()
                .text_sm()
                .child(
                    TextView::markdown("issue-description-markdown-text", markdown_source)
                        .on_link_click(|url, _, _, cx| {
                            if safe_browser_url(url) {
                                cx.open_url(url);
                            }
                        }),
                )
                .into_any_element()
        } else {
            rich_description
                .as_ref()
                .map(|document| {
                    render_rich_text_with_actions(
                        document,
                        self.rich_text_palette(cx),
                        image_states,
                        0,
                        ImageSource::ResolvedAdf,
                        inline_attachment_action.clone(),
                    )
                })
                .unwrap_or_else(|| div().text_sm().child(description).into_any_element())
        };
        let assignee = issue.assignee.clone();
        let header_assignee = assignee.clone();
        let reporter = issue.reporter.clone();
        let status_category = issue.status_category.clone();
        let parent = issue
            .parent
            .as_ref()
            .map(|parent| {
                parent.summary.as_ref().map_or_else(
                    || parent.key.to_string(),
                    |summary| format!("{} · {summary}", parent.key),
                )
            })
            .unwrap_or_else(|| "None".to_owned());
        let linked_issues = issue.linked_issues.clone();
        let updated = issue.updated.clone();
        let header_updated = updated.clone();
        let created = issue.created.clone();
        let due_date = issue.due_date.clone();
        let labels = issue.labels.clone();
        let details_open = self.issue_details_open;
        let dark_surface = cx.theme().background.l < 0.5;
        let issue_edit_controls_visible = !readonly
            && self.selected_issue.as_ref() == Some(&issue.id)
            && !matches!(self.issue_edit_flow.state(), IssueEditState::Idle)
            && self.workspace.is_some();
        let dashboard_for_details_a11y = cx.entity().downgrade();
        let content = v_flex()
            .id("issue-detail")
            .debug_selector(|| "issue-detail".to_owned())
            .accessibility_id("issue-detail")
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label(format!("Issue detail for {}", issue.key))
            .p(rems(layout.detail_padding() / 16.0))
            .gap(rems(if layout.is_mobile() { 1. } else { 1.25 }))
            .when(dark_surface, |this| this.bg(gpui_kit::rgb(0x0d1316)))
            .child(
                v_flex()
                    .debug_selector(|| "issue-detail-header".to_owned())
                    .min_w_0()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .id("issue-detail-breadcrumbs")
                                    .debug_selector(|| "issue-detail-breadcrumbs".to_owned())
                                    .accessibility_id("issue-detail-breadcrumbs")
                                    .role(gpui_kit::accesskit::Role::List)
                                    .min_w_0()
                                    .gap_2()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(
                                        h_flex().min_w_0().child(
                                            div()
                                                .id(detail_key_accessibility_id.clone())
                                                .debug_selector(|| "issue-detail-key".to_owned())
                                                .accessibility_id(detail_key_accessibility_id)
                                                .role(gpui_kit::accesskit::Role::Label)
                                                .aria_label(detail_key_label)
                                                .min_w_0()
                                                .child(div().min_w_0().truncate().child(key)),
                                        ),
                                    )
                                    .child(div().text_xs().child("/"))
                                    .child(self.issue_status_pill(&header_status, cx)),
                            )
                            .child(self.render_issue_header_actions(&issue, readonly, cx)),
                    )
                    .child(
                        div()
                            .id("issue-detail-summary")
                            .debug_selector(|| "issue-detail-summary".to_owned())
                            .accessibility_id("issue-detail-summary")
                            .role(gpui_kit::accesskit::Role::Heading)
                            .aria_label(summary.clone())
                            .min_w_0()
                            .line_clamp(if layout.is_mobile() { 3 } else { 4 })
                            .text_xl()
                            .font_semibold()
                            .child(summary),
                    )
                    .child(
                        h_flex()
                            .debug_selector(|| "issue-detail-metadata-row".to_owned())
                            .flex_wrap()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id("issue-detail-assignee-avatar")
                                            .accessibility_id("issue-detail-assignee-avatar")
                                            .size_5()
                                            .rounded_full()
                                            .bg(cx.theme().secondary)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .font_semibold()
                                            .role(gpui_kit::accesskit::Role::Image)
                                            .aria_label(format!("Assignee: {header_assignee}"))
                                            .child(
                                                header_assignee
                                                    .split_whitespace()
                                                    .filter_map(|part| part.chars().next())
                                                    .take(2)
                                                    .collect::<String>(),
                                            ),
                                    )
                                    .child(div().min_w_0().truncate().child(header_assignee)),
                            )
                            .child(div().text_xs().child("|"))
                            .child(
                                h_flex()
                                    .debug_selector(|| "issue-detail-priority-surface".to_owned())
                                    .h_6()
                                    .min_w_0()
                                    .items_center()
                                    .text_sm()
                                    .child(self.priority_badge_group(
                                        priority,
                                        priority_badge_accessibility_id,
                                        cx,
                                    )),
                            )
                            .child(div().text_xs().child("|"))
                            .child(
                                div()
                                    .id("issue-detail-updated-header")
                                    .debug_selector(|| "issue-detail-updated-header".to_owned())
                                    .accessibility_id("issue-detail-updated-header")
                                    .role(gpui_kit::accesskit::Role::Label)
                                    .aria_label(format!("Updated {header_updated}"))
                                    .min_w_0()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(header_updated),
                            ),
                    )
                    .when(
                        matches!(&self.remote_lookup, RemoteLookupState::Loaded { .. }),
                        |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().link)
                                    .child("Jira lookup result"),
                            )
                        },
                    ),
            )
            .when_some(
                self.render_selected_detail_feedback(&detail_state, cx),
                |this, feedback| this.child(feedback),
            )
            .when(issue_edit_controls_visible, |this| {
                this.child(self.render_issue_edit_controls(Some(&issue), layout, cx))
            })
            .child(
                v_flex()
                    .id("issue-detail-description")
                    .accessibility_id("issue-detail-description")
                    .debug_selector(|| "issue-detail-description".to_owned())
                    .role(gpui_kit::accesskit::Role::Group)
                    .aria_label(format!("Description: {description_accessible_value}"))
                    .aria_value(description_accessible_value)
                    .gap_2()
                    .child(div().text_sm().font_semibold().child("Description"))
                    .child(
                        div()
                            .p_4()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(cx.theme().border)
                            .text_sm()
                            .text_color(cx.theme().foreground)
                            .when(dark_surface, |this| this.bg(gpui_kit::rgb(0x181f25)))
                            .child(description_content),
                    ),
            )
            .when(!linked_issues.is_empty(), |this| {
                this.child(
                    v_flex()
                        .id("issue-detail-linked-issues")
                        .accessibility_id("issue-detail-linked-issues")
                        .role(gpui_kit::accesskit::Role::Group)
                        .aria_label("Linked issues")
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(div().text_sm().font_semibold().child("Linked issues"))
                        .children(linked_issues.iter().enumerate().map(|(index, linked)| {
                            let key = linked.key.clone();
                            let summary = linked
                                .summary
                                .clone()
                                .unwrap_or_else(|| "No summary supplied".to_owned());
                            let status = linked.status.clone();
                            let relationship = linked.relationship.clone();
                            let accessible_label = status.as_ref().map_or_else(
                                || format!("{} {}: {}", relationship, key, summary),
                                |status| {
                                    format!(
                                        "{} {}: {}, status {}",
                                        relationship, key, summary, status
                                    )
                                },
                            );
                            v_flex()
                                .id(("issue-detail-linked-row", index))
                                .debug_selector(move || format!("issue-detail-linked-row-{index}"))
                                .accessibility_id(format!("issue-detail-linked-{index}"))
                                .role(gpui_kit::accesskit::Role::Group)
                                .aria_label(accessible_label.clone())
                                .w_full()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .w_full()
                                        .min_w_0()
                                        .items_center()
                                        .gap_1()
                                        .when(layout.is_mobile(), |this| this.items_start())
                                        .child(
                                            div()
                                                .min_w_0()
                                                .whitespace_normal()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(relationship.clone()),
                                        )
                                        .child(
                                            Button::new(("issue-detail-linked", index))
                                                .compact()
                                                .debug_selector(move || {
                                                    format!("issue-detail-linked-key-{index}")
                                                })
                                                .accessibility_id(format!(
                                                    "issue-detail-linked-key-{index}"
                                                ))
                                                .label(key.to_string())
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.open_related_issue_key(key.clone(), cx);
                                                })),
                                        )
                                        .child(
                                            div()
                                                .debug_selector(move || {
                                                    format!("issue-detail-linked-summary-{index}")
                                                })
                                                .min_w(px(160.))
                                                .when(!layout.is_mobile(), |this| this.flex_1())
                                                .whitespace_normal()
                                                .text_sm()
                                                .child(summary),
                                        )
                                        .when_some(status, |this, status| {
                                            this.child(self.tag(status))
                                        }),
                                )
                                .into_any_element()
                        })),
                )
            })
            .when(readonly, |this| {
                this.child(self.render_issue_action_bar(&issue, layout, true, cx))
            })
            .when(!readonly, |this| {
                this.child(self.render_issue_action_bar(&issue, layout, false, cx))
            })
            .when(!readonly, |this| {
                this.child(
                    v_flex()
                        .id("issue-detail-details")
                        .accessibility_id("issue-detail-details")
                        .debug_selector(|| "issue-detail-details".to_owned())
                        .role(gpui_kit::accesskit::Role::Group)
                        .aria_label("Issue details")
                        .child(
                            Accordion::new("issue-detail-details-accordion")
                                .bordered(true)
                                .with_size(Size::Small)
                                .item(|item| {
                                    let item = item.open(details_open).title(
                                        div()
                                            .id("issue-detail-details-trigger-label")
                                            .debug_selector(|| {
                                                "issue-detail-details-trigger".to_owned()
                                            })
                                            .accessibility_id("issue-detail-details-trigger")
                                            .role(gpui_kit::accesskit::Role::Button)
                                            .aria_label("Details")
                                            .aria_expanded(details_open)
                                            // The Accordion component owns the pointer interaction;
                                            // this non-tab-stop semantic child gives macOS AX clients
                                            // a stable, pressable trigger without replacing it.
                                            .tab_index(-1)
                                            .on_a11y_action(
                                                gpui_kit::AccessibleAction::Click,
                                                move |_, _, cx| {
                                                    if let Some(dashboard) =
                                                        dashboard_for_details_a11y.upgrade()
                                                    {
                                                        dashboard.update(cx, |this, cx| {
                                                            this.issue_details_open =
                                                                !this.issue_details_open;
                                                            cx.notify();
                                                        });
                                                    }
                                                },
                                            )
                                            .child("Details"),
                                    );
                                    if details_open {
                                        item.child(
                                            DescriptionList::horizontal()
                                                .with_size(Size::Small)
                                                .columns(1)
                                                .bordered(false)
                                                .label_width(rems(if layout.is_rail() {
                                                    6.75
                                                } else {
                                                    8.25
                                                }))
                                                .item(
                                                    "Project",
                                                    detail_metadata_value(
                                                        issue.project.clone(),
                                                        "issue-detail-project",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Issue type",
                                                    detail_metadata_value(
                                                        issue.issue_type.clone(),
                                                        "issue-detail-type",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Assignee",
                                                    detail_metadata_value(
                                                        assignee,
                                                        "issue-detail-assignee",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Reporter",
                                                    detail_metadata_value(
                                                        reporter,
                                                        "issue-detail-reporter",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Status category",
                                                    detail_metadata_value(
                                                        status_category,
                                                        "issue-detail-status-category",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Parent",
                                                    detail_metadata_value(
                                                        parent,
                                                        "issue-detail-parent",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Created",
                                                    detail_metadata_value(
                                                        created,
                                                        "issue-detail-created",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Updated",
                                                    detail_metadata_value(
                                                        updated,
                                                        "issue-detail-updated",
                                                    ),
                                                    1,
                                                )
                                                .item(
                                                    "Due date",
                                                    detail_metadata_value(
                                                        due_date,
                                                        "issue-detail-due-date",
                                                    ),
                                                    1,
                                                ),
                                        )
                                    } else {
                                        item
                                    }
                                })
                                .on_toggle_click(cx.listener(
                                    |this, open_indices: &[usize], _, cx| {
                                        this.issue_details_open = open_indices.contains(&0);
                                        cx.notify();
                                    },
                                )),
                        ),
                )
                .when(!labels.is_empty(), |this| {
                    this.child(
                        v_flex()
                            .gap_2()
                            .child(div().text_sm().font_semibold().child("Labels"))
                            .child(h_flex().flex_wrap().min_w_0().gap_2().children(
                                labels.iter().cloned().map(|label| {
                                    let id = format!("issue-detail-label-{label}");
                                    let selector = id.clone();
                                    div()
                                        .id(id.clone())
                                        .debug_selector(move || selector.clone())
                                        .accessibility_id(id)
                                        .role(gpui_kit::accesskit::Role::ListItem)
                                        .aria_label(format!("Label {label}"))
                                        .child(self.tag(label))
                                }),
                            )),
                    )
                })
                .child(self.render_detail_state_for(&detail_state, layout, cx))
            });
        if readonly {
            content.min_w_0().into_any_element()
        } else {
            content
                .flex_1()
                .min_w_0()
                .overflow_y_scrollbar()
                .into_any_element()
        }
    }

    fn render_selected_detail_feedback(
        &self,
        detail_state: &DetailState,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match detail_state {
            DetailState::Loading { .. } => Some(
                h_flex()
                    .id("issue-detail-loading")
                    .debug_selector(|| "issue-detail-loading".to_owned())
                    .role(gpui_kit::accesskit::Role::Status)
                    .aria_label("Loading issue details")
                    .min_w_0()
                    .gap_2()
                    .p_3()
                    .rounded(cx.theme().radius)
                    .border_1()
                    .border_color(cx.theme().link.opacity(0.45))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(Spinner::new())
                    .child(div().min_w_0().child("Loading issue details…"))
                    .into_any_element(),
            ),
            DetailState::Error { copy, .. } => Some(
                v_flex()
                    .id("issue-detail-error")
                    .debug_selector(|| "issue-detail-error".to_owned())
                    .accessibility_id("issue-detail-error")
                    .role(gpui_kit::accesskit::Role::Group)
                    .aria_label(format!("Unable to load issue details: {}", copy.message()))
                    .child(
                        Alert::error("issue-detail-error-alert", copy.message().to_owned())
                            .title("Unable to load issue details"),
                    )
                    .into_any_element(),
            ),
            DetailState::Empty
            | DetailState::RemoteLoading { .. }
            | DetailState::RemoteError { .. }
            | DetailState::Loaded(_)
            | DetailState::Refreshing { .. } => None,
        }
    }

    fn issue_status_pill(&self, status: &str, cx: &mut Context<Self>) -> AnyElement {
        let active = status.trim().eq_ignore_ascii_case("in progress");
        let dark_surface = cx.theme().background.l < 0.5;
        let (background, foreground): (gpui_kit::Hsla, gpui_kit::Hsla) = if active {
            if dark_surface {
                (
                    gpui_kit::rgb(0x142f53).into(),
                    gpui_kit::rgb(0x9cc5ff).into(),
                )
            } else {
                (cx.theme().blue.opacity(0.16), cx.theme().blue)
            }
        } else {
            (cx.theme().secondary, cx.theme().foreground)
        };
        div()
            .id("issue-detail-status-pill")
            .debug_selector(|| "issue-detail-status-pill".to_owned())
            .accessibility_id("issue-detail-status-pill")
            .role(gpui_kit::accesskit::Role::Label)
            .aria_label(format!("Status: {status}"))
            .px_2()
            .py_1()
            .rounded_full()
            .bg(background)
            .text_xs()
            .text_color(foreground)
            .child(status.to_owned())
            .into_any_element()
    }

    fn render_issue_header_actions(
        &self,
        issue: &IssueViewModel,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let issue_id_for_watch = issue.id.clone();
        let selected_watch_state = match self.watch_flow.state() {
            WatchState::Ready {
                issue_id,
                issue_key,
                watching,
            } if issue_id == &issue.id => Some((Some(issue_key.as_str()), Some(*watching), false)),
            WatchState::Confirming {
                issue_id,
                issue_key,
                target_watching,
            } if issue_id == &issue.id => {
                Some((Some(issue_key.as_str()), Some(!*target_watching), true))
            }
            WatchState::Submitting {
                identity,
                target_watching,
            } if identity.issue_id() == &issue.id => {
                Some((Some(identity.issue_key()), Some(!*target_watching), true))
            }
            WatchState::Loading { issue_id, .. } if issue_id == &issue.id => {
                Some((None, None, false))
            }
            WatchState::Error { issue_id, .. } if issue_id == &issue.id => Some((None, None, true)),
            _ => None,
        };
        let watch_label = match selected_watch_state {
            Some((_, Some(true), _)) => "Unwatch",
            Some((_, _, _)) => "Watch",
            None => "Watch",
        };
        let watch_checking = matches!(
            self.watch_flow.state(),
            WatchState::Loading { issue_id, .. } if issue_id == &issue.id
        );
        let watch_submitting = matches!(
            self.watch_flow.state(),
            WatchState::Submitting { identity, .. } if identity.issue_id() == &issue.id
        );
        let watch_pending = watch_checking || watch_submitting;
        let watch_identity_matches = match self.watch_flow.state() {
            WatchState::Idle => true,
            WatchState::Loading { issue_id, .. }
            | WatchState::Ready { issue_id, .. }
            | WatchState::Confirming { issue_id, .. }
            | WatchState::Error { issue_id, .. } => issue_id == &issue.id,
            WatchState::Submitting { identity, .. } => identity.issue_id() == &issue.id,
        };
        let watch_is_available = self.selected_issue.as_ref() == Some(&issue.id)
            && watch_identity_matches
            && !matches!(&self.remote_lookup, RemoteLookupState::Loaded { .. })
            && !self.operation_in_progress
            && (self.workspace.is_some() || self.issue_watch_fixture_ready());
        let watch_confirmation_open = selected_watch_state
            .is_some_and(|(_, _, confirming)| confirming)
            && matches!(
                self.watch_flow.state(),
                WatchState::Confirming { issue_id, .. } | WatchState::Error { issue_id, .. }
                    if issue_id == &issue.id
            );
        let watch_feedback = match self.watch_flow.state() {
            WatchState::Error {
                issue_id,
                message,
                unknown,
            } if issue_id == &issue.id => Some((message.as_str(), *unknown)),
            _ => None,
        };
        let watch_issue_key = selected_watch_state
            .and_then(|(key, _, _)| key)
            .unwrap_or(issue.key.as_str())
            .to_owned();
        h_flex()
            .id("issue-detail-header-actions")
            .debug_selector(|| "issue-detail-header-actions".to_owned())
            .accessibility_id("issue-detail-header-actions")
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label("Issue actions")
            .flex_shrink_0()
            .relative()
            .items_center()
            .gap_2()
            .child(if readonly {
                Button::new("issue-watch-button")
                    .debug_selector(|| "issue-watch-button".to_owned())
                    .accessibility_id("issue-watch-button")
                    .secondary()
                    .outline()
                    .small()
                    .icon(Icon::new(IconName::Eye))
                    .label("Watch")
                    .tooltip("Open the issue in Issues to manage watching")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_issue_in_issues(issue_id_for_watch.clone(), cx);
                    }))
                    .into_any_element()
            } else {
                let label = if watch_checking {
                    "Checking…"
                } else if watch_submitting {
                    "Saving…"
                } else {
                    watch_label
                };
                Popover::new("issue-watch-confirmation")
                    .anchor(Anchor::TopRight)
                    .open(watch_confirmation_open)
                    .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                        if !*open {
                            this.cancel_issue_watch_confirmation(cx);
                        }
                    }))
                    .trigger(
                        Button::new("issue-watch-button")
                            .debug_selector(|| "issue-watch-button".to_owned())
                            .accessibility_id("issue-watch-button")
                            .secondary()
                            .outline()
                            .small()
                            .icon(Icon::new(IconName::Eye))
                            .label(label)
                            .disabled(!watch_is_available || watch_pending)
                            .tooltip(if watch_checking {
                                "Checking the current Watch setting".to_owned()
                            } else if watch_submitting {
                                "Saving the confirmed Watch change".to_owned()
                            } else if !watch_is_available {
                                "Select this issue in Issues and connect Jira to manage watching"
                                    .to_owned()
                            } else {
                                "Review the Watch change before applying it".to_owned()
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.begin_issue_watch_state(cx);
                            })),
                    )
                    .child(self.render_issue_watch_confirmation(
                        &watch_issue_key,
                        watch_feedback,
                        cx,
                    ))
                    .into_any_element()
            })
            .child(
                Popover::new("issue-detail-overflow")
                    .anchor(Anchor::TopRight)
                    .open(self.issue_overflow_open)
                    .on_open_change(cx.listener(|this, open, _, cx| {
                        this.issue_overflow_open = *open;
                        cx.notify();
                    }))
                    .trigger(
                        Button::new("issue-detail-overflow-trigger")
                            .debug_selector(|| "issue-detail-overflow-trigger".to_owned())
                            .accessibility_id("issue-detail-overflow-trigger")
                            .secondary()
                            .outline()
                            .small()
                            .label("•••")
                            .accessibility_label("More issue actions"),
                    )
                    .child(self.render_issue_overflow_menu(issue, readonly, cx)),
            )
            .into_any_element()
    }

    fn render_issue_watch_confirmation(
        &self,
        issue_key: &str,
        feedback: Option<(&str, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let confirmation = match self.watch_flow.state() {
            WatchState::Confirming {
                issue_key: state_key,
                target_watching,
                ..
            } if state_key == issue_key => Some(*target_watching),
            _ => None,
        };
        let heading = confirmation.map(|target| {
            if target {
                format!("Watch {issue_key}?")
            } else {
                format!("Stop watching {issue_key}?")
            }
        });
        v_flex()
            .id("issue-watch-confirmation")
            .debug_selector(|| "issue-watch-confirmation".to_owned())
            .accessibility_id("issue-watch-confirmation")
            .role(gpui_kit::accesskit::Role::AlertDialog)
            .aria_label(format!("Confirm issue Watch change for {issue_key}"))
            .gap_2()
            .p_3()
            .when_some(heading, |this, heading| {
                this.child(
                    div()
                        .id("issue-watch-confirmation-title")
                        .accessibility_id("issue-watch-confirmation-title")
                        .role(gpui_kit::accesskit::Role::Label)
                        .aria_label(heading.clone())
                        .text_sm()
                        .font_semibold()
                        .child(heading),
                )
            })
            .when_some(feedback, |this, (message, unknown)| {
                this.child(
                    div()
                        .id("issue-watch-feedback")
                        .debug_selector(|| "issue-watch-feedback".to_owned())
                        .accessibility_id("issue-watch-feedback")
                        .text_sm()
                        .child(if unknown {
                            format!(
                                "The result is unknown. Check Jira before trying again. {message}"
                            )
                        } else {
                            message.to_owned()
                        }),
                )
            })
            .when(confirmation.is_some(), |this| {
                this.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("issue-watch-cancel")
                                .debug_selector(|| "issue-watch-cancel".to_owned())
                                .accessibility_id("issue-watch-cancel")
                                .secondary()
                                .outline()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_issue_watch_confirmation(cx);
                                })),
                        )
                        .child(
                            Button::new("issue-watch-confirm")
                                .debug_selector(|| "issue-watch-confirm".to_owned())
                                .accessibility_id("issue-watch-confirm")
                                .primary()
                                .label("Confirm")
                                .disabled(self.workspace.is_none() || self.operation_in_progress)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_issue_watch(window, cx);
                                })),
                        ),
                )
            })
            .when(feedback.is_some(), |this| {
                this.child(
                    Button::new("issue-watch-refresh")
                        .debug_selector(|| "issue-watch-refresh".to_owned())
                        .accessibility_id("issue-watch-refresh")
                        .secondary()
                        .outline()
                        .label("Refresh Watch status")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_issue_watch_state(cx);
                        })),
                )
            })
            .into_any_element()
    }

    fn render_issue_overflow_menu(
        &self,
        issue: &IssueViewModel,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let issue_id_for_details = issue.id.clone();
        let issue_id_for_assignee = issue.id.clone();
        let parent = issue.parent.as_ref().map(|parent| parent.key.clone());
        let parent_for_click = parent.clone();
        v_flex()
            .id("issue-detail-overflow-menu")
            .debug_selector(|| "issue-detail-overflow-menu".to_owned())
            .accessibility_id("issue-detail-overflow-menu")
            .role(gpui_kit::accesskit::Role::Menu)
            .aria_label("More issue actions")
            .min_w_48()
            .p_1()
            .gap_1()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(
                Button::new("issue-detail-overflow-toggle-details")
                    .compact()
                    .accessibility_id("issue-detail-overflow-toggle-details")
                    .label(if self.issue_details_open {
                        "Hide details"
                    } else {
                        "Show details"
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if readonly {
                            this.open_issue_in_issues(issue_id_for_details.clone(), cx);
                        } else {
                            this.issue_details_open = !this.issue_details_open;
                            this.issue_overflow_open = false;
                            cx.notify();
                        }
                    })),
            )
            .when_some(parent, |this, _| {
                this.child(
                    Button::new("issue-detail-overflow-open-parent")
                        .compact()
                        .accessibility_id("issue-detail-overflow-open-parent")
                        .label("Open parent issue")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(parent) = parent_for_click.clone() {
                                this.issue_overflow_open = false;
                                this.open_related_issue_key(parent, cx);
                            }
                        })),
                )
            })
            .when(readonly, |this| {
                this.child(
                    Button::new("issue-detail-overflow-assignee")
                        .compact()
                        .accessibility_id("issue-detail-overflow-assignee")
                        .label("Open assignee details")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.issue_overflow_open = false;
                            this.open_issue_in_issues(issue_id_for_assignee.clone(), cx);
                        })),
                )
            })
            .when(!readonly, |this| {
                this.child(self.render_idle_assignee_trigger(Some(issue), cx))
            })
            .into_any_element()
    }

    fn render_issue_action_bar(
        &self,
        issue: &IssueViewModel,
        _layout: LayoutMode,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let comment_button_variant = ButtonCustomVariant::new(cx)
            .color(gpui_kit::rgb(0x2563eb).into())
            .foreground(gpui_kit::rgb(0xffffff).into())
            .hover(gpui_kit::rgb(0x1d4ed8).into())
            .active(gpui_kit::rgb(0x1e40af).into());
        let issue_id_for_status = issue.id.clone();
        let issue_id_for_comment = issue.id.clone();
        let issue_id_for_menu_navigation = issue.id.clone();
        let comment_composer_available = self.selected_issue.as_ref() == Some(&issue.id)
            && matches!(
                &self.detail_state,
                DetailState::Loaded(_) | DetailState::Refreshing { .. }
            );
        let status_control = if readonly {
            Button::new("issue-detail-change-status")
                .debug_selector(|| "issue-detail-change-status".to_owned())
                .accessibility_id("issue-detail-change-status")
                .secondary()
                .outline()
                .dropdown_caret(true)
                .label("Change status")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_issue_in_issues(issue_id_for_status.clone(), cx);
                }))
                .into_any_element()
        } else {
            self.status_control(Some(issue), cx)
        };
        let comment_options = Popover::new("issue-comment-options-popover")
            .anchor(Anchor::TopLeft)
            .open(self.comment_options_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.comment_options_open = *open;
                cx.notify();
            }))
            .trigger(
                Button::new("issue-detail-add-comment-menu")
                    .debug_selector(|| "issue-detail-add-comment-menu".to_owned())
                    .accessibility_id("issue-detail-add-comment-menu")
                    .custom(comment_button_variant)
                    .bg(gpui_kit::rgb(0x2563eb))
                    .with_size(Size::Medium)
                    .rounded(gpui_kit::component::button::ButtonRounded::None)
                    .dropdown_caret(true)
                    .label("")
                    .disabled(!readonly && !comment_composer_available)
                    .accessibility_label("Comment options"),
            )
            .child(if readonly {
                v_flex()
                    .id("issue-comment-options-menu")
                    .debug_selector(|| "issue-comment-options-menu".to_owned())
                    .role(gpui_kit::accesskit::Role::Menu)
                    .aria_label("Comment options")
                    .w(px(252.))
                    .gap_1()
                    .p_1()
                    .child(
                        Button::new("issue-comment-options-open-issue")
                            .ghost()
                            .w_full()
                            .label("")
                            .child(div().w_full().text_left().child("Open issue in Issues"))
                            .accessibility_label("Open issue in Issues")
                            .accessibility_id("issue-comment-options-open-issue")
                            .debug_selector(|| "issue-comment-options-open-issue".to_owned())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.comment_options_open = false;
                                this.open_issue_in_issues(issue_id_for_menu_navigation.clone(), cx);
                            })),
                    )
                    .into_any_element()
            } else {
                let toggle_label = if self.issue_comments_open {
                    "Hide comments and attachments"
                } else {
                    "View comments"
                };
                v_flex()
                    .id("issue-comment-options-menu")
                    .debug_selector(|| "issue-comment-options-menu".to_owned())
                    .role(gpui_kit::accesskit::Role::Menu)
                    .aria_label("Comment options")
                    .w(px(252.))
                    .gap_1()
                    .p_1()
                    .child(
                        Button::new("issue-comment-options-write")
                            .ghost()
                            .w_full()
                            .label("")
                            .child(div().w_full().text_left().child("Write comment"))
                            .accessibility_label("Write comment")
                            .accessibility_id("issue-comment-options-write")
                            .debug_selector(|| "issue-comment-options-write".to_owned())
                            .disabled(!comment_composer_available)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.comment_options_open = false;
                                this.issue_comments_open = true;
                                if let Some(input) = this.comment_input.clone() {
                                    input.update(cx, |input, cx| input.focus(window, cx));
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("issue-comment-options-toggle-comments")
                            .ghost()
                            .w_full()
                            .label("")
                            .child(div().w_full().text_left().child(toggle_label))
                            .accessibility_label(toggle_label)
                            .accessibility_id("issue-comment-options-toggle-comments")
                            .debug_selector(|| "issue-comment-options-toggle-comments".to_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.comment_options_open = false;
                                this.issue_comments_open = !this.issue_comments_open;
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            });
        h_flex()
            .id("issue-detail-action-bar")
            .debug_selector(|| "issue-detail-action-bar".to_owned())
            .accessibility_id("issue-detail-action-bar")
            .role(gpui_kit::accesskit::Role::Toolbar)
            .aria_label("Issue actions")
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                h_flex()
                    .id("issue-detail-comment-button-group")
                    .debug_selector(|| "issue-detail-comment-button-group".to_owned())
                    .accessibility_id("issue-detail-comment-button-group")
                    .items_center()
                    .gap_0()
                    .rounded_md()
                    .overflow_hidden()
                    .child(
                        Button::new("issue-detail-add-comment")
                            .debug_selector(|| "issue-detail-add-comment".to_owned())
                            .accessibility_id("issue-detail-add-comment")
                            .custom(comment_button_variant)
                            .bg(gpui_kit::rgb(0x2563eb))
                            .with_size(Size::Medium)
                            .rounded(gpui_kit::component::button::ButtonRounded::None)
                            .label("Add comment")
                            .disabled(!readonly && !comment_composer_available)
                            .tooltip(if readonly {
                                "Open the full issue in Issues".to_owned()
                            } else if comment_composer_available {
                                "Focus the comment composer".to_owned()
                            } else {
                                "Load issue details before adding a comment".to_owned()
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if readonly {
                                    this.open_issue_in_issues(issue_id_for_comment.clone(), cx);
                                } else {
                                    this.issue_comments_open = true;
                                    if let Some(input) = this.comment_input.clone() {
                                        input.update(cx, |input, cx| input.focus(window, cx));
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .id("issue-detail-comment-split-divider")
                            .debug_selector(|| "issue-detail-comment-split-divider".to_owned())
                            .w(px(1.))
                            .h_8()
                            .bg(gpui_kit::rgb(0x93b4ff)),
                    )
                    .child(comment_options),
            )
            .child(status_control)
            .child(
                Button::new("issue-detail-action-overflow")
                    .debug_selector(|| "issue-detail-action-overflow".to_owned())
                    .accessibility_id("issue-detail-action-overflow")
                    .secondary()
                    .outline()
                    .label("•••")
                    .accessibility_label("More issue actions")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.issue_overflow_open = !this.issue_overflow_open;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_detail_state_for(
        &self,
        detail_state: &DetailState,
        layout: LayoutMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match detail_state {
            DetailState::Empty => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("Comments and attachments"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(if self.selected_issue.is_some() {
                            "This cached issue is a preview. Connect to Jira to load comments and attachments."
                        } else {
                            "Select an issue to load comments and attachments."
                        }),
                )
                .into_any_element(),
            DetailState::Loading { .. } | DetailState::Error { .. } => v_flex().into_any_element(),
            DetailState::Refreshing { .. } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("Comments and attachments"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Refreshing comments and attachments in the background."),
                )
                .into_any_element(),
            DetailState::RemoteLoading { query } => v_flex()
                .gap_2()
                .child(div().text_sm().font_semibold().child("Jira lookup"))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Looking up {query}…")),
                )
                .into_any_element(),
            DetailState::RemoteError { query, copy } => Alert::error(
                "issue-detail-remote-error",
                copy.message().to_owned(),
            )
            .title(format!("Jira lookup failed for {}", normalized_lookup_query(query)))
            .into_any_element(),
            DetailState::Loaded(detail) => {
                let palette = self.rich_text_palette(cx);
                let comments = if detail.comments.is_empty() {
                    v_flex()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No comments.")
                        .into_any_element()
                } else {
                    v_flex()
                        .min_w_0()
                        .gap_2()
                        .child(
                            h_flex()
                                .min_w_0()
                                .flex_wrap()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("Issue"),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("Jira exposes these comments at issue level"),
                                ),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap_3()
                                .border_l_1()
                                .border_color(cx.theme().border)
                                .pl_3()
                                .children(detail.comments.iter().enumerate().map(
                                    |(comment_index, comment)| {
                                        let body = comment
                                            .rich_body
                                            .as_ref()
                                            .map(|document| {
                                                render_rich_text(
                                                    document,
                                                    palette,
                                                    self.active_image_states(),
                                                    comment_index.saturating_add(1),
                                                    ImageSource::ResolvedAdf,
                                                )
                                            })
                                            .unwrap_or_else(|| {
                                                div()
                                                    .text_sm()
                                                    .child(comment.body.clone())
                                                    .into_any_element()
                                            });
                                        v_flex()
                                            .gap_1()
                                            .p_3()
                                            .rounded(cx.theme().radius)
                                            .border_1()
                                            .border_color(cx.theme().border)
                                            .child(
                                                h_flex()
                                                    .min_w_0()
                                                    .flex_wrap()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .min_w_0()
                                                            .truncate()
                                                            .text_sm()
                                                            .font_semibold()
                                                            .child(comment.author.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(comment.created.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child("On issue"),
                                            )
                                            .child(div().min_w_0().child(body))
                                            .when_some(comment.updated.clone(), |this, updated| {
                                                this.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(format!("Updated {updated}")),
                                                )
                                            })
                                    },
                                )),
                        )
                        .into_any_element()
                };
                let attachments = if detail.attachments.is_empty() {
                    v_flex()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No attachments.")
                        .into_any_element()
                } else {
                    v_flex()
                        .gap_2()
                        .children(detail.attachments.iter().map(|attachment| {
                            let attachment_for_click = attachment.clone();
                            let downloading = matches!(
                                &self.attachment_download_state,
                                AttachmentDownloadState::Saving { attachment_id }
                                    if attachment_id == &attachment.id
                            );
                            let download_active = !matches!(
                                self.attachment_download_state,
                                AttachmentDownloadState::Idle
                            );
                            let attachment_ax_id = format!("attachment-{}", attachment.id);
                            let download_ax_id = format!("download-attachment-{}", attachment.id);
                            let attachment_label = format!(
                                "Attachment {}, {} · {}",
                                attachment.filename, attachment.mime_type, attachment.size
                            );
                            div()
                                .id(attachment_ax_id.clone())
                                .accessibility_id(attachment_ax_id.clone())
                                .role(gpui_kit::accesskit::Role::Group)
                                .aria_label(attachment_label)
                                .max_w_full()
                                .child(
                                    Attachment::new()
                                        .id(format!("attachment-card-{}", attachment.id))
                                        .content(
                                            AttachmentContent::new()
                                                .title(AttachmentTitle::new(
                                                    attachment.filename.clone(),
                                                ))
                                                .description(AttachmentDescription::new(format!(
                                                    "{} · {}",
                                                    attachment.mime_type, attachment.size
                                                ))),
                                        )
                                        .actions(
                                            AttachmentActions::new().child(
                                                Button::new(download_ax_id.clone())
                                                    .accessibility_id(download_ax_id)
                                                    .ghost()
                                                    .label(attachment_download_button_label(
                                                        downloading,
                                                    ))
                                                    .loading(downloading)
                                                    .disabled(download_active)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.download_attachment(
                                                                attachment_for_click.clone(),
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            ),
                                        ),
                                )
                                .into_any_element()
                        }))
                        .into_any_element()
                };
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_sm().font_semibold().child("Comments"))
                            .child(
                                Button::new("refresh-comments")
                                    .secondary()
                                    .outline()
                                    .compact()
                                    .label("Refresh comments")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.refresh_comments(cx)),
                                    ),
                            ),
                    )
                    .when(self.issue_comments_open, |this| {
                        this.child(comments)
                            .child(div().text_sm().font_semibold().child("Attachments"))
                            .child(attachments)
                            .child(self.render_comment_composer(layout, cx))
                    })
                    .when(!self.issue_comments_open, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Comments and attachments are hidden."),
                        )
                    })
                    .into_any_element()
            }
        }
    }

    fn status_control(&self, issue: Option<&IssueViewModel>, cx: &mut Context<Self>) -> AnyElement {
        let is_selected_issue = issue
            .map(|issue| self.selected_issue.as_ref() == Some(&issue.id))
            .unwrap_or(false);
        let is_remote_lookup = matches!(self.remote_lookup, RemoteLookupState::Loaded { .. });
        let editable = status_control_is_editable(
            self.workspace.is_some(),
            is_selected_issue,
            is_remote_lookup,
            self.operation_in_progress,
            self.issue_edit_flow.state(),
        );
        let ready = issue.is_some_and(|issue| {
            matches!(
                self.status_transition_state,
                StatusTransitionReadState::Ready { ref issue_id } if issue_id == &issue.id
            )
        });
        let trigger_disabled = !editable || !ready || self.status_transition_items.is_empty();
        let status_feedback = match &self.status_transition_state {
            StatusTransitionReadState::Error { issue_id, copy }
                if issue.map(|issue| &issue.id) == Some(issue_id) =>
            {
                let retry = Button::new("retry-status-transitions")
                    .ghost()
                    .compact()
                    .label("Retry")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload_status_transitions(cx);
                    }));
                Some(
                    h_flex()
                        .id("issue-status-feedback")
                        .debug_selector(|| "issue-status-feedback".to_owned())
                        .role(gpui_kit::accesskit::Role::Alert)
                        .min_w_0()
                        .gap_2()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(div().min_w_0().child(copy.message().to_owned()))
                        .child(retry)
                        .into_any_element(),
                )
            }
            _ => None,
        };
        let status_aria_label = match &self.status_transition_state {
            StatusTransitionReadState::Loading { issue_id, .. }
                if issue.map(|issue| &issue.id) == Some(issue_id) =>
            {
                "Issue status · loading available transitions".to_owned()
            }
            StatusTransitionReadState::Error { issue_id, copy }
                if issue.map(|issue| &issue.id) == Some(issue_id) =>
            {
                format!("Issue status · transitions unavailable: {}", copy.message())
            }
            StatusTransitionReadState::Ready { issue_id }
                if issue.map(|issue| &issue.id) == Some(issue_id)
                    && self.status_transition_items.is_empty() =>
            {
                "Issue status · no status changes are currently available".to_owned()
            }
            _ if editable => "Change issue status".to_owned(),
            _ => "Issue status · editing unavailable in this view".to_owned(),
        };
        let trigger = Button::new("issue-status-trigger")
            .debug_selector(|| "issue-status-trigger".to_owned())
            .accessibility_id("issue-status-trigger")
            .secondary()
            .with_size(Size::Small)
            .dropdown_caret(true)
            .label("Change status")
            .disabled(trigger_disabled)
            .tooltip(status_aria_label.clone());
        let status_control = Popover::new("issue-status-popover")
            .anchor(Anchor::TopLeft)
            .open(self.status_popover_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.status_popover_open = *open;
                cx.notify();
            }))
            .trigger(trigger)
            .child(
                div()
                    .id("issue-status-transition-list")
                    .debug_selector(|| "issue-status-transition-list".to_owned())
                    .w_72()
                    .h(status_transition_list_height(
                        self.status_transition_items.len(),
                    ))
                    .child(List::new(
                        self.status_list.as_ref().expect("status list initialized"),
                    )),
            );
        v_flex()
            .id("issue-status-control")
            .debug_selector(|| "issue-status-control".to_owned())
            .min_w_0()
            .aria_label(status_aria_label)
            .child(status_control)
            .when_some(status_feedback, |this, feedback| this.child(feedback))
            .into_any_element()
    }

    fn render_issue_edit_controls(
        &self,
        issue: Option<&IssueViewModel>,
        layout: LayoutMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(issue) = issue else {
            return div().into_any_element();
        };
        #[cfg(feature = "ui-automation")]
        let has_workspace = self.workspace.is_some() || self.ui_automation_show_assignee;
        #[cfg(not(feature = "ui-automation"))]
        let has_workspace = self.workspace.is_some();
        if !has_workspace || self.selected_issue.as_ref() != Some(&issue.id) {
            return div().into_any_element();
        }
        let busy = self.operation_in_progress;
        let state = self.issue_edit_flow.state().clone();
        match state {
            IssueEditState::Idle => div().into_any_element(),
            IssueEditState::LoadingAssignees { .. } => h_flex()
                .gap_2()
                .child(Spinner::new())
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Loading assignable users…"),
                )
                .child(
                    Button::new("cancel-assignee-load")
                        .compact()
                        .label("Cancel")
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_issue_edit(cx))),
                )
                .into_any_element(),
            IssueEditState::AssigneeChooser { users, .. } => {
                let no_users = users.is_empty();
                v_flex()
                    .gap_2()
                    .child(div().text_sm().font_semibold().child("Choose assignee"))
                    .when_some(self.assignee_input.clone(), |this, input| {
                        this.child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Input::new(&input)
                                        .cleanable(true)
                                        .aria_label("Filter assignees")
                                        .flex_1(),
                                )
                                .child(
                                    Button::new("search-assignees")
                                        .compact()
                                        .label("Search")
                                        .disabled(busy)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let query = this
                                                .assignee_input
                                                .as_ref()
                                                .map(|input| input.read(cx).value().to_string())
                                                .unwrap_or_default();
                                            this.start_assignee_search(query, cx);
                                        })),
                                ),
                        )
                    })
                    .when_some(self.assignee_list.clone(), |this, list| {
                        this.child(
                            div()
                                .id("assignee-list")
                                .accessibility_id("assignee-list")
                                .role(gpui_kit::accesskit::Role::List)
                                .aria_label("Assignee choices")
                                .w_full()
                                .h_40()
                                .child(List::new(&list)),
                        )
                    })
                    .when(no_users, |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("No assignable Jira users match this search."),
                        )
                    })
                    .child(
                        Button::new("cancel-assignee")
                            .compact()
                            .label("Cancel")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_issue_edit(cx))),
                    )
                    .into_any_element()
            }
            IssueEditState::ConfirmingAssignee {
                issue_key,
                display_name,
                ..
            } => v_flex()
                .id("assignee-confirmation")
                .accessibility_id("assignee-confirmation")
                .role(gpui_kit::accesskit::Role::Group)
                .aria_label(format!("Assign {issue_key} to {display_name}?"))
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().warning)
                        .child(format!("Assign {issue_key} to {display_name}?")),
                )
                .child(
                    h_flex()
                        .when(layout.is_mobile(), |this| this.flex_col())
                        .gap_2()
                        .child(
                            Button::new("confirm-assignee")
                                .accessibility_id("confirm-assignee")
                                .primary()
                                .label("Confirm change")
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_assignee(window, cx)
                                })),
                        )
                        .child(
                            Button::new("cancel-assignee-confirmation")
                                .compact()
                                .label("Cancel")
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_issue_edit(cx))),
                        ),
                )
                .into_any_element(),
            IssueEditState::ConfirmingTransition {
                issue_key,
                transition_name,
                target_status,
                ..
            } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().warning)
                        .child(format!(
                            "Move {issue_key} via {transition_name} to {target_status}?"
                        )),
                )
                .child(
                    h_flex()
                        .when(layout.is_mobile(), |this| this.flex_col())
                        .gap_2()
                        .child(
                            Button::new("confirm-transition")
                                .primary()
                                .label("Confirm change")
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_transition(window, cx)
                                })),
                        )
                        .child(
                            Button::new("cancel-transition-confirmation")
                                .compact()
                                .label("Cancel")
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_issue_edit(cx))),
                        ),
                )
                .into_any_element(),
            IssueEditState::Submitting { target, .. } => h_flex()
                .gap_2()
                .child(Spinner::new())
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("Applying {target}…")),
                )
                .into_any_element(),
            IssueEditState::Error {
                copy, operation, ..
            } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(copy.message()),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .when(copy.recovery() == RecoveryDirective::Retry, |this| {
                            this.child(
                                Button::new("retry-issue-edit")
                                    .compact()
                                    .label("Choose again")
                                    .disabled(busy)
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| match operation {
                                            IssueEditOperation::Assignee => {
                                                this.begin_assignee_chooser(window, cx)
                                            }
                                            IssueEditOperation::Transition => {
                                                this.reload_status_transitions(cx)
                                            }
                                        },
                                    )),
                            )
                        })
                        .when(copy.recovery() == RecoveryDirective::Refresh, |this| {
                            this.child(
                                Button::new("refresh-after-issue-edit")
                                    .compact()
                                    .label("Refresh Jira")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.begin_refresh(window, cx)
                                    })),
                            )
                        }),
                )
                .into_any_element(),
        }
    }

    fn render_idle_assignee_trigger(
        &self,
        issue: Option<&IssueViewModel>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(issue) = issue else {
            return div().into_any_element();
        };
        #[cfg(feature = "ui-automation")]
        let workspace_available = self.workspace.is_some() || self.ui_automation_show_assignee;
        #[cfg(not(feature = "ui-automation"))]
        let workspace_available = self.workspace.is_some();
        if !workspace_available
            || self.selected_issue.as_ref() != Some(&issue.id)
            || !matches!(self.issue_edit_flow.state(), IssueEditState::Idle)
        {
            return div().into_any_element();
        }
        Button::new("change-assignee")
            .debug_selector(|| "change-assignee".to_owned())
            .accessibility_id("change-assignee")
            .secondary()
            .outline()
            .small()
            .compact()
            .label("Change assignee")
            .disabled(self.operation_in_progress)
            .on_click(cx.listener(|this, _, window, cx| this.begin_assignee_chooser(window, cx)))
            .into_any_element()
    }

    fn render_comment_composer(&self, _layout: LayoutMode, cx: &mut Context<Self>) -> AnyElement {
        let Some(input) = self.comment_input.as_ref() else {
            return div().into_any_element();
        };
        let input_body = input.read(cx).value().to_string();
        let body = self.comment_flow.composer_body(&input_body);
        let posting = self.comment_flow.is_posting();
        let editing_confirmed = self.comment_flow.is_confirming();
        let mut composer = v_flex()
            .id("comment-composer")
            .debug_selector(|| "comment-composer".to_owned())
            .accessibility_id("comment-composer")
            .role(gpui_kit::accesskit::Role::Group)
            .aria_label("Comment composer")
            .min_w_0()
            .gap_2()
            .child(div().text_sm().font_semibold().child("Add comment"))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Plain text accepted · sent as safe Jira ADF"),
            )
            .child(
                Textarea::new(input)
                    .w_full()
                    .aria_label("Comment text")
                    .disabled(posting || editing_confirmed),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} characters · {} bytes",
                        body.chars().count(),
                        body.len()
                    )),
            );
        if let Some((issue_key, _, chars, bytes)) = self.comment_flow.confirmation_details() {
            composer = composer
                .child(
                    div()
                        .min_w_0()
                        .text_sm()
                        .text_color(cx.theme().warning)
                        .child(format!(
                            "Post this comment to {issue_key}? {chars} characters · {bytes} bytes"
                        )),
                )
                .child(
                    h_flex()
                        .id("comment-composer-actions")
                        .debug_selector(|| "comment-composer-actions".to_owned())
                        .accessibility_id("comment-composer-actions")
                        .role(gpui_kit::accesskit::Role::Group)
                        .aria_label("Comment actions")
                        .w_full()
                        .justify_end()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("post-comment-now")
                                .primary()
                                .small()
                                .compact()
                                .debug_selector(|| "post-comment-now".to_owned())
                                .accessibility_id("post-comment-now")
                                .label("Post now")
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.post_comment(window, cx)
                                    }),
                                ),
                        )
                        .child(
                            Button::new("cancel-comment")
                                .small()
                                .compact()
                                .debug_selector(|| "cancel-comment".to_owned())
                                .accessibility_id("cancel-comment")
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_comment_confirmation(cx)
                                })),
                        ),
                );
        } else if posting {
            composer = composer.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Posting comment…"),
            );
        } else if let Some(copy) = self.comment_flow.error_details() {
            composer = composer
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(copy.message()),
                )
                .child(
                    h_flex()
                        .id("comment-composer-actions")
                        .debug_selector(|| "comment-composer-actions".to_owned())
                        .accessibility_id("comment-composer-actions")
                        .role(gpui_kit::accesskit::Role::Group)
                        .aria_label("Comment actions")
                        .w_full()
                        .justify_end()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("post-comment")
                                .primary()
                                .small()
                                .compact()
                                .debug_selector(|| "post-comment".to_owned())
                                .accessibility_id("post-comment")
                                .label("Post comment")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.begin_comment_confirmation(cx)
                                })),
                        )
                        .when(copy.recovery() == RecoveryDirective::Refresh, |this| {
                            this.child(
                                Button::new("refresh-comments-after-unknown")
                                    .secondary()
                                    .outline()
                                    .small()
                                    .compact()
                                    .label("Refresh comments")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.refresh_comments(cx)),
                                    ),
                            )
                        }),
                );
        } else {
            composer = composer.child(
                h_flex()
                    .id("comment-composer-actions")
                    .debug_selector(|| "comment-composer-actions".to_owned())
                    .accessibility_id("comment-composer-actions")
                    .role(gpui_kit::accesskit::Role::Group)
                    .aria_label("Comment actions")
                    .w_full()
                    .justify_end()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("post-comment")
                            .primary()
                            .small()
                            .compact()
                            .debug_selector(|| "post-comment".to_owned())
                            .accessibility_id("post-comment")
                            .label("Post comment")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.begin_comment_confirmation(cx)),
                            ),
                    ),
            );
        }
        composer.into_any_element()
    }

    fn tag(&self, label: String) -> AnyElement {
        Tag::secondary()
            .small()
            .rounded_full()
            .child(label)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use jira_domain::{RichBlock, RichInline, RichMark, RichTextDocument};

    use super::{
        bounded_description_accessible_value, issue_detail_key_accessibility_id,
        markdown_accessible_text, markdown_description_source,
    };

    #[test]
    fn issue_detail_key_accessibility_id_is_stable_and_keyed() {
        assert_eq!(
            issue_detail_key_accessibility_id("DESK-179"),
            "issue-detail-key-DESK-179"
        );
        assert_eq!(
            issue_detail_key_accessibility_id("IX-2109"),
            "issue-detail-key-IX-2109"
        );
    }

    #[test]
    fn bounded_description_accessible_value_preserves_empty_copy_and_caps_long_text() {
        assert_eq!(
            bounded_description_accessible_value(""),
            "No description supplied."
        );
        assert_eq!(
            bounded_description_accessible_value("  Plain description  "),
            "Plain description"
        );

        let bounded = bounded_description_accessible_value(&"a".repeat(513));
        assert_eq!(bounded.len(), super::MAX_DESCRIPTION_ACCESSIBLE_VALUE_BYTES);
        assert!(bounded.ends_with('…'));
    }

    #[test]
    fn markdown_description_requires_block_syntax_and_preserves_source() {
        let source = "## Problem\n\nUse `RecordingFilePreparer#s3_filename`.";
        let document = RichTextDocument::new(
            vec![RichBlock::Paragraph(vec![RichInline::Text {
                text: source.to_owned(),
                marks: Vec::new(),
            }])],
            false,
        );
        assert_eq!(
            markdown_description_source(&document).as_deref(),
            Some(source)
        );
        assert_eq!(
            markdown_accessible_text(source),
            "Problem\n\nUse RecordingFilePreparer#s3_filename."
        );
    }

    #[test]
    fn markdown_description_rejects_ambiguous_prose_markdown_and_images() {
        let document = |text: &str| {
            RichTextDocument::new(
                vec![RichBlock::Paragraph(vec![RichInline::Text {
                    text: text.to_owned(),
                    marks: Vec::new(),
                }])],
                false,
            )
        };
        assert!(
            markdown_description_source(&document("Hash # in ordinary prose with `code`."))
                .is_none()
        );
        assert!(
            markdown_description_source(&document(
                "See ![diagram](https://example.invalid/a.png)\n\n## Details"
            ))
            .is_none()
        );
        assert!(
            markdown_description_source(&document(
                "<IMG src=\"https://example.invalid/a.png\">\n\n## Details"
            ))
            .is_none()
        );

        let marked = RichTextDocument::new(
            vec![RichBlock::Paragraph(vec![RichInline::Text {
                text: "## Details".to_owned(),
                marks: vec![RichMark::Strong],
            }])],
            false,
        );
        assert!(markdown_description_source(&marked).is_none());
    }
}
