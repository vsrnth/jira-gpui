//! Bounded, transport-neutral rendering helpers for Jira's structured text.

mod find;
mod reader;
mod viewer;

use std::{collections::HashMap, rc::Rc, sync::Arc};

use jira_domain::{RichBlock, RichInline, RichMark, RichTextDocument};
use nsh_base::text_view::{MarkdownOptions, TextViewLinkPressEvent, TextViewLinks, text_view};
use nsh_core::desktop::MenuRole;
use nsh_core::element::ImageSrc;
use nsh_core::element::desktop::{MenuItem, popup_menu_at};
use nsh_core::prelude::*;
use url::Url;

use crate::presentation::CommentViewModel;

pub(super) fn reader_tools(
    detail: &jira_domain::IssueDetail,
    images: Signal<Vec<(String, ImageSrc)>>,
    generation: Signal<u64>,
    site_label: Signal<String>,
    detail_view: &crate::presentation::IssueDetailViewModel,
    image_labels: &HashMap<String, String>,
) -> AnyElement {
    let issue = &detail.core.issue;
    let url = reader::browse_url(&site_label.get(), issue.key.as_str());
    reader::actions(
        Rc::new(reader::Reader {
            key: issue.key.to_string(),
            summary: issue.summary.clone(),
            data: detail_view.clone(),
            image_labels: image_labels.clone(),
            url,
        }),
        Some(reader::Launcher { images, generation }),
    )
}

fn tool_button(label: &'static str, id: &'static str, action: impl Fn() + 'static) -> AnyElement {
    nsh_base::button()
        .test_id(id)
        .accessibility_label(label)
        .px_2()
        .py_1()
        .rounded_md()
        .app_class("hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary")
        .on_press(action)
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(move || nsh_base::theme().primary),
        )
        .into_element()
}

#[derive(Clone)]
pub(super) struct ReplyControls {
    pub(super) on_reply: Option<Rc<dyn Fn(String)>>,
    pub(super) composer: Rc<dyn Fn(String) -> AnyElement>,
    pub(super) list_ref: ElementRef,
    pub(super) pending_row: Stored<Option<u32>>,
}

fn comment_row(
    comment: &CommentViewModel,
    images: Signal<Vec<(String, ImageSrc)>>,
    controls: Option<&ReplyControls>,
) -> AnyElement {
    let controls = controls.filter(|_| comment.can_reply());
    let reply = controls.and_then(|c| c.on_reply.as_ref()).map(|callback| {
        let callback = callback.clone();
        let id = comment.id.clone();
        nsh_base::button()
            .test_id(&format!("issue-comment-reply-{id}"))
            .accessibility_label(format!("Reply to {}", comment.author))
            .px_2()
            .py_1()
            .rounded_md()
            .app_class("hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary")
            .on_press(move || callback(id.clone()))
            .child(
                text("Reply")
                    .text_size(px(12.0))
                    .text_color(move || nsh_base::theme().primary),
            )
    });
    let body = comment
        .rich_body
        .as_ref()
        .map(|doc| render_document(doc, images).into_element())
        .unwrap_or_else(|| {
            text(comment.body.clone())
                .select_text()
                .w_full()
                .min_w(px(0.0))
                .line_height(nsh_core::LineHeight::Multiple(1.5))
                .into_element()
        });
    let plain_text = comment.body.clone();
    let copy_comment = MenuItem::new("Copy comment")
        .on_select(move || drop(set_clipboard_text(plain_text.clone())));
    let row = view()
        .test_id(&format!("issue-comment-row-{}", comment.id))
        .role(AccessibilityRole::Group)
        .label(match &comment.reply_context {
            Some(context) => format!("{} · {context}", comment.author),
            None => format!("Comment by {}", comment.author),
        })
        .on_context_menu(move |event: &ContextMenuEvent| {
            // A row menu replaces the desktop's selection menu. Keep its native commands.
            drop(popup_menu_at(
                vec![
                    MenuItem::role(MenuRole::Copy),
                    MenuItem::role(MenuRole::SelectAll),
                    MenuItem::separator(),
                    copy_comment.clone(),
                ],
                event.page_position,
            ));
        })
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .gap_1()
        .p_2()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .flex_1()
                        .min_w(px(120.0))
                        .gap_1()
                        .child(text(comment.author.clone()).font_weight(FontWeight(600)))
                        .child(text(comment.created.clone()).text_size(px(12.0))),
                )
                .child(reply),
        )
        .child(comment.reply_context.as_ref().map(|context| {
            text(context.clone())
                .text_size(px(12.0))
                .text_color(crate::layout::SECONDARY_TEXT)
        }))
        .child(body)
        .child(
            comment
                .updated
                .as_ref()
                .map(|updated| text(format!("Edited {updated}")).text_size(px(12.0))),
        )
        .into_element();
    // Keep the editor outside the comment's text-selection and copy menu.
    let row = view()
        .flex_col()
        .min_w(px(0.0))
        .w_full()
        .border_b_1()
        .border_color(move || nsh_base::theme().border)
        .child(row)
        .child(controls.map(|controls| (controls.composer)(comment.id.clone())))
        .into_element();
    if comment.is_attached_reply {
        view()
            .pl_3()
            .min_w(px(0.0))
            .w_full()
            .child(
                view()
                    .border_l(px(2.0))
                    .border_color(move || nsh_base::theme().border)
                    .pl_1()
                    .child(row),
            )
            .into_element()
    } else {
        row
    }
}

