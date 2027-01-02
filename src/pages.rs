//! What the right side shows besides a conversation: writing, drafts, rules and the brief.

use rune::{Align, El, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};

use crate::app::{App, now};
use crate::lists::{SUBJECT, Task};
use crate::rules::Rule;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{BAR_H, moment};

/// How long a rule can leave mail in the inbox.
const DAYS: [(i64, &str); 5] = [(0, "As it comes in"), (1, "After a day"), (3, "3 days"), (7, "A week"), (30, "A month")];

pub fn words(t: &Theme, s: impl Into<String>, size: f32, weight: f32) -> El {
    let e = text(s.into()).font(leaded(size, weight, size * 1.5)).color(t.text).wrap().w_full();
    if size >= 17.0 && weight >= 700.0 { e.role("heading") } else { e }
}

/// Lines that belong together, on one card with thin rules between them.
pub fn group(t: &Theme, hair: f32, lines: Vec<El>) -> El {
    let last = lines.len().saturating_sub(1);
    col().w_full().radius(12.0).clip_rounded(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).children(lines.into_iter().enumerate().map(|(i, l)| {
        // As far in on both sides as what's on the card.
        let rule = (i < last).then(|| row().w_full().px(14.0).child(el().grow(1.0).h(hair).fill(t.edge)));
        col().w_full().child(l).children(rule)
    }))
}

