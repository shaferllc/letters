//! Around the calendar's days: a panel for one event, where it's read and changed, a small month with the
//! calendars to show, and a plain list of what's coming.

use rune::{Align, El, LocalTime, PointerPress, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};

use crate::agenda::{Change, DAY, View, deletes, hue, join, on, plus, read, said, weekday};
use crate::app::{App, now, plural};
use crate::cal::{Busy, midnight};
use crate::pages::{button, group, soft};
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{avatar, clock, month};

pub const PANEL: f32 = 330.0;
pub const RAIL: f32 = 218.0;
/// The narrowest window the small month fits in, and the widest where an event takes the place of the days.
pub const RAIL_FITS: f32 = 1120.0;
pub const SLIM: f32 = 1000.0;

/// An event being changed.
pub struct Edit {
    pub title: TextEdit,
    pub when: TextEdit,
    /// What `when` said to begin with. Left alone, the times stay exactly as they were.
    was: String,
    pub place: TextEdit,
    pub notes: TextEdit,
    pub calendar: String,
    pub every: String,
    pub alert: i64,
    /// Who to invite, as typed, and who the mail it's from is with.
    pub guests: TextEdit,
    pub about: Vec<String>,
    /// The account an invitation goes from, and the message it came from.
    pub account: String,
    pub link: String,
    pub trouble: Option<String>,
}

/// The addresses in what's typed.
pub fn invited(typed: &str) -> Vec<String> {
    typed.split([',', ';', ' ', '\n']).map(|a| a.trim().trim_matches(['<', '>']).to_lowercase()).filter(|a| crate::provider::is_address(a)).collect()
}

/// When an event is, in words that `read` understands.
fn spoken(b: &Busy) -> String {
    let t = LocalTime::at(b.starts * 1000);
    let day = format!("{} {}", month(t.month), t.day);
    if b.whole { day } else { format!("{day}, {} – {}", clock(&t), clock(&LocalTime::at(b.ends * 1000))) }
}

impl Edit {
    pub fn of(b: &Busy) -> Self {
        let was = spoken(b);
        Self {
            title: TextEdit::new(b.title.clone()), when: TextEdit::new(was.clone()), was, place: TextEdit::new(b.place.clone()), notes: TextEdit::new(b.notes.clone()),
            calendar: b.list.clone(), every: b.every.clone(), alert: b.alert, guests: TextEdit::default(), about: Vec::new(), account: String::new(), link: b.link.clone(), trouble: None,
        }
    }

    /// The times as they're typed. One that only says when it starts lasts as long as it did.
    pub fn times(&self, b: &Busy, now: i64) -> Option<(i64, i64, bool)> {
        let typed = self.when.text.trim();
        if typed == self.was {
            return Some((b.starts, b.ends, b.whole));
        }
        let (rest, from, to, whole) = read(&format!("x {typed}"), Some(b.starts), now)?;
        // Anything it didn't understand would be left over.
        if rest != "x" {
            return None;
        }
        // Nothing about a day or a time leaves one that's all day as it is.
        if b.whole && !whole && from == b.starts {
            return Some((b.starts, b.ends, true));
        }
        let long = b.ends - b.starts;
        let says = typed.to_lowercase();
        let ends_said = says.contains('–') || says.contains('-') || [" to ", " until ", "for "].iter().any(|w| says.contains(w));
        Some(if whole { (from, if b.whole { plus(from, ((long + DAY / 2) / DAY).max(1)) } else { to }, true) } else if ends_said || b.whole { (from, to, false) } else { (from, from + long, false) })
    }
}

impl App {
    pub fn hidden_calendars(&self) -> Vec<String> {
        self.store.setting("calendars hidden").and_then(|h| serde_json::from_str(&h).ok()).unwrap_or_default()
    }

    /// Without what's on calendars that are hidden.
    pub fn unhidden(&self, mut all: Vec<Busy>) -> Vec<Busy> {
        let hidden = self.hidden_calendars();
        all.retain(|b| !hidden.contains(&b.list));
        all
    }

    /// Works out what to show from what was read, and keeps the panel on the same event.
    pub fn sift_agenda(&mut self) {
        self.agenda.all = crate::agenda::once(self.unhidden(self.agenda.every.clone()));
        if let Some(o) = self.agenda.open.as_ref().filter(|o| !o.id.is_empty() && !o.id.starts_with(crate::spare::HELD)) {
            // One that was moved is the one nearest to where it was.
            let near = self.agenda.all.iter().filter(|b| b.id == o.id).min_by_key(|b| (b.starts - o.starts).abs()).cloned();
            self.agenda.open = near;
        }
        if self.agenda.open.is_none() {
            self.agenda.edit = None;
        }
    }

