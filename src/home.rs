//! How Today and clearing the inbox look. Both have the window to themselves.

use rune::{Align, El, ScrollSpec, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};

use crate::app::{App, now, plural};
use crate::hero::{part, tinted};
use crate::pages::{button, go, group, line, opens, soft, title, words};
use crate::pass::WAYS;
use crate::sorts::guess;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{BAR_H, avatar, when};

/// A page in the middle of all the room there is.
pub fn wide(t: &Theme, kit: &Kit, key: &'static str, body: El, most: f32) -> El {
    col().key("main").role("main").grow(1.0).min_w(0.0).h_full().fill(t.bg)
        .child(el().w_full().h(BAR_H * 0.6).window_drag())
        .child(
            col().key(key).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
                .child(row().w_full().justify_center().child(body.grow(1.0).flex_basis(0.0).min_w(0.0).max_w(most).px(32.0).pb(60.0)))
                .scroll_bar(kit),
        )
}

pub fn today(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let (d, at) = (&app.today, now());
    let of = app.today_of.as_deref();
    let n = app.count(of);
    // What's in the inbox, and ways through it.
    let does = (n > 0).then(|| {
        use crate::hero::on_banner;
        row().w_full().gap(8.0).items_center().flex_wrap()
            .child(text(format!("{n} in {} inbox", if of.is_some() { "this" } else { "your" })).font(font(14.0, 650.0)).color(rune::Color::WHITE).truncate().grow(1.0).min_w(110.0))
            .child(on_banner("see-inbox", "Open Inbox", false).on_press(|s: &mut App, tx: &mut Tx| s.choose(s.today_of.clone(), tx)))
            .children((!app.is_focused(at)).then(|| on_banner("start-focus", "Focus…", false).help("Holds new mail for a while, except from people you marked as important").on_press(|s: &mut App, tx: &mut Tx| s.focus_menu("start-focus", tx))))
            .children((n > 4 && crate::hero::room(app, 760.0) >= 560.0).then(|| on_banner("start-sweep", "Two-Minute Sweep", false).on_press(go("sweep"))))
            .child(on_banner("start-pass", "Clear It (P)", true).on_press(go("pass")))
    });
    let mut body = col().gap(8.0)
        .child(crate::hero::day(app, at, crate::today::date(at), d.told(), does).mb(4.0))
        .children(mailboxes(app, t).map(|m| m.mb(4.0)));
    if app.is_all_clear() && of.is_none() {
        body = body.child(row().w_full().justify_center().py(10.0).child(crate::scene::all_clear(app, t, at, 520.0)));
    }
    if let Some((n, next)) = app.coming(at) {
        body = body.child(row().w_full().px(16.0).py(9.0).gap(12.0).items_center().radius(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 }))
            .child(icon(&icons::CLOCK, 17.0).color(t.soft))
            .child(text(format!("{} at {}", if n == 1 { "1 message comes".to_string() } else { format!("{n} messages come") }, crate::ui::clock(&rune::LocalTime::at(next * 1000)))).font(font(13.5, 500.0)).color(t.text).grow(1.0))
            .child(button(t, "see-coming", "See Them Now", false).on_press(go("coming"))));
    }
    if of.is_none() {
        body = body.children(crate::with::next_up(app, t, hair));
    }
    body = asking(app, t, hair, body);
    let brief = app.brief_of(of);
    if let Some(b) = brief {
        body = body.child(part(t, &icons::SUN, 0xA8540F, &of.map_or("Brief".to_string(), |o| format!("Brief for {}", app.short(o)))).child(text(when(b.at)).font(font(12.5, 400.0)).color(t.soft)).child(button(t, "brief-aloud", "Read Aloud", false).help("Press again to stop").on_press(|s: &mut App| s.speak_brief())))
            .child(words(t, b.summary.clone(), 14.5, 450.0).selectable(true));
    }
    if of.is_none() {
        body = body.children(crate::hours::today(app, t, hair));
    }
    if !d.waiting.is_empty() {
        let lines = d.waiting.iter().enumerate().map(|(i, m)| {
            // What they want, when the brief worked it out.
            let said = brief.and_then(|b| b.answer.iter().find(|x| x.id == m.id.to_string())).map_or_else(|| m.subject.clone(), |x| x.text.clone());
            let about = words(t, said.clone(), 13.0, if m.seen { 400.0 } else { 600.0 });
            let id = m.id;
            let on = app.quick.as_ref().is_some_and(|(q, _)| *q == id);
            let l = line(app, t, format!("waiting-{i}"), &m.address, &m.name, &when(m.received), about)
                .child(col().h_full().justify_center().child(button(t, &format!("quick-{i}"), if on { "Cancel" } else { "Reply" }, false).on_press(move |s: &mut App, tx: &mut Tx| s.quick_reply(id, tx))));
            let l = opens(t, l, id, format!("{}: {said}", m.name));
            if on { col().w_full().child(l).children(quick(app, t, id)) } else { l }
        });
        body = body.child(part(t, &icons::REPLY, 0x2A62D6, "Waiting on you")).child(tinted(t, 0x2A62D6, group(t, hair, lines.collect())));
        if d.more > 0 {
            body = body.child(row().child(button(t, "more-people", &format!("{} More", d.more), false).on_press(go("tab-people"))));
        }
    }
    if !d.slow.is_empty() {
        let lines = d.slow.iter().enumerate().map(|(i, m)| {
            let (id, done) = (m.id, m.id);
            let days = (at - m.received) / 86_400;
            let l = line(app, t, format!("slow-{i}"), &m.address, &m.name, &format!("{} ago", plural(days as usize, "day")), words(t, m.subject.clone(), 13.0, 400.0))
                .child(col().h_full().justify_center().child(button(t, &format!("slow-done-{i}"), "Done", false).on_press(move |s: &mut App| s.no_answer_needed(done))));
            opens(t, l, id, format!("{}: {}", m.name, m.subject))
        });
        body = body.child(part(t, &icons::HOURGLASS, 0x98560F, "Still waiting for an answer")).child(tinted(t, 0x98560F, group(t, hair, lines.collect())));
    }
    let callers = app.callers(of);
    if !callers.is_empty() {
        let lines = callers.iter().take(5).enumerate().map(|(i, c)| {
            let about = text(c.newest.subject.clone()).font(font(13.0, 400.0)).color(t.text).truncate().w_full();
            let (who, away, id) = (c.address.clone(), c.address.clone(), c.newest.id);
            let l = line(app, t, format!("caller-{i}"), &c.address, &c.name, &c.address, about)
                .child(row().h_full().gap(6.0).items_center()
                    .child(button(t, &format!("in-{i}"), "Let In", false).on_press(move |s: &mut App| s.let_in(&who)))
                    .child(button(t, &format!("away-{i}"), "Block", false).on_press(move |s: &mut App, tx: &mut Tx| s.turn_away(&away, tx))));
            l.role("button").label(format!("{}, {}", c.name, c.newest.subject)).focusable(true).hover(t.hover).press(t.press).on_press(move |s: &mut App, tx: &mut Tx| s.open_caller(id, tx))
        }).collect();
        body = body.child(part(t, &icons::PEOPLE, 0x7C47D1, if app.is_strict() { "Waiting to get in" } else { "Writing for the first time" })).child(tinted(t, 0x7C47D1, group(t, hair, lines)));
        if callers.len() > 5 {
            body = body.child(row().child(button(t, "more-callers", &format!("{} More", callers.len() - 5), false).on_press(go("gate"))));
        }
    }
    if !app.promises.is_empty() {
        let lines = app.promises.iter().map(|p| {
            let (n, open) = (p.n, p.n);
            let due = p.due <= at;
            row().key(format!("promise-{n}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(col().key(format!("promise-open-{n}")).role("button").label(format!("Open: {}", p.said)).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                    .child(words(t, format!("“{}”", p.said), 13.5, 600.0))
                    .child(text(format!("To {}", p.to)).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())
                    .on_press(move |s: &mut App, tx: &mut Tx| s.open_promise(open, tx)))
                .child(text(if due { "Now".to_string() } else { crate::ui::moment(p.due) }).font(font(12.5, 600.0)).color(if due { t.danger } else { t.soft }))
                .child(button(t, &format!("promise-done-{n}"), "Done", due).on_press(move |s: &mut App| s.done_promise(n)))
        });
        body = body.child(part(t, &icons::TICK, 0x1B7A5C, "You said you would")).child(tinted(t, 0x1B7A5C, group(t, hair, lines.collect())));
    }
    if !d.soon.is_empty() {
        // Two across when there's room, each with the day it's on.
        let wide_ = crate::hero::room(app, 760.0);
        let w = if wide_ >= 520.0 { ((wide_ - 10.0) / 2.0).floor() } else { wide_ };
        let cards = d.soon.iter().enumerate().map(|(i, s)| {
            let day = s.day(at);
            let (late, id) = (s.days < 0, s.id);
            let c = if late { 0xB3261E } else if s.bill { 0x1A7A56 } else { 0x2468B8 };
            let (top, under) = if s.bill { (s.about.clone(), s.title.clone()) } else { (s.title.clone(), s.about.clone()) };
            row().key(format!("soon-{i}")).role("button").label(format!("{}, {}, {day}", s.title, s.about)).focusable(true).w(w).px(12.0).py(12.0).gap(13.0).items_center().radius(14.0)
                .fill(rune::Color::srgb(c).alpha(if t.dark { 0.15 } else { 0.07 })).hover(t.hover).press_scale(0.985)
                .child(crate::hero::leaf(t, at + s.days * 86_400, rune::Color::srgb(c), 46.0))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(top).font(font(if s.bill { 18.0 } else { 14.0 }, 700.0)).color(t.text).truncate().w_full())
                    .child(text(under).font(font(12.5, 450.0)).color(t.soft).truncate().w_full())
                    .child(text(day).font(font(12.5, 650.0)).color(if late { t.danger } else { t.readable(rune::Color::srgb(c)) }).truncate().w_full()))
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
        }).collect::<Vec<_>>();
        body = body.child(part(t, &icons::CALENDAR, 0x2468B8, "Coming up")).child(row().w_full().gap(10.0).flex_wrap().children(cards));
    }
    if !d.health.is_empty() {
        let dots = d.health.iter().enumerate().map(|(i, h)| {
            let up = h.is_up();
            let id = h.things.iter().find(|x| x.up == up).map_or(0, |x| x.id);
            let told = format!("{}: {}", h.name, if up { "all up" } else { "something is down" });
            row().key(format!("app-{i}")).role("button").label(told.clone()).help(told).focusable(true).h(28.0).px(11.0).gap(7.0).items_center().radius(14.0).fill(t.field).hover(t.hover)
                .child(el().size(8.0, 8.0).radius(4.0).fill(if up { t.good } else { t.danger }))
                .child(text(h.name.clone()).font(font(13.0, 600.0)).color(t.text))
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
        }).collect::<Vec<_>>();
        body = body.child(part(t, &icons::ACTIVITY, 0x1F8A5B, "Your apps")).child(row().w_full().gap(8.0).flex_wrap().children(dots));
        let down = d.health.iter().flat_map(|h| h.things.iter().filter(|x| !x.up).map(move |x| (h, x))).enumerate().map(|(i, (h, x))| {
            let (what, id, at_board) = (x.what.clone(), x.id, format!("down-board-{i}"));
            let on = app.on_boards().contains_key(&id.to_string());
            let l = row().key(format!("down-{i}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(el().size(8.0, 8.0).radius(4.0).fill(t.danger))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(x.subject.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("{} · since {}", h.name, crate::ui::moment(x.at))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .children((!on && app.here.manifest).then(|| button(t, &at_board.clone(), "To Board", false).help("Adds it to its project in Manifest").on_press(move |s: &mut App| s.to_board(id, at_board.clone()))))
                .child(button(t, &format!("fixed-{i}"), "It’s Fixed", false).on_press(move |s: &mut App| s.is_fixed(&what)));
            opens(t, l, id, x.subject.clone())
        }).collect::<Vec<_>>();
        if !down.is_empty() {
            body = body.child(tinted(t, 0xC22B21, group(t, hair, down)).mt(4.0));
        }
    }
    if !d.trouble.is_empty() {
        let boards = app.on_boards();
        let lines = d.trouble.iter().enumerate().map(|(i, (m, n))| {
            let about = text(m.subject.clone()).font(font(13.0, 400.0)).color(t.text).truncate().w_full();
            let aside = if *n > 1 { format!("{n} times, last {}", when(m.received)) } else { when(m.received) };
            let (id, on) = (m.id, boards.get(&m.id.to_string()).and_then(|b| b.as_str()));
            let l = line(app, t, format!("trouble-{i}"), &m.address, &m.name, &aside, about).child(col().h_full().justify_center().children(match on {
                Some(b) => Some(text(format!("On {b}")).font(font(12.5, 600.0)).color(t.soft)),
                None => app.here.manifest.then(|| button(t, &format!("board-{i}"), "To Board", false).help("Adds it to its project in Manifest").on_press(move |s: &mut App| s.to_board(id, format!("board-{i}")))),
            }));
            opens(t, l, m.id, m.subject.clone())
        });
        body = body.child(part(t, &icons::BUG, 0xB5432F, "Something broke")).child(tinted(t, 0xC22B21, group(t, hair, lines.collect())));
    }
    if d.fixed > 0 {
        body = body.child(soft(t, format!("{} fixed themselves today and {} put away.", plural(d.fixed, "alert"), if d.fixed == 1 { "was" } else { "were" })).mt(if d.trouble.is_empty() { 18.0 } else { 4.0 }));
    }
    if !app.unanswered.is_empty() {
        let lines = app.unanswered.iter().enumerate().map(|(i, (m, d))| {
            let (again, stop) = (m.clone(), m.clone());
            row().key(format!("wait-{i}")).w_full().px(14.0).py(10.0).gap(8.0).items_center()
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(d.to.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("{} · no answer in {}", d.subject, plural(d.remind as usize, "day"))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .children(app.can_ask().then(|| {
                    let m = m.clone();
                    button(t, &format!("again-{i}-claude"), &app.named("Draft With Claude"), false).help(app.named("Sends Claude what you wrote. The draft waits in Drafts")).on_press(move |s: &mut App| s.draft_again(&m))
                }))
                .child(button(t, &format!("again-{i}"), "Write Again", true).on_press(move |s: &mut App, tx: &mut Tx| s.write_again(&again, tx)))
                .child(button(t, &format!("stop-{i}"), "Stop Waiting", false).on_press(move |s: &mut App| s.stop_waiting(&stop)))
        });
        body = body.child(part(t, &icons::HOURGLASS, 0x98560F, "No answer yet")).child(tinted(t, 0x98560F, group(t, hair, lines.collect())));
    }
    if !d.boxes.is_empty() {
        let of = |id: i64| app.store.get(id).ok().flatten().map(|m| m.address).unwrap_or_default();
        let lines = d.boxes.iter().map(|b| {
            let about = col().w_full().gap(6.0).child(text(b.subject.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full()).child(row().w_full().child(crate::hero::way(t, b.state).max_w(300.0)));
            let mut l = line(app, t, format!("box-{}", b.id), &of(b.id), &b.name, &b.going(now()), about).items_center();
            if let Some((number, url)) = &b.tracking {
                let url = url.clone();
                l = l.child(button(t, &format!("track-{}", b.id), "Track", false).help(number.clone()).on_press(move |_: &mut App, tx: &mut Tx| {
                    tx.open_url(&url).ok();
                }));
            }
            opens(t, l, b.id, format!("{}, {}, {}", b.name, b.going(now()), b.subject))
        });
        body = body.child(part(t, &icons::BOX, 0x8A5A1A, "On its way")).child(tinted(t, 0x98560F, group(t, hair, lines.collect())));
    }
    let bundles = app.bundles(of);
    if !bundles.is_empty() {
        let lines = bundles.iter().enumerate().map(|(i, b)| {
            let (all, gone, id) = (b.address.clone(), b.address.clone(), b.mail[0].id);
            let one = b.mail.len() == 1;
            let subjects = b.mail.iter().take(3).map(|m| m.subject.as_str()).collect::<Vec<_>>().join(" · ");
            let about = text(subjects).font(font(13.0, 400.0)).color(t.soft).truncate().w_full();
            line(app, t, format!("bundle-{i}"), &b.address, &b.name, &plural(b.mail.len(), "message"), about)
                .child(row().h_full().items_center().child(button(t, &format!("bundle-done-{i}"), "Archive", false).on_press(move |s: &mut App| s.clear_digest(Some(&gone)))))
                .role("button").label(format!("{}, {}", b.name, plural(b.mail.len(), "message"))).focusable(true).hover(t.hover).press(t.press)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.command("digest", tx);
                    s.filter(Some(all.clone()), tx);
                    if one {
                        s.open_thread_of(id, tx);
                    }
                })
        }).collect();
        body = body.child(part(t, &icons::NEWS, 0x6D48C4, "Today’s digest").child(button(t, "clear-digest", "Archive All", false).h(26.0).on_press(go("clear-digest")))).child(group(t, hair, lines));
    }
    if of.is_none() {
        body = body.children(crate::with::worth_dropping(app, t, hair));
    }
    if let Some(e) = &app.brief_trouble {
        body = body.child(text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(14.0));
    }
    body = body.children(app.can_ask().then(|| row().w_full().mt(22.0).gap(12.0).items_center()
        .child(button(t, "make-brief", if app.is_briefing(of) { "Reading your mail…" } else if brief.is_some() { "New Brief" } else { "Brief Me" }, false).on_press(go("make-brief")))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, format!("{} {} Everything else here is worked out on this Mac.", app.named("Claude reads the last four days of this mailbox, or all of them under All, and sums it up."), app.counts_toward()))))));
    wide(t, kit, "page", body, 760.0)
}