/// A line on a card: a picture, a name with something quiet across from it, and what it's about.
pub fn line(app: &App, t: &Theme, key: String, address: &str, name: &str, aside: &str, about: El) -> El {
    row().key(key).w_full().px(14.0).py(11.0).gap(14.0).items_center()
        .child(crate::ui::avatar(app, address, name, true, 32.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(name.to_string()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
            .child(about))
        .children((!aside.is_empty()).then(|| text(aside.to_string()).font(font(12.5, 400.0)).color(t.soft)))
}

/// Makes a line open its message, wherever that is now.
pub fn opens(t: &Theme, line: El, id: i64, label: String) -> El {
    line.role("button").label(label).focusable(true).hover(t.hover).press(t.press).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
        .child(col().h_full().justify_center().child(icon(&icons::CHEVRON, 14.0).color(t.faint)))
}

pub fn title(t: &Theme, glyph: &'static rune::Icon, name: &str) -> El {
    row().w_full().gap(8.0).items_center().mt(22.0).mb(2.0)
        .child(icon(glyph, 17.0).color(t.accent))
        .child(text(name.to_string()).role("heading").font(font(14.0, 700.0)).color(t.text).grow(1.0))
}

pub fn soft(t: &Theme, s: impl Into<String>) -> El {
    text(s.into()).font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full()
}

pub fn button(t: &Theme, key: &str, name: &str, strong: bool) -> El {
    el().key(key.to_string())
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .h(30.0)
        .px(13.0)
        .center()
        .radius(7.0)
        .fill(if strong { t.accent } else { t.field })
        .press(t.press)
        .press_scale(0.96)
        .child(text(name.to_string()).font(font(13.0, 600.0)).color(if strong { t.on_accent } else { t.text }))
}

/// The top of a page: what it's called, and what there is to say about it.
pub fn top(t: &Theme, name: &str, said: impl Into<String>) -> El {
    col().w_full().gap(4.0)
        .child(text(name.to_string()).font(font(13.0, 600.0)).color(t.soft))
        .child(text(said.into()).role("heading").font(leaded(21.0, 700.0, 30.0)).color(t.text).wrap().w_full())
}

/// What everything that's picked one of a few sits on: a switch, with the one that's on raised.
pub fn track(t: &Theme, role: &'static str, all: Vec<El>) -> El {
    row().role(role).focus_group().px(2.0).py(2.0).gap(2.0).radius(9.0).fill(t.field).items_center().children(all)
}

/// Raises the one that's on. With the same name, it glides there from the last one.
pub fn raise(t: &Theme, e: El, name: &str, on: bool) -> El {
    if !on {
        return e.hover(t.hover);
    }
    let fill = if t.dark { t.text.alpha(0.17) } else { t.bg };
    e.child(crate::scene::glide(name, fill, 7.0).shadow(1.0, 3.0, t.shadow.alpha(if t.dark { 0.2 } else { 0.14 })).paint_order(-1))
}

/// How many, beside a name in a switch.
pub fn badge(t: &Theme, n: usize, on: bool) -> El {
    row().h(16.0).min_w(16.0).px(5.0).center().radius(8.0).fill(if on { tint(t) } else { t.text.alpha(if t.dark { 0.1 } else { 0.06 }) })
        .child(crate::scene::rolling(n, font(11.0, 600.0), if on { t.accent } else { t.soft }))
}

/// A part of a page to turn to.
pub fn tab(t: &Theme, key: &str, name: &str, on: bool) -> El {
    let e = el().key(key.to_string()).role("tab").checked(on).focus_selected(on).label(name.to_string()).focusable(true).h(28.0).px(13.0).center().radius(7.0)
        .child(text(name.to_string()).font(font(13.0, 600.0)).color(if on { t.text } else { t.soft }));
    raise(t, e, key.rsplit_once('-').map_or(key, |(a, _)| a), on)
}

pub fn tabs(t: &Theme, all: Vec<El>) -> El {
    row().w_full().mb(6.0).child(track(t, "tablist", all).flex_wrap().max_w_full())
}

/// What marks the one that's picked in a list.
pub fn tint(t: &Theme) -> rune::Color {
    t.accent.alpha(if t.dark { 0.2 } else { 0.11 })
}

/// One of a few choices side by side, for `choices`.
pub fn choice(t: &Theme, key: String, role: &'static str, label: String, name: &str, on: bool) -> El {
    let group = key.rsplit_once('-').map_or(key.clone(), |(a, _)| a.to_string());
    let e = el().key(key).role(role).checked(on).focus_selected(on).label(label).focusable(true).h(26.0).px(12.0).center().radius(7.0)
        .child(text(name.to_string()).font(font(12.5, 600.0)).color(if on { t.text } else { t.soft }));
    raise(t, e, &group, on)
}

pub fn choices(t: &Theme, all: Vec<El>) -> El {
    track(t, "radiogroup", all)
}

pub fn go(id: &'static str) -> impl Fn(&mut App, &mut Tx) {
    move |s, tx| s.command(id, tx)
}

fn page(t: &Theme, kit: &Kit, hair: f32, bar: El, body: El) -> El {
    col()
        .key("main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(t.bg)
        .child(bar.w_full().h(BAR_H).px(18.0).gap(8.0).items_center().window_drag())
        .child(el().w_full().h(hair).fill(t.edge))
        .child(
            col()
                .key("page")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(body.w_full().max_w(760.0).px(32.0).pt(24.0).pb(60.0))
                .scroll_bar(kit),
        )
}

fn heading(t: &Theme, s: &str) -> El {
    text(s.to_string()).role("heading").font(font(15.0, 700.0)).color(t.text).truncate()
}

pub fn field(t: &Theme, key: &'static str, name: &str, hint: &str, value: &TextEdit, edit: fn(&mut App) -> &mut TextEdit, next: &'static str) -> El {
    text_input(value, font(14.0, 400.0))
        .key(key)
        .label(name.to_string())
        .test_id(crate::shy::PICTURE).placeholder(hint.to_string(), t.faint)
        .on_edit(edit)
        .single_line()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .on_submit(move |_: &mut App, tx: &mut Tx| tx.focus(next, false))
}

// Writing

pub fn write(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let Some(w) = &app.writing else { return el().grow(1.0) };
    if let Some(ink) = crate::ink::page(app, t, kit) {
        return el().key("main").grow(1.0).min_w(0.0).h_full().child(ink);
    }
    let id = w.draft.id;
    let bar = row()
        // The buttons that close a window are on the left.
        .children(app.at_desk().then(|| el().w(66.0)))
        .child(heading(t, if !w.notes.is_empty() || app.space.get().0 < 920.0 { "" } else if w.draft.forwards { "Forward" } else if w.draft.answers.is_empty() { "New" } else { "Reply" }).grow(1.0))
        // Claude's draft comes back to the main window, so it's asked for there.
        .children((!app.at_desk() && app.can_ask()).then(|| button(t, "write-for-me", &if app.ghost { "Writing…".to_string() } else { app.named("Write With Claude") }, false)
                .help(app.named("Sends this conversation, what you’ve typed and a few emails you’ve sent to Claude"))
                .on_press(go("write-for-me"))))
        .child(button(t, "stop-writing", "Close", false).help("Keeps it in Drafts").on_press(go("stop-writing")))
        .child(crate::ui::named_button(t, "send-later", "Send Later (⌘⇧Return)", &icons::CLOCK, "Later", true))
        .child(button(t, "send", if w.notes.is_empty() { "Send" } else { "Send Anyway" }, true).help("Send (⌘Return)").on_press(go("send")));
    // What can go in it or be done with it, each with its name.
    let does = |id: &'static str, help: &str, glyph: &'static rune::Icon, name: &'static str| {
        row().key(id).role("button").label(help.to_string()).help(help.to_string()).focusable(true).h(28.0).px(8.0).gap(5.0).items_center().radius(7.0).hover(t.hover).press(t.press).press_scale(0.96).hover_group()
            .child(icon(glyph, 16.0).color(t.soft).group_color(t.text)).child(text(name).font(font(12.5, 550.0)).color(t.text)).on_press(go(id))
    };
    let kit_row = row().role("toolbar").label("This message").focus_group().w_full().ml(-8.0).mt(-12.0).mb(4.0).flex_wrap()
        .child(does("attach", "Attach Files (⌘⇧A)", &icons::CLIP, "Attach"))
        .child(does("offer-times", "Offer Times You’re Free", &icons::CALENDAR, "Offer Times"))
        .child(does("templates", "Templates", &icons::DRAFT, "Templates"))
        .child(does("earlier", "Earlier Versions", &icons::HOURGLASS, "Versions"))
        .children((!app.at_desk()).then(|| does("own-window", "Open in Its Own Window (⌃⌘O)", &icons::OUT, "Window")))
        .child(does("discard", "Throw Away This Draft", &icons::TRASH, "Discard").on_press(move |s: &mut App, tx: &mut Tx| s.discard(id, tx)));
    let line = |label: &str, inside: Vec<El>| {
        col()
            .w_full()
            .child(
                row()
                    .w_full()
                    .h(38.0)
                    .gap(10.0)
                    .items_center()
                    .child(text(label.to_string()).font(font(13.0, 500.0)).color(t.soft).w(56.0))
                    .children(inside),
            )
            .child(el().w_full().h(hair).fill(t.edge))
    };
    let accounts: Vec<String> = app.in_sight().flat_map(|a| std::iter::once(a.email.clone()).chain(app.aliases(&a.email))).collect();
    let mut from = row()
        .key("from")
        .h(26.0)
        .px(8.0)
        .ml(-8.0)
        .items_center()
        .radius(6.0)
        .child(text(w.draft.sender().to_string()).font(font(13.5, 400.0)).color(t.text));
    // An answer goes from the account it came to.
    if accounts.len() > 1 && w.draft.answers.is_empty() {
        from = from
            .role("button")
            .label(format!("From {}. Change address", w.draft.sender()))
            .focusable(true)
            .fill(t.field)
            .on_press(move |_: &mut App, tx: &mut Tx| {
                let menu = accounts.iter().fold(PopupMenu::new(), |m, a| m.item(PopupItem::new(a.clone(), a.clone())));
                tx.popup_menu(menu, "from", |s: &mut App, picked, _| {
                    if let Some(a) = picked {
                        s.write_from(a);
                    }
                });
            });
    }
    let mut body = col()
        .child(kit_row)
        .child(line("To", vec![field(t, "to", "To", "name@example.com, another@example.com", &w.to, |s| &mut writing(s).to, "cc")]));
    for (name, address) in app.suggested() {
        let pick = address.clone();
        body = body.child(
            row()
                .key(format!("suggest-{address}"))
                .role("button")
                .label(format!("Add {address}"))
                .focusable(true)
                .w_full()
                .h(30.0)
                .pl(66.0)
                .gap(8.0)
                .items_center()
                .radius(6.0)
                .hover(t.hover)
                .child(text(name).font(font(13.0, 500.0)).color(t.text))
                .child(text(address).font(font(12.5, 400.0)).color(t.soft).truncate())
                .on_press(move |s: &mut App, tx: &mut Tx| s.take_suggestion(&pick, tx)),
        );
    }
    body = body.children(crate::with::hints(app, t)).children(crate::pen::apart(app, t));
    body = body
        .child(line("Cc", vec![field(t, "cc", "Cc", "", &w.cc, |s| &mut writing(s).cc, if w.bcc_shown { "bcc" } else { "subject" })]
            .into_iter().chain((!w.bcc_shown).then(|| text("Bcc").key("show-bcc").role("button").label("Add Bcc").help("Someone who gets it without the others seeing").focusable(true).align_y(Align::Center).h(24.0).px(7.0).radius(6.0).hover(t.hover).font(font(12.5, 600.0)).color(t.soft)
                .on_press(|s: &mut App, tx: &mut Tx| { writing(s).bcc_shown = true; tx.focus("bcc", false); }))).collect()))
        .children(w.bcc_shown.then(|| line("Bcc", vec![field(t, "bcc", "Bcc", "", &w.bcc, |s| &mut writing(s).bcc, "subject")])))
        .child(line("From", vec![
            from,
            text("as").font(font(13.0, 400.0)).color(t.soft),
            field(t, "from-name", "Your name", "Your name", &w.name, |s| &mut writing(s).name, "subject"),
        ]))
        .child(line("Subject", vec![field(t, "subject", "Subject", "", &w.subject, |s| &mut writing(s).subject, "body")]))
        .children((!w.files.is_empty()).then(|| {
            row().w_full().gap(8.0).pt(12.0).flex_wrap().children(w.files.iter().enumerate().map(|(i, f)| {
                if crate::ink::is_picture(f) {
                    return picture_chip(app, t, w, i, f);
                }
                row().h(28.0).pl(10.0).pr(4.0).gap(6.0).items_center().radius(6.0).fill(t.field)
                    .child(icon(&icons::CLIP, 14.0).color(t.soft))
                    .child(text(crate::files::shown(f)).font(font(12.0, 500.0)).color(t.text).truncate())
                    .child(small_close(t, &format!("detach-{i}"), "Take this file off").size(20.0, 20.0).on_press(move |s: &mut App| s.detach(i)))
            }))
        }))
        .children(w.trouble.as_ref().map(|e| {
            text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().pt(12.0)
        }))
        .children(crate::bulky::strip(app, t).map(|n| n.mt(12.0)))
        .children(notes(t, &w.notes, true).map(|n| n.mt(12.0)))
        .children(crate::pen::blanks(app, t))
        .children(app.prefs.rich.then(|| tools(t, w.looks, app.is_heard(crate::ear::To::Message))))
        .child(if w.looks { looks(app, t, &w.body.text).min_h(if w.draft.quoted.is_empty() { 320.0 } else { 160.0 }).pt(16.0) } else {
            text_input(&w.body, leaded(14.0, 400.0, 22.0))
                .key("body")
                .label("Message")
                .placeholder("Write your message", t.faint)
                .w_full()
                .min_h(if w.draft.quoted.is_empty() { 320.0 } else { 160.0 })
                .pt(16.0)
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .no_focus_ring()
                .on_edit(|s: &mut App| &mut writing(s).body)
                .on_input_paste(|s: &mut App, c, _| s.paste_in(c))
                // Return starts a new line. Sending takes a button or ⌘Return.
                .on_submit(|s: &mut App, tx: &mut Tx| s.new_line(tx))
        })
        .children(slash_menu(app, t));
    let only = App::only_to(&w.to.text);
    let theirs = only.as_ref().and_then(|(_, a)| app.signature_for(a));
    let own = theirs.is_some();
    let sign = theirs.unwrap_or_else(|| app.signature(&w.draft.from));
    let who = only.map(|(n, a)| if n.is_empty() { a } else { crate::pen::first_name(&n) });
    if let Some((e, who)) = w.signing.as_ref().zip(who.as_ref()) {
        body = body.child(col().w_full().gap(8.0).mt(10.0)
            .child(text(format!("Signature for {who}")).font(font(12.5, 600.0)).color(t.soft))
            .child(col().w_full().px(10.0).py(8.0).radius(8.0).fill(t.field).child(
                text_input(e, leaded(13.5, 400.0, 20.0)).key("signing").label(format!("Signature for {who}")).placeholder("No signature for them", t.faint).w_full().min_h(60.0).color(t.text)
                    .caret(t.accent, t.accent.alpha(0.25)).no_focus_ring()
                    .on_edit_opt(|s: &mut App| s.writing.as_mut().and_then(|w| w.signing.as_mut()))
                    .on_submit(|s: &mut App, _: &mut Tx| {
                        if let Some(e) = s.writing.as_mut().and_then(|w| w.signing.as_mut()) {
                            e.insert("\n");
                        }
                    })))
            .child(row().gap(8.0)
                .child(button(t, "keep-signing", "Keep for Them", true).on_press(|s: &mut App, tx: &mut Tx| s.keep_signing(tx)))
                .child(button(t, "no-signing", "Cancel", false).on_press(|s: &mut App| writing(s).signing = None))));
    } else if !sign.is_empty() || own {
        let out = w.draft.unsigned;
        body = body.child(
            row().w_full().gap(12.0).mt(8.0)
                .child(text(if out || sign.is_empty() { "No signature".to_string() } else { sign.clone() }).key("signed").font(leaded(13.5, 400.0, 20.0)).color(t.soft).wrap().grow(1.0).min_w(0.0))
                .children(who.filter(|_| !out).map(|who| {
                    let now = sign.clone();
                    text(if own { format!("Change for {who}") } else { format!("Another for {who}") }).key("sign-for").align_y(rune::Align::Center).h(24.0).role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            writing(s).signing = Some(rune::TextEdit::new(now.clone()));
                            tx.focus("signing", false);
                        })
                }))
                .child(text(if out { "Add Signature" } else { "Leave Out" }).key("unsign").align_y(rune::Align::Center).h(24.0).role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent)
                    .on_press(move |s: &mut App| {
                        writing(s).draft.unsigned = !out;
                        if writing(s).draft.id != 0 {
                            let d = writing(s).draft.clone();
                            s.store.set_draft(&d, None).ok();
                        }
                    })),
        );
    }
    body = body.child(
        row().w_full().gap(6.0).mt(18.0).items_center()
            .child(text("Tell me if no one answers in").font(font(12.5, 400.0)).color(t.soft))
            .child(choices(t, [(0, "Off"), (2, "2 days"), (4, "4 days"), (7, "A week")].into_iter().map(|(n, name)| {
                choice(t, format!("remind-{n}"), "radio", name.into(), name, w.draft.remind == n).on_press(move |s: &mut App| {
                    writing(s).draft.remind = n;
                    if s.writing.as_ref().is_some_and(|w| w.draft.id != 0) {
                        let d = s.writing.as_ref().map(|w| w.draft.clone()).unwrap_or_default();
                        s.store.set_draft(&d, None).ok();
                    }
                })
            }).collect())),
    );
    if !w.draft.quoted.is_empty() {
        let said: String = w.draft.quoted.chars().take(4000).collect();
        body = body
            .child(el().w_full().h(hair).fill(t.edge).mt(16.0).mb(14.0))
            .child(quoted(t, &said));
    }
    page(t, kit, hair, bar, body).on_drop_files(|s: &mut App, files, _| s.drop_in(files))
}

