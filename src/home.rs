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
fn wide(t: &Theme, kit: &Kit, key: &'static str, body: El, most: f32) -> El {
    col().key("main").grow(1.0).min_w(0.0).h_full().fill(t.bg)
        .child(el().w_full().h(BAR_H * 0.6).window_drag())
        .child(
            col().key(key).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
                .child(row().w_full().justify_center().child(body.grow(1.0).max_w(most).px(32.0).pb(60.0)))
                .scroll_bar(kit),
        )
}

pub fn today(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let (d, at) = (&app.today, now());
    let mut body = col().gap(8.0)
        .child(text(crate::today::date(at)).font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, d.told(), 21.0, 700.0).mb(8.0));
    let n = app.count(None);
    if n > 0 {
        body = body.child(
            row().w_full().px(16.0).py(12.0).gap(12.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }))
                .child(icon(&icons::INBOX, 19.0).color(t.accent))
                .child(text(format!("{} in your inbox", plural(n, "message"))).font(font(14.0, 600.0)).color(t.text).grow(1.0))
                .child(button(t, "see-inbox", "Open Inbox", false).on_press(go("inbox")))
                .child(button(t, "start-pass", "Clear It (P)", true).on_press(go("pass"))),
        );
    }
    body = asking(app, t, hair, body);
    let brief = app.brief.as_ref().filter(|b| at - b.at < 86_400);
    if let Some(b) = brief {
        body = body.child(title(t, &icons::SUN, "Brief").child(text(when(b.at)).font(font(12.5, 400.0)).color(t.soft)))
            .child(words(t, b.summary.clone(), 14.5, 450.0).selectable(true));
    }
    if !d.waiting.is_empty() {
        let lines = d.waiting.iter().enumerate().map(|(i, m)| {
            // What they want, when the brief worked it out.
            let said = brief.and_then(|b| b.answer.iter().find(|x| x.id == m.id.to_string())).map_or_else(|| m.subject.clone(), |x| x.text.clone());
            let about = words(t, said.clone(), 13.0, if m.seen { 400.0 } else { 600.0 });
            opens(t, line(app, t, format!("waiting-{i}"), &m.address, &m.name, &when(m.received), about), m.id, format!("{}: {said}", m.name))
        });
        body = body.child(title(t, &icons::REPLY, "Waiting on you")).child(group(t, hair, lines.collect()));
        if d.more > 0 {
            body = body.child(row().child(button(t, "more-people", &format!("{} More", d.more), false).on_press(go("tab-people"))));
        }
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
    if !d.trouble.is_empty() {
        let lines = d.trouble.iter().enumerate().map(|(i, (m, n))| {
            let about = text(m.subject.clone()).font(font(13.0, 400.0)).color(t.text).truncate().w_full();
            let aside = if *n > 1 { format!("{n} times, last {}", when(m.received)) } else { when(m.received) };
            opens(t, line(app, t, format!("trouble-{i}"), &m.address, &m.name, &aside, about), m.id, m.subject.clone())
        });
        body = body.child(title(t, &icons::BUG, "Something broke")).child(group(t, hair, lines.collect()));
    }
    if !app.unanswered.is_empty() {
        let lines = app.unanswered.iter().enumerate().map(|(i, (m, d))| {
            let (again, stop) = (m.clone(), m.clone());
            row().key(format!("wait-{i}")).w_full().px(14.0).py(10.0).gap(8.0).items_center()
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(d.to.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("{} · no answer in {}", d.subject, plural(d.remind as usize, "day"))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .child(button(t, &format!("again-{i}"), "Write Again", true).on_press(move |s: &mut App, tx: &mut Tx| s.write_again(&again, tx)))
                .child(button(t, &format!("stop-{i}"), "Stop Waiting", false).on_press(move |s: &mut App| s.stop_waiting(&stop)))
        });
        body = body.child(title(t, &icons::HOURGLASS, "No answer yet")).child(group(t, hair, lines.collect()));
    }
    if !d.boxes.is_empty() {
        let of = |id: i64| app.store.get(id).ok().flatten().map(|m| m.address).unwrap_or_default();
        let lines = d.boxes.iter().map(|b| {
            let about = text(b.subject.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full();
            let mut l = line(app, t, format!("box-{}", b.id), &of(b.id), &b.name, b.state, about).items_center();
            if let Some((number, url)) = &b.tracking {
                let url = url.clone();
                l = l.child(button(t, &format!("track-{}", b.id), "Track", false).help(number.clone()).on_press(move |_: &mut App, tx: &mut Tx| {
                    tx.open_url(&url).ok();
                }));
            }
            opens(t, l, b.id, format!("{}, {}, {}", b.name, b.state, b.subject))
        });
        body = body.child(title(t, &icons::BOX, "On its way")).child(group(t, hair, lines.collect()));
    }
    if let Some(e) = &app.brief_trouble {
        body = body.child(text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(14.0));
    }
    body = body.child(row().w_full().mt(22.0).gap(12.0).items_center()
        .child(button(t, "make-brief", if app.briefing { "Reading your mail…" } else if brief.is_some() { "New Brief" } else { "Brief Me" }, false).on_press(go("make-brief")))
        .child(col().grow(1.0).min_w(0.0).child(soft(t, "Claude reads the last four days of your inbox and sums it up. It counts toward your Claude usage. Everything else here is worked out on this Mac."))));
    wide(t, kit, "page", body, 760.0)
}

/// The box to ask about mail, and the answer.
fn asking(app: &App, t: &Theme, hair: f32, mut body: El) -> El {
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
    wide(t, kit, "page", body, 720.0)
}
