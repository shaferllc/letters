//! Letters: a small, quick mail app for Gmail, iCloud and Proton.

#![forbid(unsafe_code)]

mod agent;
mod ai;
mod aim;
mod app;
mod background;
mod backup;
mod bar;
mod bridge;
mod alike;
mod board;
mod brief;
mod cal;
mod check;
mod deck;
mod door;
mod person;
mod subs;
mod claude;
mod closes;
mod codes;
mod compose;
#[cfg(any(test, debug_assertions))]
mod demo;
mod event;
mod expire;
mod faces;
mod files;
mod found;
mod gate;
mod gist;
mod groups;
mod google;
mod heads;
mod help;
mod health;
mod home;
mod imap;
mod inside;
mod invites;
mod jot;
mod junk;
mod links;
mod lists;
mod lock;
mod mcp;
mod md;
mod message;
mod misses;
mod money;
mod menubar;
mod notices;
mod pages;
mod pass;
mod pick;
mod prefs;
mod promise;
mod provider;
mod quiet;
mod cells;
mod reading;
mod receipts;
mod road;
mod rules;
mod scene;
mod settings;
mod setup;
mod shelf;
mod slide;
mod smtp;
mod snips;
mod sorts;
mod spam;
mod store;
mod sync;
mod tabs;
#[cfg(test)]
mod tests;
mod theme;
mod thread;
mod tidy;
mod tls;
mod today;
mod tour;
mod ui;
mod updates;
mod web;
mod welcome;
mod wire;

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
        .keep_running()
        .on_close(|s: &mut App, tx: &mut Tx| {
            if !s.prefs.menu_bar {
                tx.quit();
            }
        })
        .on_focus(|s: &mut App, front, _| s.watch_focus(front))
        .on_popup_menu(|s: &mut App, request, _| s.menu = Some(request));
    menus(|_| true).into_iter().fold(app, rune::App::menu_item)
}

/// The menus, without what can't be done now.
pub fn menus(shows: impl Fn(&str) -> bool) -> Vec<MenuItem<App>> {
    let all: Vec<(&'static str, &'static str, MenuItem<App>)> = every_item().into_iter().filter(|(_, id, _)| id.is_empty() || shows(id)).collect();
    let mut out: Vec<(&'static str, &'static str, MenuItem<App>)> = Vec::new();
    for (menu, id, item) in all {
        // A line with nothing above it in its menu, or another line, has nothing to part.
        if id.is_empty() && out.last().is_none_or(|(m, i, _)| *m != menu || i.is_empty()) {
            continue;
        }
        if out.last().is_some_and(|(m, i, _)| *m != menu && i.is_empty()) {
            out.pop();
        }
        out.push((menu, id, item));
    }
    if out.last().is_some_and(|(_, i, _)| i.is_empty()) {
        out.pop();
    }
    out.into_iter().map(|(.., item)| item).collect()
}

