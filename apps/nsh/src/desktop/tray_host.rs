//! A watcher can be running with no panel or it can reject our item. Check
//! both before hiding, and recover if the panel disappears while hidden.
use super::*;
use nsh_platform_linux::gtk4::{gio, glib, prelude::*};
use std::collections::HashMap;

pub(super) fn hide_or_quit(context: WorkspaceContext, desktop: Desktop) {
    desktop.owner.run(move || {
        spawn(async move {
            let available = background_task(registered).await == Some(true);
            if desktop.confirming.get_untracked() {
                return;
            }
            if !available {
                request_quit(context, desktop);
                return;
            }
            desktop.window.get().hide();
            loop {
                timer(Duration::from_secs(5)).await;
                if desktop
                    .window
                    .get()
                    .state()
                    .is_none_or(|state| state.visible || state.minimized)
                {
                    break;
                }
                if background_task(registered).await != Some(true) {
                    desktop.window.get().show();
                    break;
                }
            }
        });
    });
}

fn registered() -> bool {
    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    let Ok(reply) = bus.call_sync(
        Some(WATCHER),
        "/StatusNotifierWatcher",
        "org.freedesktop.DBus.Properties",
        "GetAll",
        Some(&(WATCHER,).to_variant()),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        750,
        gio::Cancellable::NONE,
    ) else {
        return false;
    };
    if reply.type_().as_str() != "(a{sv})" {
        return false;
    }
    let Some((properties,)) = reply.get::<(HashMap<String, glib::Variant>,)>() else {
        return false;
    };
    // Outside Flatpak, NSH registers org.kde.StatusNotifierItem-<pid>-<generation>.
    let prefix = format!("org.kde.StatusNotifierItem-{}-", std::process::id());
    properties
        .get("IsStatusNotifierHostRegistered")
        .and_then(glib::Variant::get::<bool>)
        == Some(true)
        && properties
            .get("RegisteredStatusNotifierItems")
            .filter(|items| items.type_().as_str() == "as")
            .and_then(glib::Variant::get::<Vec<String>>)
            .is_some_and(|items| items.iter().any(|item| item.starts_with(&prefix)))
}
