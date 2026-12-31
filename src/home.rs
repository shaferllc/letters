//! How Today and clearing the inbox look. Both have the window to themselves.

use rune::{Align, El, ScrollSpec, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};

use crate::app::{App, now, plural};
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
    let mut body = col().gap(8.0)
        .child(text(crate::today::date(at)).font(font(13.0, 600.0)).color(t.soft))
        .child(text(d.told()).key("headline").role("heading").font(leaded(29.0, 700.0, 37.0)).color(t.text).wrap().w_full().mb(4.0))
        .children(mailboxes(app, t).map(|m| m.mb(8.0)));
    let of = app.today_of.as_deref();
    if app.is_all_clear() && of.is_none() {
        body = body.child(row().w_full().justify_center().py(10.0).child(crate::scene::all_clear(t, at, 520.0)));
    }
    let n = app.count(of);
    if n > 0 {
        body = body.child(
            row().w_full().px(16.0).py(12.0).gap(10.0).items_center().flex_wrap().radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }))
                .child(icon(&icons::INBOX, 19.0).color(t.accent))
                .child(text(format!("{n} in {} inbox", if of.is_some() { "this" } else { "your" })).font(font(14.0, 600.0)).color(t.text).truncate().grow(1.0).min_w(110.0))
                .child(button(t, "see-inbox", "Open Inbox", false).on_press(|s: &mut App, tx: &mut Tx| s.choose(s.today_of.clone(), tx)))
                .children((!app.is_focused(at)).then(|| button(t, "start-focus", "Focus…", false).help("Holds new mail for a while, except from people you marked as important").on_press(|s: &mut App, tx: &mut Tx| s.focus_menu("start-focus", tx))))
                .children((n > 4).then(|| button(t, "start-sweep", "Two-Minute Sweep", false).on_press(go("sweep"))))
                .child(button(t, "start-pass", "Clear It (P)", true).on_press(go("pass"))),
        );
    }
    if let Some((n, next)) = app.coming(at) {
        body = body.child(row().w_full().px(16.0).py(9.0).gap(12.0).items_center().radius(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 }))
            .child(icon(&icons::CLOCK, 17.0).color(t.soft))
            .child(text(format!("{} at {}", if n == 1 { "1 message comes".to_string() } else { format!("{n} messages come") }, crate::ui::clock(&rune::LocalTime::at(next * 1000)))).font(font(13.5, 500.0)).color(t.text).grow(1.0))
            .child(button(t, "see-coming", "See Them Now", false).on_press(go("coming"))));
    }
    body = asking(app, t, hair, body);
    let brief = app.brief_of(of);
    if let Some(b) = brief {
        body = body.child(title(t, &icons::SUN, &of.map_or("Brief".to_string(), |o| format!("Brief for {}", app.short(o)))).child(text(when(b.at)).font(font(12.5, 400.0)).color(t.soft)).child(button(t, "brief-aloud", "Read Aloud", false).help("Press again to stop").on_press(|s: &mut App| s.speak_brief())))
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
        body = body.child(title(t, &icons::REPLY, "Waiting on you")).child(group(t, hair, lines.collect()));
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
        body = body.child(title(t, &icons::HOURGLASS, "Still waiting for an answer")).child(group(t, hair, lines.collect()));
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
        body = body.child(title(t, &icons::PEOPLE, if app.is_strict() { "Waiting to get in" } else { "Writing for the first time" })).child(group(t, hair, lines));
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
        body = body.child(title(t, &icons::TICK, "You said you would")).child(group(t, hair, lines.collect()));
    }
    if !d.soon.is_empty() {
        let lines = d.soon.iter().enumerate().map(|(i, s)| {
            let day = s.day(at);
            let late = s.days < 0;
            let l = row().key(format!("soon-{i}")).w_full().px(14.0).py(11.0).gap(14.0).items_center()
                .child(el().size(32.0, 32.0).center().radius(9.0).fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(icon(if s.bill { &icons::MONEY } else { &icons::CALENDAR }, 17.0).color(t.accent)))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(s.title.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(s.about.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full()))
                .child(text(if s.order == i64::MAX { String::new() } else { day.clone() }).font(font(13.0, 600.0)).color(if late { t.danger } else { t.text }));
            opens(t, l, s.id, format!("{}, {}, {day}", s.title, s.about))
        });
        body = body.child(title(t, &icons::CALENDAR, "Coming up")).child(group(t, hair, lines.collect()));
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
        body = body.child(title(t, &icons::ACTIVITY, "Your apps")).child(row().w_full().gap(8.0).flex_wrap().children(dots));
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
            body = body.child(col().w_full().mt(4.0).child(group(t, hair, down)));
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
        body = body.child(title(t, &icons::BUG, "Something broke")).child(group(t, hair, lines.collect()));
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
                .children(app.here.claude.then(|| {
                    let m = m.clone();
                    button(t, &format!("again-{i}-claude"), "Draft With Claude", false).help("Sends Claude what you wrote. The draft waits in Drafts").on_press(move |s: &mut App| s.draft_again(&m))
                }))
                .child(button(t, &format!("again-{i}"), "Write Again", true).on_press(move |s: &mut App, tx: &mut Tx| s.write_again(&again, tx)))
                .child(button(t, &format!("stop-{i}"), "Stop Waiting", false).on_press(move |s: &mut App| s.stop_waiting(&stop)))
        });
        body = body.child(title(t, &icons::HOURGLASS, "No answer yet")).child(group(t, hair, lines.collect()));
    }
    if !d.boxes.is_empty() {
        let of = |id: i64| app.store.get(id).ok().flatten().map(|m| m.address).unwrap_or_default();
        let lines = d.boxes.iter().map(|b| {
            let about = text(b.subject.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full();
            let mut l = line(app, t, format!("box-{}", b.id), &of(b.id), &b.name, &b.going(now()), about).items_center();
            if let Some((number, url)) = &b.tracking {
                let url = url.clone();
                l = l.child(button(t, &format!("track-{}", b.id), "Track", false).help(number.clone()).on_press(move |_: &mut App, tx: &mut Tx| {
                    tx.open_url(&url).ok();
                }));
            }
            opens(t, l, b.id, format!("{}, {}, {}", b.name, b.going(now()), b.subject))
        });
        body = body.child(title(t, &icons::BOX, "On its way")).child(group(t, hair, lines.collect()));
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
        body = body.child(title(t, &icons::NEWS, "Today’s digest").child(button(t, "clear-digest", "Archive All", false).h(26.0).on_press(go("clear-digest")))).child(group(t, hair, lines));
    }
    if let Some(e) = &app.brief_trouble {
        body = body.child(text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(14.0));
    }
    body = body.children(app.here.claude.then(|| row().w_full().mt(22.0).gap(12.0).items_center()
        .child(button(t, "make-brief", if app.is_briefing(of) { "Reading your mail…" } else if brief.is_some() { "New Brief" } else { "Brief Me" }, false).on_press(go("make-brief")))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, "Claude reads the last four days of this mailbox, or all of them under All, and sums it up. It counts toward your Claude usage. Everything else here is worked out on this Mac.")))));
    wide(t, kit, "page", body, 760.0)
}

