//! One keyboard stop for the virtual list, independent of row recycling.

use jira_domain::IssueId;
use nsh_core::{keymap::When, prelude::*};

use super::{StatusFilter, WorkspaceContext, filter::SearchEntry, filter_issues, issue_row};

#[derive(Clone, Copy)]
struct Results {
    index: Memo<Vec<SearchEntry>>,
    matches: Memo<Vec<usize>>,
}

impl Results {
    fn new(context: WorkspaceContext, query: Signal<String>, filter: Signal<StatusFilter>) -> Self {
        let index = computed(move || {
            context.cached.with(|cache| {
                cache
                    .issues
                    .iter()
                    .map(SearchEntry::from)
                    .collect::<Vec<_>>()
            })
        });
        let matches = computed(move || {
            index.with(|index| query.with(|query| filter_issues(index, filter.get(), query)))
        });
        Self { index, matches }
    }

    fn position(self, id: &IssueId) -> Option<usize> {
        self.index.with_untracked(|index| {
            self.matches
                .with_untracked(|rows| rows.iter().position(|&i| index[i].id.as_ref() == id))
        })
    }

    fn target(self, key: &str, current: Option<IssueId>) -> Option<(usize, IssueId)> {
        let last = self.matches.with_untracked(Vec::len).checked_sub(1)?;
        let current = current.as_ref().and_then(|id| self.position(id));
        let row = match key {
            "home" => 0,
            "end" => last,
            "down" => current.map_or(0, |i| (i + 1).min(last)),
            "up" => current.map_or(last, |i| i.saturating_sub(1)),
            _ => current.unwrap_or(0),
        };
        let i = self.matches.with_untracked(|rows| rows[row]);
        Some((
            row,
            self.index.with_untracked(|index| (*index[i].id).clone()),
        ))
    }
}

/// The compact list has its own cursor until Enter opens the detail page.
/// On a split screen the detail pane follows keyboard selection directly.
pub(super) fn issue_list(
    context: WorkspaceContext,
    query: Signal<String>,
    filter: Signal<StatusFilter>,
    selected: Signal<Option<IssueId>>,
    compact: Memo<bool>,
    open: impl Fn(IssueId) + Copy + 'static,
) -> impl IntoElement {
    let results = Results::new(context, query, filter);
    let cursor = signal(selected.get_untracked());
    effect(move || cursor.set(selected.get()));

    let root = element_ref();
    let list_ref = element_ref();
    let focused = signal(false);
    let active_row = signal(None::<ElementRef>);
    let visible = stored(None::<(usize, usize)>);
    let reveal = move |row: usize| {
        let alignment = match visible.get() {
            Some((first, last)) if (first..=last).contains(&row) => return,
            Some((first, _)) if row < first => 0.0,
            _ if row == 0 => 0.0,
            _ => 1.0,
        };
        list_ref.scroll_to_index(row as u32, Percentage(alignment), px(0.0), false);
    };
    effect(move || {
        if !focused.get() {
            return;
        }
        for key in ["down", "up", "home", "end", "enter", "space"] {
            on_key_with(
                key,
                KeyOptions {
                    when: When::NotEditing,
                    for_focus: true,
                    repeat: matches!(key, "up" | "down"),
                    ..KeyOptions::default()
                },
                move |key| {
                    let Some((row, id)) = results.target(key, cursor.get_untracked()) else {
                        return;
                    };
                    reveal(row);
                    cursor.set(Some(id.clone()));
                    let should_open = if compact.get_untracked() {
                        matches!(key, "enter" | "space")
                    } else {
                        selected.get_untracked().as_ref() != Some(&id)
                    };
                    if should_open {
                        open(id);
                    }
                },
            );
        }
    });

    let rows = list(
        move || results.matches.with(Vec::len),
        move |position| {
            // An old position can outlive its key during a filter change.
            let source = computed(move || {
                results
                    .matches
                    .with(|rows| rows.get(position.index()).copied())
            });
            dynamic(move || {
                let source = source.get()?;
                let issue = context
                    .cached
                    .with(|cache| cache.issues.get(source).cloned())?;
                let id = issue.id.clone();
                let lit = computed(move || cursor.with(|cursor| cursor.as_ref() == Some(&id)));
                let row = element_ref();
                effect(move || {
                    if lit.get() {
                        active_row.set(Some(row));
                        cleanup(move || {
                            if active_row.try_get() == Some(Some(row)) {
                                active_row.set(None);
                            }
                        });
                    }
                });
                let id = issue.id.clone();
                Some(
                    issue_row(issue, cursor, context.users, move || {
                        root.focus();
                        cursor.set(Some(id.clone()));
                        open(id.clone());
                    })
                    .element_ref(&row)
                    .project_focused(move || focused.get() && lit.get()),
                )
            })
        },
    )
    .test_id("issue-list-rows")
    .element_ref(&list_ref)
    .bounces(|| !reduce_motion())
    .keys(move || {
        results.index.with(|index| {
            results.matches.with(|rows| {
                rows.iter()
                    .map(|&i| index[i].id.clone())
                    .collect::<Vec<_>>()
            })
        })
    })
    .viewability(Viewability {
        item_visible_threshold: Some(Percentage(1.0)),
        ..Viewability::default()
    })
    .on_viewable_items_change(move |items: &ViewableItems| {
        visible.replace(items.viewable);
    })
    .flex_1()
    .min_h(px(0.0));

    view()
        .test_id("issue-list")
        .role(AccessibilityRole::Listbox)
        .label("Issues")
        .element_ref(&root)
        .focusable(move || results.matches.with(|rows| !rows.is_empty()))
        .accessibility_active_descendant(active_row)
        .on_focus(move || {
            focused.set(true);
            if let Some(id) = cursor.get_untracked()
                && let Some(row) = results.position(&id)
            {
                reveal(row);
            }
        })
        .on_blur(move || focused.set(false))
        .app_class("focus-visible:ring-2 focus-visible:ring-primary")
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(
            when(
                move || results.matches.with(Vec::is_empty),
                move || {
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .items_center()
                        .justify_center()
                        .px_4()
                        .gap_1()
                        .child(
                            text(move || {
                                if results.index.with(Vec::is_empty) {
                                    "No cached issues"
                                } else {
                                    "No matching issues"
                                }
                            })
                            .font_weight(FontWeight(600)),
                        )
                        .child(
                            text(move || {
                                if results.index.with(Vec::is_empty) {
                                    "Refresh Jira to check for new issues."
                                } else {
                                    "Try another search or change the status filters."
                                }
                            })
                            .text_center()
                            .text_size(px(13.0))
                            .text_color(crate::layout::SECONDARY_TEXT),
                        )
                },
            )
            .otherwise(move || rows.clone()),
        )
}

