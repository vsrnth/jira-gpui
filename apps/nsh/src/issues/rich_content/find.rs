//! Plain, selectable view of the loaded snapshot. Jira text is never reparsed as
//! markup. Matching uses original UTF-8 ranges, including across marked spans.
use super::*;
use std::ops::Range;

struct Thread {
    text: String,
    headings: Vec<(usize, String)>,
    folded: String,
    // Lowercasing a character can change its byte length (e.g. İ or K).
    offsets: Vec<(usize, usize)>,
}

impl Thread {
    fn new(reader: &reader::Reader) -> Self {
        let mut text = format!("{}  {}\n\n", reader.key, reader.summary);
        let mut headings = vec![(0, reader.key.clone())];
        let mut append = |heading: String, body: String| {
            headings.push((text.len(), heading.clone()));
            text.push_str(&heading);
            text.push('\n');
            text.push_str(&body);
            text.push_str("\n\n");
        };
        let data = &reader.data;
        append(
            "Description".into(),
            document_text(data.rich_description.as_ref(), Some(&data.description)),
        );
        for (index, comment) in data.comments.iter().enumerate() {
            let mut heading = format!(
                "Comment {} · {} · {}",
                index + 1,
                comment.author,
                comment.created
            );
            if let Some(context) = &comment.reply_context {
                heading.push_str(&format!(" · {context}"));
            }
            if let Some(updated) = &comment.updated {
                heading.push_str(&format!(" · Edited {updated}"));
            }
            append(
                heading,
                document_text(comment.rich_body.as_ref(), Some(&comment.body)),
            );
        }
        for attachment in &data.attachments {
            append("Attachment".into(), attachment.filename.clone());
        }
        Self::index(text, headings)
    }

    fn index(text: String, headings: Vec<(usize, String)>) -> Self {
        let mut folded = String::with_capacity(text.len());
        let mut offsets = vec![(0, 0)];
        for (start, c) in text.char_indices() {
            let before = folded.len();
            folded.extend(c.to_lowercase());
            if folded.len() - before != c.len_utf8() {
                offsets.push((folded.len(), start + c.len_utf8()));
            }
        }
        Self {
            text,
            headings,
            folded,
            offsets,
        }
    }

    fn original_offset(&self, offset: usize) -> usize {
        let (folded, original) =
            self.offsets[self.offsets.partition_point(|(end, _)| *end <= offset) - 1];
        original + (offset - folded)
    }

    fn matches(&self, query: &str) -> Vec<Range<usize>> {
        if query.is_empty() {
            return vec![];
        }
        let needle: String = query.chars().flat_map(char::to_lowercase).collect();
        self.folded
            .match_indices(&needle)
            .filter_map(|(start, found)| {
                let range = self.original_offset(start)..self.original_offset(start + found.len());
                self.text
                    .get(range.clone())
                    .filter(|text| !text.is_empty())
                    .map(|_| range)
            })
            .collect()
    }

    fn row(&self, hit: &Range<usize>, active: bool) -> AnyElement {
        let (_, heading) = &self.headings[self
            .headings
            .partition_point(|(start, _)| *start <= hit.start)
            - 1];
        let before = &self.text[..hit.start];
        let after = &self.text[hit.end..];
        let left = before.char_indices().rev().nth(79).map_or(0, |(i, _)| i);
        let right = after
            .char_indices()
            .nth(100)
            .map_or(after.len(), |(i, _)| i);
        let mut context = view()
            .flex_col()
            .w_full()
            .min_w(px(0.0))
            .gap_1()
            .p_2()
            .border_b_1()
            .border_color(move || nsh_base::theme().border);
        if active {
            context = context
                .test_id("issue-current-match")
                .bg(move || nsh_base::theme().muted);
        }
        context
            .child(
                text(heading.clone())
                    .text_size(px(12.0))
                    .font_weight(FontWeight(600)),
            )
            .child(
                text("")
                    .select_text()
                    .w_full()
                    .min_w(px(0.0))
                    .line_height(nsh_core::LineHeight::Multiple(1.5))
                    .child(text(before[left..].replace('\n', " ")))
                    .child(
                        text(self.text[hit.clone()].to_owned())
                            .font_weight(FontWeight(700))
                            .bg(AdaptiveColor::rgb(0xFFE290, 0x795600))
                            .when(active, |span| span.underline()),
                    )
                    .child(text(after[..right].replace('\n', " "))),
            )
            .into_element()
    }
}