    pub fn hide_calendar(&mut self, id: &str) {
        let mut all = self.hidden_calendars();
        if let Some(i) = all.iter().position(|h| h == id) { all.remove(i); } else { all.push(id.into()) }
        self.set_hidden(all);
    }

    pub fn look_at_event(&mut self, b: &Busy) {
        // The one being made is open already.
        if b.id.is_empty() {
            return;
        }
        self.agenda.edit = None;
        self.agenda.prep = self.prepare(b);
        self.agenda.open = Some(b.clone());
        (self.agenda.finding, self.agenda.home, self.agenda.seek) = (None, None, None);
        self.look_at_drive();
    }

    /// Starts an event where a day was pressed. It's on the day at once, with its details beside it, and
    /// on no calendar until Add.
    pub fn draft_event(&mut self, starts: i64, ends: i64, whole: bool, tx: &mut Tx) {
        let new = self.agenda.open.as_ref().is_some_and(|o| o.id.is_empty());
        if self.agenda.edit.is_some() && !new {
            return self.say("Save or cancel the event you’re changing first");
        }
        (self.agenda.adding, self.agenda.finding, self.agenda.seek) = (None, None, None);
        if new && self.agenda.edit.is_some() {
            // Pressing somewhere else moves it, with what's been typed.
            let Some(o) = &mut self.agenda.open else { return };
            o.whole = whole;
            self.redraft(starts, ends);
        } else {
            let can = |p: &&crate::agenda::Place| p.can;
            let into = self.agenda.places.iter().filter(can).find(|p| p.id == self.agenda.into).or(self.agenda.places.iter().find(can));
            let b = Busy {
                starts, ends, whole, alone: true, alert: -1, color: into.map_or(0, |p| p.color), calendar: into.map(|p| p.name.clone()).unwrap_or_default(), list: into.map(|p| p.id.clone()).unwrap_or_default(), ..Busy::default()
            };
            self.agenda.edit = Some(Edit::of(&b));
            self.agenda.open = Some(b);
        }
        if self.contacts.is_empty() {
            self.contacts = self.store.contacts().unwrap_or_default();
        }
        tx.focus("date-title", false);
    }

    /// Moves the event being made.
    pub fn redraft(&mut self, starts: i64, ends: i64) {
        if let (Some(o), Some(e)) = (&mut self.agenda.open, &mut self.agenda.edit) {
            (o.starts, o.ends) = (starts, ends);
            e.was = spoken(o);
            e.when = TextEdit::new(e.was.clone());
        }
    }

    /// The event being made, as it stands.
    pub fn drafted(&self) -> Option<Busy> {
        let (b, e) = (self.agenda.open.as_ref().filter(|o| o.id.is_empty())?, self.agenda.edit.as_ref()?);
        let (starts, ends, whole) = e.times(b, now()).unwrap_or((b.starts, b.ends, b.whole));
        let title = if e.title.text.trim().is_empty() { "New event".to_string() } else { e.title.text.trim().to_string() };
        let color = self.agenda.places.iter().find(|p| p.id == e.calendar).map_or(b.color, |p| p.color);
        Some(Busy { title, starts, ends, whole, color, ..b.clone() })
    }

    /// Leaves the changes, or else the event. One that was never added goes at once.
    pub fn leave_event(&mut self) -> bool {
        if self.agenda.open.as_ref().is_some_and(|o| o.id.is_empty()) {
            self.agenda.edit = None;
        }
        self.agenda.edit.take().is_some() || self.agenda.open.take().is_some()
    }

    pub fn edit_event(&mut self, tx: &mut Tx) {
        let Some(b) = &self.agenda.open else { return };
        self.agenda.edit = Some(Edit::of(b));
        if self.contacts.is_empty() {
            self.contacts = self.store.contacts().unwrap_or_default();
        }
        tx.focus("date-title", false);
    }

