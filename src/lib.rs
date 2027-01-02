//! Letters: a small, quick mail app for Gmail, iCloud and Proton.

#![forbid(unsafe_code)]

mod agenda;
mod agent;
mod ai;
mod aim;
mod api;
mod app;
mod back;
mod background;
mod backup;
mod bar;
mod book;
mod bridge;
mod alike;
mod board;
mod breach;
mod brief;
mod bulky;
mod cal;
mod card;
mod chat;
mod check;
mod crash;
mod deck;
mod door;
mod pen;
mod person;
mod subs;
mod claude;
mod closes;
mod codes;
mod compose;
// What ships uses a little of it, for the practice inbox.
mod date;
mod diary;
mod mess;
mod keys;
mod leave;
mod kinds;
mod mine;
#[cfg_attr(not(any(test, debug_assertions)), allow(dead_code))]
mod demo;
mod desk;
mod event;
mod expire;
mod faces;
mod facts;
mod feeds;
mod files;
mod folk;
mod found;
mod gate;
mod gist;
mod glance;
mod groups;
mod google;
mod hat;
mod heads;
mod hero;
mod help;
mod health;
mod here;
mod home;
mod hours;
mod imap;
mod ink;
mod inside;
mod invites;
mod jot;
mod junk;
mod reach;
mod lists;
mod lively;
mod guard;
mod kin;
mod look;
mod seek;
mod seal;
mod shut;
mod trove;
mod visit;
mod wary;
mod shy;
mod wish;
mod with;
mod lock;
mod mcp;
mod md;
mod message;
mod mind;
mod misses;
mod dev;
mod dmarc;
mod ear;
mod links;
mod money;
mod tune;
mod menubar;
mod notices;
mod pages;
mod pass;
mod perch;
mod pick;
mod phone;
mod piles;
mod places;
mod plan;
mod profiles;
mod offline;
mod own;
mod practice;
mod prefs;
mod promise;
mod purse;
mod provider;
mod quiet;
mod quit;
mod cells;
mod reading;
mod receipts;
mod ring;
mod road;
mod room;
mod rss;
mod rules;
mod scene;
mod scout;
mod servers;
mod settings;
mod setup;
mod share;
mod shelf;
mod shape;
mod craft;
mod plot;
mod sheet;
mod show;
mod side;
mod slate;
mod slide;
mod smtp;
mod snips;
mod sorts;
mod spam;
mod spare;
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
mod well;
mod trip;
mod tryout;
mod sweep;
mod week;
mod wheel;
mod welcome;
mod whose;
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
        .turn_scope_with_key(|s: &mut App, key| s.enter_window(key), |s: &mut App, key| s.leave_window(key))
        .on_focus(|s: &mut App, front, tx| {
            s.watch_focus(front);
            s.shut_after(front, app::now(), tx);
        })
        .on_modifiers(|s: &mut App, mods, _| s.picks_more = mods.shift || mods.cmd)
        .on_popup_menu(|s: &mut App, request, _| s.menu = Some(request));
    menus(|_| true, |_| None, |_| None).into_iter().fold(app, rune::App::menu_item)
}

