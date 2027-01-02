//! Working in the calendar by hand: what a right-click offers on an event, an hour, a day, a bill or a
//! calendar, copying and pasting events, taking a change back, keys, and finding an event by its words.

use rune::{El, Key, KeyEvent, LocalTime, PopupAnchor, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::{Kit, ScrollBar};

use crate::agenda::{Change, DAY, GRID, View, deletes, hue, join, on, plus, said};
use crate::app::{App, Page, now, plural};
use crate::cal::{Asked, Busy, midnight};
use crate::date::{ALERTS, open_maps};
use crate::diary::{Kind, Mark, Seed};
use crate::pages::soft;
use crate::spare::HELD;
use crate::theme::{Theme, font, icons};
use crate::ui::{clock, month};

/// How long an event can be made from its menu, in minutes.
const LONG: [(i64, &str); 7] = [(15, "15 Minutes"), (30, "30 Minutes"), (45, "45 Minutes"), (60, "An Hour"), (90, "An Hour and a Half"), (120, "Two Hours"), (180, "Three Hours")];
/// How far back and ahead events are looked for, in pieces the helper will read at once.
const PIECE: i64 = 90;
const PIECES: std::ops::Range<i64> = -4..4;

/// Looking for an event.
#[derive(Default)]
pub struct Seek {
    pub typed: TextEdit,
    /// What there is to look through, once it's been read.
    pub all: Option<Vec<Busy>>,
}

/// Those with every word typed in them: what's coming first, the soonest on top, then what's over.
pub fn matching<'a>(all: &'a [Busy], typed: &str, now: i64) -> Vec<&'a Busy> {
    let typed = typed.to_lowercase();
    let typed: Vec<&str> = typed.split_whitespace().collect();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<&Busy> = all.iter().filter(|b| {
        let mut low = format!("{} {} {} {}", b.title, b.place, b.notes, b.calendar).to_lowercase();
        b.people.iter().for_each(|p| low += &format!(" {} {}", p.name, p.address).to_lowercase());
        typed.iter().all(|w| low.contains(w))
    }).collect();
    out.sort_by_key(|b| (b.ends <= now, if b.ends <= now { -b.starts } else { b.starts }));
    out
}

/// An event in words, to paste or send.
pub fn told(b: &Busy) -> String {
    let mut out = format!("{}\n{}", b.title, said(b.starts, b.ends, b.whole));
    if !b.place.trim().is_empty() {
        out += &format!("\n{}", b.place.trim());
    }
    if let Some(l) = join(&b.words).filter(|l| !b.place.contains(l.as_str())) {
        out += &format!("\n{l}");
    }
    out
}

/// A day in words, a line for each event.
pub fn day_told(all: &[Busy], day: i64) -> String {
    let (whole, some) = on(all, day);
    let t = LocalTime::at(day * 1000);
    let mut out = said(day, plus(day, 1), true).trim_end_matches(", all day").to_string();
    for b in whole {
        out += &format!("\nAll day  {}", b.title);
    }
    for b in &some {
        out += &format!("\n{} – {}  {}", clock(&LocalTime::at(b.starts * 1000)), clock(&LocalTime::at(b.ends * 1000)), b.title);
    }
    if some.is_empty() && !out.contains('\n') {
        out += &format!("\nNothing on {} {}", month(t.month), t.day);
    }
    out
}

/// A copy of an event, as something to add.
fn again(b: &Busy, starts: i64, whole: bool) -> Change {
    let long = b.ends - b.starts;
    let ends = if whole { plus(starts, if b.whole { ((long + DAY / 2) / DAY).max(1) } else { 1 }) } else if b.whole { starts + 3600 } else { starts + long };
    Change { what: "add", title: b.title.clone(), starts, ends, whole, calendar: b.list.clone(), place: b.place.clone(), notes: b.notes.clone(), alert: Some(b.alert), link: b.link.clone(), ..Change::default() }
}

/// Everything about an event as it is, for changing one thing.
fn as_is(b: &Busy) -> Change {
    Change { what: "edit", id: b.id.clone(), at: Some(b.starts), title: b.title.clone(), starts: b.starts, ends: b.ends, whole: b.whole, place: b.place.clone(), notes: b.notes.clone(), ..Change::default() }
}

/// The same hour some days on, whatever the clocks do in between.
fn days_on(b: &Busy, n: i64) -> i64 {
    let day = midnight(b.starts);
    plus(day, n) + (b.starts - day)
}

