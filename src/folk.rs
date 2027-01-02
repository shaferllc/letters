//! The people behind the mail: a note on anyone, the days that matter to them, groups with a view
//! and a sound of their own, who gets through at night, and who hasn't been heard from in a while.

use rune::{El, LocalTime, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::Kit;
use serde::{Deserialize, Serialize};

use crate::app::{App, Page, Shelf, now, plural};
use crate::home::wide;
use crate::pages::{button, group, soft, title};
use crate::today::Soon;
use crate::theme::{Theme, font, icons, leaded};

const DAY: i64 = 86_400;
/// How many days ahead a birthday is mentioned.
const AHEAD: i64 = 7;
/// Nobody's lost before this long, however often they used to write.
const LOST: i64 = 45 * DAY;
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
/// The Mac's own sounds that suit an alert.
pub const SOUNDS: [&str; 8] = ["Glass", "Ping", "Purr", "Pop", "Submarine", "Hero", "Funk", "Tink"];

/// What's known about one person besides their mail.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folk {
    pub note: String,
    /// Gets through at night, and always makes a notification.
    pub important: bool,
    pub days: Vec<Day>,
}

/// A day that comes every year.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Day {
    pub what: String,
    pub month: u32,
    pub day: u32,
}

/// People who belong together, by address or by everyone at a domain.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Circle {
    pub name: String,
    pub who: Vec<String>,
    /// One of the Mac's sounds, or none.
    pub sound: String,
    pub important: bool,
}

/// Someone who used to write, and doesn't any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub address: String,
    pub name: String,
    pub last: i64,
}

/// A day found in someone's mail, to keep or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub address: String,
    pub name: String,
    pub day: Day,
    pub mail: i64,
}

/// What a signature says about whoever wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub phone: String,
    pub title: String,
    pub company: String,
    pub place: String,
}

#[derive(Default)]
pub struct People {
    pub known: std::collections::HashMap<String, Folk>,
    pub circles: Vec<Circle>,
    /// The group being listed.
    pub open: usize,
    /// The note being written, and whose.
    pub noting: Option<(String, TextEdit)>,
    pub naming: TextEdit,
    pub lost: Vec<Lost>,
    pub found: Vec<Found>,
}

/// A month and a day in some words, such as "March 3rd" or "3 March".
fn day_in(s: &str) -> Option<(u32, u32)> {
    let words: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(9).collect();
    let number = |w: &str| w.trim_end_matches(|c: char| c.is_alphabetic()).parse::<u32>().ok().filter(|n| (1..=31).contains(n));
    words.iter().enumerate().find_map(|(i, w)| {
        let month = MONTHS.iter().position(|m| m == w || (w.len() >= 3 && *w != "mar" && *w != "may" && m.starts_with(w) && w.len() <= 4))? as u32 + 1;
        let day = words.get(i + 1).and_then(|w| number(w)).or_else(|| words.get(i.checked_sub(1)?).and_then(|w| number(w)))?;
        Some((month, day))
    })
}

/// A birthday or anniversary someone says is theirs.
pub fn their_day(body: &str) -> Option<Day> {
    let low = crate::claude::own_words(body).to_lowercase();
    for (word, what) in [("my birthday", "Birthday"), ("our anniversary", "Anniversary"), ("my anniversary", "Anniversary")] {
        let mut from = 0;
        while let Some(i) = low[from..].find(word) {
            let at = from + i + word.len();
            let near: String = low[at..].chars().take(48).take_while(|c| !matches!(c, '.' | '!' | '?' | '\n')).collect();
            if let Some((month, day)) = day_in(&near) {
                return Some(Day { what: what.into(), month, day });
            }
            from = at;
        }
    }
    None
}

/// Whether a message wishes someone a happy birthday near its start.
fn wishes(body: &str) -> bool {
    let start: String = crate::claude::own_words(body).to_lowercase().chars().take(160).collect();
    start.contains("happy birthday") && !start.contains("belated") && !start.contains("early")
}

/// How many days until a day comes around again.
pub fn until(d: &Day, now: i64) -> i64 {
    let t = LocalTime::at(now * 1000);
    let noon = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second) + 12 * 3600;
    (0..=366).find(|n| {
        let x = LocalTime::at((noon + n * DAY) * 1000);
        (x.month, x.day) == (d.month, d.day) || (d.month == 2 && d.day == 29 && x.month == 3 && x.day == 1 && LocalTime::at((noon + (n - 1) * DAY) * 1000).day == 28)
    }).unwrap_or(366)
}