#[cfg(all(test, feature = "ui-automation"))]
mod tests {
    use super::*;
    use crate::sample_data::sample_issues;
    use jira_domain::{Issue, IssueKey};
    use nsh_core::{
        Size,
        platform::{Idiom, Os},
    };
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::{Headless, windowed_root};
    use std::time::Instant;

    fn issues(count: usize) -> Vec<Issue> {
        let template = sample_issues().remove(0);
        (1..=count)
            .map(|i| {
                let mut issue = template.clone();
                issue.id = IssueId::new(i.to_string()).expect("fixture ID");
                issue.key = IssueKey::new(format!("LIST-{i}")).expect("fixture key");
                issue.summary = format!("Review update {i}");
                issue
            })
            .collect()
    }

    fn fixture(compact: bool, count: usize) -> impl IntoElement {
        let context = WorkspaceContext::new();
        context.cached.update(|cache| cache.issues = issues(count));
        let query = signal(String::new());
        let selected = signal(None::<IssueId>);
        view()
            .flex_col()
            .flex_1()
            .child(issue_list(
                context,
                query,
                signal(StatusFilter::ALL),
                selected,
                computed(move || compact),
                move |id| selected.set(Some(id)),
            ))
            .child(text(move || {
                selected
                    .get()
                    .map_or_else(|| "None open".to_owned(), |id| format!("Opened {id}"))
            }))
            .child(
                nsh_base::button()
                    .accessibility_label("Filter results")
                    .child(text("Filter results"))
                    .on_press(move || query.set("list-7".to_owned())),
            )
            .child(super::super::search_field(
                query,
                context.issue_state.lookup,
            ))
    }

    #[component]
    fn Split() -> impl IntoElement {
        fixture(false, 80)
    }

    #[component]
    fn Compact() -> impl IntoElement {
        fixture(true, 80)
    }

    #[component]
    fn Large() -> impl IntoElement {
        fixture(false, 10_000)
    }

    fn start(root: Root, os: Os) -> Headless {
        let mut config = EngineConfig::new(root);
        config.viewport = Size::new(px(375.0), px(540.0));
        config.environment.window = config.viewport;
        config.environment.os = os;
        config.environment.idiom = Idiom::Desktop;
        config.content_culling = true;
        crate::ui_test::start(config).expect("isolated list fixture")
    }