/// What a reply answers, with a line beside each person's words in place of the marks a message carries.
fn quoted(t: &Theme, said: &str) -> El {
    col().key("quoted").w_full().gap(6.0).children(depths(said).into_iter().map(|(deep, words)| {
        let words = text(words).font(leaded(13.0, 400.0, 20.0)).color(t.soft).wrap_anywhere().grow(1.0).min_w(0.0);
        row().w_full().children((0..deep.min(4)).map(|i| el().w(3.0).h_full().radius(2.0).mr(11.0).fill(if i == 0 { t.accent.alpha(0.55) } else { t.edge }))).child(words)
    }))
}

/// Runs of lines quoted as many times over, without their marks.
fn depths(said: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for l in said.lines() {
        let (mut deep, mut rest) = (0, l);
        while let Some(r) = rest.strip_prefix('>') {
            deep += 1;
            rest = r.strip_prefix(' ').unwrap_or(r);
        }
        match out.last_mut() {
            Some((d, s)) if *d == deep => { s.push('\n'); s.push_str(rest); }
            _ => out.push((deep, rest.to_string())),
        }
    }
    for (_, s) in &mut out {
        *s = s.trim_matches('\n').to_string();
    }
    out.retain(|(_, s)| !s.trim().is_empty());
    out
}