pub(super) fn render_comments(
    comments: Rc<Vec<CommentViewModel>>,
    images: Signal<Vec<(String, ImageSrc)>>,
    controls: Option<ReplyControls>,
) -> AnyElement {
    // Keep small threads mounted for native selection across the entire thread.
    // Larger snapshots use the enclosing issue scroll view, never a nested scroller.
    if comments.len() < 80 {
        return view()
            .flex_col()
            .gap_2()
            .children(
                comments
                    .iter()
                    .map(|comment| comment_row(comment, images, controls.as_ref())),
            )
            .into_element();
    }
    let count = comments.len();
    let resume = controls
        .as_ref()
        .map(|controls| (controls.list_ref, controls.pending_row));
    let list = list(count, move |position| {
        let comments = comments.clone();
        let controls = controls.clone();
        dynamic(move || comment_row(&comments[position.index()], images, controls.as_ref()))
    })
    .test_id("issue-comment-thread")
    .keys(move || 0..count)
    .viewport(ListViewport::Parent)
    .estimated_item_size(px(120.0))
    .w_full();
    if let Some((list_ref, pending)) = resume {
        list.element_ref(&list_ref)
            .on_content_size_change(move |_: &Size<Points>| {
                if let Some(index) = pending.replace(None) {
                    list_ref.scroll_to_index(index, Percentage(0.0), px(0.), false);
                }
            })
            .into_element()
    } else {
        list.into_element()
    }
}

const CONTENT_IMAGE_OUTLINE: &str =
    "outline outline-1 outline-offset-[-1px] outline-black/10 dark:outline-white/10";

