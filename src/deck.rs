//! How Who Gets In looks: a stack of cards to let people in from, and the two lists under it.

use rune::{Align, Color, Cursor, El, Spring, SpringPair, Transition, Tx, col, el, icon, row, text, text_input};
use rune_kit::Kit;

use crate::app::{App, now, plural};
use crate::door::Caller;
use crate::gate::{Entry, FAR, named};
use crate::pages::{button, group, soft};
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{avatar, when};

const WIDE: f32 = 420.0;
const TALL: f32 = 252.0;

/// What a card shows of someone.
fn face(app: &App, t: &Theme, c: &Caller, lean: f32) -> El {
    let start: String = c.newest.snippet.chars().take(170).collect();
    let place = crate::spam::domain(&c.address).to_string();
    // The words that come up as a card is moved: let in on the way right, block on the way left.
    let stamp = |word: &str, color: Color, on: f32, right: bool| {
        let s = el().h(34.0).px(12.0).center().radius(9.0).fill(color).opacity(on.clamp(0.0, 1.0)).scale(0.8 + 0.2 * on.clamp(0.0, 1.0)).rotate(if right { -0.12 } else { 0.12 })
            .child(text(word.to_string()).font(font(14.0, 800.0)).color(Color::srgb(0xFFFFFF)));
        if right { s.pin(Some(16.0), Some(16.0), None, None) } else { s.pin(None, Some(16.0), Some(16.0), None) }
    };
    let whole = app.whole_place(c);
    let edge = if lean > 0.0 { t.good } else { t.danger };
    let far = (lean.abs() / FAR).min(1.0);
    el().w(WIDE).h(TALL).radius(18.0).fill(t.bg).border(1.5, if far > 0.05 { edge.alpha(0.25 + 0.6 * far) } else { t.edge }).shadow(10.0, 34.0, t.shadow)
        .child(
            col().w_full().h_full().px(22.0).py(20.0).gap(4.0)
                .child(row().w_full().gap(14.0).items_center()
                    .child(avatar(app, &c.address, &c.name, c.newest.bulk, 52.0))
                    .child(col().grow(1.0).min_w(0.0).gap(1.0)
                        .child(text(c.name.clone()).font(font(18.0, 700.0)).color(t.text).truncate().w_full())
                        .child(text(c.address.clone()).font(font(13.0, 400.0)).color(t.soft).truncate().w_full())))
                .child(text(c.newest.subject.clone()).font(leaded(14.5, 600.0, 20.0)).color(t.text).truncate().w_full().mt(12.0))
                .child(el().w_full().h(58.0).clip_rounded(0.0).child(text(start).font(leaded(13.0, 400.0, 19.0)).color(t.soft).wrap().w_full()))
                .child(el().grow(1.0))
                .child(row().w_full().gap(8.0).items_center()
                    .child(text(format!("{}{}", when(c.newest.received), if c.messages > 1 { format!(" · {}", plural(c.messages, "message")) } else { String::new() })).font(font(12.5, 400.0)).color(t.soft).grow(1.0))
                    .children((!crate::spam::is_free(&c.address)).then(|| {
                        let a = c.address.clone();
                        el().key(format!("whole-{a}")).role("checkbox").label(format!("Everyone at {place}")).focusable(true).h(26.0).px(11.0).center().radius(13.0)
                            .fill(if whole { t.accent.alpha(if t.dark { 0.24 } else { 0.12 }) } else { t.field }).hover(t.hover)
                            .child(text(if whole { format!("Everyone at {place}") } else { "Only this address".into() }).font(font(12.0, 600.0)).color(if whole { t.accent } else { t.soft }).truncate().max_w(200.0))
                            .on_press(move |s: &mut App| {
                                if !s.deck.turned.remove(&a) {
                                    s.deck.turned.insert(a.clone());
                                }
                            })
                    }))),
        )
        .child(stamp("LET IN", t.good, lean / FAR, true))
        .child(stamp("BLOCK", t.danger, -lean / FAR, false))
}

