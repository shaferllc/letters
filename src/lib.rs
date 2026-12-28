//! Letters: a small, quick mail app for Gmail and iCloud.

#![forbid(unsafe_code)]

mod agent;
mod app;
#[cfg(any(test, debug_assertions))]
mod demo;
mod imap;
mod mcp;
mod message;
mod provider;
mod setup;
mod store;
mod sync;
#[cfg(test)]
mod tests;
mod theme;
mod ui;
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
        item!("Mailbox", "Check for Mail", "check", "cmd+r"),
        item!("Mailbox", "Search", "search", "cmd+f"),
        item!("Mailbox", "All Mail", "inbox", "cmd+0"),
        MenuItem::separator().menu("Mailbox"),
        item!("Mailbox", "Archive Everything Listed", "archive-all", "cmd+shift+e"),
        MenuItem::separator().menu("Mailbox"),
        item!("Mailbox", "Add Account…", "add-account", "cmd+shift+n"),
        item!("Conversation", "Archive", "archive", "cmd+e"),
        item!("Conversation", "Undo Archive", "undo-archive", "cmd+shift+z"),
        item!("Conversation", "Mark as Unread", "unread", "cmd+u"),
        MenuItem::separator().menu("Conversation"),
        item!("Conversation", "Open on the Web", "web", "cmd+shift+o"),
    ]
}

pub fn start() {
    let app = build(App::launch);
    let handle = app.handle();
    let app = app.on_ready(move |_| {
        mcp::listen(handle.clone());
        let me = handle.clone();
        handle.update(move |app, _| app.ready(me));
    });
    if std::env::args().any(|a| a == mcp::BEHIND) {
        app.open_inactive().run();
    } else {
        app.run();
    }
}

/// Serves Letters to a local agent over standard input and output.
pub fn serve_mcp() {
    mcp::serve();
}