/// An attached picture: press it to mark it up, and the button to put it in the text.
fn picture_chip(app: &App, t: &Theme, w: &crate::compose::Writing, i: usize, f: &std::path::Path) -> El {
    let name = crate::files::shown(f);
    let inside = w.body.text.contains(&format!("![{name}]"));
    let shot = app.shots.get(f).map(|(p, w, h)| {
        let k = (44.0 / h).min(76.0 / w);
        el().size(w * k, h * k).radius(4.0).test_id(crate::shy::PICTURE).pixels(p)
    });
    row().h(60.0).pl(8.0).pr(6.0).gap(9.0).items_center().radius(8.0).fill(t.field)
        .children(shot)
        .child(col().gap(2.0).max_w(190.0)
            .child(text(name.clone()).font(font(12.0, 500.0)).color(t.text).truncate())
            .child(row().gap(10.0)
                .child(text("Mark Up").align_y(Align::Center).h(20.0).key(format!("ink-{i}")).role("button").label(format!("Mark up {name}")).focusable(true).font(font(12.0, 600.0)).color(t.accent).on_press(move |s: &mut App| s.open_ink(i)))
                .children(app.prefs.rich.then(|| text(if inside { "Take Out of Text" } else { "Put in Text" }).align_y(Align::Center).h(20.0).key(format!("inline-{i}")).role("button").focusable(true).font(font(12.0, 600.0)).color(t.accent)
                    .on_press(move |s: &mut App| s.picture_in_text(i))))))
        .child(small_close(t, &format!("detach-{i}"), "Take this file off").size(20.0, 20.0).on_press(move |s: &mut App| s.detach(i)))
}

/// The buttons that format what's picked.
pub fn tools(t: &Theme, looks: bool, heard: bool) -> El {
    use crate::md::Mark;
    let one = |key: &'static str, name: &'static str, help: &'static str, m: Mark, style: rune::TextStyle| {
        el().key(key).role("button").label(help).help(help).focusable(true).h(26.0).px(9.0).center().radius(6.0).hover(t.hover).press(t.press)
            .child(text(name).font(style).color(if looks { t.faint } else { t.soft }))
            .on_press(move |s: &mut App, tx: &mut Tx| s.put_mark(m, tx))
    };
    row().role("toolbar").label("Formatting").focus_group().w_full().h(26.0).mt(12.0).ml(-9.0).gap(2.0).items_center()
        .child(one("md-bold", "B", "Bold (⌘B)", Mark::Bold, font(13.5, 800.0)))
        .child(one("md-italic", "I", "Italic (⌘I)", Mark::Italic, font(13.5, 500.0).italic()))
        .child(one("md-link", "Link", "Link", Mark::Link, font(12.5, 500.0)))
        .child(one("md-list", "List", "List", Mark::List, font(12.5, 500.0)))
        .child(one("md-code", "Code", "Code", Mark::Code, font(12.0, 500.0).mono()))
        .child(one("md-todo", "To-Do", "A box to tick on each line", Mark::Todo, font(12.5, 500.0)))
        .child(one("md-table", "Table", "Table", Mark::Table, font(12.5, 500.0)))
        .child(el().grow(1.0))
        .children(heard.then(|| crate::ear::sign(t)))
        .child(el().key("dictate").role("button").label(if heard { "Stop Dictating" } else { "Dictate" }).help("Dictate, on this Mac (⌘⇧I)").focusable(true).h(26.0).px(9.0).center().radius(6.0).hover(t.hover).press(t.press)
            .child(text(if heard { "Stop" } else { "Dictate" }).font(font(12.5, 500.0)).color(t.soft)).on_press(go("dictate")))
        .child(el().key("looks").role("button").label(if looks { "Keep Writing" } else { "Preview" }).focusable(true).h(26.0).px(9.0).center().radius(6.0).hover(t.hover).press(t.press)
            .child(text(if looks { "Keep Writing" } else { "Preview" }).font(font(12.5, 600.0)).color(t.accent)).on_press(go("looks")))
}

/// What's written, the way it will look.
pub fn looks(app: &App, t: &Theme, said: &str) -> El {
    use crate::md::{Bit, Block};
    fn lay(all: &[Bit], out: &mut String, spans: &mut Vec<rune::Span>, t: &Theme, how: (bool, bool)) {
        let style = |a: usize, b: usize| {
            let s = rune::Span::new(a, b);
            let s = if how.0 { s.bold() } else { s };
            if how.1 { s.italic() } else { s }
        };
        for b in all {
            let from = out.len();
            match b {
                Bit::Text(s) => {
                    *out += s;
                    if how.0 || how.1 {
                        spans.push(style(from, out.len()));
                    }
                }
                Bit::Bold(i) => lay(i, out, spans, t, (true, how.1)),
                Bit::Italic(i) => lay(i, out, spans, t, (how.0, true)),
                Bit::Code(s) => {
                    *out += s;
                    spans.push(style(from, out.len()).mono());
                }
                Bit::Picture(n) => {
                    *out += n;
                    spans.push(style(from, out.len()).color(t.soft));
                }
                Bit::Link(s, _) => {
                    *out += s;
                    spans.push(style(from, out.len()).color(t.accent));
                }
            }
        }
    }
    let lines = |all: &[Vec<Bit>], size: f32, bold: bool| {
        let (mut s, mut spans) = (String::new(), Vec::new());
        for (i, l) in all.iter().enumerate() {
            if i > 0 {
                s.push('\n');
            }
            lay(l, &mut s, &mut spans, t, (bold, false));
        }
        rune::rich(s, spans).font(leaded(size, 400.0, size * 1.57)).color(t.text).wrap_anywhere().w_full()
    };
    let all = crate::md::read(said);
    let none = all.is_empty();
    col().key("looks-like").w_full().gap(12.0).children(none.then(|| text("Nothing written yet").font(font(14.0, 400.0)).color(t.faint))).children(all.iter().map(|b| match b {
        // A picture on a line of its own is shown. The rest are named.
        Block::Lines(l) => match l.as_slice() {
            [one] if let [Bit::Picture(n)] = one.as_slice() && let Some((_, (p, w, h))) = app.shots.iter().find(|(f, _)| crate::files::shown(f) == *n) => {
                let k = (520.0 / w).min(420.0 / h).min(1.0);
                el().size(w * k, h * k).radius(6.0).test_id(crate::shy::PICTURE).pixels(p)
            }
            _ => lines(l, 14.0, false),
        },
        Block::Table(rows) => col().radius(6.0).border(1.0, t.edge).children(rows.iter().enumerate().map(|(i, r)| {
            row().w_full().fill(if i == 0 { t.field } else { rune::Color::TRANSPARENT }).children(r.iter().map(|c| el().grow(1.0).flex_basis(0.0).min_w(60.0).px(10.0).py(6.0).child(lines(std::slice::from_ref(c), 13.5, i == 0))))
        })),
        Block::Heading(n, h) => lines(std::slice::from_ref(h), [19.0, 16.5, 14.5][n - 1], true),
        Block::List(from, all) => col().w_full().gap(4.0).children(all.iter().enumerate().map(|(i, l)| {
            let ticked = matches!(l.first(), Some(Bit::Text(s)) if s.starts_with(['☐', '☑']));
            let dot = if ticked { String::new() } else { from.map_or("•".to_string(), |n| format!("{}.", n + i)) };
            row().w_full().gap(8.0).child(text(dot).font(leaded(14.0, 400.0, 22.0)).color(t.soft).w(16.0)).child(lines(std::slice::from_ref(l), 14.0, false).grow(1.0).min_w(0.0))
        })),
        Block::Code(s) => col().w_full().px(12.0).py(10.0).radius(7.0).fill(t.field).child(text(s.clone()).font(leaded(12.5, 400.0, 19.0).mono()).color(t.text).wrap_anywhere().w_full()),
        Block::Quote(l) => row().w_full().gap(12.0).child(el().w(3.0).h_full().radius(2.0).fill(t.edge)).child(lines(l, 14.0, false).color(t.soft).grow(1.0).min_w(0.0)),
    }))
}