/// Dots that fly out from the middle as someone's let in.
fn burst(t: &Theme, n: usize) -> El {
    let colors = [t.good, t.accent, Color::srgb(0xF2B84B), Color::srgb(0xE5678A)];
    el().key(format!("burst-{n}")).pin(Some(0.0), Some(0.0), None, None).size(1.0, 1.0).children((0..18).map(|i| {
        let a = i as f32 / 18.0 * std::f32::consts::TAU + (n % 7) as f32 * 0.2;
        let far = 120.0 + (i * 37 % 60) as f32;
        let (x, y) = (a.cos() * far * 1.25, a.sin() * far * 0.8);
        let size = 5.0 + (i % 3) as f32 * 2.5;
        el().key(format!("dot-{n}-{i}")).pin(Some(x), Some(y), None, None).size(size, size).radius(size / 2.0).fill(colors[i % 4])
            .transition(Transition::asymmetric(
                Transition::offset(-x, -y).combined(Transition::scale(0.2)).springs(SpringPair::new(Spring::new(0.55, 0.25), Spring::new(0.3, 0.0))),
                Transition::opacity().combined(Transition::scale(0.0)).springs(SpringPair::new(Spring::new(0.3, 0.0), Spring::new(0.35, 0.0))),
            ))
    }))
}

fn deck(app: &App, t: &Theme) -> El {
    let cards = app.waiting_cards();
    let d = &app.deck;
    let mut stage = el().key("deck").w_full().h(TALL + 44.0).center();
    let place = |e: El, depth: usize| {
        // Those behind are smaller and lower, and step up as the one in front goes.
        e.scale(1.0 - depth as f32 * 0.05).offset(0.0, depth as f32 * 16.0).opacity(if depth > 1 { 0.6 } else { 1.0 })
    };
    let mut all: Vec<El> = Vec::new();
    for (i, c) in cards.iter().take(3).enumerate().rev() {
        let mut card = el().key(format!("card-{}", c.address)).size(WIDE, TALL)
            .transition(Transition::opacity().combined(Transition::scale(0.86)));
        card = if i == 0 {
            card.child(face(app, t, c, d.x)).offset(d.x, d.y).rotate(d.x * 0.0009).offset_motion(Spring::new(0.4, 0.22)).rotate_motion(Spring::new(0.4, 0.22))
                .cursor(if d.held { Cursor::Grabbing } else { Cursor::Grab })
                .role("group").label(format!("{}, {}. {}", c.name, c.address, c.newest.subject))
                .on_drag(|s: &mut App, d: &mut rune::Drag, tx: &mut Tx| s.drag_card(d, tx))
        } else {
            place(card.child(face(app, t, c, 0.0)), i)
        };
        all.push(card);
    }
    if let Some(l) = &d.leaving {
        let side = if l.allowed { 1.0 } else { -1.0 };
        all.push(el().key(format!("card-{}", l.caller.address)).size(WIDE, TALL).child(face(app, t, &l.caller, side * FAR))
            .offset(side * 620.0, if l.allowed { -70.0 } else { 90.0 }).rotate(side * 0.42).opacity(0.0)
            .offset_motion(Spring::new(0.5, 0.0)).rotate_motion(Spring::new(0.5, 0.0)).opacity_motion(Spring::new(0.5, 0.0)));
    }
    if cards.is_empty() {
        all.insert(0, col().key("all-seen").w(WIDE).center().gap(10.0).transition(Transition::opacity().combined(Transition::scale(0.8)))
            .child(el().size(64.0, 64.0).center().radius(32.0).fill(t.good.alpha(0.16)).child(icon(&icons::TICK, 30.0).color(t.good)))
            .child(text("No one’s waiting").font(font(17.0, 700.0)).color(t.text))
            .child(text(if app.is_strict() { "When someone who isn’t on your list writes, their card comes here" } else { "When someone writes for the first time, their card comes here" }).font(font(13.0, 400.0)).color(t.soft)));
    }
    for (i, e) in all.into_iter().enumerate() {
        let _ = i;
        stage = stage.child(col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).items_center().pt(6.0).child(e));
    }
    if d.bursting {
        stage = stage.child(col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(el().size(1.0, 1.0).child(burst(t, d.bursts))));
    }
    let round = |key: &'static str, name: &'static str, help: &'static str, glyph: &'static rune::Icon, color: Color, size: f32, go: fn(&mut App, &mut Tx)| {
        col().items_center().gap(7.0)
            .child(el().key(key).role("button").label(name).help(help).focusable(true).size(size, size).center().radius(size / 2.0).fill(color.alpha(if t.dark { 0.2 } else { 0.13 })).hover_scale(1.08).press_scale(0.9)
                .child(icon(glyph, size * 0.42).color(color)).on_press(go))
            .child(text(name).font(font(12.0, 600.0)).color(t.soft))
    };
    let mut out = col().w_full().items_center().child(stage);
    if !cards.is_empty() {
        out = out.child(row().gap(30.0).items_center().mt(2.0)
            .child(round("deck-block", "Block", "Block them (←)", &icons::CLOSE, t.danger, 54.0, |s, tx| s.decide(false, tx)))
            .child(round("deck-later", "Later", "Put this one off (↓)", &icons::CLOCK, t.soft, 44.0, |s, _| s.later_card()))
            .child(round("deck-allow", "Let In", "Let them in (→)", &icons::TICK, t.good, 54.0, |s, tx| s.decide(true, tx))));
    }
    // Those let in gather underneath.
    if d.inside.is_empty() {
        // Its place is kept, so nothing jumps when the first one arrives.
        out = out.child(el().h(48.0));
    } else {
        out = out.child(row().key("inside").h(34.0).mt(14.0).gap(6.0).items_center()
            .children(d.inside.iter().take(9).map(|(a, n)| {
                el().key(format!("inside-{a}")).size(28.0, 28.0).child(avatar(app, a, n, false, 28.0))
                    .transition(Transition::offset(0.0, -70.0).combined(Transition::scale(0.2)).combined(Transition::opacity()).springs(SpringPair::new(Spring::new(0.6, 0.35), Spring::new(0.2, 0.0))))
            }))
            .child(text(format!("{} let in", d.inside.len())).font(font(12.5, 600.0)).color(t.good).ml(4.0)));
    }
    out
}