/// The menus, without what can't be done now.
pub fn menus(shows: impl Fn(&str) -> bool, way: impl Fn(&str) -> Option<mine::Way>, key: impl Fn(&str) -> Option<String>) -> Vec<MenuItem<App>> {
    let mut all: Vec<(&'static str, &'static str, MenuItem<App>)> = Vec::new();
    let mut from = every_item().into_iter().peekable();
    while let Some(first) = from.next() {
        let menu = first.0;
        let mut these = vec![first];
        while let Some(next) = from.next_if(|(m, ..)| *m == menu) {
            these.push(next);
        }
        if let Some(w) = way(menu) {
            // A line goes by how many came before it.
            let mut lines = 0;
            let mut named: Vec<(String, _)> = these.into_iter().map(|x| (if x.1.is_empty() { lines += 1; format!("-{lines}") } else { x.1.to_string() }, x)).collect();
            named.retain(|(id, _)| !w.off.contains(id));
            named.sort_by_key(|(id, _)| w.order.iter().position(|o| o == id).unwrap_or(usize::MAX));
            these = named.into_iter().map(|(_, x)| x).collect();
        }
        all.extend(these.into_iter().filter(|(_, id, _)| id.is_empty() || shows(id)).map(|(m, id, item)| match key(id).and_then(|k| k.parse::<Shortcut>().ok()) {
            Some(k) => (m, id, item.key_equivalent(k)),
            None => (m, id, item),
        }));
    }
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

/// What's in a menu, by id and name, with its lines.
pub fn mac_items(menu: &str) -> Vec<(String, String)> {
    let mut lines = 0;
    every_item().into_iter().filter(|(m, ..)| *m == menu).map(|(_, id, item)| if id.is_empty() { lines += 1; (format!("-{lines}"), "Line".into()) } else { (id.into(), item.title().to_string()) }).collect()
}

/// Everything in the menus: where it is, what it does, its name and its shortcut.
pub fn mac_keys() -> Vec<(&'static str, &'static str, String, &'static str)> {
    every_item().into_iter().filter(|(_, id, _)| !id.is_empty()).map(|(m, id, item)| (m, id, item.title().to_string(), every_key(id))).collect()
}

/// The shortcut an item comes with.
fn every_key(id: &str) -> &'static str {
    match id {
        "settings" => "cmd+,",
        "join-next" => "",
        "side-next" => "cmd+ctrl+s",
        "write" => "cmd+n",
        "own-window" => "cmd+ctrl+o",
        "check" => "cmd+r",
        "add-account" => "cmd+shift+n",
        "attach" => "cmd+shift+a",
        "dictate" => "cmd+shift+i",
        "send" => "cmd+enter",
        "send-later" => "cmd+shift+enter",
        "copy-code" => "cmd+shift+c",
        "search" => "cmd+f",
        "everywhere" => "cmd+shift+f",
        "bar" => "cmd+k",
        "talk" => "cmd+shift+k",
        "tab-people" => "cmd+1",
        "tab-invites" => "cmd+2",
        "tab-rest" => "cmd+3",
        "tab-all" => "cmd+4",
        "group" => "cmd+g",
        "focus" => "cmd+shift+m",
        "lock" => "cmd+ctrl+l",
        "today" => "cmd+t",
        "pass" => "cmd+shift+p",
        "issue" => "cmd+ctrl+r",
        "drafts" => "cmd+shift+d",
        "next-profile" => "cmd+shift+u",
        "live" => "cmd+shift+l",
        "reply" => "cmd+shift+r",
        "forward" => "cmd+shift+j",
        "archive" => "cmd+e",
        "delete" => "cmd+backspace",
        "undo-archive" => "cmd+shift+z",
        "unread" => "cmd+u",
        "block-gone" => "cmd+shift+backspace",
        "archive-all" => "cmd+shift+e",
        "sort" => "cmd+l",
        "to-board" => "cmd+b",
        "person" => "cmd+i",
        "look" => "cmd+y",
        "headers" => "cmd+shift+h",
        "web" => "cmd+shift+o",
        _ => "",
    }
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
        item!("File", "Open Message in Its Own Window", "own-window", "cmd+ctrl+o"),
        item!("File", "New Checklist…", "new-list", ""),
        item!("File", "New Rule…", "new-rule", ""),
        gap("File"),
        item!("File", "Check for Mail", "check", "cmd+r"),
        item!("File", "Add Account…", "add-account", "cmd+shift+n"),
        gap("File"),
        item!("File", "Attach Files…", "attach", "cmd+shift+a"),
        item!("File", "Dictate, or Stop", "dictate", "cmd+shift+i"),
        item!("File", "Send", "send", "cmd+enter"),
        item!("File", "Send Later…", "send-later", "cmd+shift+enter"),
        item!("Edit", "Copy Sign-In Code", "copy-code", "cmd+shift+c"),
        gap("Edit"),
        item!("Edit", "Search", "search", "cmd+f"),
        item!("Edit", "Search All Your Mail", "everywhere", "cmd+shift+f"),
        gap("Edit"),
        item!("Edit", "Find Anything…", "bar", "cmd+k"),
        item!("Edit", "Talk to Letters", "talk", "cmd+shift+k"),
        item!("View", "People", "tab-people", "cmd+1"),
        item!("View", "Invites", "tab-invites", "cmd+2"),
        item!("View", "Other", "tab-rest", "cmd+3"),
        item!("View", "All", "tab-all", "cmd+4"),
        gap("View"),
        item!("View", "Sidebar: Full, Pictures or None", "side-next", "cmd+ctrl+s"),
        item!("View", "Arrange the Sidebar", "wiggle", ""),
        gap("View"),
        item!("View", "Group by Sender, or Don’t", "group", "cmd+g"),
        item!("View", "Fold All Groups", "fold-all", ""),
        item!("View", "Open All Groups", "unfold-all", ""),
        item!("View", "Cover What I’ve Seen, or Lift", "cover", ""),
        gap("View"),
        item!("View", "Only the Message, or Everything", "focus", "cmd+shift+m"),
        item!("View", "Focus for an Hour", "hours-1", ""),
        item!("View", "Focus for Two Hours", "hours-2", ""),
        item!("View", "End Focus Hours", "hours-end", ""),
        item!("View", "Your Week Beside the Mail, or Not", "week-beside", ""),
        gap("View"),
        item!("View", "Show Hidden Accounts, or Hide Them", "hidden", ""),
        item!("View", "Lock Letters", "lock", "cmd+ctrl+l"),
        item!("Go", "Today", "today", "cmd+t"),
        item!("Go", "Clear the Inbox", "pass", "cmd+shift+p"),
        item!("Go", "Two-Minute Sweep", "sweep", ""),
        item!("Go", "Go Through New Mail", "power", ""),
        item!("Go", "This Week’s Reading", "issue", "cmd+ctrl+r"),
        item!("Go", "Your Week", "week", ""),
        gap("Go"),
        item!("Go", "Pins", "pins", ""),
        item!("Go", "Drafts", "drafts", "cmd+shift+d"),
        item!("Go", "Sent", "sent", ""),
        item!("Go", "Archive", "kept", ""),
        item!("Go", "Trash", "trash", ""),
        item!("Go", "Snoozed", "snoozed", ""),
        item!("Go", "Set Aside", "show-aside", ""),
        item!("Go", "Reply Later", "show-later", ""),
        item!("Go", "Junk", "junk", ""),
        item!("Go", "Maybe Junk", "suspects", ""),
        gap("Go"),
        item!("Go", "Files", "files", ""),
        item!("Go", "Feeds", "feeds", ""),
        item!("Go", "Clips", "clips", ""),
        item!("Go", "Subscriptions", "subs", ""),
        item!("Go", "Join the Next Meeting", "join-next", ""),
        item!("Go", "Calendar", "agenda", ""),
        item!("Go", "Money and Home", "money", ""),
        item!("Go", "Next Profile", "next-profile", "cmd+shift+u"),
        item!("Go", "Links People Sent", "links", ""),
        item!("Go", "Folders and Labels", "folders", ""),
        item!("Go", "Developer", "dev", ""),
        item!("Go", "Privacy", "privacy", ""),
        item!("Go", "Trips", "trips", ""),
        item!("Go", "Projects", "projects", ""),
        item!("Go", "People", "folk", ""),
        item!("Go", "Make Room", "room", ""),
        gap("Go"),
        item!("Go", "Unsubscribe From Several Senders…", "quit", ""),
        item!("Go", "Who Gets In", "gate", ""),
        item!("Go", "Rules", "rules", ""),
        item!("Go", "Activity", "activity", ""),
        item!("Go", "AI Activity", "ai", ""),
        item!("Go", "Live Server Activity", "live", "cmd+shift+l"),
        item!("Message", "Reply", "reply", "cmd+shift+r"),
        item!("Message", "Reply All", "reply-all", ""),
        item!("Message", "Forward", "forward", "cmd+shift+j"),
        gap("Message"),
        item!("Message", "Archive", "archive", "cmd+e"),
        item!("Message", "Delete", "delete", "cmd+backspace"),
        item!("Message", "Snooze…", "snooze", ""),
        item!("Message", "Undo the Last Thing", "undo-archive", "cmd+shift+z"),
        gap("Message"),
        item!("Message", "Mark as Read", "read", ""),
        item!("Message", "Mark as Unread", "unread", "cmd+u"),
        item!("Message", "Mark as Junk", "spam", ""),
        item!("Message", "Not Junk", "not-spam", ""),
        item!("Message", "Unsubscribe", "unsubscribe", ""),
        item!("Message", "Delete and Block Sender", "block-gone", "cmd+shift+backspace"),
        gap("Message"),
        item!("Message", "Archive Everything Listed", "archive-all", "cmd+shift+e"),
        item!("Message", "Open the Wheel", "wheel", ""),
        item!("Conversation", "Sum Up", "gist", ""),
        item!("Conversation", "Reader View, On or Off", "clean", ""),
        item!("Conversation", "Read Aloud, or Stop", "aloud", ""),
        item!("Conversation", "Translate, or Go Back", "translate", ""),
        item!("Conversation", "Read Together", "together", ""),
        gap("Conversation"),
        item!("Conversation", "Categorize…", "sort", "cmd+l"),
        item!("Conversation", "Pin to the Top, or Not", "pin", ""),
        item!("Conversation", "Mute, or Not", "mute", ""),
        item!("Conversation", "Set Aside, or Put Back", "aside", ""),
        item!("Conversation", "Reply Later, or Not", "later", ""),
        item!("Conversation", "Make an Event…", "to-event", ""),
        item!("Conversation", "Note to Yourself…", "note", ""),
        item!("Conversation", "Call It Something Else…", "call", ""),
        item!("Conversation", "Add to Manifest", "to-board", "cmd+b"),
        gap("Conversation"),
        item!("Conversation", "Everything With This Person", "person", "cmd+i"),
        item!("Conversation", "Quick Look at the Files", "look", "cmd+y"),
        item!("Conversation", "Copy Table for a Spreadsheet", "copy-table", ""),
        item!("Conversation", "Show Headers", "headers", "cmd+shift+h"),
        item!("Conversation", "View Source", "source", ""),
        item!("Conversation", "Save as .eml", "eml", ""),
        item!("Conversation", "Open in Claude Code", "fix", ""),
        item!("Conversation", "Open on the Web", "web", "cmd+shift+o"),
        item!("Help", "Letters Help", "help", ""),
        item!("Help", "Tutorials", "tutorials", ""),
        item!("Help", "Practice Inbox", "practice", ""),
        item!("Help", "Keyboard Shortcuts", "keys", ""),
        item!("Help", "Roadmap", "road", ""),
        item!("Help", "Suggest a Change to This Screen…", "suggest", ""),
    ]
}