/// A phone number in a line, the way it's written.
fn phone_in(line: &str) -> Option<String> {
    let low = line.to_lowercase();
    if low.contains("fax") || low.contains("http") {
        return None;
    }
    let from = line.find(|c: char| c.is_ascii_digit() || c == '+' || c == '(')?;
    let end = line[from..].find(|c: char| !(c.is_ascii_digit() || " +()-.\u{a0}".contains(c))).map_or(line.len(), |i| from + i);
    let said = line[from..end].trim().trim_end_matches(['.', '-', '(']).trim();
    let n = said.bytes().filter(u8::is_ascii_digit).count();
    ((10..=13).contains(&n)).then(|| said.to_string())
}

/// Reads the signature at the end of a message, for someone by this name.
pub fn signature(body: &str, name: &str) -> Card {
    let own = crate::claude::own_words(body);
    let lines: Vec<&str> = own.lines().map(|l| l.trim().trim_matches(['*', '_', '|']).trim()).filter(|l| !l.is_empty()).collect();
    let tail = &lines[lines.len().saturating_sub(10)..];
    let mut c = Card::default();
    let first = name.split_whitespace().next().unwrap_or_default().to_lowercase();
    // Their name on a line of its own starts it.
    let Some(at) = tail.iter().rposition(|l| !first.is_empty() && l.to_lowercase().starts_with(&first) && l.split_whitespace().count() <= 5) else { return c };
    for l in &tail[at + 1..] {
        let digits = l.bytes().filter(u8::is_ascii_digit).count();
        if c.phone.is_empty() && let Some(p) = phone_in(l) {
            c.phone = p;
        } else if c.place.is_empty() && digits >= 5 && l.contains(',') && l.split(|x: char| !x.is_ascii_digit()).any(|w| w.len() == 5) {
            c.place = (*l).into();
        } else if digits == 0 && !l.contains(['@', ':']) && !l.contains("www.") && l.chars().count() <= 60 && l.split_whitespace().count() <= 8 {
            if c.title.is_empty() { c.title = (*l).into() } else if c.company.is_empty() { c.company = (*l).into() }
        }
    }
    c
}

impl Card {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Circle {
    pub fn has(&self, address: &str) -> bool {
        let address = address.to_lowercase();
        self.who.iter().any(|w| *w == address || (w.starts_with('@') && address.ends_with(w.as_str())))
    }
}

impl App {
    pub fn read_people(&mut self) {
        self.people.known = self.store.settings_like("person ").into_iter()
            .filter_map(|(k, v)| Some((k.strip_prefix("person ")?.to_string(), serde_json::from_str(&v).ok()?))).collect();
        self.people.circles = self.store.setting("circles").and_then(|c| serde_json::from_str(&c).ok()).unwrap_or_default();
    }

    /// The address what's known about someone is kept under: this one, or another that's theirs.
    fn kept_under(&self, address: &str) -> String {
        let address = address.to_lowercase();
        if self.people.known.contains_key(&address) {
            return address;
        }
        let other = self.book.same(&address).find(|a| self.people.known.contains_key(a));
        other.unwrap_or(address)
    }

    pub fn folk(&self, address: &str) -> Folk {
        self.people.known.get(&self.kept_under(address)).cloned().unwrap_or_default()
    }

    pub fn set_folk(&mut self, address: &str, f: Folk) {
        let address = self.kept_under(address);
        let kept = if f == Folk::default() { String::new() } else { serde_json::to_string(&f).unwrap_or_default() };
        self.store.set_setting(&format!("person {address}"), &kept).ok();
        if kept.is_empty() { self.people.known.remove(&address) } else { self.people.known.insert(address, f) };
    }

    pub fn keep_circles(&mut self) {
        self.store.set_setting("circles", &serde_json::to_string(&self.people.circles).unwrap_or_default()).ok();
    }

    /// Whether someone's mail gets through at night.
    pub fn is_important(&self, address: &str) -> bool {
        self.people.known.get(&self.kept_under(address)).is_some_and(|f| f.important) || self.people.circles.iter().any(|c| c.important && self.is_in(c, address))
    }

    /// Whether someone's in a group, by any address that's theirs.
    pub fn is_in(&self, c: &Circle, address: &str) -> bool {
        c.has(address) || self.book.same(address).any(|a| c.has(&a))
    }

    /// The sound of the first group someone's in that has one.
    pub fn sound_for(&self, address: &str) -> Option<&str> {
        self.people.circles.iter().find(|c| !c.sound.is_empty() && self.is_in(c, address)).map(|c| c.sound.as_str())
    }