pub(super) fn image_ids(
    documents: &[&RichTextDocument],
) -> Vec<(
    String,
    String,
    Option<String>,
    String,
    crate::diagnostics::ImageSource,
)> {
    use crate::diagnostics::ImageSource;

    fn walk(
        blocks: &[RichBlock],
        depth: usize,
        output: &mut Vec<(String, String, Option<String>, String, ImageSource)>,
    ) {
        if depth > 24 || output.len() >= 16 {
            return;
        }
        for block in blocks {
            match block {
                RichBlock::Image(image) if !image.attachment_id.is_empty() => {
                    if !output
                        .iter()
                        .any(|(id, _, _, _, _)| id == &image.attachment_id)
                    {
                        output.push((
                            image.attachment_id.clone(),
                            image.filename.clone(),
                            image.alt_text.clone(),
                            image.mime_type.clone(),
                            ImageSource::ResolvedAdf,
                        ));
                    }
                }
                RichBlock::BulletList(items) | RichBlock::OrderedList { items, .. } => {
                    for item in items {
                        walk(&item.blocks, depth + 1, output);
                    }
                }
                RichBlock::TaskList(items) => {
                    for item in items {
                        walk(&item.content, depth + 1, output);
                    }
                }
                RichBlock::BlockQuote(blocks)
                | RichBlock::Panel {
                    content: blocks, ..
                }
                | RichBlock::Expand {
                    content: blocks, ..
                }
                | RichBlock::NestedExpand {
                    content: blocks, ..
                } => walk(blocks, depth + 1, output),
                RichBlock::Table(table) => {
                    for row in &table.rows {
                        for cell in &row.cells {
                            walk(&cell.content, depth + 1, output);
                        }
                    }
                }
                _ => {}
            }
            if output.len() >= 16 {
                break;
            }
        }
    }
    let mut output = Vec::new();
    for document in documents {
        // Resolved references take precedence when the same attachment is also
        // retained as an ambiguous fallback candidate.
        walk(&document.blocks, 0, &mut output);
        for image in document.fallback_images.iter().take(16) {
            if output.len() >= 16 {
                break;
            }
            if !image.attachment_id.is_empty()
                && !output
                    .iter()
                    .any(|(id, _, _, _, _)| id == &image.attachment_id)
            {
                output.push((
                    image.attachment_id.clone(),
                    image.filename.clone(),
                    image.alt_text.clone(),
                    image.mime_type.clone(),
                    ImageSource::FallbackCandidate,
                ));
            }
        }
    }
    output
}

/// Use the same source order as the bounded image loader, even when replies move.
pub(super) fn image_labels(detail: &jira_domain::IssueDetail) -> HashMap<String, String> {
    let docs = detail
        .core
        .issue
        .rich_description
        .iter()
        .chain(detail.comments.iter().filter_map(|c| c.rich_body.as_ref()))
        .collect::<Vec<_>>();
    image_ids(&docs)
        .into_iter()
        .map(|(id, filename, alt, ..)| {
            let name = image_accessible_name(alt.as_deref(), &filename, &id);
            (id, name)
        })
        .collect()
}

pub(super) fn render_gallery(
    images: Signal<Vec<(String, ImageSrc)>>,
    labels: std::collections::HashMap<String, String>,
) -> impl IntoElement {
    dynamic(move || {
        let resolved = images.get();
        if resolved.is_empty() {
            return view().into_element();
        }
        view()
            .flex_col()
            .gap_2()
            .child(text("Image previews").font_weight(FontWeight(700)))
            .children(resolved.into_iter().map(|(id, source)| {
                let label = labels
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| format!("Jira image {id}"));
                viewer::preview(source, label, false)
            }))
            .into_element()
    })
}

const MAX_IMAGE_WIDTH: f32 = 480.0;
const MAX_IMAGE_HEIGHT: f32 = 360.0;

fn image_frame_ratio(width: Option<u32>, height: Option<u32>) -> f32 {
    match (width, height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => {
            (width as f32 / height as f32).clamp(MAX_IMAGE_WIDTH / MAX_IMAGE_HEIGHT, 4.0)
        }
        _ => 4.0 / 3.0,
    }
}

/// Recognize the legacy Jira representation where an otherwise structureless ADF
/// document contains a whole Markdown document as its paragraph text.
pub(super) fn legacy_markdown_source(document: &RichTextDocument) -> Option<String> {
    if document.truncated
        || !document.fallback_images.is_empty()
        || document.blocks.is_empty()
        || document.blocks.len() > 256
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
            if source.len() > 64 * 1024 {
                return None;
            }
        }
    }
    let source = source.trim().to_owned();
    if source.is_empty()
        || source.contains("![")
        || contains_raw_html(&source)
        || !has_strong_markdown_block_syntax(&source)
    {
        return None;
    }
    Some(source)
}

fn contains_raw_html(source: &str) -> bool {
    source.to_ascii_lowercase().split('<').skip(1).any(|tail| {
        let Some(first) = tail.chars().next() else {
            return false;
        };
        (first.is_ascii_alphabetic() || matches!(first, '/' | '!' | '?')) && tail.contains('>')
    })
}