pub(super) fn dialog(reader: &reader::Reader, open: Signal<bool>) -> impl IntoElement {
    let thread = Rc::new(Thread::new(reader));
    let query = signal(String::new());
    let cursor = signal(0_usize);
    let hits = computed({
        let thread = thread.clone();
        move || Rc::new(thread.matches(&query.get()))
    });
    let list_ref = element_ref();
    let advance = move |back: bool| {
        let count = hits.with(|hits| hits.len());
        if count > 0 {
            let index = (cursor.get() + if back { count - 1 } else { 1 }) % count;
            cursor.set(index);
            list_ref.scroll_to_index(index as u32, Percentage(0.0), px(0.0), false);
        }
    };
    nsh_base::dialog()
        .label(format!("Find in {}", reader.key))
        .on_cancel(move || open.set(false))
        .child(
            view()
                .flex_1()
                .p_3()
                .items_center()
                .bg(move || nsh_base::theme().background)
                .text_color(move || nsh_base::theme().foreground)
                .child(
                    view()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_1()
                        .flex_col()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    nsh_base::input()
                                        .test_id("issue-find-input")
                                        .label("Find in issue")
                                        .placeholder(format!("Find in {}", reader.key))
                                        .auto_focus(true)
                                        .value(move || query.get())
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(crate::layout::CONTROL_OUTLINE)
                                        .app_class(
                                            "focus-visible:ring-2 focus-visible:ring-primary",
                                        )
                                        .on_change(move |value: &str| {
                                            cursor.set(0);
                                            query.set(value.to_owned());
                                        })
                                        .on_submit(move |_: &str| advance(false)),
                                )
                                .child(tool_button("Close", "issue-find-close", move || {
                                    open.set(false)
                                })),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    text(move || {
                                        let count = hits.with(|hits| hits.len());
                                        if query.get().is_empty() {
                                            "Select text".to_owned()
                                        } else if count == 0 {
                                            "No matches".to_owned()
                                        } else {
                                            format!("{} of {count}", cursor.get() + 1)
                                        }
                                    })
                                    .test_id("issue-find-count")
                                    .tabular_nums()
                                    .flex_1(),
                                )
                                .child(tool_button("Previous", "issue-find-previous", move || {
                                    advance(true)
                                }))
                                .child(tool_button("Next", "issue-find-next", move || {
                                    advance(false)
                                })),
                        )
                        .child(dynamic(move || {
                            if query.get().is_empty() {
                                return scroll()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .child(
                                        view().selectable(true).child(
                                            text(thread.text.clone())
                                                .test_id("issue-select-thread")
                                                .w_full()
                                                .min_w(px(0.0))
                                                .line_height(nsh_core::LineHeight::Multiple(1.5))
                                                .select_text(),
                                        ),
                                    )
                                    .into_element();
                            }
                            let matches = hits.get();
                            let thread = thread.clone();
                            list(matches.len(), move |position| {
                                let matches = matches.clone();
                                let thread = thread.clone();
                                dynamic(move || {
                                    let index = position.index();
                                    thread.row(&matches[index], index == cursor.get())
                                })
                            })
                            .element_ref(&list_ref)
                            .test_id("issue-find-results")
                            .key(query.get())
                            .estimated_item_size(px(96.0))
                            .flex_1()
                            .min_h(px(0.0))
                            .into_element()
                        })),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folded_ranges_always_point_to_whole_original_characters() {
        let thread = Thread::index("K İxy café 💡".into(), vec![]);
        for (query, original) in [
            ("k", "K"),
            ("İ", "İ"),
            ("x", "x"),
            ("CAFÉ", "café"),
            ("💡", "💡"),
        ] {
            let matches = thread.matches(query);
            assert_eq!(matches.len(), 1);
            assert_eq!(&thread.text[matches[0].clone()], original);
        }
        for partial in ["i", "\u{307}", "\u{307}xy"] {
            assert!(thread.matches(partial).is_empty());
        }
    }
}
