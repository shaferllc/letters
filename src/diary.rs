//! What mail has to do with the calendar: bills, deliveries and follow-ups on their days, reminders,
//! messages dropped on a day, getting ready to meet someone, clashes, and templates.

use std::collections::{HashMap, HashSet};

use rune::{DragPayload, El, LocalTime, PopupItem, PopupMenu, Tx, col, el, icon, row, text};
use serde::{Deserialize, Serialize};

use crate::agenda::{helper, plus, said};
use crate::app::{App, now, plural};
use crate::cal::{Busy, midnight};
use crate::pages::{button, group, soft};
use crate::person::Talk;
use crate::shelf::Filed;
use crate::store::Mail;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{avatar, clock};

/// Something with a day to it that isn't an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Bills,
    Boxes,
    Follow,
    Todo,
}

impl Kind {
    pub const EACH: [Self; 4] = [Self::Bills, Self::Boxes, Self::Follow, Self::Todo];

    pub fn name(self) -> &'static str {
        match self {
            Self::Bills => "Bills and Trials",
            Self::Boxes => "Deliveries",
            Self::Follow => "Follow-Ups",
            Self::Todo => "Reminders",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Bills => "bills",
            Self::Boxes => "boxes",
            Self::Follow => "follow",
            Self::Todo => "todo",
        }
    }

    pub fn color(self, t: &Theme) -> rune::Color {
        use crate::mess::Kind as Part;
        use crate::sorts::Sort;
        match self {
            Self::Bills => Part::Sort(Sort::Bills).color(t),
            Self::Boxes => Part::Sort(Sort::Deliveries).color(t),
            Self::Follow => Part::People.color(t),
            Self::Todo => Part::Invites.color(t),
        }
    }

    fn icon(self) -> &'static rune::Icon {
        match self {
            Self::Bills => &icons::MONEY,
            Self::Boxes => &icons::BOX,
            Self::Follow => &icons::REPLY,
            Self::Todo => &icons::TICK,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: Kind,
    pub title: String,
    pub at: i64,
    /// The message it's from.
    pub mail: Option<i64>,
    /// Which of Apple's reminders it is, and whether it's checked off.
    pub todo: String,
    pub done: bool,
}

/// One of Apple's reminders.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Todo {
    pub id: String,
    pub title: String,
    pub due: i64,
    pub done: bool,
}

/// What there is to know before meeting people.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prep {
    pub talks: Vec<Talk>,
    pub files: Vec<Filed>,
    /// Whose, and what you wrote about them.
    pub notes: Vec<(String, String)>,
    pub promises: Vec<crate::promise::Promise>,
}

/// An event made again and again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub title: String,
    pub long: i64,
    pub whole: bool,
    pub place: String,
    pub notes: String,
    pub calendar: String,
    pub every: String,
    pub alert: i64,
}

/// A conversation being dragged to a day.
pub struct Dragged(pub i64);

/// A conversation as something to drag to the calendar.
pub fn drag(thread: i64) -> Option<DragPayload> {
    Some(DragPayload::new(Dragged(thread)))
}

/// What takes up the same time, and what touches either end.
pub fn around<'a>(all: &'a [Busy], id: &str, starts: i64, ends: i64) -> (Vec<&'a Busy>, Vec<&'a Busy>) {
    let others = || all.iter().filter(|b| !b.whole && !b.free && b.ends - b.starts < crate::agenda::DAY && !(b.id == id && b.starts == starts));
    (others().filter(|b| b.starts < ends && b.ends > starts).collect(), others().filter(|b| (0..300).contains(&(starts - b.ends)) || (0..300).contains(&(b.starts - ends))).collect())
}

/// The first time from `from` on that's free for so long, in the day's hours.
pub fn next_free(all: &[Busy], from: i64, long: i64) -> Option<i64> {
    let mut at = (from + 1799).div_euclid(1800) * 1800;
    for _ in 0..48 * 30 {
        let day = midnight(at);
        let (open, shut) = (day + 8 * 3600, day + 18 * 3600);
        if at < open {
            at = open;
        } else if at + long > shut.max(open + long) {
            at = plus(day, 1) + 8 * 3600;
            continue;
        }
        match all.iter().filter(|b| !b.whole && !b.free && b.starts < at + long && b.ends > at).map(|b| b.ends).max() {
            Some(end) => at = (end.max(at + 1) + 1799).div_euclid(1800) * 1800,
            None => return Some(at),
        }
    }
    None
}

