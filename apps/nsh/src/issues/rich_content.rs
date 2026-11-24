//! Bounded, transport-neutral rendering helpers for Jira's structured text.

use jira_domain::{RichBlock, RichInline, RichMark, RichTextDocument};
use nsh_base::button;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use url::Url;

pub(super) fn image_ids(
    documents: &[&RichTextDocument],
) -> Vec<(String, String, String, crate::diagnostics::ImageSource)> {
    use crate::diagnostics::ImageSource;

    fn walk(
        blocks: &[RichBlock],
        depth: usize,
        output: &mut Vec<(String, String, String, ImageSource)>,
    ) {
        if depth > 24 || output.len() >= 16 {
            return;
        }
        for block in blocks {
            match block {
                RichBlock::Image(image) if !image.attachment_id.is_empty() => {
                    if !output
                        .iter()
                        .any(|(id, _, _, _)| id == &image.attachment_id)
                    {
                        output.push((
                            image.attachment_id.clone(),
                            image.filename.clone(),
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
                    .any(|(id, _, _, _)| id == &image.attachment_id)
            {
                output.push((
                    image.attachment_id.clone(),
                    image.filename.clone(),
                    image.mime_type.clone(),
                    ImageSource::FallbackCandidate,
                ));
            }
        }
    }
    output
}

pub(super) fn render_gallery(images: Signal<Vec<(String, ImageSrc)>>) -> impl IntoElement {
    dynamic(move || {
        let resolved = images.get();
        if resolved.is_empty() {
            return view().into_element();
        }
        view()
            .flex_col()
            .gap_2()
            .child(text("Image previews").font_weight(FontWeight(700)))
            .children(
                resolved
                    .into_iter()
                    .map(|(_, source)| nsh_core::element::image(source).w(px(480.0))),
            )
            .into_element()
    })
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
        .gap_2()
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
            RichBlock::Heading { level: _, content } => view()
                .child(text(render_inline_text(content)).font_weight(FontWeight(700)))
                .into_element(),
            RichBlock::BulletList(items) => view()
                .flex_col()
                .gap_1()
                .children(items.iter().map(|item| {
                    view().flex_row().gap_2().child(text("•")).child(
                        view()
                            .flex_col()
                            .children(render_blocks(&item.blocks, depth + 1, images)),
                    )
                }))
                .into_element(),
            RichBlock::OrderedList { order, items } => view()
                .flex_col()
                .gap_1()
                .children(items.iter().enumerate().map(|(index, item)| {
                    view()
                        .flex_row()
                        .gap_2()
                        .child(text(format!("{}.", order.saturating_add(index as u32))))
                        .child(view().flex_col().children(render_blocks(
                            &item.blocks,
                            depth + 1,
                            images,
                        )))
                }))
                .into_element(),
            RichBlock::TaskList(items) => view()
                .flex_col()
                .gap_1()
                .children(items.iter().map(|item| {
                    view()
                        .flex_row()
                        .gap_2()
                        .child(text(
                            if matches!(item.state, jira_domain::RichTaskState::Done) {
                                "☑"
                            } else {
                                "☐"
                            },
                        ))
                        .child(view().flex_col().children(render_blocks(
                            &item.content,
                            depth + 1,
                            images,
                        )))
                }))
                .into_element(),
            RichBlock::DecisionList(items) => view()
                .flex_col()
                .gap_1()
                .children(items.iter().map(|item| {
                    view()
                        .flex_row()
                        .gap_2()
                        .child(text(match item.state {
                            jira_domain::RichDecisionState::Decided => "✓",
                            jira_domain::RichDecisionState::Undecided => "○",
                            jira_domain::RichDecisionState::Unknown => "·",
                        }))
                        .child(render_inlines(&item.content))
                }))
                .into_element(),
            RichBlock::CodeBlock { text: code, .. } => {
                view().p_2().child(text(code.clone())).into_element()
            }
            RichBlock::BlockQuote(content)
            | RichBlock::Panel { content, .. }
            | RichBlock::Expand { content, .. }
            | RichBlock::NestedExpand { content, .. } => view()
                .flex_col()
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
                move || {
                    images
                        .get()
                        .into_iter()
                        .find(|(candidate, _)| candidate == &id)
                        .map(|(_, src)| nsh_core::element::image(src).w(px(480.0)).into_element())
                        .unwrap_or_else(|| {
                            text(format!("Image: {filename} (preview unavailable)")).into_element()
                        })
                }
            })
            .into_element(),
            RichBlock::Placeholder { label } => text(label.clone()).into_element(),
        })
        .collect()
}

fn render_inlines(inlines: &[RichInline]) -> impl IntoElement {
    view()
        .flex_row()
        .children(inlines.iter().take(4_096).map(|inline| match inline {
            RichInline::Text { text: label, marks } => {
                let href = marks.iter().find_map(|mark| match mark {
                    RichMark::Link { href, .. } | RichMark::JiraIssueLink { href, .. } => {
                        safe_browser_url(href).then(|| href.clone())
                    }
                    _ => None,
                });
                if let Some(href) = href {
                    button()
                        .accessibility_label(label.clone())
                        .on_press(move || {
                            let target = href.clone();
                            spawn(async move {
                                let _ = open_url(target).await;
                            });
                        })
                        .child(text(label.clone()))
                        .into_element()
                } else {
                    text(label.clone()).into_element()
                }
            }
            RichInline::JiraIssueLink(link) if safe_browser_url(&link.href) => {
                let label = link.issue_key.clone();
                let target = link.href.clone();
                button()
                    .accessibility_label(label.clone())
                    .on_press(move || {
                        let target = target.clone();
                        spawn(async move {
                            let _ = open_url(target).await;
                        });
                    })
                    .child(text(label))
                    .into_element()
            }
            _ => text(inline_text(inline)).into_element(),
        }))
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
    fn image_catalog_preserves_resolved_and_fallback_sources() {
        let fallback_only = image("fallback");
        let also_fallback = image("resolved");
        let resolved = RichTextDocument::new(vec![RichBlock::Image(also_fallback.clone())], false)
            .with_fallback_images(vec![fallback_only.clone(), also_fallback]);
        let catalog = image_ids(&[&resolved]);
        assert_eq!(catalog.len(), 2);
        assert_eq!(catalog[0].0, "resolved");
        assert_eq!(catalog[0].3, ImageSource::ResolvedAdf);
        assert_eq!(catalog[1].0, "fallback");
        assert_eq!(catalog[1].3, ImageSource::FallbackCandidate);
    }
}