fn entry(app: &App, t: &Theme, e: &Entry, i: usize) -> El {
    let place = e.who.starts_with('@');
    let name = if place { format!("Everyone at {}", &e.who[1..]) } else { app.name_of(&e.who).unwrap_or_else(|| e.who.clone()) };
    let about = if place || name == e.who { e.why.clone() } else { format!("{} · {}", e.who, e.why) };
    let (go, off, allowed) = (e.who.clone(), e.who.clone(), e.allowed);
    row().key(format!("gate-{i}")).w_full().px(14.0).py(9.0).gap(12.0).items_center()
        .child(avatar(app, if place { e.who.as_str() } else { &e.who }, &name.replace("Everyone at ", ""), place, 30.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
            .child(text(about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
        .children((e.at > now() - 86_400).then(|| text("New").font(font(12.0, 600.0)).color(t.accent)))
        .child(button(t, &format!("gate-switch-{i}"), if allowed { "Block" } else { "Allow" }, false).on_press(move |s: &mut App| s.switch_gate(&go, !allowed)))
        .child(el().key(format!("gate-off-{i}")).role("button").label(format!("Take {name} off the list")).help("Take off the list, so they wait again").focusable(true).size(26.0, 26.0).center().radius(7.0).hover(t.hover)
            .child(icon(&icons::CLOSE, 13.0).color(t.soft)).on_press(move |s: &mut App| s.off_the_lists(&off)))
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let d = &app.deck;
    let n = app.waiting_cards().len();
    let mut body = col().gap(8.0)
        .child(text("Who Gets In").font(font(13.0, 600.0)).color(t.soft))
        .child(row().w_full().items_center().gap(12.0)
            .child(text(match n { 0 => "Your list decides who reaches you".to_string(), 1 => "1 person is waiting".into(), n => format!("{n} people are waiting") }).font(leaded(21.0, 700.0, 28.0)).color(t.text).grow(1.0))
            .children((n > 0).then(|| button(t, "see-waiting", "See as a List", false).on_press(|s: &mut App, tx: &mut Tx| s.command("door", tx))))
            .children((n > 1).then(|| button(t, "all-in", "Let Everyone In", false).on_press(|s: &mut App| {
                s.let_everyone_in();
                s.read_gate();
            }))))
        .child(deck(app, t).mt(10.0));
    if !d.tiring.is_empty() {
        let lines = d.tiring.iter().enumerate().map(|(i, (a, name, n))| {
            let (block, keep) = (a.clone(), a.clone());
            row().key(format!("tiring-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(avatar(app, a, name, true, 30.0))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("You’ve deleted {} unread, and read none", plural(*n, "message"))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .child(button(t, &format!("tiring-keep-{i}"), "Keep", false).on_press(move |s: &mut App| s.keep_them(&keep)))
                .child(button(t, &format!("tiring-block-{i}"), "Block", false).on_press(move |s: &mut App| s.switch_gate(&block, false)))
        });
        body = body.child(crate::pages::title(t, &icons::ACTIVITY, "Letters noticed")).child(group(t, hair, lines.collect()));
    }
    let count = |allowed: bool| d.entries.iter().filter(|e| e.allowed == allowed).count();
    let tab = |blocked: bool, name: String, key: &'static str| {
        let on = d.blocked == blocked;
        let e = el().key(key).role("tab").label(name.clone()).focusable(true).h(28.0).px(13.0).center().radius(7.0)
            .child(text(name).font(font(13.0, 600.0)).color(if on { t.on_accent } else { t.text })).on_press(move |s: &mut App| s.deck.blocked = blocked);
        if on { e.fill(t.accent) } else { e.hover(t.hover) }
    };
    let typed = d.find.text.trim().to_lowercase();
    body = body.child(row().w_full().mt(18.0).gap(12.0).items_center()
        .child(row().px(2.0).py(2.0).gap(2.0).radius(9.0).fill(t.field).child(tab(false, format!("Allowed {}", count(true)), "gate-allowed")).child(tab(true, format!("Blocked {}", count(false)), "gate-blocked")))
        .child(row().grow(1.0).min_w(0.0).h(32.0).px(11.0).gap(7.0).items_center().radius(8.0).fill(t.field)
            .child(icon(&icons::SEARCH, 14.0).color(t.soft))
            .child(text_input(&d.find, font(13.5, 400.0)).key("gate-find").label("Find or add").placeholder("Find, or add an address or a place", t.faint).on_edit(|s: &mut App| &mut s.deck.find)
                .single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().grow(1.0).min_w(0.0).h_full()
                .on_submit(|s: &mut App, _: &mut Tx| {
                    let allow = !s.deck.blocked;
                    s.add_to_gate(allow);
                }))));
    if let Some(who) = named(&typed).filter(|w| d.entries.iter().all(|e| e.who != *w)) {
        body = body.child(row().key("gate-new").w_full().px(14.0).py(10.0).gap(10.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }))
            .child(text(who.strip_prefix('@').map_or(who.clone(), |p| format!("Everyone at {p}"))).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(button(t, "gate-add-block", "Block", false).on_press(|s: &mut App| s.add_to_gate(false)))
            .children((!crate::gate::is_anyones(&who)).then(|| button(t, "gate-add-allow", "Allow", true).on_press(|s: &mut App| s.add_to_gate(true)))));
    }
    let shown: Vec<&Entry> = d.entries.iter().filter(|e| e.allowed != d.blocked)
        .filter(|e| typed.is_empty() || e.who.contains(&typed) || app.name_of(&e.who).is_some_and(|n| n.to_lowercase().contains(&typed))).collect();
    let most = 150;
    if shown.is_empty() {
        body = body.child(soft(t, if !typed.is_empty() { "No one by that name here" } else if d.blocked { "No one’s blocked" } else { "No one’s allowed yet. People you write to are added by themselves." }));
    } else {
        body = body.child(group(t, hair, shown.iter().take(most).enumerate().map(|(i, e)| entry(app, t, e, i)).collect()));
    }
    if shown.len() > most {
        body = body.child(soft(t, &format!("And {} more. Type to find someone.", shown.len() - most)));
    }
    body = body.child(soft(t, if app.is_strict() {
        "Everyone waits until they’re allowed. Letters allows whoever you write to, sort, or bring back from Junk. Sign-in codes, invitations and answers to you always come through. Waiting mail stays in the inbox at your mail service. Blocked mail goes to Junk."
    } else {
        "Only first messages wait right now. In Settings, under Junk and New Senders, you can have everyone wait until they’re allowed."
    }).mt(10.0));
    crate::home::wide(t, kit, "page", body, 760.0)
}