    /// What someone's called, by Contacts or their mail here, or else their address.
    pub fn called(&self, address: &str) -> String {
        if let Some(c) = self.book.of(address) {
            return c.name();
        }
        let known = self.contacts.iter().find(|(_, a)| a == address).map(|(n, _)| n.clone());
        known.or_else(|| self.mail.iter().find(|m| m.address.eq_ignore_ascii_case(address)).map(|m| m.name.clone())).filter(|n| !n.is_empty()).unwrap_or_else(|| address.into())
    }

    // Notes

    pub fn note_on(&mut self, address: &str, tx: &mut Tx) {
        self.people.noting = Some((address.to_lowercase(), TextEdit::new(self.folk(address).note)));
        tx.focus("person-note", false);
    }

    pub fn keep_person_note(&mut self) {
        if let Some((who, e)) = self.people.noting.take() {
            let f = Folk { note: e.text.trim().into(), ..self.folk(&who) };
            self.set_folk(&who, f);
        }
    }

    // Groups

    pub fn new_circle(&mut self) {
        let name = self.people.naming.text.trim().to_string();
        if name.is_empty() {
            return self.say("Give the group a name first");
        }
        if self.people.circles.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
            return self.say(&format!("There’s a group called {name} already"));
        }
        self.people.circles.push(Circle { name, ..Circle::default() });
        self.people.naming = TextEdit::new("");
        self.keep_circles();
    }

    /// Puts someone in a group, or takes them out.
    pub fn in_circle(&mut self, i: usize, who: &str) {
        let who = who.to_lowercase();
        let Some(c) = self.people.circles.get_mut(i) else { return };
        let had = c.who.len();
        c.who.retain(|w| *w != who);
        if c.who.len() == had {
            c.who.push(who);
        }
        self.keep_circles();
        if self.shelf == Shelf::Group {
            self.list();
        }
    }

    pub fn drop_circle(&mut self, i: usize, tx: &mut Tx) {
        if i < self.people.circles.len() {
            let c = self.people.circles.remove(i);
            self.keep_circles();
            if self.shelf == Shelf::Group {
                self.choose(None, tx);
            }
            self.say(&format!("Removed the group {}. Their mail stays where it is", c.name));
        }
    }

    pub fn open_circle(&mut self, i: usize, tx: &mut Tx) {
        self.people.open = i;
        self.shelve(Shelf::Group, tx);
    }

    pub fn change_circle(&mut self, i: usize, f: impl FnOnce(&mut Circle)) {
        if let Some(c) = self.people.circles.get_mut(i) {
            f(c);
        }
        self.keep_circles();
    }

    // The page