/// Whose day it is, when there's more than one mailbox. The ones with a fresh brief are marked.
fn mailboxes(app: &App, t: &Theme) -> Option<El> {
    if app.accounts.len() < 2 {
        return None;
    }
    let n = app.counts().1;
    let each = app.accounts.iter().filter_map(|a| Some((a.email.clone(), *n.get(a.email.as_str())?))).collect();
    Some(row().w_full().mb(6.0).child(crate::whose::line(app, t, crate::whose::Whose {
        id: "today", room: 740.0_f32.min(app.space.get().0 - crate::shape::side_w(app) - 90.0), all: app.profile().map_or("All".into(), |p| p.name.clone()),
        now: app.today_of.as_deref(), each, fill: false, news: |app, e| app.brief_of(e).is_some(), pick: App::today_for,
    })))
}

/// What someone wrote, with a place to answer under it.
fn quick(app: &App, t: &Theme, id: i64) -> Option<El> {
    let (_, e) = app.quick.as_ref()?;
    let said = app.store.body(id).ok().flatten().map(|(b, _)| crate::claude::own_words(&b)).unwrap_or_default();
    let said: String = said.chars().take(1500).collect();
    Some(
        col().key("quick-reply").w_full().pl(60.0).pr(14.0).pb(14.0).gap(10.0)
            .children((!said.trim().is_empty()).then(|| words(t, said, 13.0, 400.0).selectable(true)))
            .child(col().w_full().px(12.0).py(9.0).radius(9.0).fill(t.bg).child(
                text_input(e, leaded(13.5, 400.0, 20.0)).key("quick").label("Your answer").placeholder("Write your answer. Type / for a saved one", t.faint)
                    .w_full().min_h(64.0).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring()
                    .on_edit(|s: &mut App| &mut s.quick.as_mut().expect("an answer is open").1)
                    .on_submit(|s: &mut App, tx: &mut Tx| s.new_line(tx))))
            .children(crate::pages::slash_menu(app, t))
            .children(crate::pages::notes(t, &app.quick_notes, false))
            .child(row().gap(8.0)
                .child(button(t, "send-quick", if app.quick_notes.is_empty() { "Send" } else { "Send Anyway" }, true).help("Send (⌘Return)").on_press(|s: &mut App, tx: &mut Tx| s.send_quick(tx)))
                .child(button(t, "quick-more", "Open in Full", false).on_press(move |s: &mut App, tx: &mut Tx| {
                    let typed = s.quick.take().map(|(_, e)| e.text.clone()).unwrap_or_default();
                    s.open_task(id, tx);
                    s.reply(false, tx);
                    if let Some(w) = s.writing.as_mut().filter(|_| !typed.trim().is_empty()) {
                        w.body = rune::TextEdit::new(typed);
                    }
                }))),
    )
}

