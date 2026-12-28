//! The window: senders, conversations and the one being read.

use std::borrow::Cow;

use rune::{
    Align, Cx, El, GrowthSpec, Icon, LocalTime, PointerPress, PopupItem, PopupMenu, ScrollSpec, Side, Tx,
    col, el, icon, row, text, text_input,
};
use rune_kit::{Kit, Menu, ScrollBar};

use crate::app::{Account, App, Correspondent, LIST, Letter, READER, Row, Status, now, plural};
use crate::provider::Kind;
use crate::theme::{Theme, font, icons, leaded, theme};
use crate::welcome::welcome;

pub const BAR_H: f32 = 52.0;
const SIDE_W: f32 = 232.0;
const LIST_W: f32 = 372.0;
const ROW_H: f32 = 82.0;
/// The most of a message to lay out. Hardly any are longer, and the web can show those.
const LONGEST: usize = 60_000;

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    cx.keyboard_focus_only();
    let dark = cx.system_dark();
    let t = theme(dark);
    let mut kit = Kit::neutral(dark);
    kit.c.bg_accent = t.accent;
    let hair = if cx.env().scale >= 1.5 { 0.5 } else { 1.0 };
    let mut root = row().w_full().h_full().fill(t.bg);
    if app.setting_up() {
        return root.child(welcome(app, &t));
    }
    root = root
        .child(sidebar(app, &t, &kit, cx.titlebar_inset()))
        .child(el().w(hair).h_full().fill(t.edge))
        .child(conversations(app, &t, &kit, hair))
        .child(el().w(hair).h_full().fill(t.edge))
        .child(reader(app, &t, &kit, hair));
    if let Some((what, _)) = &app.notice {
        root = root.child(notice(app, &t, what));
    }
    if let Some(req) = &app.menu {
        let mut layer = Vec::new();
        Menu::from_popup_menu("menu", req, |s: &mut App, picked: Option<&str>, tx: &mut Tx| {
            s.menu = None;
            tx.resolve_popup_menu(picked);
        })
        .build(&kit, &mut layer);
        root = root.children(layer);
    }
    root
}

fn command(id: &'static str) -> impl Fn(&mut App, &mut Tx) {
    move |s, tx| s.command(id, tx)
}

fn icon_button(t: &Theme, id: &'static str, label: &str, glyph: &'static Icon) -> El {
    el().key(id)
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .focusable(true)
        .size(32.0, 30.0)
        .center()
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .child(icon(glyph, 18.0).color(t.soft))
        .on_press(command(id))
}

// Who the mail is from

fn sidebar(app: &App, t: &Theme, kit: &Kit, lights: f32) -> El {
    let top = row()
        .w_full()
        .h(BAR_H)
        .items_center()
        .pl(if lights > 0.0 { lights + 8.0 } else { 18.0 })
        .window_drag()
        .children((lights <= 0.0).then(|| text("Letters").font(font(15.0, 700.0)).color(t.text)));
    let several = app.accounts.len() > 1;
    let all = side_row(t, "all-senders", if several { "All Inboxes" } else { "Inbox" }, app.mail.len(),
        app.sender.is_none() && app.only.is_none())
        .on_press(|s: &mut App, tx: &mut Tx| s.choose(None, tx));
    let accounts = row()
        .w_full()
        .h(26.0)
        .pl(20.0)
        .pr(10.0)
        .mt(12.0)
        .items_center()
        .child(text("Accounts").font(font(12.0, 600.0)).color(t.soft).grow(1.0))
        .child(icon_button(t, "add-account", "Add Account", &icons::ADD).size(28.0, 26.0));
    let heading = text("Senders").font(font(12.0, 600.0)).color(t.soft).px(20.0).pt(14.0).pb(6.0);
    let th = *t;
    let list = col()
        .key("senders")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().px(10.0).pb(10.0).growth(GrowthSpec::default()).virtual_rows(
            app.senders.len(),
            30.0,
            |s: &App, i| Cow::Owned(format!("from-{}", s.senders[i].address)),
            move |s: &App, i| sender(s, &th, &s.senders[i]),
        ));
    col()
        .w(SIDE_W)
        .h_full()
        .fill(t.side)
        .child(top)
        .child(col().w_full().px(10.0).child(all))
        .child(accounts)
        .child(col().w_full().px(10.0).children(app.accounts.iter().map(|a| account(app, t, a))))
        .child(heading)
        .child(list.scroll_bar(kit))
        .child(status(app, t))
}

