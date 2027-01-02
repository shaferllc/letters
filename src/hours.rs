//! Focus hours, when only the people you chose get through, and the three things that matter tomorrow.

use rune::{El, LocalTime, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row, text, text_input};
use serde::{Deserialize, Serialize};

use crate::app::{App, now, plural};
use crate::cal::midnight;
use crate::pages::{button, group, soft, title};
use crate::store::Mail;
use crate::theme::{Theme, font, icons};
use crate::ui::clock;

/// The hour tomorrow can be planned from.
const EVENING: u32 = 17;
const MOST: usize = 3;

/// Something chosen for a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub text: String,
    /// The conversation it's about, or 0.
    pub thread: i64,
    pub done: bool,
}

#[derive(Default)]
pub struct Hours {
    /// When focus hours began and when they end.
    pub on: Option<(i64, i64)>,
    pub typed: TextEdit,
}

/// How a day's plan is kept, by the day.
fn key(day: i64) -> String {
    let t = LocalTime::at(day * 1000);
    format!("plan {}-{}-{}", t.year, t.month, t.day)
}

impl App {
    pub fn read_hours(&mut self) {
        self.hours.on = self.store.setting("focus hours").and_then(|s| {
            let (a, b) = s.split_once(' ')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        });
    }

    pub fn is_focused(&self, now: i64) -> bool {
        self.hours.on.is_some_and(|(_, to)| now < to)
    }

    /// Whether a message waits for focus hours to end. Whoever was chosen gets through.
    pub fn is_after_hours(&self, m: &Mail, now: i64) -> bool {
        self.hours.on.is_some_and(|(from, to)| now < to && m.received >= from) && !self.is_important(&m.address) && !self.watched.contains(&m.address)
    }

    pub fn focus_until(&mut self, until: i64) {
        let now = now();
        if until <= now {
            return self.say("That time has gone by today");
        }
        // Going on longer keeps what's waiting already.
        let from = self.hours.on.filter(|(_, to)| *to > now).map_or(now, |(from, _)| from);
        self.hours.on = Some((from, until));
        self.store.set_setting("focus hours", &format!("{from} {until}")).ok();
        self.refresh();
        self.say(&format!("New mail waits until {}. People you marked as important still get through", clock(&LocalTime::at(until * 1000))));
    }

    /// Follows the Mac's own Focus. It says when it ends, so this only has an end in case that's missed.
    /// It can pick a profile too: the one named, or the one set to go with it.
    pub fn focus_with_mac(&mut self, on: bool, named: &str, tx: &mut Tx) -> Result<(), String> {
        let named = named.trim();
        let all = &self.profiles.all;
        let want = if named.is_empty() { all.iter().position(|p| p.focus) } else {
            Some(all.iter().position(|p| p.name.eq_ignore_ascii_case(named)).ok_or_else(|| format!("There’s no profile called {named}. Settings, Accounts has the ones there are."))?)
        };
        if on && let Some(i) = want {
            if self.profiles.before.is_none() {
                self.profiles.before = Some(self.profiles.on);
            }
            self.pick_profile(Some(i), tx);
        } else if !on && let Some(was) = self.profiles.before.take() {
            self.pick_profile(was.filter(|i| *i < self.profiles.all.len()), tx);
        }
        self.hold_with_mac(on);
        Ok(())
    }

    fn hold_with_mac(&mut self, on: bool) {
        if !on {
            if self.is_focused(now()) {
                self.end_focus();
            }
            return;
        }
        let now = now();
        let from = self.hours.on.filter(|(_, to)| *to > now).map_or(now, |(from, _)| from);
        self.hours.on = Some((from, now + 16 * 3600));
        self.store.set_setting("focus hours", &format!("{from} {}", now + 16 * 3600)).ok();
        self.refresh();
        self.say("New mail waits while your Mac’s Focus is on. People you marked as important still get through");
    }

    pub fn end_focus(&mut self) {
        let now = now();
        let n = self.mail.iter().filter(|m| self.is_after_hours(m, now)).count();
        self.hours.on = None;
        self.store.set_setting("focus hours", "").ok();
        self.refresh();
        self.say(&if n == 0 { "Focus hours are over. Nothing came".to_string() } else { format!("Focus hours are over. {} came", plural(n, "message")) });
    }