pub fn files(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    use crate::shelf::Sort;
    if app.trove.on {
        return wide(t, kit, "page", col().gap(12.0).child(crate::trove::switch(app, t)).child(crate::trove::body(app, t, hair)), 760.0);
    }
    let found = app.found_files();
    let find = row().w_full().h(40.0).px(13.0).gap(9.0).items_center().radius(10.0).fill(t.field)
        .child(icon(&icons::SEARCH, 17.0).color(t.soft))
        .child(text_input(&app.files_find, font(14.5, 400.0)).key("files-find").label("Find a file")
            .placeholder("Name, sender or subject", t.faint).on_edit(|s: &mut App| &mut s.files_find).single_line().color(t.text)
            .caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().grow(1.0).h_full()
            .on_submit(|s: &mut App, _: &mut Tx| s.find_files_everywhere()));
    let kinds = row().w_full().gap(6.0).items_center().child(crate::pages::choices(t, Sort::EACH.into_iter().map(|(k, name)| {
        let on = app.files_sort == k;
        crate::pages::choice(t, format!("files-{}", name.to_lowercase()), "radio", name.into(), name, on).on_press(move |s: &mut App| s.files_sort = k)
    }).collect()));
    // As many across as fit, each a page of its kind.
    let wide_ = crate::hero::room(app, 900.0);
    let n = (wide_ / 168.0).floor().clamp(2.0, 5.0);
    let w = ((wide_ - 12.0 * (n - 1.0)) / n).floor();
    let cards: Vec<El> = found.iter().take(200).enumerate().map(|(i, f)| {
        let (id, open, save, name) = (f.id, f.name.clone(), f.name.clone(), f.name.clone());
        let runs = crate::files::runs(&f.name);
        col().key(format!("filed-{i}")).role("button").label(format!("{name} from {}, {}", f.who, when(f.received))).help(f.subject.clone()).focusable(true).w(w).radius(13.0).clip_rounded(13.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).hover(t.hover).press_scale(0.98)
            .child(el().w_full().h(112.0).center().child(crate::hero::page_of(&f.name, 70.0, 88.0).shadow(3.0, 10.0, t.shadow.alpha(0.16))))
            .child(col().w_full().px(11.0).pb(10.0).gap(1.0)
                .child(text(f.name.clone()).font(font(13.0, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("{} · {}", f.who, when(f.received))).font(font(12.0, 400.0)).color(t.soft).truncate().w_full())
                .child(row().w_full().gap(5.0).mt(7.0)
                    .child(button(t, &format!("filed-save-{i}"), "Save", false).h(26.0).px(10.0).on_press(move |s: &mut App| s.fetch_files(id, crate::files::Want::Save(save.clone()))))
                    .child(button(t, &format!("filed-mail-{i}"), "Message", false).h(26.0).px(10.0).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx)))))
            .on_press(move |s: &mut App| s.fetch_files(id, if runs { crate::files::Want::Save(open.clone()) } else { crate::files::Want::Open(open.clone()) }))
    }).collect();
    let mut body = col().gap(12.0).child(crate::trove::switch(app, t)).child(find).child(kinds);
    body = if cards.is_empty() {
        body.child(col().w_full().items_center().pt(50.0).gap(12.0).child(crate::lively::picture(app, t, &icons::CLIP)).child(text("Nothing matches here").key("no-files").font(font(14.0, 400.0)).color(t.soft)))
    } else {
        body.child(row().w_full().gap(12.0).flex_wrap().items_start().children(cards))
    };
    body = body.child(row().w_full().gap(12.0).items_center().mt(6.0)
        .child(button(t, "files-everywhere", if app.files_waiting > 0 { "Looking…" } else { "Look Through All My Mail" }, false).on_press(|s: &mut App| s.find_files_everywhere()))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, "This list is from the mail kept on this Mac. Older files are still with your mail services."))));
    wide(t, kit, "page", body, 900.0)
}