    pub fn open_folk(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Folk, tx);
        self.look_for_days();
        self.look_for_lost(now());
        self.contacts = self.store.contacts().unwrap_or_default();
        self.read_ways();
        self.find_doubles();
        self.list_book();
        self.read_book();
        if let Some(k) = self.book.picked.clone() {
            self.person = self.read_person(&k);
        }
    }

    /// Has the servers find older mail about birthdays, and from people who've been let in.
    pub fn look_for_folk(&mut self) {
        let known: Vec<String> = (self.store.gate().unwrap_or_default().into_iter())
            .filter(|e| e.allowed && !e.who.starts_with('@') && e.who.contains('@') && !crate::tabs::is_machine(&e.who) && !e.who.contains([' ', '"', '(']))
            .map(|e| e.who).filter(|w| !self.accounts.iter().any(|a| self.is_mine(&a.email, w))).take(40).collect();
        let mut gmail = vec!["birthday".to_string()];
        if !known.is_empty() {
            gmail.push(format!("older_than:45d from:({})", known.join(" OR ")));
        }
        // Other services are asked one person at a time, so only for a few.
        let others: Vec<String> = std::iter::once("birthday".to_string()).chain(known.into_iter().take(8)).collect();
        self.gather(&gmail, &others);
    }

    /// Finds birthdays people mention, and ones they were wished.
    pub fn look_for_days(&mut self) {
        let mut out: Vec<Found> = Vec::new();
        let no: Vec<String> = self.store.setting("days dropped").and_then(|d| serde_json::from_str(&d).ok()).unwrap_or_default();
        for (m, body) in self.store.about_days().unwrap_or_default() {
            let (address, name, day) = if self.is_mine(&m.account, &m.address) {
                let Some((name, address)) = Self::only_to(&m.to).filter(|_| wishes(&body)) else { continue };
                let t = LocalTime::at(m.received * 1000);
                (address, name, Day { what: "Birthday".into(), month: t.month, day: t.day })
            } else {
                let Some(d) = their_day(&body) else { continue };
                (m.address.to_lowercase(), m.name.clone(), d)
            };
            let has = self.folk(&address).days.iter().any(|d| d.what == day.what) || (day.what == "Birthday" && self.has_birthday(&address)) || out.iter().any(|f| f.address == address && f.day.what == day.what);
            if !has && !self.accounts.iter().any(|a| a.email == address) && !no.contains(&format!("{address} {}", day.what)) {
                let name = if name.is_empty() { self.called(&address) } else { name };
                out.push(Found { address, name, day, mail: m.id });
            }
        }
        self.people.found = out;
    }

    /// Keeps a day that was found, or never brings it up again.
    pub fn take_day(&mut self, i: usize, keep: bool) {
        if i >= self.people.found.len() {
            return;
        }
        let f = self.people.found.remove(i);
        if keep {
            let mut folk = self.folk(&f.address);
            folk.days.push(f.day);
            self.set_folk(&f.address, folk);
        } else {
            let mut no: Vec<String> = self.store.setting("days dropped").and_then(|d| serde_json::from_str(&d).ok()).unwrap_or_default();
            no.push(format!("{} {}", f.address, f.day.what));
            self.store.set_setting("days dropped", &serde_json::to_string(&no).unwrap_or_default()).ok();
        }
    }

    pub fn look_for_lost(&mut self, now: i64) {
        let mut out: Vec<Lost> = Vec::new();
        for (address, name, n, first, last) in self.store.writers().unwrap_or_default() {
            if n < 3 || crate::tabs::is_machine(&address) || self.accounts.iter().any(|a| self.is_mine(&a.email, &address)) {
                continue;
            }
            let last = last.max(self.store.last_to(&address).unwrap_or(0));
            let gap = (last - first) / (n - 1).max(1);
            if now - last > LOST.max(gap * 4) {
                out.push(Lost { address, name, last });
            }
        }
        out.sort_by_key(|l| std::cmp::Reverse(l.last));
        out.truncate(12);
        self.people.lost = out;
    }

    /// The days coming up soon, for Today.
    pub fn days_soon(&self, now: i64) -> Vec<Soon> {
        let mut out: Vec<Soon> = Vec::new();
        for (address, d) in self.all_days() {
            let days = until(&d, now);
            if days <= AHEAD {
                let who = self.store.mail_with(&address, 1).ok().and_then(|m| m.into_iter().next());
                let name = self.called(&address);
                let card = self.book.of(&address);
                // How old they turn, or else how to reach them. What a card goes by inside isn't for anyone to read.
                let age = card.and_then(|c| c.birthday).filter(|_| d.what == "Birthday").and_then(|b| crate::book::turns(b, now).0).map(|n| format!("Turns {n}"));
                let about = age.or_else(|| (!address.starts_with("card ")).then(|| address.clone())).or_else(|| card.and_then(|c| c.phones.first()).map(|p| p.value.clone())).unwrap_or_default();
                out.push(Soon { id: who.map_or(0, |m| m.id), days, order: 0, title: format!("{name}’s {}", d.what.to_lowercase()), about, bill: false });
            }
        }
        out
    }

    /// Says whose day it is, once, in the morning.
    pub fn tell_days(&mut self) {
        let now = now();
        let t = LocalTime::at(now * 1000);
        let today = format!("{}-{}-{}", t.year, t.month, t.day);
        if !(8..21).contains(&t.hour) || self.store.setting("days told").as_deref() == Some(&today) {
            return;
        }
        self.store.set_setting("days told", &today).ok();
        for s in self.days_soon(now).into_iter().filter(|s| s.days == 0) {
            crate::app::post_notice(&format!("day {}", s.title), &s.title, "It’s today", 0);
        }
    }

    /// What the newest signature they've written says.
    pub fn card_of(&self, address: &str, name: &str) -> Card {
        let theirs = self.store.mail_with(address, 60).unwrap_or_default().into_iter().filter(|m| m.address.eq_ignore_ascii_case(address) && !m.bulk).take(8);
        theirs.filter_map(|m| self.store.body(m.id).ok().flatten()).map(|(b, _)| signature(&b, name)).find(|c| !c.phone.is_empty() || !c.title.is_empty()).unwrap_or_default()
    }
}

/// Plays one of the Mac's sounds.
pub fn play(sound: &str) {
    if !cfg!(test) && SOUNDS.contains(&sound) {
        std::process::Command::new("/usr/bin/afplay").arg(format!("/System/Library/Sounds/{sound}.aiff")).spawn().ok();
    }
}