fn side_row(t: &Theme, key: &str, name: &str, count: usize, on: bool) -> El {
    let e = row()
        .key(key.to_string())
        .role("button")
        .label(format!("{name}, {}", plural(count, "message")))
        .focusable(true)
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(7.0)
        .child(
            text(name.to_string())
                .font(font(13.0, if on { 600.0 } else { 400.0 }))
                .color(if on { t.accent } else { t.text })
                .truncate()
                .grow(1.0),
        )
        .child(text(count.to_string()).font(font(12.0, 400.0)).color(if on { t.accent } else { t.soft }));
    if on { e.fill(t.accent.alpha(if t.dark { 0.18 } else { 0.11 })) } else { e.hover(t.hover) }
}

fn account(app: &App, t: &Theme, a: &Account) -> El {
    let on = app.only.as_ref() == Some(&a.email) && app.sender.is_none();
    let count = app.mail.iter().filter(|m| m.account == a.email).count();
    let (pick, menu) = (a.email.clone(), a.email.clone());
    let about = match &a.status {
        Status::Denied => format!("{} needs signing in again", a.email),
        Status::Offline(why) => format!("{}: {why}", a.email),
        _ => format!("{}, {}", a.email, a.kind.web()),
    };
    let mut e = side_row(t, &format!("account-{}", a.email), &a.email, count, on)
        .help(about)
        .on_press(move |s: &mut App, tx: &mut Tx| s.choose(Some(pick.clone()), tx))
        .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| {
            let email = menu.clone();
            tx.popup_menu(account_menu(s, &email), at, move |s: &mut App, picked, tx| {
                pick_for_account(s, &email, picked, tx);
            });
        });
    if a.status == Status::Denied {
        e = e.child(el().size(7.0, 7.0).radius(3.5).fill(t.danger));
    }
    e
}

fn account_menu(app: &App, email: &str) -> PopupMenu {
    let mut menu = PopupMenu::new().item(PopupItem::new("again", "Sign In Again…"));
    let rules: Vec<&String> = app.rules.iter().filter(|(a, _)| a == email).map(|(_, s)| s).collect();
    if !rules.is_empty() {
        menu = menu.separator();
    }
    // The sender leaves the sidebar with their mail, so this is where to find them again.
    for s in rules.iter().take(20) {
        menu = menu.item(PopupItem::new(format!("rule {s}"), format!("Stop Archiving {s}")));
    }
    let lost = match app.unsent(email) {
        0 => "Remove Account".to_string(),
        n => format!("Remove Account and Lose {}", plural(n, "Unsent Change")),
    };
    menu.separator().item(PopupItem::new("remove", lost))
}

fn pick_for_account(s: &mut App, email: &str, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some("again") => s.sign_in_again(email, tx),
        Some("remove") => s.remove_account(email, tx),
        Some(rule) => {
            if let Some(sender) = rule.strip_prefix("rule ") {
                s.always_archive(&[email.to_string()], sender, false, tx);
            }
        }
        None => {}
    }
}

/// Whether every account looked at that hears from a sender archives their mail.
fn ruled(app: &App, accounts: &[String], address: &str) -> bool {
    !accounts.is_empty() && accounts.iter().all(|a| app.is_ruled(a, address))
}

fn sender(app: &App, t: &Theme, s: &Correspondent) -> El {
    let (pick, menu) = (s.address.clone(), s.address.clone());
    let on = app.sender.as_ref() == Some(&s.address);
    side_row(t, &format!("from-{}", s.address), &s.name, s.count, on)
        .help(s.address.clone())
        .on_press(move |s: &mut App, tx: &mut Tx| s.filter(Some(pick.clone()), tx))
        .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| {
            let address = menu.clone();
            let accounts = s.hears_from(&address);
            tx.popup_menu(sender_menu(ruled(s, &accounts, &address)), at, move |s: &mut App, picked, tx| {
                pick_for_sender(s, &accounts, &address, picked, tx);
            });
        })
}

fn sender_menu(ruled: bool) -> PopupMenu {
    let rule = if ruled { "Stop Archiving New Mail" } else { "Always Archive" };
    PopupMenu::new()
        .item(PopupItem::new("all", "Archive All"))
        .separator()
        .item(PopupItem::new("rule", rule))
}