fn has_strong_markdown_block_syntax(source: &str) -> bool {
    source.lines().any(|line| {
        let line = line.trim_start();
        let heading = line
            .strip_prefix('#')
            .is_some_and(|rest| rest.trim_start_matches('#').starts_with(' '));
        let list = ["- ", "* ", "+ "]
            .iter()
            .any(|marker| line.starts_with(marker))
            || line.split_once(". ").is_some_and(|(prefix, _)| {
                !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_digit())
            });
        heading
            || list
            || line.starts_with("> ")
            || matches!(line, "---" | "***" | "___")
            || line.starts_with("```")
            || line.starts_with("~~~")
    })
}

pub(super) fn render_legacy_markdown(
    source: String,
    workspace: Signal<Option<Arc<crate::live_workspace::LiveWorkspace>>>,
) -> impl IntoElement {
    text_view()
        .markdown(source)
        .w_full()
        .min_w(px(0.0))
        .options(MarkdownOptions {
            html: false,
            math: false,
            ..MarkdownOptions::default()
        })
        .links(TextViewLinks::Report)
        .on_link_press(move |event: &TextViewLinkPressEvent| {
            // Fixture data never launches external applications. Live links
            // are revalidated at activation, matching canonical ADF links.
            if workspace.get().is_none() || !safe_browser_url(event.url.as_ref()) {
                return;
            }
            let target = event.url.to_string();
            spawn(async move {
                let _ = open_url(target).await;
            });
        })
        .selectable(true)
}

pub(super) fn document_text(document: Option<&RichTextDocument>, fallback: Option<&str>) -> String {
    document
        .map(RichTextDocument::plain_text)
        .filter(|text| !text.trim().is_empty())
        .or_else(|| fallback.map(str::to_owned))
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "No description supplied.".to_owned())
}

pub(super) fn render_document(
    document: &RichTextDocument,
    images: Signal<Vec<(String, ImageSrc)>>,
) -> impl IntoElement {
    view()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .gap_2()
        .line_height(nsh_core::LineHeight::Multiple(1.5))
        .children(render_blocks(&document.blocks, 0, images))
        .child(if document.truncated {
            Some(text(
                "Some Jira content was omitted because it exceeded the display limit.",
            ))
        } else {
            None
        })
}