/// The replies that fit what follows a slash.
pub fn slash_menu(app: &App, t: &Theme) -> Option<El> {
    use crate::snips::Offer;
    let all = app.offers();
    if all.is_empty() {
        return None;
    }
    let at = app.slash_at.min(all.len() - 1);
    Some(col().key("slash").role("menu").w_full().max_w(460.0).px(5.0).py(5.0).radius(10.0).fill(t.bg).shadow(3.0, 14.0, t.shadow).border(1.0, t.edge).children(all.into_iter().enumerate().map(|(i, o)| {
        let (name, about) = match o {
            Offer::Put(s) => (s.name, s.text.lines().next().unwrap_or_default().to_string()),
            Offer::Keep => ("Save this as a reply".to_string(), "Keeps what you’ve written so far".to_string()),
            Offer::Emoji(face, name) => (format!("{face}  {}", name.replace('_', " ")), String::new()),
        };
        let e = row().key(format!("slash-{i}")).role("menuitem").label(name.clone()).w_full().h(32.0).px(10.0).gap(10.0).items_center().radius(6.0)
            .child(text(name).font(font(13.0, 600.0)).color(t.text).truncate())
            .child(text(about).font(font(12.5, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0))
            .on_press(move |s: &mut App, tx: &mut Tx| s.take_offer(i, tx));
        if i == at { e.fill(t.accent.alpha(if t.dark { 0.24 } else { 0.13 })) } else { e.hover(t.hover) }
    })))
}

/// The draft being edited. Its fields are only on screen while there is one.
fn writing(s: &mut App) -> &mut crate::compose::Writing {
    s.writing.as_mut().expect("a draft is open")
}

pub fn drafts(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let bar = row().child(heading(t, "Drafts").grow(1.0)).child(button(t, "write", "New Message", true).on_press(go("write")));
    let mut body = col().gap(8.0);
    if app.drafts.is_empty() && app.scheduled.is_empty() {
        body = body.child(soft(t, "Nothing here. What you’ve started and not sent waits here, and so does anything AI drafts for you."));
    }
    let scheduled: Vec<_> = app.scheduled.iter().filter(|(d, _)| !app.is_shut(&d.from)).collect();
    if !scheduled.is_empty() {
        body = body.child(text("Going later").font(font(13.0, 700.0)).color(t.text));
        for (d, due) in scheduled {
            let id = d.id;
            body = body.child(
                row().w_full().px(14.0).py(10.0).gap(12.0).radius(8.0).items_center().fill(t.field)
                    .child(icon(&icons::CLOCK, 18.0).color(t.accent))
                    .child(col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(if d.subject.is_empty() { "No subject".into() } else { d.subject.clone() }).font(font(13.0, 600.0)).color(t.text).truncate().w_full())
                        .child(text(format!("{} · {}", moment(*due), d.to)).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                    .child(button(t, &format!("unschedule-{id}"), "Don’t Send", false).on_press(move |s: &mut App, tx: &mut Tx| s.unschedule(id, tx))),
            );
        }
        if !app.background {
            body = body.child(soft(t, "These go while Letters is open. If it’s closed then, they go the next time it opens."));
        }
        body = body.child(el().h(10.0));
    }
    for d in &app.drafts {
        let id = d.id;
        let to = if d.to.is_empty() { "No one yet" } else { &d.to };
        let subject = if d.subject.is_empty() { "No subject" } else { &d.subject };
        body = body.child(
            row()
                .key(format!("draft-{id}"))
                .role("button")
                .label(format!("Draft to {to}, {subject}"))
                .focusable(true)
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(12.0)
                .items_center()
                .radius(8.0)
                .fill(t.field)
                .hover(t.hover)
                .on_press(move |s: &mut App, tx: &mut Tx| s.edit_draft(id, tx))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text(to.to_string()).font(font(13.0, 600.0)).color(t.text).truncate().w_full())
                        .child(text(subject.to_string()).font(font(13.0, 400.0)).color(t.text).truncate().w_full())
                        .children((!d.trouble.is_empty()).then(|| {
                            text(d.trouble.clone()).font(leaded(12.5, 500.0, 18.0)).color(t.danger).wrap().w_full()
                        })),
                )
                .child(small_close(t, &format!("discard-{id}"), "Throw this draft away").on_press(move |s: &mut App, tx: &mut Tx| s.discard(id, tx))),
        );
    }
    page(t, kit, hair, bar, body)
}

