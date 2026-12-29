//! What the right side shows besides a conversation: writing, drafts, rules and the brief.

use rune::{Align, El, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};

use crate::app::{App, now};
use crate::brief::Item;
use crate::lists::{SUBJECT, Task};
use crate::rules::Rule;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{BAR_H, moment};

/// How long a rule can leave mail in the inbox.
const DAYS: [(i64, &str); 5] = [(0, "As it comes in"), (1, "After a day"), (3, "3 days"), (7, "A week"), (30, "A month")];

fn words(t: &Theme, s: impl Into<String>, size: f32, weight: f32) -> El {
    text(s.into()).font(leaded(size, weight, size * 1.5)).color(t.text).wrap().w_full()
}

/// Lines that belong together, on one card with thin rules between them.
fn group(t: &Theme, hair: f32, lines: Vec<El>) -> El {
    let last = lines.len().saturating_sub(1);
    col().w_full().radius(12.0).clip_rounded(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).children(lines.into_iter().enumerate().map(|(i, l)| {
        // The rule starts where the words do.
        let rule = (i < last).then(|| row().w_full().pl(60.0).child(el().grow(1.0).h(hair).fill(t.edge)));
        col().w_full().child(l).children(rule)
    }))
}

/// A line on a card: a picture, a name with something quiet across from it, and what it's about.
fn line(app: &App, t: &Theme, key: String, address: &str, name: &str, aside: &str, about: El) -> El {
    row().key(key).w_full().px(14.0).py(12.0).gap(14.0)
        .child(crate::ui::avatar(app, address, name, true, 32.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(row().w_full().gap(10.0).items_center()
                .child(text(name.to_string()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(aside.to_string()).font(font(12.0, 400.0)).color(t.soft)))
            .child(about))
}

/// Makes a line open its message, wherever that is now.
fn opens(t: &Theme, line: El, id: i64, label: String) -> El {
    line.role("button").label(label).focusable(true).hover(t.hover).press(t.press).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
        .child(col().h_full().justify_center().child(icon(&icons::CHEVRON, 14.0).color(t.faint)))
}

fn title(t: &Theme, glyph: &'static rune::Icon, name: &str) -> El {
    row().w_full().gap(8.0).items_center().mt(22.0).mb(2.0)
        .child(icon(glyph, 17.0).color(t.accent))
        .child(text(name.to_string()).font(font(14.0, 700.0)).color(t.text).grow(1.0))
}

fn soft(t: &Theme, s: impl Into<String>) -> El {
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
        .child(text(name.to_string()).font(font(13.0, 600.0)).color(if strong { t.on_accent } else { t.text }))
}

fn go(id: &'static str) -> impl Fn(&mut App, &mut Tx) {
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
    text(s.to_string()).font(font(15.0, 700.0)).color(t.text).truncate()
}

fn field(t: &Theme, key: &'static str, name: &str, hint: &str, value: &TextEdit, edit: fn(&mut App) -> &mut TextEdit, next: &'static str) -> El {
    text_input(value, font(14.0, 400.0))
        .key(key)
        .label(name.to_string())
        .placeholder(hint.to_string(), t.faint)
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
    let id = w.draft.id;
    let bar = row()
        .child(heading(t, if w.draft.forwards { "Forward" } else if w.draft.answers.is_empty() { "New Message" } else { "Reply" }).grow(1.0))
        .child(
            button(t, "write-for-me", if app.ghost { "Writing…" } else { "Write With Claude" }, false)
                .help("Sends this conversation, what you’ve typed and a few emails you’ve sent to Claude")
                .on_press(go("write-for-me")),
        )
        .child(crate::ui::icon_button(t, "attach", "Attach Files (⌘⇧A)", &icons::CLIP))
        .child(crate::ui::icon_button(t, "discard", "Throw Away This Draft", &icons::TRASH).on_press(move |s: &mut App, tx: &mut Tx| s.discard(id, tx)))
        .child(button(t, "stop-writing", "Close", false).help("Keeps it in Drafts").on_press(go("stop-writing")))
        .child(crate::ui::icon_button(t, "send-later", "Send Later (⌘⇧Return)", &icons::CLOCK))
        .child(button(t, "send", "Send", true).help("Send (⌘Return)").on_press(go("send")));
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
    let accounts: Vec<String> = app.accounts.iter().flat_map(|a| std::iter::once(a.email.clone()).chain(app.aliases(&a.email))).collect();
    let mut from = row()
        .key("from")
        .h(26.0)
        .px(8.0)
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
    body = body
        .child(line("Cc", vec![field(t, "cc", "Cc", "", &w.cc, |s| &mut writing(s).cc, "subject")]))
        .child(line("From", vec![
            from,
            text("as").font(font(13.0, 400.0)).color(t.soft),
            field(t, "from-name", "Your name", "Your name", &w.name, |s| &mut writing(s).name, "subject"),
        ]))
        .child(line("Subject", vec![field(t, "subject", "Subject", "", &w.subject, |s| &mut writing(s).subject, "body")]))
        .children((!w.files.is_empty()).then(|| {
            row().w_full().gap(8.0).pt(12.0).wrap().children(w.files.iter().enumerate().map(|(i, f)| {
                row().h(28.0).pl(10.0).pr(4.0).gap(6.0).items_center().radius(6.0).fill(t.field)
                    .child(icon(&icons::CLIP, 14.0).color(t.soft))
                    .child(text(crate::files::shown(f)).font(font(12.0, 500.0)).color(t.text).truncate())
                    .child(small_close(t, &format!("detach-{i}"), "Take this file off").size(20.0, 20.0).on_press(move |s: &mut App| s.detach(i)))
            }))
        }))
        .children(w.trouble.as_ref().map(|e| {
            text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().pt(12.0)
        }))
        .child(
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
                // Return starts a new line. Sending takes a button or ⌘Return.
                .on_submit(|s: &mut App, _: &mut Tx| writing(s).body.insert("\n")),
        );
    let sign = app.signature(&w.draft.from);
    if !sign.is_empty() {
        let out = w.draft.unsigned;
        body = body.child(
            row().w_full().gap(12.0).mt(8.0)
                .child(text(if out { "No signature".to_string() } else { sign }).key("signed").font(leaded(13.5, 400.0, 20.0)).color(t.soft).wrap().grow(1.0).min_w(0.0))
                .child(text(if out { "Add Signature" } else { "Leave Out" }).key("unsign").role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent)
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
            .children([(0, "Off"), (2, "2 days"), (4, "4 days"), (7, "A week")].into_iter().map(|(n, name)| {
                chip(t, format!("remind-{n}"), name, w.draft.remind == n).on_press(move |s: &mut App| {
                    writing(s).draft.remind = n;
                    if s.writing.as_ref().is_some_and(|w| w.draft.id != 0) {
                        let d = s.writing.as_ref().map(|w| w.draft.clone()).unwrap_or_default();
                        s.store.set_draft(&d, None).ok();
                    }
                })
            })),
    );
    if !w.draft.quoted.is_empty() {
        let quoted: String = w.draft.quoted.chars().take(4000).collect();
        body = body
            .child(el().w_full().h(hair).fill(t.edge).mt(16.0).mb(14.0))
            .child(text(quoted).font(leaded(13.0, 400.0, 20.0)).color(t.soft).wrap().w_full());
    }
    page(t, kit, hair, bar, body)
}

/// The draft being edited. Its fields are only on screen while there is one.
fn writing(s: &mut App) -> &mut crate::compose::Writing {
    s.writing.as_mut().expect("a draft is open")
}

pub fn drafts(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let bar = row().child(heading(t, "Drafts").grow(1.0)).child(button(t, "write", "New Message", true).on_press(go("write")));
    let mut body = col().gap(8.0);
    if app.drafts.is_empty() && app.scheduled.is_empty() {
        body = body.child(soft(t, "Nothing here. What you’ve started and not sent waits here, and so does anything Claude drafts for you."));
    }
    if !app.scheduled.is_empty() {
        body = body.child(text("Going later").font(font(13.0, 700.0)).color(t.text));
        for (d, due) in &app.scheduled {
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

pub fn rules(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let bar = row().child(heading(t, "Rules").grow(1.0)).child(button(t, "new-rule", "New Rule", true).on_press(go("new-rule")));
    let mut body = col().gap(8.0);
    if app.rules.is_empty() {
        body = body.child(soft(t, "Rules archive mail for you. One can be about a sender, about certain words, or both, and can wait some days first."));
    }
    let several = app.accounts.len() > 1;
    for r in &app.rules {
        let (n, edit) = (r.n, r.clone());
        let mut lines = col().grow(1.0).min_w(0.0).gap(2.0).child(words(t, r.told(), 13.0, 500.0));
        if several {
            lines = lines.child(text(r.account.clone()).font(font(12.0, 400.0)).color(t.soft));
        }
        body = body.child(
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
                .radius(8.0)
                .fill(t.field)
                .hover(t.hover)
                .on_press(move |s: &mut App, tx: &mut Tx| s.edit_rule(edit.clone(), tx))
                .child(lines)
                .child(small_close(t, &format!("drop-{n}"), "Remove this rule").on_press(move |s: &mut App| s.drop_rule(n))),
        );
    }
    let on = app.background;
    body = body
        .child(text("While Letters is closed").font(font(13.0, 700.0)).color(t.text).mt(22.0))
        .child(soft(t, if on {
            "A short run every 5 minutes keeps the rules and notifications going. It’s listed in System Settings under Login Items."
        } else {
            "Rules only work while Letters is open. It can also look in for a moment every 5 minutes while it’s closed."
        }))
        .child(row().mt(4.0).child(button(t, "background", if on { "Turn Off" } else { "Turn On" }, false).on_press(go("background"))));
    page(t, kit, hair, bar, body)
}

fn chip(t: &Theme, key: String, name: &str, on: bool) -> El {
    el().key(key)
        .role("radio")
        .label(name.to_string())
        .focusable(true)
        .h(28.0)
        .px(12.0)
        .center()
        .radius(14.0)
        .fill(if on { t.accent } else { t.field })
        .child(text(name.to_string()).font(font(12.5, 600.0)).color(if on { t.on_accent } else { t.text }))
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
        body = body.child(label("In")).child(row().w_full().gap(8.0).wrap().children(app.accounts.iter().map(|a| {
            let email = a.email.clone();
            chip(t, format!("rule-in-{email}"), &a.email, a.email == f.account)
                .on_press(move |s: &mut App| s.rule.account.clone_from(&email))
        })));
    }
    let takes = app.rule_takes().len();
    let whole = !f.address.text.trim().is_empty() || !f.says.text.trim().is_empty();
    body = body
        .child(label("Archive mail from"))
        .child(boxed(field(t, "rule-address", "Sender’s address", "Anyone", &f.address, |s| &mut s.rule.address, "rule-says")))
        .child(label("That says any of"))
        .child(boxed(field(t, "rule-says", "Words it says", "Anything. Separate words with commas", &f.says, |s| &mut s.rule.says, "rule-unless")))
        .child(label("Unless it says any of"))
        .child(boxed(field(t, "rule-unless", "Words that keep it", "Such as: error, failed", &f.unless, |s| &mut s.rule.unless, "rule-says")))
        .child(label("When"))
        .child(row().w_full().gap(6.0).wrap().children(DAYS.iter().map(|(n, name)| {
            let n = *n;
            chip(t, format!("rule-days-{n}"), name, f.days == n).on_press(move |s: &mut App| s.rule.days = n)
        })))
        .children(f.trouble.as_ref().map(|e| {
            text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(12.0)
        }))
        .children(whole.then(|| {
            soft(t, match takes {
                0 => "Nothing in your inbox matches this right now.".to_string(),
                n => format!("Saving it archives {} already in your inbox.", crate::app::plural(n, "message")),
            })
            .mt(16.0)
        }));
    page(t, kit, hair, bar, body)
}

// The brief

pub fn brief(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let label = if app.briefing { "Reading your mail…" } else { "Make a New One" };
    let bar = row().child(heading(t, "Brief").grow(1.0)).child(button(t, "make-brief", label, true).on_press(go("make-brief")));
    let mut body = col().gap(8.0);
    if let Some(e) = &app.brief_trouble {
        body = body.child(text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full());
    }
    match &app.brief {
        Some(b) => {
            body = body
                .child(
                    col().w_full().px(18.0).py(16.0).gap(8.0).radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.07 }))
                        .child(row().gap(8.0).items_center()
                            .child(icon(&icons::SUN, 17.0).color(t.accent))
                            .child(text(moment(b.at)).font(font(12.5, 600.0)).color(t.accent)))
                        .child(words(t, b.summary.clone(), 15.0, 500.0).selectable(true)),
                );
            body = section(app, t, hair, body, &icons::REPLY, "Waiting for you", &b.answer);
            body = section(app, t, hair, body, &icons::CALENDAR, "Coming up", &b.due);
            body = could_go(app, t, hair, body, &b.archive);
        }
        None if app.briefing => body = body.child(soft(t, "This takes up to a minute.")),
        None => body = body.child(soft(t, "Claude can read what’s new and tell you who’s waiting for an answer, what’s coming up, and what could be cleared out.")),
    }
    let daily = app.daily_brief();
    body = body
        .child(el().h(18.0))
        .child(soft(t, "This sends the last four days of mail in your inbox to Claude, through the Claude Code on this Mac, and counts toward your Claude usage. Claude gets no tools, so it can only write this page."))
        .child(row().mt(4.0).child(
            button(t, "daily-brief", if daily { "Stop Making One Each Morning" } else { "Make One Each Morning at 6" }, false).on_press(
                move |s: &mut App| {
                    s.store.set_setting("daily brief", if daily { "off" } else { "on" }).ok();
                },
            ),
        ));
    page(t, kit, hair, bar, body)
}

fn section(app: &App, t: &Theme, hair: f32, body: El, glyph: &'static rune::Icon, name: &str, items: &[Item]) -> El {
    if items.is_empty() {
        return body;
    }
    let lines = items.iter().enumerate().map(|(i, item)| {
        let id: i64 = item.id.parse().unwrap_or_default();
        let kept = app.store.get(id).ok().flatten();
        let (who, address) = kept.as_ref().map_or((item.sender.as_str(), item.sender.as_str()), |m| (m.name.as_str(), m.address.as_str()));
        let when = kept.as_ref().map(|m| crate::ui::when(m.received)).unwrap_or_default();
        // One dealt with since is quieter, and still opens.
        let here = app.mail.iter().any(|m| m.id == id);
        let about = words(t, item.text.clone(), 13.0, 400.0).color(if here { t.text } else { t.soft });
        let aside = if here { when } else { "Archived".into() };
        let l = line(app, t, format!("brief-{name}-{i}"), address, who, &aside, about);
        if kept.is_some() { opens(t, l, id, format!("{who}: {}", item.text)) } else { l }
    });
    body.child(title(t, glyph, name)).child(group(t, hair, lines.collect()))
}

/// Mail the brief thinks could be cleared, by sender, with a button that does it.
fn could_go(app: &App, t: &Theme, hair: f32, body: El, items: &[Item]) -> El {
    let threads = |address: &str| -> Vec<i64> {
        let mut out: Vec<i64> = app.mail.iter().filter(|m| m.address == address && !app.is_asleep(m.thread, now())).map(|m| m.thread).collect();
        out.dedup();
        out
    };
    let left: Vec<(&Item, Vec<i64>)> = items.iter().map(|i| (i, threads(&i.sender))).filter(|(_, n)| !n.is_empty()).collect();
    if left.is_empty() {
        return body;
    }
    let all: Vec<i64> = left.iter().flat_map(|(_, n)| n.iter().copied()).collect();
    let lines = left.iter().map(|(item, n)| {
        let who = app.mail.iter().find(|m| m.address == item.sender).map_or(item.sender.as_str(), |m| m.name.as_str());
        let go = n.clone();
        line(app, t, format!("could-go-{}", item.sender), &item.sender, who, &crate::app::plural(n.len(), "message"), words(t, item.text.clone(), 13.0, 400.0))
            .items_center()
            .child(button(t, &format!("clear-{}", item.sender), "Archive", false).on_press(move |s: &mut App, tx: &mut Tx| s.archive(&go, tx)))
    });
    let lines = lines.collect();
    body.child(title(t, &icons::ARCHIVE, "Could go").child(
        button(t, "clear-suggested", &format!("Archive All {}", all.len()), false).on_press(move |s: &mut App, tx: &mut Tx| s.archive(&all, tx)),
    ))
    .child(group(t, hair, lines))
}

/// The times to snooze until.
pub fn snooze_menu() -> PopupMenu {
    let add = |m: PopupMenu, (name, at): (String, i64)| m.item(PopupItem::new(at.to_string(), name));
    let menu = crate::tidy::later(now()).into_iter().fold(PopupMenu::new(), add);
    // No two items in a menu may share an id, and a day can be both a shortcut and in the list.
    let day = |m: PopupMenu, (name, at): (String, i64)| m.item(PopupItem::new(format!("day {at}"), name));
    menu.submenu("Pick a Day", crate::tidy::days_ahead(now()).into_iter().fold(PopupMenu::new(), day))
}

/// The time an item of the snooze menu stands for.
pub fn time_picked(id: &str) -> Option<i64> {
    id.trim_start_matches("day ").parse().ok()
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
        .label(format!("{}{}", if done { "Done: " } else { "" }, k.title))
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
        .label(format!("{}, {}", k.title, if open { "hide details" } else { "show details" }))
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

// Settings

pub fn settings(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let bar = row().child(heading(t, "Settings"));
    let title = |name: &str| text(name.to_string()).font(font(13.0, 700.0)).color(t.text);
    let switch = |key: String, name: &str, about: &str, on: bool| {
        (
            row().w_full().px(14.0).py(10.0).gap(12.0).radius(8.0).items_center().fill(t.field)
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(name.to_string()).font(font(13.0, 600.0)).color(t.text))
                    .child(words(t, about.to_string(), 13.0, 400.0))),
            chip(t, key, if on { "On" } else { "Off" }, on),
        )
    };
    let mut body = col().gap(8.0).child(title("Notifications"));
    for (kind, name, about) in crate::notices::KINDS {
        let on = app.is_told(kind);
        let (line, set) = switch(format!("notify-{kind}"), name, about, on);
        body = body.child(line.child(set.on_press(move |s: &mut App| s.set_told(kind, !on))));
    }
    body = body.child(text("Senders you picked").font(font(13.0, 700.0)).color(t.text).mt(22.0));
    if app.watched.is_empty() {
        body = body.child(soft(t, "None. Right-click a message and choose From, then Notify Me."));
    }
    for a in &app.watched {
        let who = a.clone();
        body = body.child(
            row().w_full().px(14.0).py(8.0).gap(12.0).radius(8.0).items_center().fill(t.field)
                .child(text(a.clone()).font(font(13.0, 500.0)).color(t.text).truncate().grow(1.0))
                .child(small_close(t, &format!("unwatch-{a}"), "Stop notifying me").on_press(move |s: &mut App| s.watch(&who, false))),
        );
    }
    body = body.child(title("Pictures of senders").mt(22.0));
    let (line, set) = switch("logos".into(), "Company logos", "Fetched once from each company’s own website when its mail first comes, then kept here. Opening mail fetches nothing", app.has_logos());
    body = body.child(line.child(set.on_press(go("logos"))));
    let (line, set) = switch("photos".into(), "Photos from Contacts", "macOS asks you first. They stay on this Mac", app.has_photos());
    body = body.child(line.child(set.on_press(go("photos"))));
    body = body.child(title("Signatures").mt(22.0));
    for a in &app.accounts {
        let (email, sign) = (a.email.clone(), app.signature(&a.email));
        let mut one = col().w_full().px(14.0).py(10.0).gap(8.0).radius(8.0).fill(t.field);
        if let Some((_, edit)) = app.signing.as_ref().filter(|(who, _)| *who == a.email) {
            one = one.child(text(a.email.clone()).font(font(13.0, 600.0)).color(t.text)).child(
                text_input(edit, leaded(13.5, 400.0, 20.0)).key("signature").label("Signature").placeholder("Your name, a title, a phone number", t.faint)
                    .w_full().min_h(80.0).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring()
                    .on_edit(|s: &mut App| &mut s.signing.as_mut().expect("a signature is open").1)
                    .on_submit(|s: &mut App, _: &mut Tx| {
                        if let Some((_, e)) = &mut s.signing {
                            e.insert("\n");
                        }
                    }),
            ).child(row().child(button(t, "save-signature", "Save", true).on_press(|s: &mut App, tx: &mut Tx| {
                if let Some((who, e)) = s.signing.take() {
                    s.store.set_setting(&format!("signature {who}"), e.text.trim()).ok();
                    tx.blur();
                }
            })));
        } else {
            one = one.child(row().w_full().gap(12.0).items_center()
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(a.email.clone()).font(font(13.0, 600.0)).color(t.text).truncate().w_full())
                    .child(words(t, if sign.is_empty() { "None".into() } else { sign.clone() }, 13.0, 400.0)))
                .child(button(t, &format!("sign-{}", a.email), if sign.is_empty() { "Add" } else { "Change" }, false).on_press(move |s: &mut App, tx: &mut Tx| {
                    s.signing = Some((email.clone(), TextEdit::new(sign.clone())));
                    tx.focus("signature", false);
                    tx.scroll_into_view_in("page", "save-signature");
                })));
        }
        body = body.child(one);
    }
    let on = app.background;
    body = body
        .child(text("While Letters is closed").font(font(13.0, 700.0)).color(t.text).mt(22.0))
        .child(soft(t, if on { "A short run every 5 minutes keeps these going." } else { "These only come while Letters is open. It can also look in for a moment every 5 minutes while it’s closed." }))
        .child(row().mt(4.0).child(button(t, "background", if on { "Turn Off" } else { "Turn On" }, false).on_press(go("background"))));
    page(t, kit, hair, bar, body)
}