fn render_blocks(
    blocks: &[RichBlock],
    depth: usize,
    images: Signal<Vec<(String, ImageSrc)>>,
) -> Vec<AnyElement> {
    if depth > 24 || blocks.len() > 512 {
        return vec![text("Some Jira content was omitted.").into_element()];
    }
    blocks
        .iter()
        .map(|block| match block {
            RichBlock::Paragraph(inlines) => render_inlines(inlines).into_element(),
            RichBlock::Heading { level, content } => {
                // Pair weights at each size to keep all six levels between the
                // 18-point section title and the 15-point description body.
                let (size, weight) = match level {
                    1 => (17.0, 700),
                    2 => (17.0, 600),
                    3 => (16.0, 700),
                    4 => (16.0, 600),
                    5 => (15.0, 700),
                    _ => (15.0, 600),
                };
                text(render_inline_text(content))
                    .role(AccessibilityRole::Header)
                    .accessibility_level(u32::from(*level))
                    .select_text()
                    .text_size(px(size))
                    .font_weight(FontWeight(weight))
                    .line_height(nsh_core::LineHeight::Multiple(1.4))
                    .w_full()
                    .min_w(px(0.0))
                    .into_element()
            }
            RichBlock::BulletList(items) => view()
                .flex_col()
                .min_w(px(0.0))
                .gap_1()
                .children(items.iter().map(|item| {
                    view()
                        .flex_row()
                        .min_w(px(0.0))
                        .items_start()
                        .gap_2()
                        .child(text("•").flex_shrink_0())
                        .child(
                            view()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .children(render_blocks(&item.blocks, depth + 1, images)),
                        )
                }))
                .into_element(),
            RichBlock::OrderedList { order, items } => view()
                .flex_col()
                .min_w(px(0.0))
                .gap_1()
                .children(items.iter().enumerate().map(|(index, item)| {
                    view()
                        .flex_row()
                        .min_w(px(0.0))
                        .items_start()
                        .gap_2()
                        .child(
                            text(format!("{}.", order.saturating_add(index as u32)))
                                .flex_shrink_0(),
                        )
                        .child(
                            view()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .children(render_blocks(&item.blocks, depth + 1, images)),
                        )
                }))
                .into_element(),
            RichBlock::TaskList(items) => view()
                .flex_col()
                .min_w(px(0.0))
                .gap_1()
                .children(items.iter().map(|item| {
                    view()
                        .flex_row()
                        .min_w(px(0.0))
                        .items_start()
                        .gap_2()
                        .child(
                            text(if matches!(item.state, jira_domain::RichTaskState::Done) {
                                "☑"
                            } else {
                                "☐"
                            })
                            .flex_shrink_0(),
                        )
                        .child(
                            view()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .children(render_blocks(&item.content, depth + 1, images)),
                        )
                }))
                .into_element(),
            RichBlock::DecisionList(items) => view()
                .flex_col()
                .gap_1()
                .children(items.iter().map(|item| {
                    view()
                        .flex_row()
                        .min_w(px(0.0))
                        .gap_2()
                        .child(text(match item.state {
                            jira_domain::RichDecisionState::Decided => "✓",
                            jira_domain::RichDecisionState::Undecided => "○",
                            jira_domain::RichDecisionState::Unknown => "·",
                        }))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(render_inlines(&item.content)),
                        )
                }))
                .into_element(),
            RichBlock::CodeBlock { text: code, .. } => view()
                .p_2()
                .min_w(px(0.0))
                .child(
                    text(code.clone())
                        .font_family("monospace")
                        .select_text()
                        .w_full()
                        .min_w(px(0.0)),
                )
                .into_element(),
            RichBlock::BlockQuote(content)
            | RichBlock::Panel { content, .. }
            | RichBlock::Expand { content, .. }
            | RichBlock::NestedExpand { content, .. } => view()
                .flex_col()
                .min_w(px(0.0))
                .pl_3()
                .children(render_blocks(content, depth + 1, images))
                .into_element(),
            RichBlock::Table(table) => view()
                .flex_col()
                .gap_1()
                .children(table.rows.iter().map(|row| {
                    view()
                        .flex_row()
                        .gap_2()
                        .children(row.cells.iter().map(|cell| {
                            view().flex_col().flex_1().children(render_blocks(
                                &cell.content,
                                depth + 1,
                                images,
                            ))
                        }))
                }))
                .into_element(),
            RichBlock::Image(image) => dynamic({
                let id = image.attachment_id.clone();
                let filename = image.filename.clone();
                let alt_text = image.alt_text.clone();
                let aspect_ratio = image_frame_ratio(image.width, image.height);
                move || {
                    let label = image_accessible_name(alt_text.as_deref(), &filename, &id);
                    images
                        .get()
                        .into_iter()
                        .find(|(candidate, _)| candidate == &id)
                        .map(|(_, src)| {
                            view()
                                .w_full()
                                .max_w(px(MAX_IMAGE_WIDTH))
                                .child(
                                    view()
                                        .w_full()
                                        .aspect_ratio(aspect_ratio)
                                        .child(viewer::preview(src, label.clone(), true)),
                                )
                                .into_element()
                        })
                        .unwrap_or_else(|| {
                            view()
                                .w_full()
                                .max_w(px(MAX_IMAGE_WIDTH))
                                .child(
                                    view()
                                        .w_full()
                                        .aspect_ratio(aspect_ratio)
                                        .flex_col()
                                        .justify_center()
                                        .p_2()
                                        .child(
                                            text(format!(
                                                "Image: {} (preview unavailable)",
                                                filename_for_display(&filename)
                                            ))
                                            .label(format!("{label} (preview unavailable)")),
                                        ),
                                )
                                .into_element()
                        })
                }
            })
            .into_element(),
            RichBlock::Placeholder { label } => text(label.clone()).select_text().into_element(),
        })
        .collect()
}

fn filename_for_display(filename: &str) -> &str {
    let filename = filename.trim();
    if filename.is_empty() {
        "unnamed image"
    } else {
        filename
    }
}