    /// Ends focus hours when their time is up. True when it did.
    pub fn focus_if_over(&mut self, now: i64) -> bool {
        let over = self.hours.on.is_some_and(|(_, to)| to <= now);
        if over {
            // What waited is counted by when it came, since nothing waits any more.
            let from = self.hours.on.map_or(0, |(f, _)| f);
            let n = self.mail.iter().filter(|m| m.received >= from && !m.seen).count();
            self.hours.on = None;
            self.store.set_setting("focus hours", "").ok();
            self.say(&if n == 0 { "Focus hours are over".to_string() } else { format!("Focus hours are over. {} waiting", plural(n, "message")) });
        }
        over
    }

    pub fn five_today(now: i64) -> i64 {
        midnight(now) + 17 * 3600
    }

    pub fn focus_menu(&self, anchor: &str, tx: &mut Tx) {
        let mut menu = PopupMenu::new().item(PopupItem::new("1", "For an Hour")).item(PopupItem::new("2", "For Two Hours")).item(PopupItem::new("3", "For Three Hours"));
        if Self::five_today(now()) > now() + 900 {
            menu = menu.item(PopupItem::new("five", "Until 5 PM"));
        }
        if self.is_focused(now()) {
            menu = menu.separator().item(PopupItem::new("end", "End Focus Hours"));
        }
        tx.popup_menu(menu, anchor, |s: &mut App, picked, _| match picked {
            Some("five") => s.focus_until(Self::five_today(now())),
            Some("end") => s.end_focus(),
            Some(h) => if let Ok(h) = h.parse::<i64>() { s.focus_until(now() + h * 3600) },
            None => {}
        });
    }

    // The plan

    pub fn plan_of(&self, day: i64) -> Vec<Pick> {
        self.store.setting(&key(day)).and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default()
    }

    fn keep_plan(&self, day: i64, p: &[Pick]) {
        self.store.set_setting(&key(day), &if p.is_empty() { String::new() } else { serde_json::to_string(p).unwrap_or_default() }).ok();
    }

    /// Puts something on a day's plan, or takes it off. Three is all it holds.
    pub fn plan_pick(&mut self, day: i64, text: &str, thread: i64) {
        let mut p = self.plan_of(day);
        let same = |x: &Pick| if thread == 0 { x.thread == 0 && x.text == text } else { x.thread == thread };
        if p.iter().any(same) {
            p.retain(|x| !same(x));
        } else if p.len() >= MOST {
            return self.say("Three is enough for one day. Take one off first");
        } else {
            p.push(Pick { text: text.into(), thread, done: false });
        }
        self.keep_plan(day, &p);
    }

    pub fn plan_done(&mut self, day: i64, i: usize) {
        let mut p = self.plan_of(day);
        if let Some(x) = p.get_mut(i) {
            x.done = !x.done;
        }
        self.keep_plan(day, &p);
    }

    pub fn plan_typed(&mut self, day: i64) {
        let said = self.hours.typed.text.trim().to_string();
        if !said.is_empty() {
            self.plan_pick(day, &said, 0);
            self.hours.typed = TextEdit::new("");
        }
    }

    /// What could matter tomorrow: who's waiting, what was promised, and what's due.
    pub fn plan_ideas(&self) -> Vec<(String, i64)> {
        let mut out: Vec<(String, i64)> = Vec::new();
        for p in self.promises.iter().filter(|p| p.due <= now() + 2 * 86_400) {
            let thread = self.store.by_message(&p.answers).and_then(|id| self.store.get(id).ok().flatten()).map_or(0, |m| m.thread);
            out.push((format!("{} ({})", p.said, p.to), thread));
        }
        for m in self.today.waiting.iter().chain(&self.today.slow) {
            out.push((format!("Answer {}: {}", m.name, m.subject), m.thread));
        }
        for s in self.today.soon.iter().filter(|s| s.days <= 1 && s.bill) {
            let thread = self.store.get(s.id).ok().flatten().map_or(0, |m| m.thread);
            out.push((format!("Pay {}, {}", s.title, s.about), thread));
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|(t, n)| if *n == 0 { true } else { !t.is_empty() && seen.insert(*n) });
        out.truncate(6);
        out
    }
}