    fn assert_selected(app: &Headless, index: usize) -> Result<(), String> {
        let label = format!("Open LIST-{index}: Review update {index}");
        assert!(app.screen().selected(&format!("label:{label}"))?, "{label}");
        let nodes = app.screen().layout_nodes();
        let bounds = |id: &str| {
            nodes
                .iter()
                .find(|n| n.test_id.as_deref() == Some(id) && !n.hidden)
                .unwrap_or_else(|| panic!("visible {id}"))
                .bounds
        };
        let list = bounds("issue-list");
        let row = bounds(&format!("issue-row-LIST-{index}"));
        assert!(row.size.height.0 > 0.0);
        assert!(
            row.origin.y.0 >= list.origin.y.0 - 1.0,
            "{row:?} above {list:?}"
        );
        assert!(
            row.origin.y.0 + row.size.height.0 <= list.origin.y.0 + list.size.height.0 + 1.0,
            "{row:?} below {list:?}"
        );
        assert!(row.size.width.0 <= list.size.width.0 + 1.0);
        Ok(())
    }

    #[test]
    fn keyboard_scrolls_to_both_ends_and_tab_leaves_the_list() -> Result<(), String> {
        for os in [Os::MacOs, Os::Linux] {
            let mut app = start(windowed_root::<Split>(), os);
            app.wait_for("id:issue-list")?;
            app.press_key("tab")?;
            for (key, i) in [
                ("down", 1),
                ("down", 2),
                ("end", 80),
                ("up", 79),
                ("home", 1),
                ("up", 1),
            ] {
                app.press_key(key)?;
                assert_selected(&app, i)?;
                assert!(app.screen().matches(&format!("text:Opened {i}"))?);
            }
            app.press_key("tab")?;
            app.press_key("enter")?;
            assert_eq!(app.screen().input_text("id:issues-search")?, Some("list-7"));
            app.press_key("shift+tab")?;
            app.press_key("down")?;
            assert_selected(&app, 7)?;
            app.press_key("down")?;
            assert_selected(&app, 70)?;
        }
        Ok(())
    }

    #[test]
    fn compact_cursor_waits_for_activation_and_follows_mouse_selection() -> Result<(), String> {
        for os in [Os::MacOs, Os::Linux] {
            let mut app = start(windowed_root::<Compact>(), os);
            app.wait_for("id:issue-row-LIST-1")?;
            app.press_key("tab")?;
            app.press_key("end")?;
            assert_selected(&app, 80)?;
            assert!(app.screen().matches("text:None open")?);
            app.press_key("enter")?;
            assert!(app.screen().matches("text:Opened 80")?);
            app.press_key("home")?;
            app.press("id:issue-row-LIST-2")?;
            app.press_key("down")?;
            assert_selected(&app, 3)?;
            assert!(app.screen().matches("text:Opened 2")?);
        }
        Ok(())
    }

