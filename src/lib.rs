//! Letters: a small, quick mail app for Gmail, iCloud and Proton.

#![forbid(unsafe_code)]

mod agent;
mod app;
mod background;
mod bar;
mod brief;
mod claude;
mod compose;
#[cfg(any(test, debug_assertions))]
mod demo;
mod event;
mod faces;
mod files;
mod imap;
mod invites;
mod lists;
mod mcp;
mod message;
mod money;
mod notices;
mod pages;
mod pick;
mod provider;
mod rules;
mod setup;
mod slide;
mod smtp;
mod spam;
mod store;
mod sync;
mod tabs;
#[cfg(test)]
mod tests;
mod theme;
mod tidy;
mod tls;
mod ui;
mod web;
mod welcome;

use app::App;
use rune::{AppSpec, MenuItem, Shortcut, Titlebar, Tx};

fn spec(init: fn() -> App) -> AppSpec<App> {
    AppSpec {
        min_size: Some((860.0, 480.0)),
        families: if cfg!(target_os = "macos") {
            ("system-ui", "ui-monospace")
        } else {
            ("Inter", "ui-monospace")
        },
        poll: Some(App::poll),
        on_key: Some(App::key),
        #[cfg(debug_assertions)]
        scenes: demo::SCENES,
        ..AppSpec::new("Letters", (1200.0, 780.0), init, ui::view)
    }
}

fn build(init: fn() -> App) -> rune::App<App> {
    let app = rune::App::new(spec(init))
        .titlebar(Titlebar::new(ui::BAR_H))
        .on_popup_menu(|s: &mut App, request, _| s.menu = Some(request));
    menus().into_iter().fold(app, rune::App::menu_item)
}

fn menus() -> Vec<MenuItem<App>> {
    macro_rules! item {
        ($menu:literal, $title:literal, $id:literal, $keys:literal) => {{
            let item = MenuItem::new($title, |s: &mut App, tx: &mut Tx| s.command($id, tx)).id($id).menu($menu);
            match $keys.parse::<Shortcut>() {
                Ok(keys) => item.key_equivalent(keys),
                Err(_) => item,
            }
        }};
    }
    vec![
        item!("Mailbox", "New Message", "write", "cmd+n"),
        item!("Mailbox", "Check for Mail", "check", "cmd+r"),
        item!("Mailbox", "Search", "search", "cmd+f"),
        item!("Mailbox", "Search All Your Mail", "everywhere", "cmd+shift+f"),
        item!("Mailbox", "All Mail", "inbox", "cmd+0"),
        item!("Mailbox", "People", "tab-people", "cmd+1"),
        item!("Mailbox", "Invites", "tab-invites", "cmd+2"),
        item!("Mailbox", "News", "tab-news", "cmd+3"),
        item!("Mailbox", "Alerts", "tab-alerts", "cmd+4"),
        item!("Mailbox", "All", "tab-all", "cmd+5"),
        MenuItem::separator().menu("Mailbox"),
        item!("Mailbox", "Drafts", "drafts", "cmd+shift+d"),
        item!("Mailbox", "Rules", "rules", ""),
        item!("Mailbox", "Settings…", "settings", "cmd+,"),
        item!("Mailbox", "Activity", "activity", ""),
        item!("Mailbox", "New Checklist…", "new-list", ""),
        item!("Mailbox", "Brief", "brief", "cmd+b"),
        item!("Mailbox", "Ask Your Mail", "ask", ""),
        item!("Mailbox", "Bills and Deliveries", "money", ""),
        MenuItem::separator().menu("Mailbox"),
        item!("Mailbox", "Find Anything…", "bar", "cmd+k"),
        MenuItem::separator().menu("Mailbox"),
        item!("Mailbox", "Archive Everything Listed", "archive-all", "cmd+shift+e"),
        MenuItem::separator().menu("Mailbox"),
        item!("Mailbox", "Add Account…", "add-account", "cmd+shift+n"),
        item!("Conversation", "Reply", "reply", "cmd+shift+r"),
        item!("Conversation", "Reply All", "reply-all", ""),
        item!("Conversation", "Send", "send", "cmd+enter"),
        item!("Conversation", "Send Later…", "send-later", "cmd+shift+enter"),
        MenuItem::separator().menu("Conversation"),
        item!("Conversation", "Forward", "forward", "cmd+shift+j"),
        item!("Conversation", "Attach Files…", "attach", "cmd+shift+a"),
        MenuItem::separator().menu("Conversation"),
        item!("Conversation", "Archive", "archive", "cmd+e"),
        item!("Conversation", "Delete", "delete", "cmd+backspace"),
        item!("Conversation", "Report Spam", "spam", ""),
        item!("Conversation", "Not Spam", "not-spam", ""),
        item!("Conversation", "Undo Archive", "undo-archive", "cmd+shift+z"),
        item!("Conversation", "Mark as Read", "read", ""),
        item!("Conversation", "Mark as Unread", "unread", "cmd+u"),
        item!("Conversation", "Select All", "pick-all", ""),
        MenuItem::separator().menu("Conversation"),
        item!("Conversation", "Open on the Web", "web", "cmd+shift+o"),
    ]
}

pub fn start() {
    let app = build(App::launch);
    let handle = app.handle();
    let app = app.on_ready(move |_| {
        mcp::listen(handle.clone());
        let clicked = handle.clone();
        rune_notify::on_click(move |c| {
            let thread = c.get("thread").and_then(|t| t.parse().ok());
            clicked.update(move |app, tx| {
                if let Some(t) = thread {
                    app.choose(None, tx);
                    app.show(t, tx);
                }
            });
            clicked.activate("");
        });
        let me = handle.clone();
        handle.update(move |app, _| app.ready(me));
    });
    if std::env::args().any(|a| a == mcp::BEHIND) {
        app.open_inactive().run();
    } else {
        app.run();
    }
}

/// Does what the rules say while the app is closed.
pub fn tend() {
    background::tend();
}

/// Serves Letters to a local agent over standard input and output.
pub fn serve_mcp() {
    mcp::serve();
}