impl App {
    /// A calendar new events can go on: the event's own, or else the usual one.
    fn can_take(&self, id: &str) -> String {
        if self.agenda.places.iter().any(|p| p.can && p.id == id) { id.into() } else { self.agenda.into.clone() }
    }

    pub fn copy_event(&mut self, b: &Busy, tx: &mut Tx) {
        tx.copy(&told(b));
        self.agenda.kept = Some(b.clone());
        self.say(&format!("Copied {}. Right-click a time to paste it there", b.title));
    }

    /// Adds a copy of an event at a time. Nobody is invited to the copy.
    pub fn put_copy(&mut self, b: &Busy, starts: i64, whole: bool) {
        let mut c = again(b, starts, whole);
        c.calendar = self.can_take(&b.list);
        let told = format!("Added {}, {}", b.title, said(c.starts, c.ends, whole));
        // It shows at once, and is read again once it's there.
        self.agenda.all.push(Busy { id: "new".into(), starts: c.starts, ends: c.ends, whole, alone: false, every: String::new(), people: Vec::new(), ..b.clone() });
        self.change_agenda(c, told);
    }

    /// Pastes onto the day or the hour picked: the one in the panel, or the day shown.
    fn paste_event(&mut self, at: Option<(i64, bool)>) {
        let Some(b) = self.agenda.kept.clone() else { return self.say("Copy an event first") };
        let (starts, whole) = at.unwrap_or_else(|| {
            let day = midnight(self.agenda.at);
            (if b.whole { day } else { day + (b.starts - midnight(b.starts)) }, b.whole)
        });
        self.put_copy(&b, starts, whole);
    }

    /// Takes back the last change to the calendar that can be.
    pub fn undo_event(&mut self) -> bool {
        let Some((c, told)) = self.agenda.back.take() else { return false };
        self.notice = None;
        self.change_agenda(c, told);
        true
    }

    fn alter(&mut self, c: Change, done: String) {
        // One of several is changed by itself.
        self.change_agenda(c, done);
    }