/// Whose day it is, when there's more than one mailbox. A dot marks one with a fresh brief.
/// How many mailboxes Today shows by name.
const SHOWN: usize = 5;

fn mailboxes(app: &App, t: &Theme) -> Option<El> {
    if app.accounts.len() < 2 {
        return None;
    }
    let one = |name: String, email: Option<String>| {
        let on = app.today_of == email;
        let e = row().key(format!("today-{}", email.as_deref().unwrap_or("all"))).role("tab").checked(on).focus_selected(on).label(name.clone()).focusable(true).h(28.0).px(12.0).gap(6.0).items_center().radius(7.0)
            .child(text(name).font(font(13.0, 600.0)).color(if on { t.accent } else { t.text }))
            .children(app.brief_of(email.as_deref()).is_some().then(|| el().size(5.0, 5.0).radius(2.5).fill(t.accent)))
            .on_press(move |s: &mut App, tx: &mut Tx| s.today_for(email.clone(), tx));
        if on { e.fill(crate::pages::tint(t)) } else { e.hover(t.hover) }
    };
    // With many, the ones with something in them are enough. The rest are behind a button.
    let (mut shown, mut rest): (Vec<_>, Vec<_>) = app.accounts.iter().filter(|a| app.shows(None, &a.email)).partition(|a| app.accounts.len() <= SHOWN || app.today_of.as_ref() == Some(&a.email) || app.count(Some(&a.email)) > 0);
    if shown.len() > SHOWN {
        let (keep, over): (Vec<_>, Vec<_>) = shown.into_iter().enumerate().partition(|(i, a)| *i < SHOWN || app.today_of.as_ref() == Some(&a.email));
        shown = keep.into_iter().map(|(_, a)| a).collect();
        rest.extend(over.into_iter().map(|(_, a)| a));
    }
    let rest: Vec<(String, String)> = rest.into_iter().map(|a| (a.email.clone(), app.short(&a.email))).collect();
    Some(row().key("today-mailboxes").role("tablist").focus_group().w_full().gap(2.0).mb(6.0).flex_wrap()
        .child(one(app.profile().map_or("All".into(), |p| p.name.clone()), None))
        .children(shown.into_iter().map(|a| one(app.short(&a.email), Some(a.email.clone()))))
        .children((!rest.is_empty()).then(|| button(t, "today-more", &format!("{} More", rest.len()), false).h(28.0).on_press(move |_: &mut App, tx: &mut Tx| {
            let menu = rest.iter().fold(rune::PopupMenu::new(), |m, (email, name)| m.item(rune::PopupItem::new(email.clone(), name.clone())));
            tx.popup_menu(menu, "today-more", |s: &mut App, picked, tx| {
                if let Some(email) = picked {
                    s.today_for(Some(email.into()), tx);
                }
            });
        }))))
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
    let lines: Vec<El> = found.iter().take(200).enumerate().map(|(i, f)| {
        let (id, open, save, name) = (f.id, f.name.clone(), f.name.clone(), f.name.clone());
        let runs = crate::files::runs(&f.name);
        row().key(format!("filed-{i}")).role("button").label(format!("{name} from {}", f.who)).focusable(true).w_full().px(14.0).py(10.0).gap(14.0).items_center().hover(t.hover).press(t.press)
            .child(el().size(34.0, 34.0).center().radius(8.0).fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(
                text(name.rsplit_once('.').map(|(_, e)| e.chars().take(4).collect::<String>().to_uppercase()).unwrap_or_else(|| "?".into())).font(font(9.5, 800.0)).color(t.accent)))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(f.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("{} · {}", f.who, f.subject)).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .child(text(when(f.received)).font(font(12.5, 400.0)).color(t.soft))
            .child(button(t, &format!("filed-save-{i}"), "Save", false).on_press(move |s: &mut App| s.fetch_files(id, crate::files::Want::Save(save.clone()))))
            .child(button(t, &format!("filed-mail-{i}"), "Message", false).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx)))
            .on_press(move |s: &mut App| s.fetch_files(id, if runs { crate::files::Want::Save(open.clone()) } else { crate::files::Want::Open(open.clone()) }))
    }).collect();
    if app.trove.on {
        return wide(t, kit, "page", col().gap(12.0).child(crate::trove::switch(app, t)).child(crate::trove::body(app, t, hair)), 760.0);
    }
    let mut body = col().gap(12.0).child(crate::trove::switch(app, t)).child(find).child(kinds);
    body = if lines.is_empty() {
        body.child(col().w_full().items_center().pt(50.0).gap(12.0).child(crate::ui::picture(t, &icons::CLIP)).child(text("Nothing matches here").key("no-files").font(font(14.0, 400.0)).color(t.soft)))
    } else {
        body.child(group(t, hair, lines))
    };
    body = body.child(row().w_full().gap(12.0).items_center().mt(6.0)
        .child(button(t, "files-everywhere", if app.files_waiting > 0 { "Looking…" } else { "Look Through All My Mail" }, false).on_press(|s: &mut App| s.find_files_everywhere()))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, "This list is from the mail kept on this Mac. Older files are still with your mail services."))));
    wide(t, kit, "page", body, 760.0)
}