/// The note on someone, or the box to write one.
pub fn note(app: &App, t: &Theme, address: &str) -> El {
    let who = address.to_lowercase();
    if let Some((_, e)) = app.people.noting.as_ref().filter(|(w, _)| *w == who) {
        return col().w_full().px(14.0).py(12.0).gap(9.0).radius(10.0).fill(t.field)
            .child(text_input(e, leaded(14.0, 400.0, 21.0)).key("person-note").label("Note on this person").placeholder("Only you see this. It shows whenever they write", t.faint)
                .on_edit_opt(|s: &mut App| s.people.noting.as_mut().map(|(_, e)| e)).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().min_h(44.0))
            .child(row().gap(8.0)
                .child(button(t, "person-note-save", "Save", true).on_press(|s: &mut App| s.keep_person_note()))
                .child(button(t, "person-note-drop", "Cancel", false).on_press(|s: &mut App| s.people.noting = None)));
    }
    let said = app.folk(address).note;
    let none = said.is_empty();
    row().key("person-note-shown").role("button").label(if none { "Add a note" } else { "Change the note" }).focusable(true).w_full().px(14.0).py(10.0).gap(10.0).items_center().radius(10.0).fill(t.field).hover(t.hover)
        .child(icon(&icons::DRAFT, 16.0).color(t.soft))
        .child(text(if none { "Add a note. It shows whenever they write".into() } else { said }).font(leaded(13.5, 400.0, 20.0)).color(if none { t.soft } else { t.text }).wrap().grow(1.0).flex_basis(0.0))
        .on_press(move |s: &mut App, tx: &mut Tx| s.note_on(&who, tx))
}

/// The note on whoever wrote a message, above it.
pub fn shown(app: &App, t: &Theme, address: &str) -> Option<El> {
    let said = app.people.known.get(&app.kept_under(address)).map(|f| f.note.clone()).filter(|n| !n.is_empty())?;
    let who = address.to_string();
    Some(row().key("folk-note").role("button").label("Everything with them").focusable(true).w_full().mt(10.0).px(12.0).py(9.0).gap(9.0).items_center().radius(9.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.07 })).hover(t.hover)
        .child(icon(&icons::DRAFT, 15.0).color(t.accent))
        .child(text(said).font(leaded(13.0, 400.0, 19.0)).color(t.text).wrap().grow(1.0).flex_basis(0.0))
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_person(&who, tx)))
}

/// How someone's mail is treated, as one quiet row, with what's wanted less often behind a button.
pub fn about(app: &App, t: &Theme, address: &str) -> El {
    let f = app.folk(address);
    let (a, b, w) = (address.to_string(), address.to_string(), address.to_string());
    let watched = app.watched.iter().any(|x| x.eq_ignore_ascii_case(address));
    let mine: Vec<&str> = app.people.circles.iter().filter(|c| app.is_in(c, address)).map(|c| c.name.as_str()).collect();
    let looking = app.gathering.contains(&app.person.address);
    row().w_full().gap(8.0).flex_wrap()
        .child(button(t, "person-important", if f.important { "Important ✓" } else { "Mark as Important" }, false).help("Gets through quiet hours, and always makes a notification").on_press(move |s: &mut App| {
            let f = s.folk(&a);
            let on = !f.important;
            s.set_folk(&a, Folk { important: on, ..f });
            s.say(if on { "Their mail gets through quiet hours now" } else { "Quiet hours keep their mail quiet too now" });
        }))
        .child(button(t, "person-watch", if watched { "Notifying ✓" } else { "Notify Me" }, false).help("A notification for each message from them").on_press(move |s: &mut App| {
            for a in s.book.same(&w).chain([w.clone()]).collect::<std::collections::BTreeSet<_>>() {
                s.watch(&a, !watched);
            }
        }))
        .child(button(t, "person-groups", &if mine.is_empty() { "Groups".to_string() } else { format!("In {}", mine.join(", ")) }, false).on_press(move |s: &mut App, tx: &mut Tx| {
            if s.people.circles.is_empty() {
                s.open_folk(tx);
                (s.book.picked, s.book.home) = (None, true);
                tx.focus("circle-name", false);
                return s.say("Name a group first. Then add them to it from their card");
            }
            let menu = s.people.circles.iter().enumerate().fold(PopupMenu::new(), |m, (i, c)| m.item(PopupItem::new(i.to_string(), c.name.clone()).checked(c.has(&b))));
            // A client is often everyone at one place.
            let site = crate::spam::domain(&b);
            let all = format!("@{site}");
            let menu = if site.is_empty() || crate::spam::is_free(&b) { menu } else {
                s.people.circles.iter().enumerate().fold(menu.separator(), |m, (i, c)| m.item(PopupItem::new(format!("all {i}"), format!("Everyone at {site} in {}", c.name)).checked(c.who.contains(&all))))
            };
            let who = b.clone();
            tx.popup_menu(menu, "person-groups", move |s: &mut App, picked, _| match picked.map(|p| (p.strip_prefix("all "), p)) {
                Some((Some(i), _)) => if let Ok(i) = i.parse() { s.in_circle(i, &all) },
                Some((None, i)) => if let Ok(i) = i.parse() { s.in_circle(i, &who) },
                None => {}
            });
        }))
        .child(button(t, "person-more", if looking { "Looking…" } else { "More…" }, false).on_press(|s: &mut App, tx: &mut Tx| {
            let a = s.person.address.clone();
            // Everything that's theirs, so they don't come in by another address.
            let every: Vec<String> = s.person.addresses.clone();
            let blocked = s.is_blocked(&a);
            let n = s.store.ids_from(&a).map_or(0, |i| i.len());
            let menu = PopupMenu::new().item(PopupItem::new("inbox", "Show Their Mail in the Inbox")).item(PopupItem::new("look", "Look Through All My Mail for Them")).separator();
            let menu = if blocked { menu.item(PopupItem::new("unblock", "Unblock")) } else {
                menu.submenu("Block", PopupMenu::new().item(PopupItem::new("block", "Block")).item(PopupItem::new("gone", "Block, and Delete What’s in the Inbox")).item(PopupItem::new("all", format!("Block, and Delete All {}", plural(n, "Message")))))
            };
            tx.popup_menu(menu, "person-more", move |s: &mut App, picked, tx| match picked {
                Some("inbox") => {
                    s.choose(None, tx);
                    s.filter(Some(a.clone()), tx);
                }
                Some("look") => s.look_for_person(),
                Some("unblock") => {
                    for a in &every {
                        s.off_the_lists(a);
                    }
                    s.say(&format!("Unblocked {a}"));
                }
                Some("all") => {
                    s.block_and_forget(&a, tx);
                    if every.len() > 1 {
                        s.block_now(&every, true, tx);
                    }
                }
                Some(what) => {
                    s.block_now(&every, what == "gone", tx);
                    s.open_person(&a, tx);
                }
                None => {}
            });
        }))
}