/// The box to ask about mail, and the answer.
fn asking(app: &App, t: &Theme, hair: f32, mut body: El) -> El {
    if !app.can_ask() {
        return body;
    }
    let a = &app.asking;
    body = body.child(
        row().w_full().gap(8.0).mt(4.0)
            .child(row().grow(1.0).min_w(0.0).h(38.0).px(12.0).gap(9.0).items_center().radius(9.0).fill(t.field)
                .child(icon(&icons::ASK, 17.0).color(t.soft))
                .child(text_input(&a.question, font(14.0, 400.0)).key("question").label("Ask about your mail")
                    .placeholder("Ask about your mail: when is the vet appointment?", t.faint)
                    .on_edit(|s: &mut App| &mut s.asking.question).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25))
                    .align_y(Align::Center).no_focus_ring().grow(1.0).h_full().on_submit(|s: &mut App, _: &mut Tx| s.ask_mail())))
            .children((a.busy || !a.question.text.trim().is_empty()).then(|| {
                button(t, "ask-now", if a.busy { "Looking…" } else { "Ask" }, true).h(38.0).on_press(|s: &mut App| s.ask_mail())
            })),
    );
    if let Some(e) = &a.trouble {
        body = body.child(text(e.clone()).key("ask-trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full());
    }
    if let Some(answer) = &a.answer {
        body = body.child(words(t, answer.answer.clone(), 16.0, 500.0).selectable(true).mt(6.0));
        let lines: Vec<El> = app.sources().iter().map(|m| {
            let about = text(m.subject.clone()).font(font(13.0, 400.0)).color(t.text).truncate().w_full();
            opens(t, line(app, t, format!("source-{}", m.id), &m.address, &m.name, &when(m.received), about), m.id, m.subject.clone())
        }).collect();
        if !lines.is_empty() {
            body = body.child(group(t, hair, lines));
        }
    }
    body
}

pub fn pass(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let mail = app.pass_mail();
    let p = &app.pass;
    let Some(m) = mail.first() else {
        let left = app.count(None);
        let body = col().w_full().items_center().pt(110.0).gap(14.0)
            .child(crate::lively::picture(app, t, &icons::TICK))
            .child(text(if left == 0 { "Your inbox is empty" } else { "That’s everyone" }).key("pass-over").font(font(24.0, 700.0)).color(t.text))
            .child(text(app.pass_told()).font(font(14.0, 400.0)).color(t.soft))
            .children((left > 0).then(|| text(format!("{} kept", plural(left, "message"))).font(font(14.0, 400.0)).color(t.soft)))
            .child(row().gap(8.0).mt(8.0)
                .children((!p.did.is_empty()).then(|| button(t, "pass-back", "Undo the Last One (Z)", false).on_press(|s: &mut App| s.pass_back())))
                .child(button(t, "pass-done", "Done", true).on_press(go("today"))));
        return wide(t, kit, "page", body, 620.0);
    };
    let far = p.at as f32 / p.who.len().max(1) as f32;
    let unread = mail.iter().filter(|m| !m.seen).count();
    let sort = m.bulk.then(|| app.sort_of(m).unwrap_or_else(|| guess(&m.subject, &m.snippet, &m.address, app.leavable.contains(&m.id))).name());
    let bar = row().w_full().gap(14.0).items_center()
        .child(row().grow(1.0).h(5.0).radius(2.5).fill(t.field).child(el().h_full().radius(2.5).fill(t.accent).w(640.0 * far)))
        .child(text(format!("{} of {}", p.at + 1, p.who.len())).font(font(12.5, 500.0)).color(t.soft))
        .child(button(t, "pass-stop", "Stop (Esc)", false).on_press(go("today")));
    let head = row().w_full().gap(16.0).items_center().mt(26.0)
        .child(avatar(app, &m.address, &m.name, m.bulk, 56.0))
        .child(col().grow(1.0).min_w(0.0).gap(3.0)
            .child(text(m.name.clone()).key("pass-who").font(font(22.0, 700.0)).color(t.text).truncate().w_full())
            .child(text(m.address.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full()))
        .child(col().items_end().gap(3.0)
            .child(text(plural(mail.len(), "message")).font(font(14.0, 650.0)).color(t.text))
            .child(text([sort.unwrap_or("A person").to_string()].into_iter().chain((unread > 0).then(|| format!("{unread} unread"))).collect::<Vec<_>>().join(" · ")).font(font(12.5, 400.0)).color(t.soft)));
    let lines: Vec<El> = mail.iter().take(if p.peek { 1 } else { 6 }).map(|m| {
        col().w_full().px(16.0).py(9.0).gap(1.0)
            .child(row().w_full().gap(10.0).items_center()
                .child(text(if m.subject.is_empty() { "No subject".to_string() } else { m.subject.clone() }).font(font(13.5, if m.seen { 500.0 } else { 700.0 })).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(when(m.received)).font(font(12.0, 400.0)).color(t.soft)))
            .children((!p.peek).then(|| text(m.snippet.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
    }).collect();
    let more = mail.len().saturating_sub(6);
    let mut body = col().gap(12.0).child(bar).child(head).child(group(t, hair, lines));
    if p.peek {
        let said = app.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
        let said: String = said.chars().take(4000).collect();
        body = body.child(words(t, said, 13.5, 400.0).selectable(true).px(16.0));
    } else if more > 0 {
        body = body.child(soft(t, format!("and {more} more")).px(16.0));
    }
    let way = |(id, name, key, about): &(&'static str, &'static str, &'static str, &'static str)| {
        let id = *id;
        let off = id == "leave" && !app.pass_can_leave();
        let name = if id == "open" && p.peek { "Close" } else { *name };
        let e = row().key(format!("way-{id}")).role("button").label(format!("{name}: {about}")).focusable(true).grow(1.0).flex_basis(0.0).min_w(0.0)
            .h(58.0).px(12.0).gap(10.0).items_center().radius(10.0).fill(t.field).press(t.press)
            .child(el().size(24.0, 24.0).center().radius(6.0).fill(t.bg).child(text(*key).font(font(12.0, 700.0)).color(if off { t.faint } else { t.accent })))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(name).font(font(13.5, 650.0)).color(if off { t.faint } else { t.text }).truncate())
                .child(text(if off { "They don’t offer it" } else { *about }).font(font(11.5, 400.0)).color(if off { t.faint } else { t.soft }).truncate().w_full()));
        if off { e } else { e.hover(t.hover).on_press(move |s: &mut App, tx: &mut Tx| s.pass_does(id, tx)) }
    };
    for two in WAYS.chunks(2) {
        body = body.child(row().w_full().gap(8.0).children(two.iter().map(way)));
    }
    body = body.child(row().w_full().items_center().gap(12.0).mt(4.0)
        .children((!p.did.is_empty()).then(|| button(t, "pass-back", "Undo (Z)", false).on_press(|s: &mut App| s.pass_back())))
        .children((!p.did.is_empty()).then(|| text(app.pass_told()).font(font(12.5, 400.0)).color(t.soft))));
    wide(t, kit, "page", body, 760.0)
}

/// What changed, with a newer version on top when there is one.
pub fn news(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let u = &app.updates;
    let list = |all: &[crate::updates::Changes], dated: bool| {
        all.iter().map(|c| {
            let lines = c.items.iter().enumerate().map(|(i, (name, about, tries))| {
                let said = col().grow(1.0).min_w(0.0).gap(2.0)
                    .children((!name.is_empty()).then(|| words(t, name.clone(), 14.0, 650.0)))
                    .children((!about.is_empty()).then(|| text(about.clone()).font(leaded(13.5, 400.0, 20.0)).color(if name.is_empty() { t.text } else { t.soft }).wrap().w_full()));
                let line = row().w_full().px(16.0).py(11.0).gap(16.0).items_center().child(said);
                let Some(id) = tries.clone() else { return line };
                // The whole line can be pressed, and says so.
                line.key(format!("try-{}-{i}", c.version)).role("button").label(format!("Try {name}")).focusable(true).hover(t.hover).hover_group()
                    .child(row().h(28.0).px(12.0).items_center().radius(8.0).fill(t.accent.alpha(if t.dark { 0.2 } else { 0.1 })).child(text("Try It").font(font(12.5, 650.0)).color(t.accent)))
                    .on_press(move |s: &mut App, tx: &mut Tx| s.try_out(&id, tx))
            }).collect();
            col().w_full().gap(8.0)
                .children(dated.then(|| title(t, &icons::GIFT, &c.version).child(text(day_of(&c.day)).font(font(12.5, 400.0)).color(t.soft))))
                .child(group(t, hair, lines))
        }).collect::<Vec<_>>()
    };
    let mut body = col().w_full().gap(10.0);
    if let Some(r) = &u.ready {
        let all = crate::updates::changes(&format!("## {}\n{}", r.version, r.notes));
        body = body
            .child(text("Update").font(font(13.0, 600.0)).color(t.soft))
            .child(words(t, format!("Letters {} is ready", r.version), 21.0, 700.0))
            .child(row().w_full().gap(12.0).items_center().mb(6.0)
                .child(button(t, "put-in-update", u.doing.unwrap_or("Update and Reopen"), true).on_press(go("put-in-update")))
                .child(text(format!("You have {}", crate::updates::VERSION)).font(font(13.0, 400.0)).color(t.soft)))
            .children(u.trouble.as_ref().map(|e| text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full()))
            .children(list(&all, false));
        return wide(t, kit, "page", body, 760.0);
    }
    let all = app.news();
    let new = u.since.is_some();
    body = body
        .child(text(if new { "Letters was updated" } else { "What’s new" }).font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, if new { format!("What’s new in {}", crate::updates::VERSION) } else { format!("Letters {}", crate::updates::VERSION) }, 21.0, 700.0).mb(4.0))
        .children(list(&all, !new || all.len() > 1))
        .child(row().mt(10.0).gap(8.0)
            .child(button(t, "news-done", "Done", true).on_press(go("today")))
            .child(button(t, "look-for-update", u.doing.unwrap_or("Check for Updates"), false).on_press(go("look-for-update")))
            .child(button(t, "road", "Roadmap", false).on_press(go("road"))));
    wide(t, kit, "page", body, 760.0)
}

/// Everything with one person.
/// Someone's card, and everything with them.
pub fn person(app: &App, t: &Theme, hair: f32) -> El {
    let p = &app.person;
    let card = app.book.of(&p.key);
    let told = if p.first == 0 {
        if p.address.is_empty() { String::new() } else { "No mail from them is kept on this Mac".to_string() }
    } else {
        let yours = if p.yours > 0 { format!(", {} from you", p.yours) } else { String::new() };
        let since = when(p.first);
        let (who, at) = if p.last_yours > p.last_theirs { ("You", p.last_yours) } else { ("They", p.last_theirs) };
        format!("{} from them{yours}, since {}. {who} wrote last, {}", plural(p.theirs, "message"), if since.contains(':') { "today".into() } else { since }, when(at))
    };
    let work = card.map(crate::book::Contact::work).filter(|w| !w.is_empty()).unwrap_or_else(|| [p.card.title.as_str(), p.card.company.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
    let small = |s: String, selectable: bool| (!s.is_empty()).then(|| text(s).font(font(13.5, 400.0)).color(t.soft).truncate().w_full().selectable(selectable));
    let key = p.key.clone();
    let has = card.is_some();
    let (star_key, star) = (p.key.clone(), app.is_star(&p.key));
    let mut body = col().gap(10.0)
        .child(row().w_full().gap(16.0).items_center().mb(4.0)
            .child(avatar(app, if p.address.is_empty() { &p.key } else { &p.address }, &p.name, false, 64.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(p.name.clone()).role("heading").font(font(22.0, 700.0)).color(t.text).truncate().w_full())
                .children(small(work, true))
                .children(small(if has { String::new() } else { p.address.clone() }, true))
                .children((!told.is_empty()).then(|| text(told).font(leaded(12.5, 400.0, 17.0)).color(t.soft).wrap().w_full())))
            .child(button(t, "person-star", if star { "Favorite ✓" } else { "Favorite" }, false).help("At the top of People").on_press(move |s: &mut App| s.star(std::slice::from_ref(&star_key), !star)))
            .child(button(t, "person-contacts", if has { "Edit" } else { "Add to Contacts" }, false).on_press(move |s: &mut App, tx: &mut Tx| {
                if s.page != crate::app::Page::Folk {
                    s.book.picked = Some(key.clone());
                    s.open_folk(tx);
                }
                s.edit_card(Some(&key), tx);
            })))
        .child(crate::book::doings(app, t))
        .children(crate::book::found(app, t))
        .children(crate::book::lines(app, t, hair));
    if !p.address.is_empty() {
        let phone = if has || p.card.phone.is_empty() { None } else { Some(soft(t, format!("From their signature: {}", [&p.card.phone, &p.card.place].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ")))) };
        body = body.children(phone).child(crate::folk::note(app, t, &p.address)).child(crate::folk::about(app, t, &p.address)).children(crate::folk::days_of(app, t, &p.address));
    }
    if !p.promises.is_empty() {
        let lines = p.promises.iter().map(|x| {
            let n = x.n;
            row().key(format!("person-promise-{n}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(words(t, format!("“{}”", x.said), 13.5, 500.0).grow(1.0).min_w(0.0))
                .child(text(when(x.due)).font(font(12.5, 600.0)).color(t.soft))
        }).collect();
        body = body.child(title(t, &icons::TICK, "You said you would")).child(group(t, hair, lines));
    }
    if !p.dates.is_empty() {
        let lines = p.dates.iter().enumerate().map(|(i, b)| {
            let at = b.starts;
            row().key(format!("person-date-{i}")).role("button").label(b.title.clone()).focusable(true).w_full().px(14.0).py(11.0).gap(12.0).items_center().hover(t.hover).press(t.press)
                .child(el().w(3.0).h(22.0).radius(2.0).fill(crate::agenda::hue(b)))
                .child(text(b.title.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(crate::agenda::said(b.starts, b.ends, b.whole)).font(font(12.5, 500.0)).color(t.soft))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.open_agenda(tx);
                    s.turn_agenda(crate::agenda::View::Day, at);
                })
        }).collect();
        body = body.child(title(t, &icons::CALENDAR, "On your calendar")).child(group(t, hair, lines));
    }
    if !p.events.is_empty() {
        let lines = p.events.iter().enumerate().map(|(i, (id, name, at))| {
            let l = row().key(format!("person-event-{i}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(crate::ui::moment(*at)).font(font(12.5, 500.0)).color(t.soft));
            opens(t, l, *id, name.clone())
        }).collect();
        body = body.child(title(t, &icons::CALENDAR, "Coming up")).child(group(t, hair, lines));
    }
    if !p.talks.is_empty() {
        let lines = p.talks.iter().take(60).enumerate().map(|(i, k)| {
            let m = &k.newest;
            let subject = if m.subject.is_empty() { "No subject".to_string() } else { m.subject.clone() };
            let l = row().key(format!("talk-{i}")).w_full().px(14.0).py(10.0).gap(14.0).items_center()
                .child(icon(if k.yours { &icons::REPLY } else { &icons::LETTER }, 17.0).color(if k.yours { t.faint } else { t.accent }))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(subject.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(m.snippet.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .children((k.messages > 1).then(|| text(k.messages.to_string()).font(font(12.0, 500.0)).color(t.soft)))
                .child(text(when(m.received)).font(font(12.5, 400.0)).color(t.soft));
            opens(t, l, m.id, subject)
        }).collect();
        body = body.child(title(t, &icons::LETTER, "Conversations").child(text(p.talks.len().to_string()).font(font(12.5, 400.0)).color(t.soft))).child(group(t, hair, lines));
    }
    if !p.files.is_empty() {
        let lines = p.files.iter().take(30).enumerate().map(|(i, f)| {
            let (id, open, runs) = (f.id, f.name.clone(), crate::files::runs(&f.name));
            row().key(format!("person-file-{i}")).role("button").label(f.name.clone()).focusable(true).w_full().px(14.0).py(10.0).gap(14.0).items_center().hover(t.hover).press(t.press)
                .child(icon(&icons::CLIP, 17.0).color(t.accent))
                .child(text(f.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(when(f.received)).font(font(12.5, 400.0)).color(t.soft))
                .on_press(move |s: &mut App| s.fetch_files(id, if runs { crate::files::Want::Save(open.clone()) } else { crate::files::Want::Open(open.clone()) }))
        }).collect();
        body = body.child(title(t, &icons::CLIP, "Files")).child(group(t, hair, lines));
    }
    body
}

/// What renews, when, and what it costs a year.
pub fn subs(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    use crate::subs::{Sub, dollars};
    let (at, going) = (now(), app.subs.iter().filter(|s| !s.stopped).count());
    let row_of = |i: usize, s: &Sub| {
        let (id, gone) = (s.id, s.key.clone());
        let days = (s.next - at).div_euclid(86_400);
        let next = if s.stopped { format!("Last paid {}", when(s.at)) } else if days < 0 { "Due about now".into() } else { format!("Renews about {}", when(s.next)) };
        let rose = s.was.filter(|w| *w < s.cents).map(|w| format!(" · up from {}", dollars(w))).unwrap_or_default();
        let l = row().key(format!("sub-{i}")).w_full().px(14.0).py(11.0).gap(14.0).items_center()
            .child(avatar(app, &s.address, &s.name, true, 32.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(s.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("{next}{rose}")).font(font(12.5, 400.0)).color(if rose.is_empty() { t.soft } else { t.danger }).truncate().w_full()))
            .child(col().items_end().gap(1.0)
                .child(text(format!("{} a {}", dollars(s.cents), s.every.word())).font(font(13.5, 600.0)).color(t.text))
                .children((s.every != crate::subs::Every::Year).then(|| text(format!("{} a year", dollars(s.a_year()))).font(font(12.5, 400.0)).color(t.soft))))
            .child(button(t, &format!("not-sub-{i}"), "Leave Out", false).on_press(move |s: &mut App| s.not_a_sub(&gone)));
        opens(t, l, id, format!("{}, {} a {}", s.name, dollars(s.cents), s.every.word()))
    };
    let mut body = col().gap(8.0)
        .child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if going == 0 { "No subscriptions found yet".to_string() } else { format!("About {} a year, across {}", dollars(app.subs_a_year()), plural(going, "subscription")) }))
        .child(crate::purse::tabs(app, t))
        .children(crate::hero::month_ahead(app, t, hair, &app.money_ahead()));
    let part = |stopped: bool| app.subs.iter().enumerate().filter(|(_, s)| s.stopped == stopped).map(|(i, s)| row_of(i, s)).collect::<Vec<_>>();
    if going > 0 {
        body = body.child(group(t, hair, part(false)));
    }
    if going < app.subs.len() {
        body = body.child(title(t, &icons::HOURGLASS, "May have ended")).child(group(t, hair, part(true)));
    }
    let looking = !app.gathering.is_empty();
    body = body.child(row().w_full().gap(12.0).items_center().mt(10.0)
        .child(button(t, "subs-look", if looking { "Looking…" } else { "Look Through a Year of Mail" }, going == 0).on_press(|s: &mut App| {
            if s.gathering.is_empty() {
                s.look_for_subs();
            }
        }))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, "Worked out on this Mac from your receipts, so it only knows what comes by mail. Dates are a guess unless the receipt says."))));
    wide(t, kit, "page", body, 760.0)
}

/// What AI has done with the mail here, with what it was shown.
pub fn ai(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    use crate::ai::{TEXTS, Use, dollars};
    let week: Vec<&Use> = app.uses.iter().filter(|u| u.at > now() - 7 * 86_400).collect();
    let asked = week.iter().filter(|u| !u.is_agent()).count();
    let cost: f64 = week.iter().map(|u| u.cost).sum();
    let told = if week.is_empty() { "No AI has touched your mail this week".to_string() } else {
        let mut parts = Vec::new();
        if asked > 0 {
            parts.push(format!("Letters asked AI {}", match asked { 1 => "once".into(), 2 => "twice".into(), n => format!("{n} times") }));
        }
        if week.len() > asked {
            parts.push(format!("agents did {}", plural(week.len() - asked, "thing")));
        }
        let s = parts.join(" and ");
        format!("{}{} this week", s[..1].to_uppercase(), &s[1..])
    };
    let body = col().gap(8.0);
    if let Some(part) = match app.mind.tab {
        crate::mind::Tab::Log => None,
        crate::mind::Tab::Facts => Some(crate::mind::facts as fn(&App, &Theme, f32, El) -> El),
        crate::mind::Tab::Groups => Some(crate::mind::groups as _),
        crate::mind::Tab::Cost => Some(crate::mind::cost as _),
        crate::mind::Tab::Tune => Some(crate::tune::page as _),
        crate::mind::Tab::Table => Some(crate::mind::table as _),
    } {
        return wide(t, kit, "page", part(app, t, hair, body), 760.0);
    }
    let mut body = body
        .child(crate::hero::top(app, crate::hero::Scene::Mind, "AI Activity", told))
        .child(crate::mind::tabs(app, t))
        .children((cost > 0.0).then(|| soft(t, &format!("Claude Code puts this week’s at {} in API prices. On a Claude plan it counts toward your usage instead.", dollars(cost)))));
    let some_agents = app.uses.iter().any(Use::is_agent);
    let of = app.uses_of.filter(|_| some_agents);
    if some_agents {
        body = body.child(row().mt(6.0).child(crate::pages::choices(t, [(None, "All"), (Some(false), "Letters"), (Some(true), "Agents")].into_iter().map(|(which, name)| {
            let on = of == which;
            crate::pages::choice(t, format!("uses-{}", name.to_lowercase()), "radio", name.into(), name, on).on_press(move |s: &mut App| s.uses_of = which)
        }).collect())));
    }
    let shown: Vec<&Use> = app.uses.iter().filter(|u| of.is_none_or(|a| u.is_agent() == a)).take(200).collect();
    let mut from = 0;
    while from < shown.len() {
        let day = crate::today::date(shown[from].at);
        let n = shown[from..].iter().take_while(|u| crate::today::date(u.at) == day).count();
        let name = if day == crate::today::date(now()) { "Today" } else { &day };
        body = body.child(text(name.to_string()).font(font(13.0, 700.0)).color(t.text).mt(12.0)).child(group(t, hair, shown[from..from + n].iter().map(|u| use_row(app, t, u)).collect()));
        from += n;
    }
    body = body.child(row().w_full().gap(12.0).items_center().mt(14.0)
        .children((!app.uses.is_empty()).then(|| button(t, "forget-uses", "Clear This List", false).on_press(|s: &mut App| s.forget_uses())))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, &format!("Kept on this Mac only. What was sent and what came back go after {TEXTS} days. What Letters asks gets no tools. Agents you connect can read, archive, snooze and draft, and can’t send or delete.")))));
    wide(t, kit, "page", body, 760.0)
}

fn use_row(app: &App, t: &Theme, u: &crate::ai::Use) -> El {
    let (n, going) = (u.n, app.thinking.contains(&u.n));
    let open = app.use_open.as_ref().filter(|o| o.n == n);
    let at = rune::LocalTime::at(u.at * 1000);
    // One that never ended was cut off when Letters closed.
    let end = if going { "Working…".to_string() } else if u.took == 0 { "Didn’t finish".into() } else if u.failed { "Failed".into() } else { u.told() };
    let bad = !going && (u.failed || u.took == 0);
    let about = [if u.is_agent() { u.agent.clone() } else { String::new() }, u.about.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let head = row().key(format!("use-{n}")).role("button").label(format!("{}, {about}", u.what)).focusable(true).w_full().px(14.0).py(10.0).gap(12.0).items_center().hover(t.hover).press(t.press)
        .child(el().size(30.0, 30.0).center().radius(9.0).fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(icon(if u.is_agent() { &icons::PEOPLE } else { &icons::ASK }, 16.0).color(t.accent)))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(u.what.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
            .children((!about.is_empty()).then(|| text(about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())))
        .child(col().items_end().gap(1.0)
            .child(text(crate::ui::clock(&at)).font(font(12.5, 500.0)).color(t.text))
            .children((!end.is_empty()).then(|| text(end).font(font(12.0, 400.0)).color(if bad { t.danger } else if going { t.accent } else { t.soft }))))
        .on_press(move |s: &mut App| {
            let shut = s.use_open.as_ref().is_some_and(|o| o.n == n);
            s.use_open = if shut { None } else { s.store.one_use(n) };
        });
    let Some(o) = open else { return head };
    let part = |key: &str, name: &str, said: &str| {
        (!said.is_empty()).then(|| {
            let cut: String = said.chars().take(6000).collect();
            let more = cut.len() < said.len();
            col().w_full().gap(5.0)
                .child(text(name.to_string()).font(font(12.5, 600.0)).color(t.soft))
                .child(col().key(key.to_string()).w_full().max_h(260.0).scroll(ScrollSpec { stick_bottom: false }).px(12.0).py(10.0).radius(8.0).fill(t.field)
                    .child(text(if more { format!("{cut}…") } else { cut }).font(leaded(12.0, 400.0, 18.0).mono()).color(t.text).wrap_anywhere().selectable(true).w_full()))
        })
    };
    let none = o.sent.is_empty() && o.got.is_empty();
    col().w_full().child(head).child(col().w_full().px(14.0).pb(14.0).pt(2.0).gap(12.0)
        .children((!o.model.is_empty()).then(|| text(format!("Model: {}", o.model)).font(font(12.5, 400.0)).color(t.soft)))
        .children(part("use-sent", if o.is_agent() { "The draft it wrote" } else { "What was sent" }, &o.sent))
        .children(part("use-got", if o.failed { "What went wrong" } else if o.is_agent() { "What it got" } else { "What came back" }, &o.got))
        .children(none.then(|| soft(t, "No text is kept for this.")))
        .children((!none).then(|| row().child(button(t, "copy-use", "Copy All of It", false).on_press(move |s: &mut App, tx: &mut Tx| {
            let told = s.use_told(n);
            tx.copy(&told);
            s.say("Copied");
        })))))
}

/// "2026-12-31" the way a person writes it.
fn day_of(iso: &str) -> String {
    let n: Vec<u32> = iso.split('-').filter_map(|p| p.parse().ok()).collect();
    match n[..] {
        [y, m, d] if y == rune::LocalTime::at(now() * 1000).year as u32 => format!("{} {d}", crate::ui::month(m)),
        [y, m, d] => format!("{} {d}, {y}", crate::ui::month(m)),
        _ => iso.to_string(),
    }
}