fn small_close(t: &Theme, key: &str, name: &str) -> El {
    el().key(key.to_string())
        .role("button")
        .label(name.to_string())
        .help(name.to_string())
        .focusable(true)
        .size(26.0, 26.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .press(t.press)
        .child(icon(&icons::CLOSE, 15.0).color(t.soft))
}

// Rules

pub fn rules(app: &App, t: &Theme, hair: f32) -> El {
    let mut body = col().w_full().gap(8.0).children(app.can_ask().then(|| crate::mind::rule_box(app, t))).child(row().child(button(t, "new-rule", "New Rule", false).on_press(go("new-rule"))));
    if app.rules.is_empty() {
        body = body.child(soft(t, "Rules archive mail for you. One can be about a sender, about certain words, or both, and can wait some days first."));
    }
    let several = app.accounts.len() > 1;
    let mut all = Vec::new();
    for r in &app.rules {
        let (n, edit) = (r.n, r.clone());
        let mut lines = col().grow(1.0).min_w(0.0).gap(2.0).child(words(t, r.told(), 13.0, 500.0));
        if several {
            lines = lines.child(text(r.account.clone()).font(font(12.0, 400.0)).color(t.soft));
        }
        all.push(
            row()
                .key(format!("rule-{n}"))
                .role("button")
                .label(format!("Change rule: {}", r.told()))
                .focusable(true)
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(12.0)
                .items_center()
                .hover(t.hover)
                .on_press(move |s: &mut App, tx: &mut Tx| s.edit_rule(edit.clone(), tx))
                .child(lines)
                .child(small_close(t, &format!("drop-{n}"), "Remove this rule").on_press(move |s: &mut App| s.drop_rule(n))),
        );
    }
    body.children((!all.is_empty()).then(|| group(t, hair, all)))
}

/// What to look at before a message goes, each with a way to put it right when there's one.
pub fn notes(t: &Theme, all: &[crate::check::Note], fixes: bool) -> Option<El> {
    (!all.is_empty()).then(|| {
        col().key("notes").role("alert").w_full().px(14.0).py(12.0).gap(8.0).radius(10.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.09 }))
            .child(text("Before it goes").font(font(12.5, 700.0)).color(t.accent))
            .children(all.iter().enumerate().map(|(i, n)| {
                row().w_full().gap(12.0).items_center()
                    .child(text(n.text.clone()).font(leaded(13.5, 450.0, 20.0)).color(t.text).wrap().grow(1.0).min_w(0.0))
                    .children(n.fix.clone().filter(|_| fixes).map(|f| {
                        button(t, &format!("fix-{i}"), &f.name(), false).on_press(move |s: &mut App, tx: &mut Tx| s.fix(&f, tx))
                    }))
            }))
    })
}

fn chip(t: &Theme, key: String, name: &str, on: bool) -> El {
    el().key(key)
        .role("radio")
        .checked(on)
        .focus_selected(on)
        .label(name.to_string())
        .focusable(true)
        .h(28.0)
        .px(12.0)
        .center()
        .radius(14.0)
        .fill(if on { tint(t) } else { t.field })
        .child(text(name.to_string()).font(font(12.5, 600.0)).color(if on { t.accent } else { t.text }))
}

pub fn rule(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let f = &app.rule;
    let bar = row()
        .child(heading(t, if f.n == 0 { "New Rule" } else { "Change Rule" }).grow(1.0))
        .child(button(t, "rules", "Cancel", false).on_press(go("rules")))
        .child(button(t, "save-rule", "Save", true).on_press(|s: &mut App, tx: &mut Tx| s.save_rule(tx)));
    let boxed = |inside: El| row().w_full().h(36.0).px(12.0).items_center().radius(8.0).fill(t.field).child(inside);
    let label = |s: &str| text(s.to_string()).font(font(12.5, 600.0)).color(t.soft).mt(12.0);
    let mut body = col().gap(6.0);
    if app.accounts.len() > 1 {
        body = body.child(label("In")).child(row().child(crate::whose::picker(app, t, "rule-in", Some(f.account.clone()), None, |s, who, _| s.rule.account = who.unwrap_or_default())));
    }
    let takes = app.rule_takes().len();
    let whole = !f.address.text.trim().is_empty() || !f.says.text.trim().is_empty();
    body = body
        .child(label("Mail from"))
        .child(boxed(field(t, "rule-address", "Sender’s address", "Anyone. Or an address, or everyone at a place like aol.com", &f.address, |s| &mut s.rule.address, "rule-says")))
        .children(crate::gate::named(&f.address.text).map(|who| {
            let name = who.strip_prefix('@').map_or(who.clone(), |p| format!("everyone at {p}"));
            row().w_full().mt(2.0).child(text(format!("Block {name} instead")).key("rule-block").align_y(rune::Align::Center).h(24.0).role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent)
                .help("Their mail goes to Junk, in every account").on_press(move |s: &mut App, tx: &mut Tx| s.block_from_rule(&who, tx)))
        }))
        .child(label("That says any of"))
        .child(boxed(field(t, "rule-says", "Words it says", "Anything. Separate words with commas", &f.says, |s| &mut s.rule.says, "rule-unless")))
        .child(label("Unless it says any of"))
        .child(boxed(field(t, "rule-unless", "Words that keep it", "Such as: error, failed", &f.unless, |s| &mut s.rule.unless, "rule-says")))
        .child(label("Then"))
        .child(row().child(choices(t, [(false, "Archive It"), (true, "Leave It in the Inbox")].into_iter().map(|(on, name)| choice(t, format!("rule-stay-{on}"), "radio", name.into(), name, f.stay == on).on_press(move |s: &mut App| s.rule.stay = on)).collect())))
        .child(label("And tell a web address, if you like"))
        .child(boxed(field(t, "rule-hook", "Web address to tell", "https://hooks.slack.com/…", &f.hook, |s| &mut s.rule.hook, "rule-address")))
        .children((!f.hook.text.trim().is_empty()).then(|| soft(t, "It’s sent the sender, subject and time of each new message, never what it says.")))
        .children((!f.stay).then(|| label("When")))
        .children((!f.stay).then(|| row().child(choices(t, DAYS.iter().map(|(n, name)| {
            let n = *n;
            choice(t, format!("rule-days-{n}"), "radio", (*name).into(), name, f.days == n).on_press(move |s: &mut App| s.rule.days = n)
        }).collect()))))
        .children(f.trouble.as_ref().map(|e| {
            text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(12.0)
        }))
        .children((whole && !f.stay).then(|| {
            soft(t, match takes {
                0 => "Nothing in your inbox matches this right now.".to_string(),
                n => format!("Saving it archives {} already in your inbox.", crate::app::plural(n, "message")),
            })
            .mt(16.0)
        }));
    page(t, kit, hair, bar, body)
}

/// The times to snooze until.
pub fn snooze_menu() -> PopupMenu {
    let add = |m: PopupMenu, (name, at): (String, i64)| m.item(PopupItem::new(at.to_string(), name));
    let menu = crate::tidy::later(now()).into_iter().fold(PopupMenu::new(), add).item(PopupItem::new(crate::tidy::ANSWER.to_string(), "Until They Write Again"));
    // No two items in a menu may share an id, and a day can be both a shortcut and in the list.
    let day = |m: PopupMenu, (name, at): (String, i64)| m.item(PopupItem::new(format!("day {at}"), name));
    menu.submenu("Pick a Day", crate::tidy::days_ahead(now()).into_iter().fold(PopupMenu::new(), day))
}