/// Every item, with its menu and what it does.
fn every_item() -> Vec<(&'static str, &'static str, MenuItem<App>)> {
    macro_rules! item {
        ($menu:literal, $title:literal, $id:literal, $keys:literal) => {{
            let item = MenuItem::new($title, |s: &mut App, tx: &mut Tx| s.command($id, tx)).id($id).menu($menu);
            ($menu, $id, match $keys.parse::<Shortcut>() {
                Ok(keys) => item.key_equivalent(keys),
                Err(_) => item,
            })
        }};
    }
    let gap = |menu: &'static str| (menu, "", MenuItem::separator().menu(menu));
    vec![
        // With no menu named, it goes under the app's own name, where Mac apps keep it.
        {
            let item = MenuItem::new("Settings…", |s: &mut App, tx: &mut Tx| s.command("settings", tx)).id("settings");
            ("", "settings", match "cmd+,".parse::<Shortcut>() {
                Ok(keys) => item.key_equivalent(keys),
                Err(_) => item,
            })
        },
        ("", "news", MenuItem::new("What’s New", |s: &mut App, tx: &mut Tx| s.command("news", tx)).id("news")),
        ("", "look-for-update", MenuItem::new("Check for Updates…", |s: &mut App, tx: &mut Tx| s.command("look-for-update", tx)).id("look-for-update")),
        item!("File", "New Message", "write", "cmd+n"),
        item!("File", "New Message in a Small Window", "jot", ""),
        item!("File", "New Checklist…", "new-list", ""),
        item!("File", "New Rule…", "new-rule", ""),
        gap("File"),
        item!("File", "Check for Mail", "check", "cmd+r"),
        item!("File", "Add Account…", "add-account", "cmd+shift+n"),
        gap("File"),
        item!("File", "Attach Files…", "attach", "cmd+shift+a"),
        item!("File", "Send", "send", "cmd+enter"),
        item!("File", "Send Later…", "send-later", "cmd+shift+enter"),
        item!("Edit", "Copy Sign-In Code", "copy-code", "cmd+shift+c"),
        gap("Edit"),
        item!("Edit", "Search", "search", "cmd+f"),
        item!("Edit", "Search All Your Mail", "everywhere", "cmd+shift+f"),
        item!("View", "Today", "today", "cmd+t"),
        item!("View", "People", "tab-people", "cmd+1"),
        item!("View", "Invites", "tab-invites", "cmd+2"),
        item!("View", "Everything Else", "tab-rest", "cmd+3"),
        item!("View", "All", "tab-all", "cmd+4"),
        gap("View"),
        item!("View", "Group by Sender, or Don’t", "group", "cmd+g"),
        item!("View", "Fold All Groups", "fold-all", ""),
        item!("View", "Open All Groups", "unfold-all", ""),
        gap("View"),
        item!("View", "Drafts", "drafts", "cmd+shift+d"),
        item!("View", "Snoozed", "snoozed", ""),
        item!("View", "Junk", "junk", ""),
        item!("View", "Maybe Junk", "suspects", ""),
        gap("View"),
        item!("View", "Clear the Inbox", "pass", "cmd+shift+p"),
        item!("View", "Files", "files", ""),
        item!("View", "Subscriptions", "subs", ""),
        item!("View", "AI Activity", "ai", ""),
        item!("View", "Who Gets In", "gate", ""),
        item!("View", "Rules", "rules", ""),
        item!("View", "Activity", "activity", ""),
        item!("View", "Live Server Activity", "live", "cmd+shift+l"),
        gap("View"),
        item!("View", "This Week’s Reading", "issue", "cmd+ctrl+r"),
        item!("View", "Clips", "clips", ""),
        item!("View", "Roadmap", "road", ""),
        item!("View", "Only the Message, or Everything", "focus", "cmd+shift+m"),
        item!("View", "Lock Letters", "lock", "cmd+ctrl+l"),
        item!("View", "Find Anything…", "bar", "cmd+k"),
        item!("Message", "Reply", "reply", "cmd+shift+r"),
        item!("Message", "Reply All", "reply-all", ""),
        item!("Message", "Forward", "forward", "cmd+shift+j"),
        gap("Message"),
        item!("Message", "Archive", "archive", "cmd+e"),
        item!("Message", "Delete", "delete", "cmd+backspace"),
        item!("Message", "Delete and Block Sender", "block-gone", "cmd+shift+backspace"),
        item!("Message", "Snooze…", "snooze", ""),
        item!("Message", "Put Back", "undo-archive", "cmd+shift+z"),
        gap("Message"),
        item!("Message", "Mark as Read", "read", ""),
        item!("Message", "Mark as Unread", "unread", "cmd+u"),
        item!("Message", "Mark as Junk", "spam", ""),
        item!("Message", "Not Junk", "not-spam", ""),
        item!("Message", "Unsubscribe", "unsubscribe", ""),
        gap("Message"),
        item!("Message", "Archive Everything Listed", "archive-all", "cmd+shift+e"),
        item!("Message", "Sum Up With Claude", "gist", ""),
        item!("Message", "Pin to the Top, or Not", "pin", ""),
        item!("Message", "Everything With This Person", "person", "cmd+i"),
        item!("Message", "Add to Manifest", "to-board", "cmd+b"),
        item!("Message", "Categorize…", "sort", "cmd+l"),
        item!("Message", "Mute, or Not", "mute", ""),
        item!("Message", "Quick Look at the Files", "look", "cmd+y"),
        item!("Message", "Reader View, On or Off", "clean", ""),
        item!("Message", "Read Aloud, or Stop", "aloud", ""),
        item!("Message", "Note to Yourself…", "note", ""),
        item!("Message", "Call It Something Else…", "call", ""),
        item!("Message", "Read Together", "together", ""),
        item!("Message", "Translate, or Go Back", "translate", ""),
        item!("Message", "Copy Table for a Spreadsheet", "copy-table", ""),
        item!("Message", "Show Headers", "headers", "cmd+shift+h"),
        item!("Message", "Open on the Web", "web", "cmd+shift+o"),
        item!("Help", "Letters Help", "help", ""),
        item!("Help", "Tutorials", "tutorials", ""),
        item!("Help", "Keyboard Shortcuts", "keys", ""),
    ]
}

pub fn start() {
    let app = build(App::launch);
    let handle = app.handle();
    let app = app.on_ready(move |_| {
        mcp::listen(handle.clone());
        let clicked = handle.clone();
        rune_notify::on_click(move |c| {
            if let Some(code) = c.get("copy").map(ToString::to_string) {
                let id = c.get("message").and_then(|m| m.parse().ok()).unwrap_or_default();
                return clicked.update(move |app, tx| app.copy_code(id, &code, tx));
            }
            if c.get("update").is_some() {
                clicked.update(|app, tx| app.open_news(tx));
                return clicked.activate("");
            }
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

#[cfg(test)]
mod menu_tests {
    #[test]
    fn no_two_menu_items_have_the_same_keys() {
        let text = include_str!("lib.rs");
        let mut keys: Vec<&str> = text.lines().map(str::trim).filter(|l| l.starts_with("item!(")).filter_map(|l| l.trim_end_matches("),").rsplit('"').nth(1)).filter(|k| !k.is_empty()).collect();
        let n = keys.len();
        assert!(n > 25);
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }
}