impl App {
    /// The kinds shown on the calendar. Reminders wait to be asked for, since macOS asks too.
    pub fn kinds_shown(&self) -> HashSet<String> {
        self.store.setting("calendar marks").and_then(|m| serde_json::from_str(&m).ok()).unwrap_or_else(|| ["bills", "boxes", "follow"].map(String::from).into())
    }

    pub fn flip_marks(&mut self, k: Kind) {
        let mut on = self.kinds_shown();
        if !on.remove(k.word()) {
            on.insert(k.word().into());
        }
        self.store.set_setting("calendar marks", &serde_json::to_string(&on).unwrap_or_default()).ok();
        if k == Kind::Todo {
            self.agenda.todo.clear();
            self.read_todos(self.agenda.asked.0, self.agenda.asked.1);
        }
    }

    /// Everything from mail and Reminders with a day between two moments.
    pub fn marks(&self, from: i64, to: i64) -> Vec<Mark> {
        let on = self.kinds_shown();
        let has = |k: Kind| on.contains(k.word());
        let mark = |kind, title: String, at, mail| Mark { kind, title, at, mail, todo: String::new(), done: false };
        let mut out = Vec::new();
        if has(Kind::Bills) {
            out.extend(self.bills.iter().filter_map(|b| Some(mark(Kind::Bills, format!("{}{}", b.name, b.amount.as_ref().map(|a| format!(", {a}")).unwrap_or_default()), b.due?, Some(b.id)))));
            let today = midnight(now());
            out.extend(self.ends_soon().into_iter().map(|s| mark(Kind::Bills, s.title, plus(today, s.days), Some(s.id))));
        }
        if has(Kind::Boxes) {
            out.extend(self.boxes.iter().filter(|b| !b.is_here()).filter_map(|b| Some(mark(Kind::Boxes, format!("{} arrives", b.name), b.arrives?, Some(b.id)))));
        }
        if has(Kind::Follow) {
            out.extend(self.asleep.iter().filter(|(_, at)| (from..to).contains(at)).filter_map(|(thread, at)| {
                let m = self.mail.iter().filter(|m| m.thread == *thread).max_by_key(|m| m.received)?;
                Some(mark(Kind::Follow, format!("{}: {}", m.name, m.subject), *at, Some(m.id)))
            }));
            out.extend(self.promises.iter().map(|p| mark(Kind::Follow, p.said.clone(), p.due, None)));
        }
        if has(Kind::Todo) {
            out.extend(self.agenda.todo.iter().map(|r| Mark { todo: r.id.clone(), done: r.done, ..mark(Kind::Todo, r.title.clone(), r.due, None) }));
        }
        out.retain(|m| m.at >= from && m.at < to);
        out.sort_by_key(|m| (m.at, m.kind as u8));
        out
    }

