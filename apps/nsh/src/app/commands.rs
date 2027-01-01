//! A local, keyboard-first palette. No write actions are registered here.
use super::*;
use nsh_base::{CommandItem, command, dialog};

pub(super) fn trigger(open: Signal<bool>, desktop: bool) -> AnyElement {
    let shortcut = nsh_core::element::key_label("mod+k");
    let mut trigger = view()
        .role(AccessibilityRole::Button)
        .focusable(true)
        .test_id("open-command-palette")
        .label("Open command palette")
        .tooltip(crate::layout::hint(format!(
            "Search issues and commands ({shortcut})"
        )))
        .min_h(px(if desktop { 30.0 } else { 44.0 }))
        .min_w(px(44.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .px_2()
        .rounded_md()
        .text_color(SECONDARY_TEXT)
        .app_class(
            "hover:bg-muted active:bg-border focus-visible:ring-2 focus-visible:ring-primary",
        )
        .child(shell_icon(ShellIcon::Search))
        .on_press(move |_: &()| open.set(true));
    if desktop {
        trigger = trigger.child(text("Commands").text_size(px(13.0))).child(
            text(shortcut)
                .test_id("command-shortcut")
                .tabular_nums()
                .text_size(px(12.0))
                .bg(SUBTLE)
                .rounded_sm()
                .border_1()
                .border_color(HAIRLINE)
                .px_1()
                .py(px(1.0)),
        );
    }
    trigger.into_element()
}

fn items(context: WorkspaceContext) -> Vec<CommandItem> {
    let mut items = vec![
        CommandItem::new("issues", "Issues").group("Go to"),
        CommandItem::new("updates", "Activity").group("Go to"),
        CommandItem::new("team", "Team tracker").group("Go to"),
        CommandItem::new("settings", "Settings").group("Go to"),
        CommandItem::new("refresh", "Refresh Jira").group("Actions"),
        CommandItem::new("refresh-team", "Refresh team").group("Actions"),
    ];
    let mut seen = HashSet::new();
    for cache in [context.cached, context.team_cached] {
        cache.with_untracked(|cache| {
            for issue in &cache.issues {
                if seen.insert(issue.id.clone()) {
                    items.push(
                        CommandItem::new(
                            format!("issue:{}", issue.id),
                            format!("{}  {}", issue.key, issue.summary),
                        )
                        .group("Cached issues"),
                    );
                }
            }
        });
    }
    items
}

fn run(context: WorkspaceContext, section: Signal<Section>, id: &str) {
    let actions = context.actions.get();
    match id {
        "issues" => section.set(Section::Issues),
        "updates" => section.set(Section::Updates),
        "team" => section.set(Section::Team),
        "settings" => section.set(Section::Settings),
        "refresh" => (actions.refresh)(),
        "refresh-team" => (actions.refresh_team)(),
        _ => {
            let Some(id) = id.strip_prefix("issue:") else {
                return;
            };
            let issue = [context.cached, context.team_cached]
                .into_iter()
                .find_map(|cache| {
                    cache.with_untracked(|cache| {
                        cache
                            .issues
                            .iter()
                            .find(|issue| issue.id.as_str() == id)
                            .map(|issue| issue.id.clone())
                    })
                });
            if let Some(issue) = issue {
                (actions.open_issue)(issue);
            } else {
                context
                    .status
                    .set("This issue is no longer cached.".to_owned());
            }
        }
    }
}

pub(super) fn palette(
    context: WorkspaceContext,
    section: Signal<Section>,
    open: Signal<bool>,
) -> impl IntoElement {
    dynamic(move || {
        if !open.get() {
            return view().into_element();
        }
        dialog()
            .label("Command palette")
            .animation(ModalAnimation::None)
            .close_on_escape(true)
            .on_cancel(move |_: &()| open.set(false))
            .child(
                view()
                    .size_full()
                    .bg(rgba(0x00000066))
                    .items_center()
                    .justify_center()
                    .p_4()
                    .child(
                        command()
                            .test_id("command-palette")
                            .items(items(context))
                            .accessibility_label("Commands")
                            .search_accessibility_label("Search issues and commands")
                            .placeholder("Search issues and commands")
                            .auto_focus(true)
                            .w_full()
                            .max_w(px(560.))
                            .max_h(relative(0.8))
                            .rounded_lg()
                            .border_1()
                            .border_color(HAIRLINE)
                            .bg(PANEL)
                            .text_color(move || nsh_base::theme().foreground)
                            .search_bar_class(Some("flex-row items-center gap-2 px-4 py-3 border-b border-border".into()))
                            .search_class(Some("flex-1 min-w-0 text-foreground".into()))
                            .search_prefix(shell_icon(ShellIcon::Search))
                            .search_suffix(
                                button()
                                    .accessibility_label("Close command palette")
                                    .min_h(px(28.0))
                                    .items_center()
                                    .justify_center()
                                    .bg(SUBTLE)
                                    .text_color(SECONDARY_TEXT)
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .app_class("hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary")
                                    .child(text("Close").text_size(px(12.)))
                                    .on_press(move || open.set(false))
                            )
                            .list_class(Some("max-h-80 p-2".into()))
                            .group_class(Some(
                                "px-2 py-1 text-xs font-semibold text-muted-foreground".into(),
                            ))
                            .item_class(Some("px-2 py-2 rounded-md focus:bg-muted".into()))
                            .empty(text("No matching issues or commands").p_4())
                            .on_select(move |id: &SharedString| {
                                open.set(false);
                                run(context, section, id);
                            })
                            .on_cancel(move || open.set(false)),
                    ),
            )
            .into_element()
    })
}