    /// Saves what was changed, for this one or for every one after it too.
    pub fn save_event(&mut self, later: bool, tx: &mut Tx) {
        let (Some(b), Some(e)) = (self.agenda.open.clone(), &mut self.agenda.edit) else { return };
        let title = e.title.text.trim().to_string();
        if title.is_empty() {
            e.trouble = Some("Give it a name.".into());
            return;
        }
        let Some((starts, ends, whole)) = e.times(&b, now()) else {
            e.trouble = Some("That time wasn’t understood. Try Friday 1 PM to 2:30 PM, or Jan 5 for all day.".into());
            return;
        };
        let (guests, account) = (invited(&e.guests.text), if e.account.is_empty() { self.prefs.from.clone() } else { e.account.clone() });
        let account = if self.accounts.iter().any(|a| a.email == account) { account } else { self.accounts.first().map(|a| a.email.clone()).unwrap_or_default() };
        if b.id.is_empty() {
            let c = Change {
                link: e.link.clone(), what: "add", title: title.clone(), starts, ends, whole, calendar: e.calendar.clone(), place: e.place.text.trim().into(), notes: e.notes.text.trim_end().into(), alert: Some(e.alert), every: Some(e.every.clone()), ..Change::default()
            };
            if c.calendar != self.agenda.into && !c.calendar.is_empty() {
                self.agenda.into = c.calendar.clone();
                self.store.set_setting("calendar into", &c.calendar).ok();
            }
            // It stays where it is while the calendar takes it.
            self.agenda.all.extend(self.drafted().map(|d| Busy { id: "new".into(), alone: false, ..d }));
            (self.agenda.open, self.agenda.edit) = (None, None);
            self.change_agenda(c, format!("Added {title}, {}", said(starts, ends, whole)));
            if !guests.is_empty() {
                self.write_invitation(&account, &guests, &title, starts, ends, whole, tx);
            }
            return;
        }
        let c = Change {
            link: String::new(), what: "edit", id: b.id.clone(), at: Some(b.starts), later, title: title.clone(), starts, ends, whole, calendar: if e.calendar == b.list { String::new() } else { e.calendar.clone() },
            place: e.place.text.trim().into(), notes: e.notes.text.trim_end().into(), alert: (e.alert != b.alert).then_some(e.alert), every: (e.every != b.every).then(|| e.every.clone()),
        };
        // It shows as it will be, and is read again once it's there.
        self.agenda.open = Some(Busy { title: title.clone(), starts, ends, whole, place: c.place.clone(), notes: c.notes.clone(), alert: e.alert, every: e.every.clone(), list: e.calendar.clone(), ..b });
        self.agenda.edit = None;
        self.change_agenda(c, format!("Saved {title}"));
        if !guests.is_empty() {
            self.write_invitation(&account, &guests, &title, starts, ends, whole, tx);
        }
    }
}

const REPEATS: [(&str, &str); 6] = [("", "Never"), ("day", "Every day"), ("weekday", "Every weekday"), ("week", "Every week"), ("month", "Every month"), ("year", "Every year")];
pub const ALERTS: [(i64, &str); 7] = [(-1, "None"), (0, "When it starts"), (5, "5 minutes before"), (15, "15 minutes before"), (60, "An hour before"), (1440, "A day before"), (10080, "A week before")];

pub fn repeat_told(word: &str) -> &str {
    REPEATS.iter().find(|(w, _)| *w == word).map_or("On its own schedule", |(_, n)| n)
}

fn alert_told(n: i64) -> String {
    ALERTS.iter().find(|(m, _)| *m == n).map_or_else(|| if n < 0 { "None".into() } else if n % 60 == 0 { format!("{} before", plural((n / 60) as usize, "hour")) } else { format!("{} before", plural(n as usize, "minute")) }, |(_, s)| (*s).into())
}

/// How often it comes, as a button with the choices behind it.
pub fn repeats(t: &Theme, key: &'static str, now: &str, set: fn(&mut App, &str)) -> El {
    let on = now.to_string();
    button(t, key, if now.is_empty() { "Doesn’t Repeat" } else { repeat_told(now) }, false).on_press(move |_: &mut App, tx: &mut Tx| {
        let menu = REPEATS.iter().fold(PopupMenu::new(), |m, (w, n)| m.item(PopupItem::new(format!("={w}"), *n).checked(*w == on)));
        tx.popup_menu(menu, key, move |s: &mut App, picked, _| if let Some(w) = picked.and_then(|p| p.strip_prefix('=')) { set(s, w) });
    })
}

pub fn alerts(t: &Theme, key: &'static str, now: i64, set: fn(&mut App, i64)) -> El {
    let name = if now < 0 { "No Alert".to_string() } else { alert_told(now) };
    button(t, key, &name, false).on_press(move |_: &mut App, tx: &mut Tx| {
        let menu = ALERTS.iter().fold(PopupMenu::new(), |m, (n, name)| m.item(PopupItem::new(n.to_string(), *name).checked(*n == now)));
        tx.popup_menu(menu, key, move |s: &mut App, picked, _| if let Some(n) = picked.and_then(|p| p.parse().ok()) { set(s, n) });
    })
}