fn image_accessible_name(alt_text: Option<&str>, filename: &str, id: &str) -> String {
    alt_text
        .map(str::trim)
        .filter(|alt| !alt.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let filename = filename_for_display(filename);
            if filename == "unnamed image" {
                format!("Jira image {id}")
            } else {
                filename.to_owned()
            }
        })
}

fn render_inlines(inlines: &[RichInline]) -> impl IntoElement {
    text("")
        .select_text()
        .test_id("rich-content-paragraph")
        .w_full()
        .min_w(px(0.0))
        .children(inlines.iter().take(4_096).map(render_inline_span))
}

fn render_inline_span(inline: &RichInline) -> AnyElement {
    let (label, marks, issue_link) = match inline {
        RichInline::Text { text, marks } => (text.clone(), marks.as_slice(), None),
        RichInline::JiraIssueLink(link) => {
            (link.issue_key.clone(), &[][..], Some(link.href.as_str()))
        }
        _ => (inline_text(inline), &[][..], None),
    };
    let href = issue_link.map(str::to_owned).or_else(|| {
        marks.iter().find_map(|mark| match mark {
            RichMark::Link { href, .. } | RichMark::JiraIssueLink { href, .. } => {
                safe_browser_url(href).then(|| href.clone())
            }
            _ => None,
        })
    });
    let mut span = text(label.clone());
    if marks.iter().any(|mark| matches!(mark, RichMark::Strong)) {
        span = span.font_weight(FontWeight(700));
    }
    if marks.iter().any(|mark| matches!(mark, RichMark::Emphasis)) {
        span = span.italic();
    }
    if marks.iter().any(|mark| matches!(mark, RichMark::Code)) {
        span = span.font_family("monospace");
    }
    if marks.iter().any(|mark| matches!(mark, RichMark::Strike)) {
        span = span.line_through();
    }
    if let Some(href) = href.filter(|href| safe_browser_url(href)) {
        span.test_id("rich-content-link")
            .label(label)
            .text_color(move || nsh_base::theme().primary)
            .underline()
            .role(AccessibilityRole::Link)
            .on_press(move || {
                let target = href.clone();
                spawn(async move {
                    let _ = open_url(target).await;
                });
            })
            .into_element()
    } else {
        span.into_element()
    }
}

fn inline_text(inline: &RichInline) -> String {
    match inline {
        RichInline::Text { text, .. }
        | RichInline::Status { text, .. }
        | RichInline::Emoji { text } => text.clone(),
        RichInline::HardBreak => "\n".to_owned(),
        RichInline::Mention { label, .. } | RichInline::Placeholder { label } => label.clone(),
        RichInline::Date { date } => date.clone(),
        RichInline::AttachmentCard(card) => format!("[Attachment: {}]", card.filename),
        RichInline::JiraIssueLink(link) => link.issue_key.clone(),
    }
}

fn safe_browser_url(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 2_048
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return false;
    }
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    parsed.as_str() == value
        && matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