/// The days kept for someone, each with a way to forget it.
pub fn days_of(app: &App, t: &Theme, address: &str) -> Vec<El> {
    app.folk(address).days.iter().enumerate().filter(|(_, d)| !(d.what == "Birthday" && app.has_birthday(address))).map(|(i, d)| {
        let who = address.to_string();
        row().w_full().gap(10.0).items_center()
            .child(icon(&icons::GIFT, 16.0).color(t.accent))
            .child(text(format!("{}: {} {}", d.what, crate::ui::month(d.month), d.day)).font(font(13.5, 500.0)).color(t.text).grow(1.0))
            .child(button(t, &format!("drop-day-{i}"), "Forget", false).on_press(move |s: &mut App| {
                let mut f = s.folk(&who);
                if i < f.days.len() {
                    f.days.remove(i);
                }
                s.set_folk(&who, f);
            }))
    }).collect()
}

/// Everyone on the left, and on the right whoever's picked, or the groups, birthdays and who's been quiet.
pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let right = match &app.book.edit {
        Some(e) => wide(t, kit, "page", crate::book::form(app, t, e), 620.0),
        None if app.book.brought.is_some() => wide(t, kit, "page", crate::card::brought(app, t, app.book.brought.as_ref().unwrap_or(&Default::default()), hair), 700.0),
        None if !app.book.several.is_empty() => wide(t, kit, "page", crate::card::several(app, t, hair), 700.0),
        None if app.book.picked.is_some() => wide(t, kit, "page", crate::home::person(app, t, hair), 760.0),
        None => home(app, t, kit, hair),
    };
    if app.is_slim() {
        if app.book.edit.is_none() && app.book.picked.is_none() && app.book.brought.is_none() && app.book.several.is_empty() && !app.book.home {
            return crate::book::list(app, t, kit, hair);
        }
        return col().grow(1.0).min_w(0.0).h_full().fill(t.bg)
            .child(row().w_full().px(14.0).pt(12.0).child(button(t, "people-list", "‹ Everyone", false).label("Everyone").on_press(|s: &mut App| if s.may_leave(None) {
                (s.book.picked, s.book.brought, s.book.home) = (None, None, false);
                s.book.several.clear();
            })))
            .child(right.h_full().min_h(0.0));
    }
    row().w_full().h_full().grow(1.0).min_w(0.0).child(crate::book::list(app, t, kit, hair)).child(el().w(hair).h_full().fill(t.edge)).child(right)
}