/// The time an item of the snooze menu stands for.
pub fn time_picked(id: &str) -> Option<i64> {
    id.trim_start_matches("day ").trim_end().parse().ok()
}

/// A form for a rule about one sender.
pub fn rule_for(account: &str, address: &str) -> Rule {
    Rule::from(account, address)
}


// Checklists

pub fn tasks(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let Some(list) = app.lists.iter().find(|l| l.n == app.list_open) else { return el().grow(1.0) };
    let (edit, n) = (list.clone(), list.n);
    let bar = row()
        .child(heading(t, &list.name))
        .child(text(format!("{} left", app.left_on(n))).font(font(13.0, 400.0)).color(t.soft).grow(1.0))
        .child(button(t, "edit-list", "Change List", false).on_press(move |s: &mut App, tx: &mut Tx| s.edit_list(edit.clone(), tx)));
    let mut body = col().gap(8.0);
    if app.tasks.iter().all(|k| k.done) {
        body = body.child(soft(t, "Nothing left to do. New mail this list is fed by goes here as it comes in."));
    }
    let older = app.older().len();
    if older > 0 {
        body = body.child(row().child(
            button(t, "add-older", &format!("Add {} From Your Archive", older), app.tasks.is_empty()).on_press(|s: &mut App| s.add_older()),
        ));
    }
    let mut did = false;
    for k in &app.tasks {
        if k.done && !did {
            did = true;
            body = body.child(text("Done").font(font(13.0, 700.0)).color(t.text).mt(18.0));
        }
        body = body.child(task(app, t, k));
    }
    page(t, kit, hair, bar, body)
}

fn task(app: &App, t: &Theme, k: &Task) -> El {
    let id = k.ids[0];
    let (ids, off, done) = (k.ids.clone(), k.ids.clone(), k.done);
    let open = app.unfolded.contains(&id);
    let tick = el()
        .size(20.0, 20.0)
        .center()
        .radius(6.0)
        .fill(if done { t.accent } else { t.faint.alpha(0.35) })
        .children(done.then(|| icon(&icons::TICK, 15.0).color(t.on_accent)));
    let tick = el()
        .key(format!("tick-{id}"))
        .role("checkbox")
        .checked(done)
        .label(k.title.clone())
        .focusable(true)
        .size(28.0, 28.0)
        .center()
        .child(tick)
        .on_press(move |s: &mut App| s.tick(&ids, !done));
    let mut about: Vec<String> = k.shown.iter().map(|(_, v)| v.replace('\n', ", ")).collect();
    about.push(crate::ui::when(k.received));
    about.extend(App::times(k));
    if k.away {
        about.push("already archived".into());
    }
    let mut lines = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(k.title.clone()).font(font(14.0, 600.0)).color(if done { t.soft } else { t.text }).truncate().w_full())
        .child(text(about.join(" · ")).font(font(12.5, 400.0)).color(t.soft).truncate().w_full());
    if open {
        for (label, value) in k.shown.iter().chain(&k.more) {
            lines = lines
                .child(text(label.clone()).font(font(12.0, 600.0)).color(t.soft).mt(8.0))
                .child(text(value.clone()).font(leaded(13.0, 400.0, 20.0)).color(t.text).wrap().selectable(true).w_full());
        }
        let mut buttons = row().w_full().gap(8.0).mt(12.0).wrap();
        for (i, (label, url)) in k.links.iter().enumerate() {
            let url = url.clone();
            buttons = buttons.child(button(t, &format!("task-link-{id}-{i}"), label, i == 0).help(url.clone()).on_press(
                move |_: &mut App, tx: &mut Tx| {
                    tx.open_url(&url).ok();
                },
            ));
        }
        buttons = buttons.child(
            button(t, &format!("task-mail-{id}"), "Open Email", k.links.is_empty()).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx)),
        );
        if !done {
            buttons = buttons.child(button(t, &format!("task-off-{id}"), "Not a Task", false).on_press(move |s: &mut App| s.off_list(&off)));
        }
        lines = lines.child(buttons);
    }
    let fold = lines
        .key(format!("task-{id}"))
        .role("button")
        .expanded(open)
        .label(format!("{}, {}", k.title, about.join(", ")))
        .focusable(true)
        .on_press(move |s: &mut App| {
            if !s.unfolded.remove(&id) {
                s.unfolded.insert(id);
            }
        });
    row().w_full().px(10.0).py(10.0).gap(8.0).radius(8.0).fill(t.field).child(tick).child(fold)
}