fn render_inline_text(inlines: &[RichInline]) -> String {
    let mut output = String::new();
    for inline in inlines.iter().take(4_096) {
        match inline {
            RichInline::Text { text, .. } => output.push_str(text),
            RichInline::HardBreak => output.push('\n'),
            RichInline::Mention { label, .. } => output.push_str(label),
            RichInline::Status { text, .. } | RichInline::Emoji { text } => output.push_str(text),
            RichInline::Date { date } => output.push_str(date),
            RichInline::AttachmentCard(card) => {
                output.push_str("[Attachment: ");
                output.push_str(&card.filename);
                output.push(']');
            }
            RichInline::JiraIssueLink(link) => output.push_str(&link.issue_key),
            RichInline::Placeholder { label } => output.push_str(label),
        }
        if output.len() > 64 * 1024 {
            let mut end = 64 * 1024;
            while !output.is_char_boundary(end) {
                end -= 1;
            }
            output.truncate(end);
            output.push('…');
            break;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::ImageSource;
    use jira_domain::RichImage;

    fn image(id: &str) -> RichImage {
        RichImage {
            attachment_id: id.to_owned(),
            filename: format!("{id}.png"),
            mime_type: "image/png".to_owned(),
            alt_text: None,
            width: None,
            height: None,
        }
    }

    #[test]
    fn content_image_outline_resolves_as_a_one_point_inset_in_both_appearances() {
        let theme = nsh_core::tailwind::Theme::default();
        let classes = nsh_core::tailwind::parse(&theme, CONTENT_IMAGE_OUTLINE);
        assert!(
            classes.unknown().is_empty(),
            "NSH must recognize every outline utility"
        );
        assert_ne!(classes.deps() & nsh_core::tailwind::deps::DARK, 0);

        for (dark, expected_color) in [(false, 0x0000_001a), (true, 0xffff_ff1a)] {
            let context = nsh_core::tailwind::Context {
                env: nsh_core::tailwind::ClassEnvironment {
                    dark,
                    ..Default::default()
                },
                window: Size::new(px(320.0), px(240.0)),
                rtl: false,
                states: 0,
                position: 0,
                group: &|_| 0,
            };
            let mut style = nsh_core::Style::default();
            let mut props = nsh_core::tailwind::ClassProps::default();
            classes.apply(&context, &theme, &mut style, &mut props, |_| {});
            assert_eq!(style.view.outline.width, px(1.0));
            assert_eq!(style.view.outline.offset, px(-1.0));
            assert_eq!(style.view.outline.color, nsh_core::Color(expected_color));
        }
    }

    #[test]
    fn image_catalog_preserves_resolved_and_fallback_sources() {
        let fallback_only = image("fallback");
        let also_fallback = image("resolved");
        let resolved = RichTextDocument::new(vec![RichBlock::Image(also_fallback.clone())], false)
            .with_fallback_images(vec![fallback_only.clone(), also_fallback]);
        let catalog = image_ids(&[&resolved]);
        assert_eq!(catalog.len(), 2);
        assert_eq!(catalog[0].0, "resolved");
        assert_eq!(catalog[0].4, ImageSource::ResolvedAdf);
        assert_eq!(catalog[1].0, "fallback");
        assert_eq!(catalog[1].4, ImageSource::FallbackCandidate);
    }

    #[test]
    fn image_accessible_name_prefers_alt_then_filename_then_identity() {
        assert_eq!(
            image_accessible_name(Some("  Diagram  "), "file.png", "att-42"),
            "Diagram"
        );
        assert_eq!(
            image_accessible_name(Some("  "), " file.png ", "att-42"),
            "file.png"
        );
        assert_eq!(
            image_accessible_name(None, "  ", "att-42"),
            "Jira image att-42"
        );
    }

    #[test]
    fn legacy_markdown_fallback_requires_block_syntax_and_rejects_media() {
        let markdown = RichTextDocument::new(
            vec![RichBlock::Paragraph(vec![RichInline::Text {
                text: "# Heading".to_owned(),
                marks: Vec::new(),
            }])],
            false,
        );
        assert_eq!(
            legacy_markdown_source(&markdown).as_deref(),
            Some("# Heading")
        );

        for unsafe_or_ambiguous in [
            "ordinary prose with https://example.test",
            "![image](https://example.test/image.png)",
            "<img src=\"https://example.test/image.png\">",
            "<script>alert(1)</script>\n\n# heading",
        ] {
            let document = RichTextDocument::new(
                vec![RichBlock::Paragraph(vec![RichInline::Text {
                    text: unsafe_or_ambiguous.to_owned(),
                    marks: Vec::new(),
                }])],
                false,
            );
            assert!(
                legacy_markdown_source(&document).is_none(),
                "{unsafe_or_ambiguous}"
            );
        }
    }

    #[test]
    fn link_policy_rejects_non_http_schemes_and_credentials() {
        assert!(safe_browser_url("https://example.test/path"));
        assert!(!safe_browser_url("javascript:alert(1)"));
        assert!(!safe_browser_url("https://user:secret@example.test/path"));
    }
}

#[cfg(all(test, feature = "ui-automation"))]
mod reader_tests;