fn pick_for_sender(s: &mut App, accounts: &[String], address: &str, picked: Option<&str>, tx: &mut Tx) {
    match picked {
        Some("all") => {
            let threads: Vec<i64> = (s.mail.iter())
                .filter(|m| m.address == address && accounts.contains(&m.account))
                .map(|m| m.thread)
                .collect();
            s.archive(&threads, tx);
        }
        Some("rule") => {
            let on = !ruled(s, accounts, address);
            s.always_archive(accounts, address, on, tx);
        }
        _ => {}
    }
}

fn status(app: &App, t: &Theme) -> El {
    let now_status = app.status();
    let (what, color) = match &now_status {
        Status::Checking => ("Checking for mail…".to_string(), t.soft),
        Status::Checked(at) => match (now() - at) / 60 {
            ..1 => ("Up to date".into(), t.soft),
            n => (format!("Checked {} ago", plural(n as usize, "minute")), t.soft),
        },
        Status::Offline(why) => (why.clone(), t.danger),
        Status::Denied => ("Sign in again".into(), t.danger),
    };
    let mut words =
        text(what.clone()).key("status").font(font(12.0, 400.0)).color(color).truncate().grow(1.0).help(what);
    if let Some(a) = app.accounts.iter().find(|a| a.status == Status::Denied) {
        let email = a.email.clone();
        words = words
            .role("button")
            .label(format!("Sign in to {email} again"))
            .help(format!("{email} needs its password again"))
            .focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| s.sign_in_again(&email, tx));
    }
    row()
        .w_full()
        .pl(20.0)
        .pr(10.0)
        .py(8.0)
        .gap(6.0)
        .items_center()
        .child(words)
        .child(icon_button(t, "check", "Check for Mail", &icons::REFRESH))
}

// The conversations

fn conversations(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let mut search = row()
        .grow(1.0)
        .min_w(0.0)
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .fill(t.field)
        .child(icon(&icons::SEARCH, 15.0).color(t.soft))
        .child(
            text_input(&app.search, font(13.0, 400.0))
                .key("search")
                .label("Search the inbox")
                .placeholder("Search", t.soft)
                .single_line()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .on_edit(|s: &mut App| &mut s.search)
                .on_submit(|s: &mut App, tx: &mut Tx| {
                    tx.blur();
                    s.step(0, tx);
                }),
        );
    if !app.search.text.is_empty() {
        search = search.child(
            el().key("clear-search")
                .role("button")
                .label("Clear search")
                .size(18.0, 18.0)
                .center()
                .radius(9.0)
                .hover(t.hover)
                .child(icon(&icons::CLOSE, 13.0).color(t.soft))
                .on_press(|s: &mut App| {
                    s.search.clear();
                    s.list();
                }),
        );
    }
    let top = row().w_full().h(BAR_H).px(12.0).items_center().window_drag().child(search);

    let title = match &app.sender {
        Some(a) => app.senders.iter().find(|s| s.address == *a).map_or(a.as_str(), |s| &s.name),
        None => app.only.as_deref().unwrap_or("Everyone"),
    };
    let mut head = row()
        .w_full()
        .h(34.0)
        .pl(18.0)
        .pr(12.0)
        .gap(8.0)
        .items_center()
        .child(text(title.to_string()).font(font(13.0, 600.0)).color(t.text).truncate())
        .child(text(plural(app.rows.len(), "conversation")).font(font(12.0, 400.0)).color(t.soft).grow(1.0).truncate());
    // Archiving a whole inbox is a menu command. Here it's for a list someone has narrowed.
    let narrowed = app.sender.is_some() || !app.search.text.trim().is_empty();
    if narrowed && !app.rows.is_empty() {
        head = head.child(
            row().key("archive-all")
                .role("button")
                .label("Archive all listed")
                .focusable(true)
                .h(26.0)
                .px(10.0)
                .items_center()
                .radius(7.0)
                .fill(t.accent)
                .child(text("Archive All").font(font(12.0, 600.0)).color(t.on_accent))
                .on_press(command("archive-all")),
        );
    }

    let th = *t;
    let body = if app.rows.is_empty() {
        let why = if narrowed {
            "Nothing matches"
        } else if app.status() == Status::Checking {
            "Getting your mail…"
        } else {
            "Your inbox is empty"
        };
        col().w_full().grow(1.0).items_center().pt(80.0).child(
            text(why).key("empty").font(font(14.0, 400.0)).color(t.soft),
        )
    } else {
        col()
            .key(LIST)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().px(8.0).pb(10.0).growth(GrowthSpec::default()).virtual_rows(
                app.rows.len(),
                ROW_H,
                |s: &App, i| Cow::Borrowed(s.rows[i].key.as_str()),
                move |s: &App, i| conversation(s, &th, &s.rows[i]),
            ))
            .scroll_bar(kit)
    };
    col()
        .w(LIST_W)
        .h_full()
        .fill(t.list)
        .child(top)
        .child(head)
        .child(el().w_full().h(hair).fill(t.edge))
        .child(body)
}