pub fn start() {
    crash::watch();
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
        std::thread::spawn(reach::register);
        let me = handle.clone();
        handle.update(move |app, _| app.ready(me));
    });
    if std::env::args().any(|a| a == mcp::BEHIND) {
        app.open_inactive().run();
    } else {
        app.run();
    }
}

/// Opens the practice inbox by itself. It has no way to reach the mail kept here.
pub fn practice() {
    let app = build(practice::app);
    // Shows the panel under the menu bar for a few seconds, to see it on a real screen without any real mail.
    #[cfg(debug_assertions)]
    if std::env::var_os("LETTERS_PERCH").is_some() {
        let handle = app.handle();
        let app = app.open_inactive().on_ready(move |_| {
            let me = handle.clone();
            handle.update(move |app, _| app.try_perch(me));
            let h = handle.clone();
            std::thread::spawn(move || {
                let wait = |s| std::thread::sleep(std::time::Duration::from_secs(s));
                wait(2);
                h.update(|app, tx| app.toggle_perch(tx));
                wait(3);
                h.update(|app, _| app.ring(ring::Ring::Came));
                wait(6);
                h.quit();
            });
        });
        return app.run();
    }
    app.run();
}

/// Does what the rules say while the app is closed.
pub fn tend() {
    background::tend();
}

/// Hands a link to the Letters that's open.
pub fn link(link: &str) -> bool {
    mcp::link(link)
}

/// Does one thing asked for in a terminal. False when it couldn't.
pub fn terminal(args: &[String]) -> bool {
    mcp::terminal(args)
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