fn home(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let p = &app.people;
    let mut body = col().w_full().gap(10.0).child(crate::pages::top(t, "People", "Groups, birthdays and who’s been quiet"))
        .children(crate::card::twice(app, t, hair));

    body = body.child(title(t, &icons::PEOPLE, "Groups"))
        .child(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).h(34.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&p.naming, font(14.0, 400.0)).key("circle-name").label("Name of a new group").placeholder("Family, a client, the team", t.faint)
                .on_edit(|s: &mut App| &mut s.people.naming).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.new_circle())))
            .child(button(t, "circle-add", "Add Group", true).on_press(|s: &mut App| s.new_circle())));
    if p.circles.is_empty() {
        body = body.child(soft(t, "A group has a place on the left, and can have a sound of its own. Name one here, then add people from their page. Press someone’s name in a message to open it."));
    } else {
        body = body.child(group(t, hair, p.circles.iter().enumerate().map(|(i, c)| {
            let about = if c.who.is_empty() { "No one yet".to_string() } else { c.who.join(", ") };
            let sound = c.sound.clone();
            row().key(format!("circle-{i}")).w_full().px(14.0).py(10.0).gap(10.0).items_center()
                .child(icon(&icons::PEOPLE, 18.0).color(t.accent))
                .child(col().key(format!("circle-open-{i}")).role("button").label(format!("Mail from {}", c.name)).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(c.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())
                    .on_press(move |s: &mut App, tx: &mut Tx| s.open_circle(i, tx)))
                .child(button(t, &format!("circle-sound-{i}"), if sound.is_empty() { "No Sound" } else { &sound }, false).on_press(move |s: &mut App, tx: &mut Tx| {
                    let now = s.people.circles.get(i).map(|c| c.sound.clone()).unwrap_or_default();
                    let menu = SOUNDS.iter().fold(PopupMenu::new().item(PopupItem::new("none", "No Sound").checked(now.is_empty())).separator(), |m, x| m.item(PopupItem::new(*x, *x).checked(now == *x)));
                    tx.popup_menu(menu, format!("circle-sound-{i}").as_str(), move |s: &mut App, picked, _| if let Some(p) = picked {
                        play(p);
                        s.change_circle(i, |c| c.sound = if p == "none" { String::new() } else { p.into() });
                    });
                }))
                .child(button(t, &format!("circle-night-{i}"), if c.important { "Gets Through ✓" } else { "Quiet at Night" }, false).help("Whether their mail gets through quiet hours").on_press(move |s: &mut App| s.change_circle(i, |c| c.important = !c.important)))
                .child(row().key(format!("circle-drop-{i}")).role("button").label(format!("Remove the group {}", c.name)).help("Remove This Group").focusable(true).size(26.0, 26.0).center().radius(6.0).hover(t.hover).press(t.press).child(icon(&icons::CLOSE, 14.0).color(t.soft)).on_press(move |s: &mut App, tx: &mut Tx| s.drop_circle(i, tx)))
        }).collect()));
    }

    let left = app.lists_left();
    if !left.is_empty() {
        body = body.child(row().w_full().gap(12.0).items_center().child(soft(t, format!("Contacts has lists of its own: {}.", left.join(", "))).grow(1.0).flex_basis(0.0))
            .child(button(t, "book-lists", "Make Them Groups", false).on_press(|s: &mut App| s.bring_lists())));
    }

    let mut days: Vec<(i64, String, Day)> = app.all_days().into_iter().map(|(a, d)| (until(&d, now()), a, d)).collect();
    days.sort_by_key(|(n, ..)| *n);
    if !days.is_empty() || !p.found.is_empty() {
        body = body.child(title(t, &icons::GIFT, "Birthdays and dates"));
    }
    if !days.is_empty() {
        body = body.child(group(t, hair, days.into_iter().take(20).enumerate().map(|(i, (n, address, d))| {
            let name = app.called(&address);
            let when = match n { 0 => "Today".to_string(), 1 => "Tomorrow".into(), n if n < 60 => format!("In {n} days"), _ => format!("{} {}", crate::ui::month(d.month), d.day) };
            row().key(format!("day-{i}")).role("button").label(name.clone()).focusable(true).hover(t.hover).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(crate::ui::avatar(app, &address, &name, false, 30.0))
                .child(text(format!("{name} · {}", d.what)).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(when).font(font(12.5, 600.0)).color(if n < 8 { t.accent } else { t.soft }))
                .on_press(move |s: &mut App, tx: &mut Tx| s.pick_person(&address, tx))
        }).collect()));
    }
    if !p.found.is_empty() {
        body = body.child(soft(t, "Found in your mail. Keep the ones that are right, and Today mentions them a week ahead."))
            .child(group(t, hair, p.found.iter().take(20).enumerate().map(|(i, f)| {
                let id = f.mail;
                row().key(format!("found-{i}")).w_full().px(14.0).py(10.0).gap(10.0).items_center()
                    .child(crate::ui::avatar(app, &f.address, &f.name, false, 30.0))
                    .child(col().key(format!("found-open-{i}")).role("button").label("Open the message").focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                        .child(text(f.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                        .child(text(format!("{}, {} {}", f.day.what, crate::ui::month(f.day.month), f.day.day)).font(font(12.5, 400.0)).color(t.soft))
                        .on_press(move |s: &mut App, tx: &mut Tx| if let Ok(Some(m)) = s.store.get(id) { s.show(m.thread, tx) }))
                    .child(button(t, &format!("keep-day-{i}"), "Keep", true).on_press(move |s: &mut App| s.take_day(i, true)))
                    .child(button(t, &format!("no-day-{i}"), "No", false).on_press(move |s: &mut App| s.take_day(i, false)))
            }).collect()));
    }

    if !p.lost.is_empty() {
        body = body.child(title(t, &icons::HOURGLASS, "It’s been a while")).child(group(t, hair, p.lost.iter().enumerate().map(|(i, l)| {
            let (who, name, to) = (l.address.clone(), l.name.clone(), l.address.clone());
            row().key(format!("lost-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(crate::ui::avatar(app, &l.address, &l.name, false, 30.0))
                .child(col().key(format!("lost-open-{i}")).role("button").label(format!("Everything with {}", l.name)).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(l.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("Last mail {} ago", plural(((now() - l.last) / DAY) as usize, "day"))).font(font(12.5, 400.0)).color(t.soft))
                    .on_press(move |s: &mut App, tx: &mut Tx| s.pick_person(&who, tx)))
                .child(button(t, &format!("lost-write-{i}"), "Write", false).on_press(move |s: &mut App, tx: &mut Tx| s.write_to(&name, &to, tx)))
        }).collect()));
    }
    let looking = !app.gathering.is_empty();
    body = body.child(row().w_full().mt(8.0).gap(12.0).items_center()
        .child(soft(t, "Worked out on this Mac, from the mail it has kept. Older mail tells it more.").grow(1.0).flex_basis(0.0))
        .child(button(t, "folk-look", if looking { "Looking…" } else { "Look Through Older Mail" }, false).on_press(|s: &mut App| if s.gathering.is_empty() { s.look_for_folk() })));
    wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birthdays_are_read_only_when_someone_says_theirs() {
        let d = |s: &str| their_day(s).map(|d| (d.what, d.month, d.day));
        assert_eq!(d("Don’t forget, my birthday is on March 3rd!"), Some(("Birthday".into(), 3, 3)));
        assert_eq!(d("It's my birthday next week (12 June)"), Some(("Birthday".into(), 6, 12)));
        assert_eq!(d("Our anniversary is Sept 9"), Some(("Anniversary".into(), 9, 9)));
        assert_eq!(d("Her birthday is March 3"), None);
        assert_eq!(d("My birthday was great. See you May 5"), None);
        assert_eq!(d("Sure.\n\nOn Monday, Tom wrote:\n> my birthday is March 3"), None);
        assert!(wishes("Happy birthday, Ann!") && !wishes("Happy belated birthday") && !wishes(&format!("{} happy birthday", "word ".repeat(60))));
    }

    #[test]
    fn a_day_comes_around_every_year() {
        let now = 1_798_570_000;
        let t = LocalTime::at(now * 1000);
        let on = |n: i64| {
            let x = LocalTime::at((now + n * DAY) * 1000);
            Day { what: "Birthday".into(), month: x.month, day: x.day }
        };
        assert_eq!((until(&on(0), now), until(&on(3), now)), (0, 3));
        assert!(until(&on(-1), now) >= 364, "{} {}", t.month, t.day);
        assert!(until(&Day { what: String::new(), month: 2, day: 29 }, now) < 366);
    }

    #[test]
    fn a_signature_says_who_someone_is() {
        let c = signature("Sounds good, see you then.\n\nThanks,\nDana Lee\nProject Manager\nNorthwind Builders\n(480) 555-0142\n120 W Main St, Mesa, AZ 85201\nwww.northwind.test\n\nOn Monday, Tom wrote:\n> Hi", "Dana Lee");
        assert_eq!(c, Card { phone: "(480) 555-0142".into(), title: "Project Manager".into(), company: "Northwind Builders".into(), place: "120 W Main St, Mesa, AZ 85201".into() });
        assert!(signature("Order 4805550142 shipped", "Dana Lee").is_empty());
        assert!(signature("Yes.\nDana", "Dana Lee").is_empty());
    }
}