fn conversation(app: &App, t: &Theme, r: &Row) -> El {
    let thread = r.thread;
    let on = app.open == Some(thread);
    let strong = if r.unread { 650.0 } else { 500.0 };
    let count = (r.count > 1).then(|| text(r.count.to_string()).font(font(12.0, 400.0)).color(t.soft));
    // Which account it's in only matters when there is more than one listed.
    let tag = (app.accounts.len() > 1 && app.only.is_none())
        .then(|| text(app.short(&r.account)).font(font(11.5, 500.0)).color(t.soft));
    let dot = el().size(7.0, 7.0).radius(3.5);
    let dot = if r.unread { dot.fill(t.accent) } else { dot };
    let e = row()
        .role("button")
        .label(format!("{}{}, {}", if r.unread { "Unread, " } else { "" }, r.name, r.subject))
        .focusable(true)
        .w_full()
        .h(ROW_H)
        .pr(10.0)
        .items_center()
        .radius(8.0)
        .child(el().w(20.0).h_full().justify_center().pt(17.0).child(dot))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(text(r.name.clone()).font(font(13.0, strong)).color(t.text).truncate())
                        .children(count)
                        .child(el().grow(1.0))
                        .child(text(when(r.received)).font(font(12.0, 400.0)).color(t.soft)),
                )
                .child(text(r.subject.clone()).font(font(13.0, strong)).color(t.text).truncate().w_full())
                .child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .items_center()
                        .child(text(r.snippet.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0))
                        .children(tag),
                ),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            tx.blur();
            s.show(thread, tx);
        })
        .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
            let menu = PopupMenu::new().item(PopupItem::new("archive", "Archive"));
            tx.popup_menu(menu, at, move |s: &mut App, picked, tx| {
                if picked.is_some() {
                    s.archive(&[thread], tx);
                }
            });
        });
    if on { e.fill(t.accent.alpha(if t.dark { 0.2 } else { 0.11 })) } else { e.hover(t.hover) }
}

/// A time as a list shows it: the hour today, else the day.
fn when(at: i64) -> String {
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (then, today) = (LocalTime::at(at * 1000), LocalTime::at(now() * 1000));
    let month = MONTHS[(then.month as usize).clamp(1, 12) - 1];
    if (then.year, then.month, then.day) == (today.year, today.month, today.day) {
        clock(&then)
    } else if then.year == today.year {
        format!("{month} {}", then.day)
    } else {
        format!("{month} {}, {}", then.day, then.year)
    }
}

fn clock(t: &LocalTime) -> String {
    let half = if t.hour < 12 { "AM" } else { "PM" };
    format!("{}:{:02} {half}", (t.hour + 11) % 12 + 1, t.minute)
}

// The conversation being read

fn reader(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let main = col().key("main").grow(1.0).min_w(0.0).h_full().fill(t.bg);
    let Some(last) = app.letters.last() else {
        return main.child(el().w_full().h(BAR_H).window_drag()).child(
            col().w_full().grow(1.0).center().pb(BAR_H).gap(10.0)
                .child(icon(&icons::LETTER, 40.0).color(t.faint))
                .child(text("Choose a conversation to read").font(font(14.0, 400.0)).color(t.soft)),
        );
    };
    let address = last.mail.address.clone();
    let account = last.mail.account.clone();
    let ruled = app.is_ruled(&account, &address);
    let web = app.open_account().map_or(Kind::Google, |a| a.kind).web();
    let bar = row()
        .w_full()
        .h(BAR_H)
        .px(14.0)
        .gap(4.0)
        .items_center()
        .window_drag()
        .child(icon_button(t, "archive", "Archive (E)", &icons::ARCHIVE))
        .child(icon_button(t, "unread", "Mark as Unread (U)", &icons::UNREAD))
        .child(icon_button(t, "web", &format!("Reply or see pictures in {web} (O)"), &icons::OUT))
        .child(el().grow(1.0))
        .child(
            el().key("more")
                .role("button")
                .label("More for this sender")
                .help("More for this sender")
                .focusable(true)
                .size(32.0, 30.0)
                .center()
                .radius(7.0)
                .hover(t.hover)
                .press(t.press)
                .child(icon(&icons::MORE, 18.0).color(t.soft))
                .on_press(move |_: &mut App, tx: &mut Tx| {
                    let (address, accounts) = (address.clone(), [account.clone()]);
                    tx.popup_menu(sender_menu(ruled), "more", move |s: &mut App, picked, tx| {
                        pick_for_sender(s, &accounts, &address, picked, tx);
                    });
                }),
        );
    let subject = if last.mail.subject.is_empty() { "No subject" } else { &app.letters[0].mail.subject };
    let page = col()
        .w_full()
        .max_w(760.0)
        .px(32.0)
        .pt(24.0)
        .pb(60.0)
        .child(
            text(subject.to_string())
                .key("subject")
                .font(leaded(21.0, 700.0, 28.0))
                
                .color(t.text)
                .wrap()
                .selectable(true)
                .w_full(),
        )
        .children(app.letters.iter().enumerate().map(|(i, l)| letter(t, l, i > 0, hair, web)));
    main.child(bar).child(el().w_full().h(hair).fill(t.edge)).child(
        col()
            .key(READER)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(page)
            .scroll_bar(kit),
    )
}