pub fn list_form(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let f = &app.list_form;
    let n = f.n;
    let mut bar = row().child(heading(t, if n == 0 { "New Checklist" } else { "Change Checklist" }).grow(1.0));
    if n != 0 {
        bar = bar.child(button(t, "drop-list", "Remove List", false).on_press(move |s: &mut App, tx: &mut Tx| s.drop_list(n, tx)));
    }
    bar = bar
        .child(button(t, "cancel-list", "Cancel", false).on_press(move |s: &mut App, tx: &mut Tx| {
            if n == 0 { s.turn_to(crate::app::Page::Read, tx) } else { s.open_list(n, tx) }
        }))
        .child(button(t, "save-list", "Save", true).on_press(|s: &mut App, tx: &mut Tx| s.save_list(tx)));
    let boxed = |inside: El| row().w_full().h(36.0).px(12.0).items_center().radius(8.0).fill(t.field).child(inside);
    let label = |s: &str| text(s.to_string()).font(font(12.5, 600.0)).color(t.soft).mt(12.0);
    let (fed, labels) = app.list_sample();
    let asked = !f.address.text.trim().is_empty() || !f.says.text.trim().is_empty();
    let mut body = col()
        .gap(6.0)
        .children((n == 0 && !app.alert_senders().is_empty()).then(|| {
            row().child(button(t, "alerts", "Start With Errors and Alerts", false).on_press(|s: &mut App| s.list_of_alerts()))
        }))
        .child(label("Name"))
        .child(boxed(field(t, "list-name", "Name", "Such as: Listing changes", &f.name, |s| &mut s.list_form.name, "list-from")))
        .child(label("Fed by mail from"))
        .child(boxed(field(t, "list-from", "Senders’ addresses", "Anyone. Separate addresses with commas", &f.address, |s| &mut s.list_form.address, "list-says")))
        .child(label("With a subject that says any of"))
        .child(boxed(field(t, "list-says", "Words in the subject", "Anything. Separate words with commas", &f.says, |s| &mut s.list_form.says, "list-name")));
    if asked {
        body = body.child(soft(t, match fed {
            0 => "Nothing in your inbox matches this right now.".to_string(),
            n => format!("Starts with {} from your inbox.", crate::app::plural(n, "message")),
        }).mt(8.0));
    }
    if fed > 0 {
        body = body.child(label("Name each item by its")).child(row().w_full().gap(8.0).wrap().children(
            [SUBJECT].into_iter().chain(labels.iter().map(|(l, _)| l.as_str())).map(|l| {
                let pick = l.to_string();
                chip(t, format!("title-{l}"), l, f.title == l).on_press(move |s: &mut App| {
                    s.list_form.title.clone_from(&pick);
                    s.list_form.shown.retain(|x| *x != pick);
                })
            }),
        ));
        let others: Vec<&(String, String)> = labels.iter().filter(|(l, _)| *l != f.title).collect();
        if !others.is_empty() {
            body = body.child(label("And show its")).child(row().w_full().gap(8.0).wrap().children(others.into_iter().map(|(l, _)| {
                let pick = l.clone();
                chip(t, format!("show-{l}"), l, f.shown.contains(l)).role("checkbox").on_press(move |s: &mut App| {
                    if s.list_form.shown.contains(&pick) {
                        s.list_form.shown.retain(|x| *x != pick);
                    } else {
                        s.list_form.shown.push(pick.clone());
                    }
                })
            }))).child(soft(t, "Everything else the message says is there when you open an item."));
        }
    }
    body = body
        .child(label("When two items have the same name"))
        .child(row().w_full().gap(8.0)
            .child(chip(t, "apart".into(), "Keep both", !f.together).on_press(|s: &mut App| s.list_form.together = false))
            .child(chip(t, "together".into(), "Count them as one", f.together).on_press(|s: &mut App| s.list_form.together = true)))
        .child(label("Calendar invitations"))
        .child(row().w_full().gap(8.0)
            .child(chip(t, "no-invites".into(), "Leave out", !f.invites).on_press(|s: &mut App| s.list_form.invites = false))
            .child(chip(t, "invites".into(), "Add until they’re over", f.invites).on_press(|s: &mut App| s.list_form.invites = true)))
        .children(f.trouble.as_ref().map(|e| {
            text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(12.0)
        }));
    page(t, kit, hair, bar, body)
}

// Activity

pub fn activity(app: &App, t: &Theme, hair: f32) -> El {
    use crate::store::Change;
    let mut body = col().w_full().gap(8.0);
    let mut lines = Vec::new();
    if app.activity.is_empty() {
        body = body.child(soft(t, "Everything that gets archived, deleted or marked as junk is listed here, whoever did it, so any of it can be undone."));
    }
    for l in &app.activity {
        let n = l.n;
        let some = app.store.some(&l.ids[..l.ids.len().min(40)]).unwrap_or_default();
        if some.iter().any(|m| app.is_shut(&m.account)) {
            continue;
        }
        let mut names: Vec<&str> = Vec::new();
        for m in &some {
            if !names.contains(&m.name.as_str()) {
                names.push(&m.name);
            }
        }
        let who = match names.as_slice() {
            [] => "mail that’s no longer kept here".into(),
            [one] if some.len() == 1 => format!("“{}” from {one}", some[0].subject),
            [one] => format!("{} from {one}", crate::app::plural(l.ids.len(), "message")),
            [a, b] => format!("{} from {a} and {b}", crate::app::plural(l.ids.len(), "message")),
            [a, b, rest @ ..] => format!("{} from {a}, {b} and {} more", crate::app::plural(l.ids.len(), "message"), rest.len()),
        };
        let did = match l.change {
            Change::Trash => "deleted",
            Change::Junk => "marked as junk",
            _ => "archived",
        };
        let mut line = row()
            .key(format!("log-{n}"))
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .items_center()
            .child(
                col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(words(t, format!("{} {did} {who}", l.who), 13.0, 500.0))
                    .child(text(moment(l.at)).font(font(12.0, 400.0)).color(t.soft)),
            );
        line = if l.undone {
            line.child(text("Undone").font(font(12.5, 500.0)).color(t.soft))
        } else {
            line.child(button(t, &format!("undo-{n}"), "Undo", false).on_press(move |s: &mut App| s.undo_logged(n)))
        };
        lines.push(line);
    }
    body.children((!lines.is_empty()).then(|| group(t, hair, lines)))
}

/// The bar that finds anything.
pub fn bar(app: &App, t: &Theme) -> El {
    let Some(value) = &app.bar else { return el() };
    let mut out = col()
        .key("bar-panel")
        .role("dialog")
        .label("Find anything")
        .w(520.0)
        .px(8.0)
        .py(8.0)
        .gap(2.0)
        .radius(12.0)
        .fill(t.bg)
        .shadow(10.0, 40.0, t.shadow)
        .child(row().w_full().h(42.0).px(12.0).items_center().radius(8.0).fill(t.field).child(
            text_input(value, font(15.0, 400.0))
                .key("bar")
                .label("Find anything")
                .placeholder("Type a command, a name or a question", t.faint)
                .active_descendant(format!("hit-{}", app.bar_at))
                .on_edit(|s: &mut App| s.bar.get_or_insert_with(|| TextEdit::new("")))
                .single_line()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .on_submit(|s: &mut App, tx: &mut Tx| s.take_hit(s.bar_at, tx)),
        ).children(app.is_heard(crate::ear::To::Bar).then(|| crate::ear::sign(t))));
    // It hangs from the search box, where the page has one.
    out = if app.shows_list() { out.anchored("search-box", rune::Side::Bottom, Align::Start, 10.0) } else { out.absolute_frac(0.32, 0.09) };
    let hits = app.hits();
    let at = app.bar_at.min(hits.len().saturating_sub(1));
    for (i, h) in hits.iter().enumerate() {
        let (name, kind) = h.told();
        let line = row()
            .key(format!("hit-{i}"))
            .role("option")
            .checked(i == at)
            .label(name.clone())
            .w_full()
            .h(34.0)
            .px(12.0)
            .gap(10.0)
            .items_center()
            .radius(7.0)
            .child(text(name).font(font(13.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(text(kind).font(font(12.0, 400.0)).color(t.soft))
            .on_press(move |s: &mut App, tx: &mut Tx| s.take_hit(i, tx));
        out = out.child(if i == at { line.fill(t.accent.alpha(if t.dark { 0.25 } else { 0.12 })) } else { line.hover(t.hover) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_message_loses_its_marks_and_keeps_who_said_what() {
        let got = depths("On Jan 1, Ann wrote:\n> Hi,\n>\n> > Are you in?\n> > Say so.\n> Yes\n\n");
        assert_eq!(got, [(0, "On Jan 1, Ann wrote:".to_string()), (1, "Hi,".into()), (2, "Are you in?\nSay so.".into()), (1, "Yes".into())]);
        assert!(depths("").is_empty() && depths(">\n>").is_empty());
    }
}