    /// Reads Apple's reminders that are due, once they've been asked for.
    pub fn read_todos(&mut self, from: i64, to: i64) {
        if !self.kinds_shown().contains(Kind::Todo.word()) {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let said = helper(&["reminders".into(), from.to_string(), to.to_string()], None);
            handle.update(move |s, _| match said {
                Ok(o) => s.agenda.todo = serde_json::from_slice(&o).unwrap_or_default(),
                Err(7) => {
                    if s.kinds_shown().contains(Kind::Todo.word()) {
                        s.flip_marks(Kind::Todo);
                    }
                    s.say("macOS didn’t let Letters see Reminders. You can allow it in System Settings, under Privacy & Security");
                }
                Err(_) => {}
            });
        });
    }

    /// Checks a reminder off, or puts it back.
    pub fn check_todo(&mut self, id: &str) {
        let Some(r) = self.agenda.todo.iter_mut().find(|r| r.id == id) else { return };
        r.done = !r.done;
        let (done, id) = (r.done, id.to_string());
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let said = helper(&["check".into(), id.clone(), if done { "done" } else { "open" }.into()], None);
            handle.update(move |s, _| if said.is_err() {
                if let Some(r) = s.agenda.todo.iter_mut().find(|r| r.id == id) {
                    r.done = !done;
                }
                s.say("Reminders didn’t take that. Try again in a moment");
            });
        });
    }

    /// Starts an event from a conversation, where it was dropped or at the next free hour.
    pub fn plan_mail(&mut self, thread: i64, at: Option<(i64, bool)>, tx: &mut Tx) {
        let all: Vec<Mail> = self.store.threads(&[thread]).unwrap_or_default();
        let Some(m) = all.iter().max_by_key(|m| m.received).cloned() else { return };
        let mut guests: Vec<String> = Vec::new();
        for m in &all {
            let a = m.address.to_lowercase();
            if crate::provider::is_address(&a) && !self.is_mine(&m.account, &a) && !guests.contains(&a) && !crate::tabs::is_machine(&a) {
                guests.push(a);
            }
        }
        let title = self.called.get(&thread).cloned().unwrap_or_else(|| bare(if m.subject.trim().is_empty() { &m.name } else { &m.subject }).to_string());
        self.plan(Seed { title, notes: format!("From mail with {}: {}", if guests.is_empty() { m.name.clone() } else { guests.join(", ") }, m.subject), link: format!("letters://message/{}", m.id), account: m.account, guests, place: String::new() }, at, tx);
    }

    /// Opens the calendar on an event to be, with what's known about it filled in.
    pub fn plan(&mut self, seed: Seed, at: Option<(i64, bool)>, tx: &mut Tx) {
        if self.page != crate::app::Page::Agenda {
            self.open_agenda(tx);
        }
        if !self.uses_calendar() {
            return self.say("Let Letters show your calendar first, then try that again");
        }
        let known: Vec<Busy> = self.agenda.coming.iter().chain(&self.agenda.all).cloned().collect();
        let (starts, whole) = at.or_else(|| next_free(&known, now() + 1800, 3600).map(|a| (a, false))).unwrap_or((now(), false));
        let (from, n) = self.agenda.view.days(self.agenda.at);
        if starts < from || starts >= plus(from, n) {
            self.turn_agenda(self.agenda.view, starts);
        }
        // What's typed for another one isn't kept for this.
        if self.agenda.open.as_ref().is_some_and(|o| o.id.is_empty()) {
            self.leave_event();
        }
        self.draft_event(starts, if whole { plus(starts, 1) } else { starts + 3600 }, whole, tx);
        if let Some(e) = self.agenda.edit.as_mut().filter(|_| self.agenda.open.as_ref().is_some_and(|o| o.id.is_empty())) {
            (e.title, e.notes, e.place) = (rune::TextEdit::new(seed.title), rune::TextEdit::new(seed.notes), rune::TextEdit::new(seed.place));
            (e.link, e.account, e.about) = (seed.link, seed.account, seed.guests);
        }
    }

    /// What to read before meeting the people on an event.
    pub fn prepare(&self, b: &Busy) -> Prep {
        let mut p = Prep::default();
        if b.ends < now() {
            return p;
        }
        let mut seen = HashSet::new();
        for g in b.people.iter().filter(|g| !g.me && !g.address.is_empty()).take(4) {
            let who = self.read_person(&g.address);
            p.talks.extend(who.talks.into_iter().take(5).filter(|t| seen.insert(t.newest.thread)));
            p.files.extend(who.files.into_iter().take(4));
            p.promises.extend(who.promises);
            let note = self.folk(&g.address).note;
            if !note.trim().is_empty() {
                p.notes.push((self.called(&g.address), note));
            }
        }
        p.talks.sort_by_key(|t| std::cmp::Reverse(t.newest.received));
        p.talks.truncate(5);
        p.files.sort_by_key(|f| std::cmp::Reverse(f.received));
        p.files.truncate(4);
        p.promises.dedup();
        p
    }

    /// Whether someone's free, if a calendar of theirs is among the ones on this Mac.
    pub fn is_free_then(&self, address: &str, starts: i64, ends: i64) -> Option<bool> {
        let name = self.called(address);
        let p = self.agenda.places.iter().find(|p| !p.can && (p.name.eq_ignore_ascii_case(address) || p.name.eq_ignore_ascii_case(&name)))?;
        Some(!self.agenda.every.iter().any(|b| b.list == p.id && !b.free && b.starts < ends && b.ends > starts))
    }

    pub fn kept_events(&self) -> Vec<Template> {
        self.store.setting("event templates").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn keep_events(&mut self, all: &[Template]) {
        self.store.set_setting("event templates", &serde_json::to_string(all).unwrap_or_default()).ok();
    }

    /// Saves the event being made or changed as a template. One with its name is replaced.
    pub fn save_template(&mut self) {
        let (Some(b), Some(e)) = (&self.agenda.open, &self.agenda.edit) else { return };
        let title = e.title.text.trim().to_string();
        let (Some((starts, ends, whole)), false) = (e.times(b, now()), title.is_empty()) else { return self.say("Give it a name and a time first") };
        let t = Template { title: title.clone(), long: ends - starts, whole, place: e.place.text.to_string(), notes: e.notes.text.to_string(), calendar: e.calendar.clone(), every: e.every.clone(), alert: e.alert };
        let mut all = self.kept_events();
        all.retain(|x| x.title != title);
        all.push(t);
        self.keep_events(&all);
        self.say(&format!("Saved {title} as a template"));
    }

    /// Fills in the event being made from a template, at the time it's at.
    pub fn use_event(&mut self, n: usize) {
        let Some(t) = self.kept_events().into_iter().nth(n) else { return };
        let here = self.agenda.places.iter().any(|p| p.can && p.id == t.calendar);
        let Some((starts, _, whole)) = self.agenda.open.as_ref().zip(self.agenda.edit.as_ref()).and_then(|(b, e)| e.times(b, now())) else { return };
        // One that's all day has no hour, so a template with one starts at nine.
        let starts = if t.whole { midnight(starts) } else if whole { starts + 9 * 3600 } else { starts };
        if let Some(o) = &mut self.agenda.open {
            o.whole = t.whole;
        }
        self.redraft(starts, if t.whole { plus(starts, ((t.long + 43_200) / 86_400).max(1)) } else { starts + t.long.max(900) });
        if let Some(e) = &mut self.agenda.edit {
            (e.title, e.place, e.notes) = (rune::TextEdit::new(t.title), rune::TextEdit::new(t.place), rune::TextEdit::new(t.notes));
            (e.every, e.alert) = (t.every, t.alert);
            if here {
                e.calendar = t.calendar;
            }
        }
    }
}