/// The box to ask about mail, and the answer.
fn asking(app: &App, t: &Theme, hair: f32, mut body: El) -> El {
    if !app.here.claude {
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
            .child(crate::ui::picture(t, &icons::TICK))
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
pub fn person(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let p = &app.person;
    let (write, show) = (p.clone(), p.address.clone());
    let watched = app.watched.contains(&p.address);
    let watch = p.address.clone();
    let looking = app.gathering.contains(&p.address);
    let told = if p.first == 0 {
        "Nothing from them is kept on this Mac".to_string()
    } else {
        let yours = if p.yours > 0 { format!(", {} from you", p.yours) } else { String::new() };
        {
            let since = when(p.first);
            format!("{} from them{yours}, since {}", plural(p.theirs, "message"), if since.contains(':') { "today".into() } else { since })
        }
    };
    // The note comes first, so everything there is to press is together.
    let mut rest = crate::folk::about(app, t, &p.address);
    let note = rest.remove(0);
    let mut body = col().gap(8.0)
        .child(row().w_full().gap(16.0).items_center().mb(6.0)
            .child(avatar(app, &p.address, &p.name, false, 56.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(p.name.clone()).font(font(21.0, 700.0)).color(t.text).truncate().w_full())
                .child(text(p.address.clone()).font(font(13.5, 400.0)).color(t.soft).truncate().w_full().selectable(true))
                .child(text(told).font(font(12.5, 400.0)).color(t.soft))))
        .child(note)
        .child(row().w_full().gap(8.0).flex_wrap()
            .child(button(t, "person-write", "Write", true).on_press(move |s: &mut App, tx: &mut Tx| s.write_to(&write.name, &write.address, tx)))
            .child(button(t, "person-inbox", "In the Inbox", false).on_press(move |s: &mut App, tx: &mut Tx| {
                s.choose(None, tx);
                s.filter(Some(show.clone()), tx);
            }))
            .child(button(t, "person-watch", if watched { "Stop Notifying Me" } else { "Notify Me" }, false).on_press(move |s: &mut App| s.watch(&watch, !watched)))
            .child({
                let (a, blocked) = (p.address.clone(), app.is_blocked(&p.address));
                button(t, "person-block", if blocked { "Unblock" } else { "Block…" }, false).on_press(move |s: &mut App, tx: &mut Tx| {
                    if blocked {
                        s.off_the_lists(&a);
                        return s.say(&format!("Unblocked {a}"));
                    }
                    let a = a.clone();
                    let n = s.store.ids_from(&a).map_or(0, |i| i.len());
                    let menu = rune::PopupMenu::new()
                        .item(rune::PopupItem::new("block", "Block"))
                        .item(rune::PopupItem::new("gone", "Block, and Delete What’s in the Inbox"))
                        .item(rune::PopupItem::new("all", format!("Block, and Delete All {}", plural(n, "Message"))));
                    tx.popup_menu(menu, "person-block", move |s: &mut App, picked, tx| match picked {
                        Some("all") => s.block_and_forget(&a, tx),
                        Some(what) => {
                            s.block_now(&[a.clone()], what == "gone", tx);
                            s.open_person(&a, tx);
                        }
                        None => {}
                    });
                })
            })
            .child(button(t, "person-look", if looking { "Looking…" } else { "Look Through All My Mail" }, false).on_press(|s: &mut App| s.look_for_person())))
        .children(rest);
    if !p.promises.is_empty() {
        let lines = p.promises.iter().map(|x| {
            let n = x.n;
            row().key(format!("person-promise-{n}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(words(t, format!("“{}”", x.said), 13.5, 500.0).grow(1.0).min_w(0.0))
                .child(text(when(x.due)).font(font(12.5, 600.0)).color(t.soft))
        }).collect();
        body = body.child(title(t, &icons::TICK, "You said you would")).child(group(t, hair, lines));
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
    wide(t, kit, "page", body, 760.0)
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
        .child(text("Money and Home").font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, if going == 0 { "No subscriptions found yet".to_string() } else { format!("About {} a year, across {}", dollars(app.subs_a_year()), plural(going, "subscription")) }, 21.0, 700.0))
        .child(crate::purse::tabs(app, t));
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
            parts.push(format!("Letters asked Claude {}", match asked { 1 => "once".into(), 2 => "twice".into(), n => format!("{n} times") }));
        }
        if week.len() > asked {
            parts.push(format!("agents did {}", plural(week.len() - asked, "thing")));
        }
        let s = parts.join(" and ");
        format!("{}{} this week", s[..1].to_uppercase(), &s[1..])
    };
    let body = col().gap(8.0).child(text("AI Activity").font(font(13.0, 600.0)).color(t.soft));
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
        .child(words(t, told, 21.0, 700.0))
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
        .child(col().grow(1.0).min_w(0.0).child(soft(t, &format!("Kept on this Mac only. What was sent and what came back go after {TEXTS} days. Claude gets no tools from Letters. Agents you connect can read, archive, snooze and draft, and can’t send or delete.")))));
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
        .children(part("use-sent", if o.is_agent() { "The draft it wrote" } else { "Sent to Claude" }, &o.sent))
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