    /// What can be done with an event.
    pub fn event_menu(&mut self, b: &Busy, at: impl Into<PopupAnchor>, tx: &mut Tx) {
        let b = b.clone();
        let item = |id: &str, name: &str| PopupItem::new(id.to_string(), name.to_string());
        if b.id.is_empty() {
            let menu = PopupMenu::new().item(item("add", "Add It")).item(item("drop", "Don’t Add It"));
            return tx.popup_menu(menu, at, |s: &mut App, picked, tx| match picked {
                Some("add") => s.save_event(false, tx),
                Some(_) => { s.leave_event(); }
                None => {}
            });
        }
        if let Some(n) = b.id.strip_prefix(HELD).and_then(|n| n.parse::<usize>().ok()) {
            let menu = PopupMenu::new().item(item("pick", "They Picked This")).item(item("drop", "Let Go of Them All"));
            return tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
                Some("pick") => s.settle(n, Some(b.starts), tx),
                Some(_) => s.settle(n, None, tx),
                None => {}
            });
        }
        // One just added has no name of its own until the calendar's been read again.
        if b.id == "new" {
            return;
        }
        let link = join(&b.words);
        let mut menu = PopupMenu::new();
        if link.is_some() {
            menu = menu.item(item("join", "Join")).item(item("copy-join", "Copy Link to Join")).separator();
        }
        menu = menu.item(item("open", "Open"));
        if b.alone {
            menu = menu.item(item("edit", "Edit…"));
        }
        menu = menu.separator().item(item("copy", "Copy")).submenu("Duplicate", PopupMenu::new()
            .item(item("twin 1", "To the Next Day")).item(item("twin 7", "To the Next Week")).item(item("twin free", "To the Next Free Time")).item(item("twin 0", "At the Same Time")));
        if b.alone {
            menu = menu.separator();
            let mut moves = PopupMenu::new();
            if !b.whole {
                moves = moves.item(item("move 3600", "An Hour Later")).item(item("move -3600", "An Hour Earlier")).item(item("move free", "To the Next Free Time")).separator();
            }
            menu = menu.submenu("Move", moves.item(item("day 1", "To the Next Day")).item(item("day -1", "To the Day Before")).item(item("day 7", "To the Next Week")));
            if !b.whole {
                menu = menu.submenu("Make It", LONG.iter().fold(PopupMenu::new(), |m, (n, name)| m.item(item(&format!("long {n}"), name).checked((b.ends - b.starts) == n * 60))));
            }
            menu = menu.submenu("Remind Me", ALERTS.iter().fold(PopupMenu::new(), |m, (n, name)| m.item(item(&format!("alert {n}"), name).checked(*n == b.alert || (*n < 0 && b.alert < 0)))));
            let places: Vec<_> = self.agenda.places.iter().filter(|p| p.can).collect();
            if places.len() > 1 {
                menu = menu.submenu("Calendar", places.iter().fold(PopupMenu::new(), |m, p| m.item(item(&format!("into {}", p.id), &if p.from.is_empty() { p.name.clone() } else { format!("{} ({})", p.name, p.from) }).checked(p.id == b.list))));
            }
        }
        menu = menu.separator();
        let others: Vec<String> = b.people.iter().filter(|p| !p.me && !p.address.is_empty() && p.said != "no").map(|p| p.address.clone()).collect();
        if !others.is_empty() {
            menu = menu.item(item("write", "Write to Everyone on It"));
            let says = crate::chat::sayings(&b, link.as_deref());
            let apps = self.chats().into_iter().fold(PopupMenu::new(), |m, c| m.submenu(c.name(), says.iter().fold(PopupMenu::new(), |m, (id, name, _)| m.item(item(&format!("chat {}-{id}", c as usize), name))).separator().item(item(&format!("chat {}-open", c as usize), "Only Open the Chat"))));
            menu = menu.submenu("Chat With Them", apps);
        }
        menu = menu.item(item("mail", "Email the Details")).item(item("find", "Find Mail About This"));
        if !b.place.trim().is_empty() && !b.place.contains("://") {
            menu = menu.item(item("map", "Open in Maps"));
        }
        menu = menu.item(item("app", "Open in Calendar"));
        if !b.list.is_empty() && self.agenda.places.len() > 1 {
            menu = menu.separator().item(item("only", &format!("Show Only {}", b.calendar))).item(item("hide", &format!("Hide {}", b.calendar)));
        }
        if b.alone {
            menu = menu.separator().submenu("Delete", deletes(&b));
        }
        let at: PopupAnchor = at.into();
        let chat_at = at.clone();
        self.popup("menu-event", menu, at, tx, move |s: &mut App, picked, tx| {
            let Some(picked) = picked else { return };
            let (what, n) = picked.split_once(' ').unwrap_or((picked, ""));
            let many: i64 = n.parse().unwrap_or_default();
            match what {
                "join" => if let Some(l) = &link { tx.open_url(l).ok(); },
                "copy-join" => if let Some(l) = &link {
                    tx.copy(l);
                    s.say("Copied the link");
                },
                "open" => s.look_at_event(&b),
                "edit" => {
                    s.look_at_event(&b);
                    s.edit_event(tx);
                }
                "copy" => s.copy_event(&b, tx),
                "twin" => match if n == "free" { s.free_after(&b) } else { Some(days_on(&b, many)) } {
                    Some(at) => s.put_copy(&b, at, b.whole),
                    None => s.say("Nothing’s free in the next month"),
                },
                "move" if n == "free" => match s.free_after(&b) {
                    Some(at) => s.move_event(&b, at - b.starts),
                    None => s.say("Nothing’s free in the next month"),
                },
                "move" => s.move_event(&b, many),
                "day" => s.move_event(&b, days_on(&b, many) - b.starts),
                "long" => s.stretch_event(&b, b.starts + many * 60 - b.ends),
                "alert" => s.alter(Change { alert: Some(many), ..as_is(&b) }, if many < 0 { format!("No reminder for {}", b.title) } else { format!("{} reminds you now", b.title) }),
                "into" if n != b.list => {
                    let name = s.agenda.places.iter().find(|p| p.id == n).map(|p| p.name.clone()).unwrap_or_default();
                    s.alter(Change { calendar: n.into(), ..as_is(&b) }, format!("{} is on {name} now", b.title));
                }
                "chat" => if let Some((app, id)) = n.split_once('-').and_then(|(i, id)| Some((*crate::chat::Chat::ALL.get(i.parse::<usize>().ok()?)?, id))) {
                    let words = crate::chat::sayings(&b, link.as_deref()).into_iter().find(|(i, ..)| *i == id).map(|(.., w)| w).unwrap_or_default();
                    let to = s.others_on(&b);
                    s.chat_or_ask(app, to, words, chat_at, tx);
                },
                "write" => s.write_about(&others.join(", "), &format!("About {}", b.title), "", tx),
                "mail" => s.write_about("", &b.title, &told(&b), tx),
                "find" => {
                    s.choose(None, tx);
                    s.turn_to(Page::Read, tx);
                    s.search = TextEdit::new(crate::look::quoted(&b.title));
                    s.search_everywhere();
                }
                "map" => open_maps(&b.place),
                "app" => s.show_in_calendar(&b),
                "only" => s.only_calendar(&b.list),
                "hide" => s.hide_calendar(&b.list),
                "delete" => s.delete_event(&b, n == "later"),
                _ => {}
            }
        });
    }

    /// The next time an event would fit, after where it is.
    fn free_after(&self, b: &Busy) -> Option<i64> {
        if b.whole {
            return Some(days_on(b, 1));
        }
        let all: Vec<Busy> = self.agenda.coming.iter().chain(&self.agenda.every).cloned().collect();
        crate::diary::next_free(&all, b.ends.max(now()), b.ends - b.starts)
    }

    fn write_about(&mut self, to: &str, subject: &str, body: &str, tx: &mut Tx) {
        self.write_new(tx);
        if let Some(w) = &mut self.writing {
            (w.to, w.subject) = (TextEdit::new(to), TextEdit::new(subject));
            if !body.is_empty() {
                w.body = TextEdit::new(format!("{body}\n"));
            }
        }
    }

    /// What can be done with an empty hour, or with a day when `whole`.
    pub fn time_menu(&mut self, at: i64, whole: bool, anchor: impl Into<PopupAnchor>, tx: &mut Tx) {
        let day = midnight(at);
        let item = |id: &str, name: &str| PopupItem::new(id.to_string(), name.to_string());
        let hour = clock(&LocalTime::at(at * 1000));
        let mut menu = PopupMenu::new();
        if !whole {
            menu = menu.item(item("new", &format!("New Event at {hour}")));
        }
        menu = menu.item(item("all", "New All-Day Event"));
        let kept = self.kept_events();
        if !kept.is_empty() {
            menu = menu.submenu("New From a Template", kept.iter().enumerate().fold(PopupMenu::new(), |m, (i, k)| m.item(item(&format!("use {i}"), &k.title))));
        }
        if let Some(b) = &self.agenda.kept {
            menu = menu.item(item("paste", &format!("Paste {} Here", b.title)));
        }
        if !whole {
            menu = menu.item(item("block", "Keep This Hour Free"));
        }
        menu = menu.separator().item(item("find", "Find Time for Something…"));
        if self.agenda.view != View::Day {
            menu = menu.item(item("day", "Show This Day"));
        }
        menu = menu.item(item("copy", "Copy This Day as Text")).item(item("mail", "Email This Day"));
        if self.agenda.view == View::Week {
            menu = menu.separator().item(item("ends", if self.agenda.short { "Show Weekends" } else { "Hide Weekends" }));
        }
        tx.popup_menu(menu, anchor, move |s: &mut App, picked, tx| {
            let Some(picked) = picked else { return };
            match picked {
                "new" => s.draft_event(at, at + 3600, false, tx),
                "all" => s.draft_event(day, plus(day, 1), true, tx),
                "paste" => {
                    // On a day, it keeps its own hour.
                    let to = s.agenda.kept.as_ref().filter(|b| whole && !b.whole).map_or((if whole { day } else { at }, whole), |b| (day + (b.starts - midnight(b.starts)), false));
                    s.paste_event(Some(to));
                }
                "block" => s.add_to_calendar("Busy", at, at + 3600, "", String::new(), |_| {}),
                "find" => s.find_time(tx),
                "day" => {
                    s.turn_agenda(View::Day, day);
                    tx.scroll_to_instant(GRID, 0.0, s.grid_at(7.4));
                }
                "copy" => {
                    tx.copy(&day_told(&s.agenda.all, day));
                    s.say("Copied that day");
                }
                "mail" => {
                    let body = day_told(&s.agenda.all, day);
                    let subject = body.lines().next().unwrap_or_default().to_string();
                    s.write_about("", &subject, &body, tx);
                }
                "ends" => s.hide_weekends(!s.agenda.short),
                other => if let Some(n) = other.strip_prefix("use ").and_then(|n| n.parse().ok()) {
                    s.draft_event(if whole { day } else { at }, if whole { plus(day, 1) } else { at + 3600 }, whole, tx);
                    s.use_event(n);
                },
            }
        });
    }

    pub fn hide_weekends(&mut self, on: bool) {
        self.agenda.short = on;
        self.store.set_setting("calendar weekends", if on { "hidden" } else { "" }).ok();
    }

    /// What can be done with a bill, a delivery, a follow-up or a reminder.
    pub fn mark_menu(&mut self, m: &Mark, at: impl Into<PopupAnchor>, tx: &mut Tx) {
        let m = m.clone();
        let item = |id: &str, name: &str| PopupItem::new(id.to_string(), name.to_string());
        let mut menu = PopupMenu::new();
        if m.kind == Kind::Todo {
            menu = menu.item(item("check", if m.done { "Not Done After All" } else { "Mark as Done" }));
        } else if m.mail.is_some() {
            menu = menu.item(item("open", "Open the Message"));
        } else {
            menu = menu.item(item("today", "Show on Today"));
        }
        menu = menu.item(item("event", "Make It an Event…")).item(item("copy", "Copy"));
        menu = menu.separator().item(item("hide", &format!("Hide {}", m.kind.name())));
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
            Some("check") => s.check_todo(&m.todo),
            Some("open") => if let Some(id) = m.mail { s.open_task(id, tx) },
            Some("today") => s.command("today", tx),
            Some("event") => {
                let day = midnight(m.at);
                let link = m.mail.map(|id| format!("letters://message/{id}")).unwrap_or_default();
                s.plan(Seed { title: m.title.clone(), link, ..Seed::default() }, Some(if m.at == day { (day, true) } else { (m.at, false) }), tx);
            }
            Some("copy") => {
                tx.copy(&format!("{}, {}", m.title, said(midnight(m.at), plus(midnight(m.at), 1), true).trim_end_matches(", all day")));
                s.say("Copied");
            }
            Some(_) => s.flip_marks(m.kind),
            None => {}
        });
    }

    /// Shows one calendar and hides the rest, or brings them all back when it's the only one already.
    pub fn only_calendar(&mut self, id: &str) {
        let others: Vec<String> = self.agenda.places.iter().filter(|p| p.id != id).map(|p| p.id.clone()).collect();
        self.set_hidden(others);
    }

    pub fn set_hidden(&mut self, all: Vec<String>) {
        self.store.set_setting("calendars hidden", &serde_json::to_string(&all).unwrap_or_default()).ok();
        self.agenda.hidden = all;
        self.agenda.looked = 0;
        self.sift_agenda();
    }

    /// What can be done with a calendar in the list of them.
    pub fn calendar_menu(&mut self, id: &str, at: impl Into<PopupAnchor>, tx: &mut Tx) {
        let Some(p) = self.agenda.places.iter().find(|p| p.id == id).cloned() else { return };
        let usual = self.agenda.places.iter().find(|x| x.can && x.id == self.agenda.into).or(self.agenda.places.iter().find(|x| x.can)).is_some_and(|x| x.id == p.id);
        let item = |id: &str, name: &str| PopupItem::new(id.to_string(), name.to_string());
        let mut menu = PopupMenu::new().item(item("only", &format!("Show Only {}", p.name))).item(item("all", "Show All Calendars").enabled(!self.agenda.hidden.is_empty()))
            .item(item("flip", if self.agenda.hidden.contains(&p.id) { "Show It" } else { "Hide It" }));
        if p.can {
            menu = menu.separator().item(item("into", "New Events Go Here").checked(usual));
        }
        tx.popup_menu(menu, at, move |s: &mut App, picked, _| match picked {
            Some("only") => s.only_calendar(&p.id),
            Some("all") => s.set_hidden(Vec::new()),
            Some("flip") => s.hide_calendar(&p.id),
            Some(_) => {
                s.agenda.into = p.id.clone();
                s.store.set_setting("calendar into", &p.id).ok();
                s.say(&format!("New events go on {}", p.name));
            }
            None => {}
        });
    }

    /// Keys on the calendar. Those that would move mail do nothing here.
    pub fn agenda_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.uses_calendar() {
            return false;
        }
        let open = self.agenda.open.clone().filter(|b| !b.id.is_empty() && !b.id.starts_with(HELD) && b.id != "new");
        let turn = |s: &mut Self, n| s.turn_agenda(s.agenda.view, s.agenda.view.step(s.agenda.at, n));
        match &e.key {
            Key::Left => turn(self, -1),
            Key::Right => turn(self, 1),
            Key::Command(c) if *c == 'c' => match open {
                Some(b) => self.copy_event(&b, tx),
                None => return false,
            },
            Key::Command(c) if *c == 'v' && self.agenda.kept.is_some() => self.paste_event(None),
            Key::Command(c) if *c == 'z' => self.undo(tx),
            Key::Backspace | Key::Delete => if let Some(b) = open {
                if !b.alone {
                    self.say("Other people are on that event. Change it in Calendar, which can tell them");
                } else if b.every.is_empty() {
                    self.delete_event(&b, false);
                } else {
                    tx.popup_menu(deletes(&b), "date-delete", move |s: &mut App, picked, _| if let Some(p) = picked { s.delete_event(&b, p == "delete later") });
                }
            },
            Key::Text(t) => match t.as_str() {
                "t" => {
                    self.turn_agenda(self.agenda.view, now());
                    self.to_now(tx);
                }
                "d" => self.turn_agenda(View::Day, self.agenda.at),
                "w" => self.turn_agenda(View::Week, self.agenda.at),
                "m" => self.turn_agenda(View::Month, self.agenda.at),
                "l" => self.turn_agenda(View::List, self.agenda.at),
                "n" => self.new_event("", None, tx),
                "f" => self.find_time(tx),
                "e" => if open.is_some_and(|b| b.alone) { self.edit_event(tx) },
                "/" => self.seek_event(tx),
                "z" => self.undo(tx),
                "u" | "#" | "!" | "D" | "U" | "r" | "a" | "s" | "o" | "h" | "." | "b" | "i" | "q" | "v" | "y" | "x" | "j" | "k" | "g" => {}
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    // Finding an event

    pub fn seek_event(&mut self, tx: &mut Tx) {
        if self.page != Page::Agenda {
            self.open_agenda(tx);
        }
        if !self.uses_calendar() {
            return;
        }
        self.leave_event();
        self.leave_event();
        (self.agenda.adding, self.agenda.finding) = (None, None);
        self.agenda.seek = Some(Seek { typed: TextEdit::default(), all: cfg!(any(test, debug_assertions)).then(|| self.agenda.all.clone()) });
        tx.focus("seek-event", false);
        let Some(handle) = self.handle.clone() else { return };
        let today = midnight(now());
        std::thread::spawn(move || {
            let mut all: Vec<Busy> = Vec::new();
            for i in PIECES {
                if let Asked::Is(some) = crate::cal::ask(plus(today, i * PIECE), plus(today, (i + 1) * PIECE)) {
                    all.extend(some);
                }
            }
            handle.update(move |s, _| {
                let all = crate::agenda::once(s.unhidden(all));
                if let Some(k) = &mut s.agenda.seek {
                    k.all = Some(all);
                }
            });
        });
    }

    fn go_to_event(&mut self, b: &Busy, tx: &mut Tx) {
        let view = if self.agenda.view == View::Month || self.agenda.view == View::List { View::Week } else { self.agenda.view };
        self.agenda.seek = None;
        self.turn_agenda(view, b.starts);
        self.look_at_event(b);
        if !b.whole {
            let t = LocalTime::at(b.starts * 1000);
            tx.scroll_to_instant(GRID, 0.0, self.grid_at(t.hour as f32 - 2.0));
        }
    }
}

/// The panel that finds an event.
pub fn seeker(t: &Theme, kit: &Kit, k: &Seek) -> El {
    let typed = k.typed.text.trim().to_string();
    let mut body = col().w_full().gap(6.0)
        .child(row().w_full().h(40.0).items_center()
            .child(text("Find an event").role("heading").font(font(18.0, 700.0)).color(t.text).grow(1.0))
            .child(crate::ui::icon_button(t, "seek-close", "Close (Esc)", &icons::CLOSE).on_press(|s: &mut App| s.agenda.seek = None)))
        .child(row().w_full().h(36.0).px(12.0).radius(8.0).fill(t.field).items_center().child(text_input(&k.typed, font(14.0, 400.0)).key("seek-event").label("Words in an event").placeholder("A name, a place or a person", t.faint)
            .on_edit_opt(|s: &mut App| s.agenda.seek.as_mut().map(|k| &mut k.typed)).single_line().align_y(rune::Align::Center).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full()
            .on_submit(|s: &mut App, tx: &mut Tx| {
                let first = s.agenda.seek.as_ref().and_then(|k| matching(k.all.as_deref()?, &k.typed.text, now()).first().map(|b| (*b).clone()));
                if let Some(b) = first { s.go_to_event(&b, tx) }
            })));
    body = match &k.all {
        None => body.child(soft(t, "Reading a year back and a year ahead…")),
        Some(_) if typed.is_empty() => body.child(soft(t, "Looks a year back and a year ahead, in names, places, notes and who’s on them.")),
        Some(all) => {
            let found = matching(all, &typed, now());
            if found.is_empty() { body.child(soft(t, "Nothing has those words.")) } else {
                let mut past = false;
                for (i, b) in found.iter().take(40).enumerate() {
                    if b.ends <= now() && !past {
                        past = true;
                        body = body.child(text("Over").font(font(12.5, 600.0)).color(t.soft).mt(8.0));
                    }
                    let b2 = (*b).clone();
                    body = body.child(row().key(format!("seek-{i}")).role("button").focusable(true).label(format!("{}, {}", b.title, said(b.starts, b.ends, b.whole))).w_full().px(10.0).py(8.0).gap(10.0).items_center().radius(8.0).fill(t.field).hover(t.hover)
                        .child(el().w(3.0).h(30.0).radius(2.0).fill(hue(b)))
                        .child(col().grow(1.0).min_w(0.0).gap(1.0)
                            .child(text(b.title.clone()).font(font(13.0, 600.0)).color(t.text).truncate().w_full())
                            .child(text(said(b.starts, b.ends, b.whole)).font(font(12.0, 400.0)).color(t.soft).truncate().w_full()))
                        .on_press(move |s: &mut App, tx: &mut Tx| s.go_to_event(&b2, tx)));
                }
                body.children((found.len() > 40).then(|| soft(t, &format!("And {} more. Type another word.", plural(found.len() - 40, "event")))))
            }
        }
    };
    col().key("seek-panel").fill(t.bg)
        .on_key_preview(|s: &mut App, e: &KeyEvent, tx: &mut Tx| e.key == Key::Escape && s.agenda.seek.take().is_some() && { tx.blur(); true })
        .child(col().key("seek-in").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body.px(20.0).pt(6.0).pb(40.0)).scroll_bar(kit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(title: &str, starts: i64, ends: i64) -> Busy {
        Busy { title: title.into(), starts, ends, alone: true, alert: -1, ..Busy::default() }
    }

    #[test]
    fn events_are_found_by_any_words_with_what_is_coming_first() {
        let mut all = vec![b("Lunch with Ann", 100, 200), b("Lunch with Ben", 900, 1000), b("Dentist", 700, 800), b("Lunch", 600, 650)];
        all[2].place = "Lunch St".into();
        let names = |t: &str| matching(&all, t, 500).iter().map(|b| b.title.clone()).collect::<Vec<_>>();
        assert_eq!(names("lunch"), ["Lunch", "Dentist", "Lunch with Ben", "Lunch with Ann"]);
        assert_eq!(names("ann LUNCH"), ["Lunch with Ann"]);
        assert!(names(" ").is_empty() && names("lunch zoo").is_empty());
    }

    #[test]
    fn a_copy_lasts_as_long_and_a_day_says_what_is_on() {
        let day = midnight(now());
        let e = b("Call", day + 9 * 3600, day + 10 * 3600 + 1800);
        let to = plus(day, 3) + 14 * 3600;
        let c = again(&e, to, false);
        assert_eq!((c.what, c.starts, c.ends, c.id.as_str()), ("add", to, to + 5400, ""));
        // An hour pasted on the row at the top takes the day, and a day pasted on an hour takes the hour.
        assert_eq!(again(&e, day, true).ends, plus(day, 1));
        let trip = Busy { whole: true, ..b("Trip", day, plus(day, 3)) };
        assert_eq!((again(&trip, plus(day, 7), true).ends, again(&trip, to, false).ends), (plus(day, 10), to + 3600));
        let said = day_told(&[e, trip], day);
        assert_eq!(said.lines().skip(1).collect::<Vec<_>>(), ["All day  Trip", "9:00 AM – 10:30 AM  Call"]);
        assert!(day_told(&[], day).contains("Nothing on"));
    }
}