    #[test]
    fn filtering_retains_the_mounted_row_and_its_selection() -> Result<(), String> {
        let mut app = start(windowed_root::<Split>(), Os::Linux);
        app.wait_for("id:issue-row-LIST-2")?;
        app.press("id:issue-row-LIST-2")?;
        let row_id = |app: &Headless| {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("issue-row-LIST-2"))
                .expect("matching row stays mounted")
                .id
        };
        let before = row_id(&app);
        app.type_text("id:issues-search", "  UPDATE 2  ")?;
        assert!(!app.screen().matches("id:issue-row-LIST-1")?);
        assert_selected(&app, 2)?;
        assert_eq!(row_id(&app), before);
        app.clear("id:issues-search")?;
        assert_eq!(row_id(&app), before);
        assert_selected(&app, 2)?;
        Ok(())
    }

    #[test]
    fn pointer_hint_identifies_the_row_and_empty_search_recovers() -> Result<(), String> {
        let mut app = start(windowed_root::<Split>(), Os::MacOs);
        app.wait_for("id:issue-row-LIST-1")?;
        app.hover("id:issue-row-LIST-1")?;
        app.wait(std::time::Duration::from_millis(600))?;
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|text| text.starts_with("LIST-1 · In Progress · ")
                    && text.ends_with("Review update 1"))
        );
        app.type_text("id:issues-search", "No such result")?;
        app.wait_for("text:No matching issues")?;
        assert!(
            app.screen()
                .matches("text:Try another search or change the status filters.")?
        );
        assert!(!app.screen().matches("id:issue-row-LIST-1")?);
        app.clear("id:issues-search")?;
        app.wait_for("id:issue-row-LIST-1")?;
        Ok(())
    }

    #[test]
    fn split_screen_pointer_then_arrows_open_the_matching_detail() -> Result<(), String> {
        let mut config = EngineConfig::new(windowed_root::<crate::fixtures::WorkspaceRoot>());
        config.viewport = Size::new(px(1440.0), px(900.0));
        config.environment.window = config.viewport;
        config.environment.os = Os::MacOs;
        config.environment.idiom = Idiom::Desktop;
        let mut app = crate::ui_test::start(config).expect("isolated workspace fixture");
        app.wait_for("id:issue-row-DESK-184")?;
        app.wait_for("label:Select an issue or find an exact Jira key.")?;
        let nodes = app.screen().layout_nodes();
        let bounds = |id: &str| {
            nodes
                .iter()
                .find(|node| node.test_id.as_deref() == Some(id) && !node.hidden)
                .unwrap_or_else(|| panic!("visible {id}"))
                .bounds
        };
        let reader = bounds("issue-reader-empty");
        let prompt = bounds("issue-reader-prompt");
        assert!(reader.size.width.0 >= 320.0 && reader.size.height.0 > 400.0);
        assert!(
            (prompt.origin.x.0 + prompt.size.width.0 / 2.0
                - reader.origin.x.0
                - reader.size.width.0 / 2.0)
                .abs()
                < 2.0
        );
        assert!((prompt.origin.y.0 - reader.origin.y.0 - reader.size.height.0 / 2.0).abs() < 50.0);
        app.press("id:issue-row-DESK-184")?;
        assert!(!app.screen().matches("id:issue-reader-empty")?);
        app.press_key("down")?;
        assert!(app.screen().selected("id:issue-row-DESK-179")?);
        app.wait_for("id:issue-detail-heading")?;
        let heading = |app: &Headless| {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|node| node.test_id.as_deref() == Some("issue-detail-heading"))
                .and_then(|node| node.text)
                .expect("visible detail heading")
                .text
                .text
                .clone()
        };
        assert_eq!(heading(&app), "Package the Wayland build as an AppImage");
        app.press_key("up")?;
        assert!(app.screen().selected("id:issue-row-DESK-184")?);
        assert_eq!(
            heading(&app),
            "Surface Jira update notifications in the desktop feed"
        );
        Ok(())
    }

    #[test]
    #[ignore = "manual local comparison of cloned results and indexed lookups"]
    fn large_issue_filter_cost() {
        let issues = issues(10_000);
        let queries = [
            "l",
            "li",
            "lis",
            "list",
            "list-",
            "list-9",
            "list-99",
            "list-999",
            "list-9999",
        ];
        // The old list cloned each match after searching the cache. Exclude
        // the old whole-cache clone and NSH layout from this comparison.
        let start = Instant::now();
        let baseline = queries.map(|query| {
            let rows: Vec<_> = issues
                .iter()
                .filter(|issue| {
                    issue.key.as_str().to_ascii_lowercase().contains(query)
                        || issue.summary.to_ascii_lowercase().contains(query)
                })
                .cloned()
                .collect();
            std::hint::black_box(&rows).len()
        });
        let cloning = start.elapsed();
        let start = Instant::now();
        let index = issues.iter().map(SearchEntry::from).collect::<Vec<_>>();
        let building = start.elapsed();
        let start = Instant::now();
        let indexed = queries.map(|query| {
            let rows = filter_issues(&index, StatusFilter::ALL, query);
            std::hint::black_box(&rows).len()
        });
        let filtering = start.elapsed();
        assert_eq!(baseline, indexed);
        eprintln!(
            "10k issues, nine query prefixes: clone matches {cloning:?}, build index {building:?}, filter indices {filtering:?}"
        );
    }

    #[test]
    #[ignore = "manual local issue-list measurements, no timing threshold"]
    fn large_issue_list_typing_and_scrolling() -> Result<(), String> {
        let mut app = start(windowed_root::<Large>(), Os::MacOs);
        app.wait_for("id:issue-row-LIST-1")?;
        let start = Instant::now();
        for key in ["l", "i", "s", "t", "-", "9", "9", "9", "9"] {
            app.type_text("id:issues-search", key)?;
        }
        app.wait_for("id:issue-row-LIST-9999")?;
        let typing = start.elapsed();
        app.clear("id:issues-search")?;
        let start = Instant::now();
        for _ in 0..10 {
            app.scroll("id:issue-list-rows", px(150.0))?;
        }
        let scrolling = start.elapsed();
        let mounted = app
            .screen()
            .layout_nodes()
            .iter()
            .filter(|node| {
                node.test_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with("issue-row-"))
            })
            .count();
        assert!(
            (1..100).contains(&mounted),
            "bounded mounted rows: {mounted}"
        );
        eprintln!(
            "10k issues, headless 375×540, nine keys: {typing:?}, ten 150pt scrolls: {scrolling:?}, {mounted} mounted rows"
        );
        Ok(())
    }
}