fn open_with(what: &str) {
    if !cfg!(test) {
        std::process::Command::new("/usr/bin/open").arg(what).spawn().ok();
    }
}

/// A place, in Maps.
pub fn open_maps(place: &str) {
    let place = place.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ");
    let q: String = place.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    open_with(&format!("maps://?q={q}"));
}

// The panel

pub fn panel(app: &App, t: &Theme, kit: &Kit, hair: f32, b: &Busy) -> El {
    let inside = match &app.agenda.edit {
        Some(e) => editing(app, t, b, e),
        None => reading(app, t, hair, b),
    };
    col().key("event-panel").fill(t.bg)
        // From a field too, one press of Esc leaves.
        .on_key_preview(|s: &mut App, e: &rune::KeyEvent, tx: &mut Tx| e.key == rune::Key::Escape && s.leave_event() && { tx.blur(); true })
        .child(col().key("panel-in").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .child(inside.w_full().px(20.0).pt(6.0).pb(40.0)).scroll_bar(kit))
}

fn reading(app: &App, t: &Theme, hair: f32, b: &Busy) -> El {
    let link = join(&b.words);
    let line = |glyph: &'static rune::Icon, what: El| row().w_full().gap(11.0).items_start().child(icon(glyph, 16.0).color(t.soft).mt(1.0)).child(what.grow(1.0).flex_basis(0.0).min_w(0.0));
    let words = |s: &str| text(s.to_string()).font(leaded(13.5, 400.0, 20.0)).color(t.text).wrap().selectable(true);
    let (b2, b3) = (b.clone(), b.clone());
    let mut body = col().w_full().gap(12.0)
        .child(row().w_full().gap(4.0).items_center()
            .child(el().size(10.0, 10.0).radius(3.0).fill(hue(b)))
            .child(text(b.calendar.clone()).font(font(12.5, 500.0)).color(t.soft).truncate().grow(1.0).min_w(0.0).ml(5.0))
            .children(b.alone.then(|| button(t, "date-edit", "Edit", false).h(28.0).on_press(|s: &mut App, tx: &mut Tx| s.edit_event(tx))))
            .child(crate::ui::icon_button(t, "date-close", "Close (Esc)", &icons::CLOSE).on_press(|s: &mut App| (s.agenda.open, s.agenda.edit) = (None, None))))
        .child(text(b.title.clone()).key("date-name").role("heading").font(leaded(20.0, 700.0, 26.0)).color(t.text).wrap().w_full().selectable(true))
        .child(line(&icons::CLOCK, words(&said(b.starts, b.ends, b.whole))))
        .children(crate::diary::clashes(app, t, b));
    if let Some(h) = crate::spare::held(t, b) {
        return body.child(h);
    }
    if !b.every.is_empty() {
        body = body.child(line(&icons::REFRESH, words(repeat_told(&b.every))));
    }
    if b.alert >= 0 {
        body = body.child(line(&icons::BELL, words(&alert_told(b.alert))));
    }
    if let Some(l) = link {
        body = body.child(row().w_full().child(button(t, "date-join", "Join", true).grow(1.0).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&l).ok(); })));
    }
    if !b.place.trim().is_empty() && !b.place.contains("://") {
        let place = b.place.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ");
        let at = place.clone();
        body = body.child(line(&icons::MAP, text(place.clone()).key("date-place").role("button").focusable(true).label(format!("{place}. Open in Maps")).help("Open in Maps").font(leaded(13.5, 500.0, 20.0)).color(t.accent).wrap().on_press(move |_: &mut App| open_maps(&at)))).children(crate::spare::leaving(app, t, b));
    }
    let others: Vec<&crate::cal::Guest> = b.people.iter().filter(|p| !p.me).collect();
    if !others.is_empty() {
        let n = |w: &str| others.iter().filter(|p| p.said == w).count();
        let told = [(n("yes"), "coming"), (n("maybe"), "maybe"), (n("no"), "not coming")].into_iter().filter(|(n, _)| *n > 0).map(|(n, w)| format!("{n} {w}")).collect::<Vec<_>>().join(", ");
        let to = others.iter().filter(|p| !p.address.is_empty() && p.said != "no").map(|p| p.address.clone()).collect::<Vec<_>>().join(", ");
        let about = format!("About {}", b.title);
        body = body.child(row().w_full().mt(8.0).items_center().gap(8.0)
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(plural(others.len(), "other person").replace("other persons", "other people")).font(font(13.5, 700.0)).color(t.text))
                .children((!told.is_empty()).then(|| text(told).font(font(12.0, 400.0)).color(t.soft).truncate().w_full())))
            .child(button(t, "date-chat", "Chat", false).h(28.0).help("Tell them you’re late, or send the link, in a chat app").on_press({
                let b = b.clone();
                move |s: &mut App, tx: &mut Tx| s.chat_about(&b, "date-chat", tx)
            }))
            .children((!to.is_empty()).then(|| button(t, "date-write", "Write to Them", false).h(28.0).on_press(move |s: &mut App, tx: &mut Tx| {
                s.write_new(tx);
                if let Some(w) = &mut s.writing {
                    (w.to, w.subject) = (TextEdit::new(to.clone()), TextEdit::new(about.clone()));
                }
            }))))
            .child(group(t, hair, others.iter().take(30).enumerate().map(|(i, p)| {
                let name = if p.address.is_empty() { p.name.clone() } else if p.name.is_empty() || p.name.contains('@') { app.called(&p.address) } else { p.name.clone() };
                let (word, ink) = match p.said.as_str() { "yes" => ("Coming", t.accent), "no" => ("Not coming", t.danger), "maybe" => ("Maybe", t.text), _ => ("No answer", t.soft) };
                let who = p.address.clone();
                row().key(format!("date-who-{i}")).role("button").label(format!("{name}, {word}")).focusable(true).w_full().px(12.0).py(8.0).gap(10.0).items_center().hover(t.hover)
                    .child(avatar(app, &p.address, &name, false, 26.0))
                    .child(text(name).font(font(13.0, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                    .child(text(word).font(font(12.0, 500.0)).color(ink))
                    .on_press(move |s: &mut App, tx: &mut Tx| if !who.is_empty() { s.open_person(&who, tx) })
            }).collect()));
    }
    if let Some(id) = b.link.strip_prefix("letters://message/").and_then(|i| i.parse::<i64>().ok()).filter(|i| app.store.get(*i).ok().flatten().is_some()) {
        body = body.child(row().child(button(t, "date-mail", "Open the Message", false).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))));
    }
    if !b.notes.trim().is_empty() {
        body = body.child(text("Notes").font(font(13.5, 700.0)).color(t.text).mt(8.0)).child(words(b.notes.trim()).w_full());
    }
    body = body.children(crate::diary::ready(app, t, hair, &app.agenda.prep));
    if !b.alone {
        body = body.child(soft(t, if b.people.is_empty() { "This calendar can only be looked at." } else { "Other people are on this, so it’s changed in Calendar, which tells them." }).mt(6.0));
    }
    body.child(row().w_full().mt(8.0).gap(8.0).flex_wrap()
        .child(button(t, "date-app", "Open in Calendar", false).on_press(move |s: &mut App| s.show_in_calendar(&b2)))
        .children(b.alone.then(|| button(t, "date-delete", "Delete…", false).on_press(move |_: &mut App, tx: &mut Tx| {
            let b = b3.clone();
            tx.popup_menu(deletes(&b), "date-delete", move |s: &mut App, picked, _| if let Some(p) = picked { s.delete_event(&b, p == "delete later") });
        }))))
}