fn letter(t: &Theme, l: &Letter, rule: bool, hair: f32, web: &str) -> El {
    let m = &l.mail;
    let date = LocalTime::at(m.received * 1000);
    let day = when(m.received);
    let sent = if day.contains(':') { day } else { format!("{day}, {}", clock(&date)) };
    let mut out = col().key(format!("m{:x}", m.id)).w_full().pt(if rule { 22.0 } else { 18.0 });
    if rule {
        out = out.child(el().w_full().h(hair).fill(t.edge).mb(20.0));
    }
    out = out.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(text(m.name.clone()).font(font(14.0, 600.0)).color(t.text).truncate().selectable(true))
            .children(
                (m.name != m.address)
                    .then(|| text(m.address.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().selectable(true)),
            )
            .child(el().grow(1.0))
            .child(text(sent).font(font(12.5, 400.0)).color(t.soft)),
    );
    if !l.attachments.is_empty() {
        out = out.child(row().w_full().gap(8.0).pt(10.0).wrap().children(l.attachments.iter().map(|a| {
            row()
                .h(26.0)
                .px(9.0)
                .gap(5.0)
                .items_center()
                .radius(6.0)
                .fill(t.field)
                .max_w_full()
                .child(icon(&icons::CLIP, 14.0).color(t.soft))
                .child(text(a.clone()).font(font(12.0, 500.0)).color(t.text).truncate())
        })));
    }
    let long = l.body.len() > LONGEST;
    let body = if long { l.body.get(..l.body.floor_char_boundary(LONGEST)).unwrap_or_default() } else { &l.body };
    let line = |s: &str| {
        text(s.to_string())
            .font(leaded(14.0, 400.0, 22.0))
            
            .color(t.text)
            .wrap()
            .selectable(true)
            .w_full()
    };
    let mut words = col().w_full().pt(16.0).gap(12.0);
    if body.trim().is_empty() {
        words = words.child(line(&format!("There’s no text in this message. Open it in {web} to see it.")).color(t.soft));
    }
    words = words.children(body.split("\n\n").filter(|p| !p.trim().is_empty()).map(line));
    if long {
        words = words.child(line(&format!("The rest is too long to show here. Open it in {web} to read it all.")).color(t.soft));
    }
    out.child(words)
}

fn notice(app: &App, t: &Theme, what: &str) -> El {
    let ink = rune::Color::srgb(0xF3F5F8);
    let mut pill = row()
        .key("notice")
        .role("status")
        .label(what.to_string())
        .h(38.0)
        .px(16.0)
        .gap(14.0)
        .items_center()
        .radius(10.0)
        .fill(t.panel)
        .shadow(6.0, 20.0, t.shadow)
        .anchored("main", Side::Bottom, Align::Center, -58.0)
        .child(text(what.to_string()).font(font(13.0, 500.0)).color(ink));
    if app.can_undo() && what.starts_with("Archived") {
        pill = pill.child(
            text("Undo")
                .key("undo")
                .role("button")
                .focusable(true)
                .font(font(13.0, 700.0))
                .color(rune::Color::srgb(0x9CC0FF))
                .on_press(|s: &mut App, tx: &mut Tx| s.undo(tx)),
        );
    }
    pill
}