/// What an event to be is made from.
#[derive(Clone, Debug, Default)]
pub struct Seed {
    pub title: String,
    pub notes: String,
    pub link: String,
    pub account: String,
    pub guests: Vec<String>,
    pub place: String,
}

/// A subject without what answering puts before it.
pub fn bare(subject: &str) -> &str {
    let mut s = subject.trim();
    while let Some(i) = s.find(':').filter(|i| matches!(s[..*i].to_lowercase().as_str(), "re" | "fwd" | "fw")) {
        s = s[i + 1..].trim();
    }
    s
}

/// One on a day, as a thin outlined line. A reminder has a box to check.
pub fn chip(t: &Theme, m: &Mark, key: String) -> El {
    let c = m.kind.color(t);
    let (m2, id) = (m.clone(), m.todo.clone());
    let front = if m.kind == Kind::Todo {
        el().key(format!("{key}-box")).role("checkbox").checked(m.done).label(m.title.clone()).focusable(true).size(18.0, 18.0).radius(5.0).center().ml(-3.0).mr(-3.0)
            .child(el().size(12.0, 12.0).radius(3.5).center().border(1.2, c).fill(if m.done { c } else { c.alpha(0.0) }).children(m.done.then(|| icon(&icons::TICK, 9.0).color(t.bg)))).on_press(move |s: &mut App| s.check_todo(&id))
    } else {
        icon(m.kind.icon(), 12.0).color(c)
    };
    let m3 = m.clone();
    let e = row().key(key).on_secondary_press(move |s: &mut App, at: rune::PointerPress, tx: &mut Tx| s.mark_menu(&m3, at, tx)).w_full().h(20.0).px(5.0).gap(5.0).items_center().radius(5.0).border(1.0, c.alpha(0.35)).opacity(if m.done { 0.55 } else { 1.0 }).child(front)
        .child(text(m.title.clone()).font(font(11.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0));
    if m.kind == Kind::Todo { e } else {
        e.role("button").label(format!("{}, {}", m.title, m.kind.name())).focusable(true).hover(t.hover).on_press(move |s: &mut App, tx: &mut Tx| match m2.mail {
            Some(id) => s.open_task(id, tx),
            None => s.command("today", tx),
        })
    }
}

/// What an event runs into, or leaves no break beside, and the next time that's free.
pub fn clashes(app: &App, t: &Theme, b: &Busy) -> Option<El> {
    if b.whole || b.ends < now() {
        return None;
    }
    let (hits, tight) = around(&app.agenda.all, &b.id, b.starts, b.ends);
    let name = |b: &&Busy| format!("{} at {}", b.title, clock(&LocalTime::at(b.starts * 1000)));
    let (words, ink) = match (hits.as_slice(), tight.as_slice()) {
        ([], []) => return None,
        ([], [one, ..]) => (if one.ends <= b.starts { format!("No break after {}", one.title) } else { format!("No break before {}", one.title) }, t.soft),
        ([one], _) => (format!("Runs into {}", name(one)), t.danger),
        (many, _) => (format!("Runs into {} things", many.len()), t.danger),
    };
    let long = b.ends - b.starts;
    let next = next_free(&app.agenda.all.iter().filter(|x| !(x.id == b.id && x.starts == b.starts)).cloned().collect::<Vec<_>>(), if hits.is_empty() { b.ends.max(now()) } else { b.starts.max(now()) }, long)
        // Only what's been read is known to be free.
        .filter(|at| b.alone && at + long <= app.agenda.asked.1.max(plus(midnight(b.starts), 1)));
    let b2 = b.clone();
    Some(col().key("event-clash").w_full().gap(6.0)
        .child(text(words).font(leaded(13.0, 600.0, 19.0)).color(ink).wrap().w_full())
        .children(next.map(|at| row().child(button(t, "event-next", &format!("Move to {}", said_short(at, b.starts)), false).h(28.0).on_press(move |s: &mut App| s.move_event(&b2, at - b2.starts))))))
}

/// A time, with its day when that's another.
fn said_short(at: i64, near: i64) -> String {
    let t = LocalTime::at(at * 1000);
    if midnight(at) == midnight(near) { clock(&t) } else { said(at, at, false).split(" – ").next().unwrap_or_default().to_string() }
}

/// The last mail, files and notes with the people on an event.
pub fn ready(app: &App, t: &Theme, hair: f32, p: &Prep) -> Option<El> {
    if *p == Prep::default() {
        return None;
    }
    let head = |s: &str| text(s.to_string()).font(font(13.5, 700.0)).color(t.text).mt(8.0);
    let mut out = col().key("event-prep").w_full().gap(8.0).child(head("Before you meet").role("heading"));
    for (who, note) in &p.notes {
        out = out.child(text(format!("{who}: {note}")).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().w_full());
    }
    for x in &p.promises {
        out = out.child(text(format!("You said: {}", x.said)).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().w_full());
    }
    if !p.talks.is_empty() {
        out = out.child(group(t, hair, p.talks.iter().enumerate().map(|(i, k)| {
            let (id, m) = (k.newest.id, &k.newest);
            row().key(format!("prep-{i}")).role("button").label(format!("{}, {}", m.subject, crate::ui::when(m.received))).focusable(true).w_full().px(12.0).py(8.0).gap(9.0).items_center().hover(t.hover)
                .child(avatar(app, &m.address, &m.name, false, 22.0))
                .child(col().grow(1.0).min_w(0.0)
                    .child(text(if m.subject.is_empty() { "No subject".to_string() } else { m.subject.clone() }).font(font(12.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("{}{}", if k.yours { "You, " } else { "" }, crate::ui::when(m.received))).font(font(11.5, 400.0)).color(t.soft).truncate().w_full()))
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
        }).collect()));
    }
    if !p.files.is_empty() {
        out = out.child(group(t, hair, p.files.iter().enumerate().map(|(i, f)| {
            let id = f.id;
            row().key(format!("prep-file-{i}")).role("button").label(f.name.clone()).focusable(true).w_full().px(12.0).py(8.0).gap(9.0).items_center().hover(t.hover)
                .child(icon(&icons::CLIP, 15.0).color(t.soft))
                .child(text(f.name.clone()).font(font(12.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
        }).collect()));
    }
    Some(out)
}

/// The templates there are, and saving this as one.
pub fn template_button(app: &App, t: &Theme) -> El {
    let all: Vec<String> = app.kept_events().into_iter().map(|t| t.title).collect();
    button(t, "event-template", "Templates", false).on_press(move |_: &mut App, tx: &mut Tx| {
        let mut menu = all.iter().enumerate().fold(PopupMenu::new(), |m, (i, n)| m.item(PopupItem::new(format!("use {i}"), n.clone())));
        if !all.is_empty() {
            menu = menu.separator();
        }
        menu = menu.item(PopupItem::new("save", "Save This as a Template"));
        if !all.is_empty() {
            menu = menu.submenu("Remove", all.iter().enumerate().fold(PopupMenu::new(), |m, (i, n)| m.item(PopupItem::new(format!("drop {i}"), n.clone()))));
        }
        tx.popup_menu(menu, "event-template", |s: &mut App, picked, _| match picked.map(|p| p.split_once(' ').unwrap_or((p, ""))) {
            Some(("use", n)) => s.use_event(n.parse().unwrap_or_default()),
            Some(("drop", n)) => {
                let mut all = s.kept_events();
                let n: usize = n.parse().unwrap_or(usize::MAX);
                if n < all.len() {
                    all.remove(n);
                }
                s.keep_events(&all);
            }
            Some(_) => s.save_template(),
            None => {}
        });
    })
}

/// Who to invite: those the mail is with, or what's typed so far fits, and whether each is free then.
pub fn guests(app: &App, t: &Theme, e: &crate::date::Edit, when: Option<(i64, i64, bool)>) -> El {
    let on: Vec<String> = crate::date::invited(&e.guests.text);
    let typed = e.guests.text.rsplit([',', ';']).next().unwrap_or_default().trim().to_lowercase();
    let mut who: Vec<String> = if typed.is_empty() { e.about.iter().filter(|a| !on.contains(a)).take(4).cloned().collect() } else { Vec::new() };
    if typed.chars().count() > 1 && !on.contains(&typed) {
        who = app.fitting(&typed).into_iter().map(|(_, a)| a).filter(|a| !on.contains(a)).collect();
    }
    col().w_full().gap(6.0)
        .children((!who.is_empty()).then(|| row().w_full().gap(6.0).flex_wrap().children(who.into_iter().enumerate().map(|(i, a)| {
            button(t, &format!("guest-{i}"), &format!("+ {}", app.called(&a)), false).h(26.0).help(a.clone()).on_press(move |s: &mut App| if let Some(e) = &mut s.agenda.edit {
                let mut all = crate::date::invited(&e.guests.text);
                all.push(a.clone());
                e.guests = rune::TextEdit::new(all.join(", ") + ", ");
            })
        }))))
        .children(when.into_iter().flat_map(|(from, to, _)| on.iter().filter_map(move |a| Some((a, app.is_free_then(a, from, to)?))).collect::<Vec<_>>()).map(|(a, free)| {
            text(format!("{} is {}", app.called(a), if free { "free then" } else { "busy then" })).font(font(12.5, 500.0)).color(if free { t.good } else { t.danger })
        }))
        .children((!on.is_empty()).then(|| soft(t, &format!("An invitation to {} opens in Letters for you to send.", plural(on.len(), "person").replace("persons", "people")))))
}

/// The list of calendars' own additions: what else shows on the days, and mail to make time for.
pub fn rail(app: &App, t: &Theme) -> Vec<El> {
    let on = app.kinds_shown();
    let head = |s: &str| text(s.to_string()).font(font(11.5, 600.0)).color(t.soft).mt(14.0).mb(2.0).px(4.0);
    let mut out = vec![head("Also on your days")];
    out.extend(Kind::EACH.map(|k| {
        let (shown, c) = (on.contains(k.word()), k.color(t));
        row().key(format!("marks-{}", k.word())).role("checkbox").checked(shown).label(k.name()).focusable(true).w_full().h(27.0).px(4.0).gap(9.0).items_center().radius(6.0).hover(t.hover)
            .child(el().size(15.0, 15.0).radius(4.5).center().border(1.5, c).fill(if shown { c } else { c.alpha(0.0) }).children(shown.then(|| icon(&icons::TICK, 11.0).color(t.bg))))
            .child(text(k.name()).font(font(12.5, 500.0)).color(if shown { t.text } else { t.soft }).truncate().grow(1.0).min_w(0.0))
            .on_press(move |s: &mut App| s.flip_marks(k))
    }));
    // What's waiting for an answer, and what's pinned.
    let mut seen = HashSet::new();
    let wait: Vec<&Mail> = app.mail.iter().filter(|m| (app.pile_of(m) == Some(crate::piles::Pile::Later) || app.pins.contains(&m.thread)) && !app.is_mine(&m.account, &m.address) && seen.insert(m.thread)).take(5).collect();
    if !wait.is_empty() {
        out.push(head("Make time for"));
        out.extend(wait.into_iter().enumerate().map(|(i, m)| {
            let thread = m.thread;
            row().key(format!("wait-{i}")).role("button").label(format!("Make time for {}", m.subject)).help("Drag it to a time").focusable(true).w_full().px(4.0).py(5.0).gap(8.0).items_center().radius(6.0).hover(t.hover)
                .child(avatar(app, &m.address, &m.name, false, 22.0))
                .child(col().grow(1.0).min_w(0.0)
                    .child(text(m.name.clone()).font(font(12.0, 600.0)).color(t.text).truncate().w_full())
                    .child(text(m.subject.clone()).font(font(11.5, 400.0)).color(t.soft).truncate().w_full()))
                .draggable(move |_: &App| drag(thread))
                .on_press(move |s: &mut App, tx: &mut Tx| s.plan_mail(thread, None, tx))
        }));
    }
    out
}

/// The days between two moments that have something on them, for the small month.
pub fn days_marked(app: &App, from: i64, to: i64) -> HashSet<i64> {
    app.marks(from, to).iter().map(|m| midnight(m.at)).collect()
}

/// By day, so each is looked for once.
pub fn by_day(all: Vec<Mark>) -> HashMap<i64, Vec<Mark>> {
    all.into_iter().fold(HashMap::new(), |mut m, x| {
        m.entry(midnight(x.at)).or_insert_with(Vec::new).push(x);
        m
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clashes_and_the_next_free_hour_are_found() {
        // A Monday at midnight by this machine's clock.
        let day = midnight(1_798_545_600) + 6 * 86_400;
        let h = |a: f64, b: f64, id: &str| Busy { id: id.into(), title: id.into(), starts: day + (a * 3600.0) as i64, ends: day + (b * 3600.0) as i64, alone: true, ..Busy::default() };
        let all = vec![h(9.0, 10.0, "a"), h(10.0, 11.0, "b"), h(13.0, 17.5, "c"), Busy { free: true, ..h(11.0, 12.0, "d") }];
        let (hits, tight) = around(&all, "x", day + 10 * 3600 + 1800, day + 11 * 3600 + 1800);
        assert_eq!((hits.len(), hits[0].id.as_str(), tight.len()), (1, "b", 0));
        let (hits, tight) = around(&all, "a", day + 9 * 3600, day + 10 * 3600);
        assert_eq!((hits.len(), tight.len(), tight[0].id.as_str()), (0, 1, "b"), "it doesn't run into itself");
        assert_eq!(next_free(&all, day + 9 * 3600, 3600), Some(day + 11 * 3600));
        assert_eq!(next_free(&all, day + 11 * 3600, 3 * 3600), Some(plus(day, 1) + 8 * 3600), "not in the evening");
        assert_eq!(next_free(&[], day + 60, 1800), Some(day + 8 * 3600));
        assert_eq!(bare("Re: FW: Fence"), "Fence");
    }
}