fn editing(app: &App, t: &Theme, b: &Busy, e: &Edit) -> El {
    type Of = fn(&mut Edit) -> &mut TextEdit;
    let save = |s: &mut App, tx: &mut Tx| {
        let (Some(b), Some(e)) = (&s.agenda.open, &s.agenda.edit) else { return };
        // How often it comes can only change for it and the ones after it.
        if b.every.is_empty() || e.every != b.every {
            let later = !b.every.is_empty();
            return s.save_event(later, tx);
        }
        let menu = PopupMenu::new().item(PopupItem::new("one", "Change Only This One")).item(PopupItem::new("later", "Change This and All Later Ones"));
        tx.popup_menu(menu, "date-save", |s: &mut App, picked, tx| if let Some(p) = picked { s.save_event(p == "later", tx) });
    };
    let boxed = |inside: El| row().w_full().px(12.0).radius(8.0).fill(t.field).child(inside.color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full());
    let one = |edit: &TextEdit, key: &'static str, name: &'static str, hint: &'static str, of: Of| boxed(text_input(edit, font(14.0, 400.0)).key(key).label(name).placeholder(hint, t.faint).single_line().align_y(Align::Center).on_edit_opt(move |s: &mut App| s.agenda.edit.as_mut().map(of)).h_full().on_submit(save)).h(36.0).items_center();
    let label = |s: &str| text(s.to_string()).font(font(12.5, 600.0)).color(t.soft).mt(6.0);
    let told = match e.times(b, now()) {
        Some((from, to, whole)) => (said(from, to, whole), t.soft),
        None => ("Try Friday 1 PM to 2:30 PM, or Jan 5 for all day".to_string(), t.danger),
    };
    let on = app.agenda.places.iter().find(|p| p.id == e.calendar);
    let places = app.agenda.places.iter().filter(|p| p.can).count();
    let new = b.id.is_empty();
    col().w_full().gap(6.0)
        // Above the fields, so it's there however long they get.
        .child(row().w_full().h(40.0).gap(6.0).items_center()
            .child(text(if new { "New event" } else { "Change event" }).key("date-new").role("heading").font(font(18.0, 700.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(button(t, "date-cancel", "Cancel", false).on_press(|s: &mut App| { s.leave_event(); }))
            .child(button(t, "date-save", if new { "Add" } else { "Save" }, true).on_press(save)))
        .children(e.trouble.as_ref().map(|w| text(w.clone()).key("date-trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full()))
        .child(label("What")).child(one(&e.title, "date-title", "What it’s called", "What it’s called", |e| &mut e.title))
        .child(label("When")).child(one(&e.when, "date-when", "When it is", "Friday 1 PM to 2:30 PM", |e| &mut e.when))
        .child(text(told.0).font(font(12.5, 400.0)).color(told.1).wrap().w_full())
        .children(e.times(b, now()).and_then(|(starts, ends, whole)| crate::diary::clashes(app, t, &Busy { starts, ends, whole, alone: new, ..b.clone() })))
        .child(row().w_full().gap(6.0).flex_wrap().mt(4.0)
            .child(repeats(t, "date-repeat", &e.every, |s, w| if let Some(e) = &mut s.agenda.edit { e.every = w.into() }))
            .child(alerts(t, "date-alert", e.alert, |s, n| if let Some(e) = &mut s.agenda.edit { e.alert = n }))
            .child(crate::diary::template_button(app, t)))
        .child(label("Where")).child(one(&e.place, "date-where", "Where it is", "An address, or a link", |e| &mut e.place))
        .child(label("Invite")).child(one(&e.guests, "date-guests", "Who to invite", "Names or addresses", |e| &mut e.guests))
        .child(crate::diary::guests(app, t, e, e.times(b, now())))
        .children((places > 1).then(|| label("Calendar")))
        .children((places > 1).then(|| row().child(button(t, "date-calendar", on.map_or(b.calendar.as_str(), |p| &p.name), false).on_press(|s: &mut App, tx: &mut Tx| {
            let now = s.agenda.edit.as_ref().map(|e| e.calendar.clone()).unwrap_or_default();
            let menu = s.agenda.places.iter().filter(|p| p.can).fold(PopupMenu::new(), |m, p| m.item(PopupItem::new(p.id.clone(), if p.from.is_empty() { p.name.clone() } else { format!("{} ({})", p.name, p.from) }).checked(p.id == now)));
            tx.popup_menu(menu, "date-calendar", |s: &mut App, picked, _| if let (Some(p), Some(e)) = (picked, &mut s.agenda.edit) { e.calendar = p.into() });
        }))))
        .child(label("Notes")).child(boxed(text_input(&e.notes, leaded(13.5, 400.0, 20.0)).key("date-notes").label("Notes").placeholder("Anything to remember", t.faint).on_edit_opt(|s: &mut App| s.agenda.edit.as_mut().map(|e| &mut e.notes)).min_h(70.0)).py(9.0))
}

// The small month, and the calendars

pub fn rail(app: &App, t: &Theme, kit: &Kit) -> El {
    let a = &app.agenda;
    let (first, _) = View::Month.days(a.at);
    let (shown, today) = (LocalTime::at(a.at * 1000), midnight(now()));
    let (from, n) = a.view.days(a.at);
    let to = plus(from, n);
    let each = (RAIL - 28.0) / 7.0;
    let heads = row().w_full().children((0..7).map(|i| text(["S", "M", "T", "W", "T", "F", "S"][(i + usize::from(crate::ui::is_monday_first())) % 7]).font(font(10.5, 600.0)).color(t.faint).w(each).align(Align::Center)));
    let marked = crate::diary::days_marked(app, first, plus(first, 42));
    let weeks = (0..6).map(|w| row().w_full().children((0..7).map(|i| {
        let day = plus(first, w * 7 + i);
        let l = LocalTime::at(day * 1000);
        let (whole, some) = on(&a.all, day);
        let (now, busy) = (day == today, !whole.is_empty() || !some.is_empty() || marked.contains(&day));
        let inside = a.view != View::Month && a.view != View::List && day >= from && day < to;
        let ink = if now { t.on_accent } else if l.month == shown.month { t.text } else { t.faint };
        row().key(format!("small-{w}-{i}")).role("button").label(format!("{} {}{}", month(l.month), l.day, if busy { ", something on" } else { "" })).focusable(true).w(each).h(27.0).center()
            .fill(if inside { t.accent.alpha(if t.dark { 0.16 } else { 0.08 }) } else { rune::Color::TRANSPARENT })
            .child(col().size(25.0, 25.0).center().radius(12.5).fill(if now { t.accent } else { rune::Color::TRANSPARENT }).hover(if now { t.accent } else { t.hover })
                .child(text(l.day.to_string()).font(font(11.5, if now { 700.0 } else { 500.0 })).color(ink))
                .child(el().size(3.0, 3.0).radius(1.5).fill(if busy { if now { t.on_accent } else { t.accent } } else { rune::Color::TRANSPARENT })))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let view = if s.agenda.view == View::Month { View::Day } else { s.agenda.view };
                s.turn_agenda(view, day);
                s.to_now(tx);
            })
            .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.time_menu(day, true, at, tx))
    })));
    let name = format!("{} {}", ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(shown.month as usize).clamp(1, 12) - 1], shown.year);
    let turn = |key: &'static str, label: &str, glyph: &'static str, n: i64| el().key(key).role("button").label(label.to_string()).focusable(true).size(24.0, 24.0).center().radius(6.0).hover(t.hover).child(text(glyph).font(font(14.0, 600.0)).color(t.soft)).on_press(move |s: &mut App| s.turn_agenda(s.agenda.view, View::Month.step(s.agenda.at, n)));
    let mut froms: Vec<&str> = Vec::new();
    a.places.iter().for_each(|p| if !froms.contains(&p.from.as_str()) { froms.push(&p.from) });
    let calendars = froms.into_iter().flat_map(|f| {
        let head = text(if f.is_empty() { "Calendars".to_string() } else { f.to_string() }).font(font(11.5, 600.0)).color(t.soft).mt(12.0).mb(2.0).px(4.0);
        std::iter::once(head).chain(a.places.iter().enumerate().filter(move |(_, p)| p.from == f).map(|(i, p)| {
            let (off, id, id2) = (a.hidden.contains(&p.id), p.id.clone(), p.id.clone());
            let color = rune::Color::srgb(if p.color == 0 { 0x3b82f6 } else { p.color });
            row().key(format!("calendar-{i}")).role("checkbox").checked(!off).label(p.name.clone()).focusable(true).w_full().h(27.0).px(4.0).gap(9.0).items_center().radius(6.0).hover(t.hover)
                .child(el().size(15.0, 15.0).radius(4.5).center().border(1.5, color).fill(if off { rune::Color::TRANSPARENT } else { color }).children((!off).then(|| icon(&icons::TICK, 11.0).color(rune::Color::srgb(0xffffff)))))
                .child(text(p.name.clone()).font(font(12.5, 500.0)).color(if off { t.soft } else { t.text }).truncate().grow(1.0).min_w(0.0))
                .on_press(move |s: &mut App| s.hide_calendar(&id))
                .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.calendar_menu(&id2, at, tx))
        }))
    });
    col().fill(t.list).child(col().key("rail-in").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(col().w_full().px(14.0).pt(8.0).pb(20.0)
        .child(row().w_full().h(28.0).items_center().child(text(name).font(font(12.5, 700.0)).color(t.text).px(4.0).grow(1.0)).child(turn("small-back", "The month before", "‹", -1)).child(turn("small-next", "The month after", "›", 1)))
        .child(heads).child(col().w_full().mt(2.0).children(weeks)).children(calendars).children(crate::diary::rail(app, t))).scroll_bar(kit))
}

// The list

/// What's coming in four weeks, by day.
pub fn list(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let a = &app.agenda;
    let (first, n) = View::List.days(a.at);
    let (now, today) = (now(), midnight(now()));
    let mut body = col().w_full().gap(6.0);
    let mut any = false;
    let mut marks = crate::diary::by_day(app.marks(first, plus(first, n)));
    for day in (0..n).map(|i| plus(first, i)) {
        let (whole, some) = on(&a.all, day);
        let here = marks.remove(&day).unwrap_or_default();
        if whole.is_empty() && some.is_empty() && here.is_empty() && day != today {
            continue;
        }
        any = true;
        let l = LocalTime::at(day * 1000);
        let name = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][weekday(day) as usize];
        let head = if day == today { format!("Today, {name}") } else if day == plus(today, 1) { format!("Tomorrow, {name}") } else { name.to_string() };
        body = body.child(row().w_full().mt(14.0).gap(8.0).items_center()
            .child(text(head).role("heading").font(font(14.0, 700.0)).color(if day == today { t.accent } else { t.text }))
            .child(text(format!("{} {}", month(l.month), l.day)).font(font(13.0, 400.0)).color(t.soft)));
        let lines: Vec<El> = whole.into_iter().chain(some).enumerate().map(|(i, b)| {
            let (b2, b3) = (b.clone(), b.clone());
            let gone = b.ends <= now;
            let when = if b.whole { "All day".to_string() } else { clock(&LocalTime::at(b.starts * 1000)) };
            let place = b.place.lines().next().filter(|p| !p.contains("://")).unwrap_or_default().to_string();
            row().key(format!("list-{day}-{i}")).role("button").label(format!("{}, {when}", b.title)).focusable(true).w_full().px(14.0).py(10.0).gap(12.0).items_center().hover(t.hover).press(t.press).opacity(if gone { 0.55 } else { 1.0 })
                .fill(if a.open.as_ref().is_some_and(|o| o.id == b.id && o.starts == b.starts) { crate::pages::tint(t) } else { rune::Color::TRANSPARENT })
                .child(text(when).font(font(13.0, 500.0)).color(t.soft).w(74.0))
                .child(el().w(3.0).h(26.0).radius(2.0).fill(hue(b)))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(b.title.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .children((!place.is_empty()).then(|| text(place).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())))
                .children(b.people.iter().filter(|p| !p.me).take(4).map(|p| avatar(app, &p.address, &p.name, false, 24.0)))
                .children(join(&b.words).is_some().then(|| icon(&icons::VIDEO, 16.0).color(t.accent)))
                .on_press(move |s: &mut App| s.look_at_event(&b2))
                .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.event_menu(&b3, at, tx))
        }).collect();
        body = if lines.is_empty() { if here.is_empty() { body.child(soft(t, "Nothing on")) } else { body } } else { body.child(group(t, hair, lines)) };
        body = body.children(here.iter().enumerate().map(|(i, m)| crate::diary::chip(t, m, format!("mark-{day}-{i}")).h(26.0)));
    }
    if !any {
        body = body.child(soft(t, "Nothing in these four weeks."));
    }
    col().key("agenda-days").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .child(row().w_full().justify_center().child(body.grow(1.0).flex_basis(0.0).min_w(0.0).max_w(700.0).px(24.0).pb(60.0))).scroll_bar(kit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_changed_by_typing_it_another_way() {
        let day = plus(midnight(now()), 3);
        let b = Busy { title: "Lunch".into(), starts: day + 12 * 3600, ends: day + 13 * 3600 + 1800, ..Busy::default() };
        let mut e = Edit::of(&b);
        assert_eq!(e.times(&b, now()), Some((b.starts, b.ends, false)), "left alone");
        let mut to = |s: &str| {
            e.when = TextEdit::new(s);
            e.times(&b, now())
        };
        // What it's written as reads back as the same time.
        assert_eq!(to(&format!("{} ", spoken(&b).replace("12:00", "12:00"))), Some((b.starts, b.ends, false)));
        assert_eq!(to("tomorrow at 3pm"), Some((plus(midnight(now()), 1) + 15 * 3600, plus(midnight(now()), 1) + 16 * 3600 + 1800, false)), "it stays as long");
        assert_eq!(to("tomorrow 3pm to 4pm"), Some((plus(midnight(now()), 1) + 15 * 3600, plus(midnight(now()), 1) + 16 * 3600, false)));
        assert_eq!(to("2pm").map(|x| x.0), Some(day + 14 * 3600), "the same day");
        assert_eq!((to("whenever works"), to("")), (None, Some((b.starts, b.starts + 5400, false))));
    }
}