// Activity

pub fn activity(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    use crate::store::Change;
    let bar = row().child(heading(t, "Activity"));
    let mut body = col().gap(8.0);
    if app.activity.is_empty() {
        body = body.child(soft(t, "Everything that gets archived, deleted or marked as spam is listed here, whoever did it, so any of it can be undone."));
    }
    for l in &app.activity {
        let n = l.n;
        let some = app.store.some(&l.ids[..l.ids.len().min(40)]).unwrap_or_default();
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
            Change::Junk => "marked as spam",
            _ => "archived",
        };
        let mut line = row()
            .key(format!("log-{n}"))
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .items_center()
            .radius(8.0)
            .fill(t.field)
            .child(
                col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(words(t, format!("{} {did} {who}", l.who), 13.0, 500.0))
                    .child(text(moment(l.at)).font(font(12.0, 400.0)).color(t.soft)),
            );
        line = if l.undone {
            line.child(text("Undone").font(font(12.5, 500.0)).color(t.soft))
        } else {
            line.child(button(t, &format!("undo-{n}"), "Undo", false).on_press(move |s: &mut App| s.undo_logged(n)))
        };
        body = body.child(line);
    }
    page(t, kit, hair, bar, body)
}

/// A line that leads to a message.
pub fn ask(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let a = &app.asking;
    let bar = row().child(heading(t, "Ask Your Mail"));
    let mut body = col().gap(10.0).child(
        row().w_full().gap(8.0)
            .child(row().grow(1.0).min_w(0.0).h(38.0).px(12.0).items_center().radius(8.0).fill(t.field).child(
                text_input(&a.question, font(14.0, 400.0))
                    .key("question")
                    .label("Question")
                    .placeholder("When is the vet appointment?", t.faint)
                    .on_edit(|s: &mut App| &mut s.asking.question)
                    .single_line()
                    .color(t.text)
                    .caret(t.accent, t.accent.alpha(0.25))
                    .align_y(Align::Center)
                    .no_focus_ring()
                    .grow(1.0)
                    .h_full()
                    .on_submit(|s: &mut App, _: &mut Tx| s.ask_mail()),
            ))
            .child(button(t, "ask-now", if a.busy { "Looking…" } else { "Ask" }, true).h(38.0).on_press(|s: &mut App| s.ask_mail())),
    );
    if let Some(e) = &a.trouble {
        body = body.child(text(e.clone()).key("trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full());
    }
    if let Some(answer) = &a.answer {
        body = body.child(words(t, answer.answer.clone(), 16.0, 500.0).selectable(true).mt(10.0));
        let from = app.sources();
        if !from.is_empty() {
            body = body.child(text("From").font(font(13.0, 700.0)).color(t.text).mt(10.0));
        }
        let lines = from.iter().map(|m| {
            let about = text(m.subject.clone()).font(font(13.0, 400.0)).color(t.text).truncate().w_full();
            opens(t, line(app, t, format!("source-{}", m.id), &m.address, &m.name, &crate::ui::when(m.received), about), m.id, m.subject.clone())
        });
        let lines: Vec<El> = lines.collect();
        if !lines.is_empty() {
            body = body.child(group(t, hair, lines));
        }
    }
    body = body.child(soft(t, "This looks through the newest 700 messages Letters keeps on this Mac. It sends their subjects, and the few that look right, to Claude through your Claude Code, and counts toward your Claude usage.").mt(18.0));
    page(t, kit, hair, bar, body)
}

pub fn money(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let bar = row().child(heading(t, "Bills and Deliveries"));
    let mut body = col().gap(8.0);
    body = body.child(title(t, &icons::MONEY, "Bills").mt(0.0));
    let of = |id: i64| app.store.get(id).ok().flatten().map(|m| m.address).unwrap_or_default();
    if app.bills.is_empty() {
        body = body.child(soft(t, "None found in the last 45 days."));
    }
    let today = now();
    let bills: Vec<El> = app.bills.iter().map(|b| {
        let late = b.due.is_some_and(|d| d + 86_400 < today);
        let due = b.due.map_or("No date found".to_string(), |d| {
            let day = rune::LocalTime::at_offset(d * 1000, 0);
            let said = format!("{} {}", crate::ui::month(day.month), day.day);
            if late { format!("Was due {said}") } else { format!("Due {said}") }
        });
        let about = text(due.clone()).font(font(13.0, if late { 600.0 } else { 400.0 })).color(if late { t.danger } else { t.soft });
        let sum = b.amount.clone().unwrap_or_default();
        let l = line(app, t, format!("bill-{}", b.id), &of(b.id), &b.name, "", about).items_center()
            .child(text(sum.clone()).font(font(16.0, 700.0)).color(t.text));
        opens(t, l, b.id, format!("{}, {sum}, {due}", b.name))
    }).collect();
    if !bills.is_empty() {
        body = body.child(group(t, hair, bills));
    }
    body = body.child(title(t, &icons::BOX, "Deliveries"));
    if app.boxes.is_empty() {
        body = body.child(soft(t, "None found in the last 45 days."));
    }
    let boxes: Vec<El> = app.boxes.iter().map(|d| {
        let about = text(d.subject.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full();
        let mut l = line(app, t, format!("box-{}", d.id), &of(d.id), &d.name, d.state, about).items_center();
        if let Some((number, url)) = &d.tracking {
            let url = url.clone();
            l = l.child(button(t, &format!("track-{}", d.id), "Track", false).help(number.clone()).on_press(move |_: &mut App, tx: &mut Tx| {
                tx.open_url(&url).ok();
            }));
        }
        opens(t, l, d.id, format!("{}, {}, {}", d.name, d.state, d.subject))
    }).collect();
    if !boxes.is_empty() {
        body = body.child(group(t, hair, boxes));
    }
    body = body.child(soft(t, "Letters works these out from what messages say, so check the message before paying anything.").mt(18.0));
    page(t, kit, hair, bar, body)
}

pub fn unanswered(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let bar = row().child(heading(t, "No Answer Yet"));
    let mut body = col().gap(8.0);
    if app.unanswered.is_empty() {
        body = body.child(soft(t, "Everyone has answered. When you write, you can ask to be told if no one does."));
    }
    for (i, (m, d)) in app.unanswered.iter().enumerate() {
        let (again, stop) = (m.clone(), m.clone());
        body = body.child(
            row().key(format!("wait-{i}")).w_full().px(14.0).py(10.0).gap(8.0).items_center().radius(8.0).fill(t.field)
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(d.to.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("{} · no answer in {}", d.subject, crate::app::plural(d.remind as usize, "day"))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .child(button(t, &format!("again-{i}"), "Write Again", true).on_press(move |s: &mut App, tx: &mut Tx| s.write_again(&again, tx)))
                .child(button(t, &format!("stop-{i}"), "Stop Waiting", false).on_press(move |s: &mut App| s.stop_waiting(&stop))),
        );
    }
    page(t, kit, hair, bar, body)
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
        .anchored("search-box", rune::Side::Bottom, Align::Start, 10.0)
        .child(row().w_full().h(42.0).px(12.0).items_center().radius(8.0).fill(t.field).child(
            text_input(value, font(15.0, 400.0))
                .key("bar")
                .label("Find anything")
                .placeholder("Type a command, a name or a question", t.faint)
                .on_edit(|s: &mut App| s.bar.get_or_insert_with(|| TextEdit::new("")))
                .single_line()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center)
                .no_focus_ring()
                .grow(1.0)
                .h_full()
                .on_submit(|s: &mut App, tx: &mut Tx| s.take_hit(s.bar_at, tx)),
        ));
    let hits = app.hits();
    let at = app.bar_at.min(hits.len().saturating_sub(1));
    for (i, h) in hits.iter().enumerate() {
        let (name, kind) = h.told();
        let line = row()
            .key(format!("hit-{i}"))
            .role("option")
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