/// Says that mail is waiting, above the list.
pub fn banner(app: &App, t: &Theme) -> Option<El> {
    let (_, to) = app.hours.on.filter(|(_, to)| now() < *to)?;
    let n = app.mail.iter().filter(|m| app.is_after_hours(m, now())).count();
    let said = format!("Focus until {}{}", clock(&LocalTime::at(to * 1000)), if n > 0 { format!(" · {n} waiting") } else { String::new() });
    Some(row().key("focus-hours").w_full().h(38.0).pl(18.0).pr(8.0).gap(8.0).items_center().fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }))
        .child(icon(&icons::CLOCK, 15.0).color(t.accent))
        .child(text(said).font(font(12.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
        .child(button(t, "end-hours", "End", false).h(26.0).on_press(|s: &mut App| s.end_focus())))
}

/// Today's three at the top of Today, and from five o'clock, picking tomorrow's.
pub fn today(app: &App, t: &Theme, hair: f32) -> Vec<El> {
    let mut out = Vec::new();
    let here = midnight(now());
    let mine = app.plan_of(here);
    if !mine.is_empty() {
        out.push(title(t, &icons::TICK, "The three that matter today"));
        out.push(group(t, hair, mine.iter().enumerate().map(|(i, p)| picked(t, p, i, here, &format!("plan-{i}"))).collect()));
    }
    if LocalTime::at(now() * 1000).hour < EVENING {
        return out;
    }
    let next = crate::agenda::plus(here, 1);
    let plan = app.plan_of(next);
    out.push(title(t, &icons::TICK, "Plan tomorrow").child(text(format!("{} of {MOST}", plan.len())).font(font(12.5, 400.0)).color(t.soft)));
    let ideas = app.plan_ideas();
    // What was typed isn't among the ideas, so it's listed first.
    let typed = plan.iter().filter(|p| !ideas.iter().any(|(s, n)| if *n == 0 { *s == p.text } else { *n == p.thread })).map(|p| (p.text.clone(), p.thread));
    let lines: Vec<El> = typed.chain(ideas.iter().cloned()).enumerate().map(|(i, (said, thread))| {
        let on = plan.iter().any(|p| if thread == 0 { p.thread == 0 && p.text == said } else { p.thread == thread });
        let words = said.clone();
        row().key(format!("idea-{i}")).role("button").label(format!("{}: {said}", if on { "Take off tomorrow" } else { "Do tomorrow" })).focusable(true).w_full().px(14.0).py(10.0).gap(12.0).items_center().hover(t.hover).press(t.press)
            .child(check(t, on))
            .child(text(said).font(font(13.5, if on { 600.0 } else { 450.0 })).color(t.text).truncate().grow(1.0).min_w(0.0))
            .on_press(move |s: &mut App| s.plan_pick(next, &words, thread))
    }).collect();
    if lines.is_empty() {
        out.push(soft(t, "Nobody’s waiting on you. Type what matters tomorrow, up to three things."));
    } else {
        out.push(group(t, hair, lines));
    }
    if plan.len() < MOST {
        out.push(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).h(34.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&app.hours.typed, font(14.0, 400.0)).key("plan-typed").label("Something else for tomorrow").placeholder("Something else", t.faint)
                .on_edit(|s: &mut App| &mut s.hours.typed).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(move |s: &mut App, _: &mut Tx| s.plan_typed(next))))
            .child(button(t, "plan-add", "Add", false).on_press(move |s: &mut App| s.plan_typed(next))));
    }
    out
}

fn check(t: &Theme, on: bool) -> El {
    let c = el().size(20.0, 20.0).center().radius(6.0).border(1.5, if on { t.accent } else { t.faint });
    if on { c.fill(t.accent).child(icon(&icons::TICK, 13.0).color(t.on_accent)) } else { c }
}

fn picked(t: &Theme, p: &Pick, i: usize, day: i64, at: &str) -> El {
    let thread = p.thread;
    let mut line = row().key(at.to_string()).w_full().px(14.0).py(10.0).gap(12.0).items_center()
        .child(check(t, p.done).key(format!("{at}-done")).role("button").label(format!("{}: {}", if p.done { "Not done" } else { "Done" }, p.text)).focusable(true).on_press(move |s: &mut App| s.plan_done(day, i)));
    let said = text(p.text.clone()).font(font(13.5, 600.0)).color(if p.done { t.faint } else { t.text }).truncate().w_full();
    line = line.child(if thread == 0 { col().grow(1.0).min_w(0.0).child(said) } else {
        col().key(format!("{at}-open")).role("button").label(format!("Open: {}", p.text)).focusable(true).grow(1.0).min_w(0.0).child(said).on_press(move |s: &mut App, tx: &mut Tx| s.show(thread, tx))
    });
    line
}
