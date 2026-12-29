//! The calendar: a day, a week or a month of what's on this Mac's calendars, adding to them, the
//! next meeting to join, and times that are free to offer someone.

use std::io::Write as _;
use std::process::{Command, Stdio};

use rune::{Color, Drag, El, LocalTime, Phase, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};
use serde::{Deserialize, Serialize};

use crate::app::{App, Page, now};
use crate::cal::{Asked, Busy, midnight};
use crate::pages::{button, soft};
use crate::theme::{Theme, font, icons};
use crate::ui::{BAR_H, SIDE_W, clock, month};

const DAY: i64 = 86_400;
/// How tall an hour is, and how wide the hours are written.
const HOUR: f32 = 46.0;
const SIDE: f32 = 58.0;
/// What moves and new events snap to.
const SNAP: i64 = 900;
/// How often what's next is looked at.
const LOOK: i64 = 600;
/// How long before a meeting it can be joined.
const EARLY: i64 = 900;
const WEEK: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const GRID: &str = "agenda-grid";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    Day,
    #[default]
    Week,
    Month,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub from: String,
    pub color: u32,
}

/// What the helper is asked to change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Change {
    pub what: &'static str,
    pub id: String,
    pub title: String,
    pub starts: i64,
    pub ends: i64,
    pub whole: bool,
    pub calendar: String,
    pub place: String,
    pub notes: String,
}

#[derive(Default)]
pub struct Agenda {
    pub view: View,
    /// A moment in the day, week or month shown.
    pub at: i64,
    pub all: Vec<Busy>,
    pub looking: bool,
    /// What's typed for a new event, and the time that was pressed for it.
    pub adding: Option<(TextEdit, Option<i64>)>,
    pub places: Vec<Place>,
    /// The calendar new events go to, when it isn't the usual one.
    pub into: String,
    /// The event being moved, and how far.
    pub moving: Option<(String, i64, f32, f32)>,
    pub coming: Vec<Busy>,
    pub looked: i64,
}

/// Midnight some days on, whatever the clocks do in between.
pub fn plus(day: i64, n: i64) -> i64 {
    midnight(day + n * DAY + DAY / 2)
}

fn weekday(at: i64) -> i64 {
    // 1970 began on a Thursday.
    ((at + i64::from(LocalTime::at(at * 1000).offset)).div_euclid(DAY) + 4).rem_euclid(7)
}

impl View {
    /// The first day shown, and how many.
    pub fn days(self, at: i64) -> (i64, i64) {
        let day = midnight(at);
        match self {
            Self::Day => (day, 1),
            Self::Week => (plus(day, -weekday(day)), 7),
            Self::Month => {
                let first = plus(day, 1 - i64::from(LocalTime::at(day * 1000).day));
                (plus(first, -weekday(first)), 42)
            }
        }
    }

    fn step(self, at: i64, n: i64) -> i64 {
        match self {
            Self::Day => plus(midnight(at), n),
            Self::Week => plus(midnight(at), 7 * n),
            Self::Month => {
                let first = plus(midnight(at), 1 - i64::from(LocalTime::at(at * 1000).day));
                let near = if n > 0 { plus(first, 40) } else { plus(first, -10) };
                plus(near, 1 - i64::from(LocalTime::at(near * 1000).day))
            }
        }
    }
}

/// A time of day in some words: "at 1", "1:30pm", "13:00", "noon". Seconds after midnight.
fn time_in(words: &[String]) -> Option<(i64, usize, usize)> {
    for (i, w) in words.iter().enumerate() {
        if w == "noon" {
            return Some((12 * 3600, i, 1));
        }
        let after_at = i > 0 && (words[i - 1] == "at" || words[i - 1] == "from");
        let half = ["am", "pm", "a", "p"].iter().find(|h| w.ends_with(*h) && w.trim_end_matches(*h).ends_with(|c: char| c.is_ascii_digit())).copied();
        let number = half.map_or(w.as_str(), |h| w.trim_end_matches(h));
        let next = words.get(i + 1).map(String::as_str).filter(|n| half.is_none() && matches!(*n, "am" | "pm"));
        let (h, m) = number.split_once(':').unwrap_or((number, "0"));
        let (Ok(h), Ok(m)) = (h.parse::<i64>(), m.parse::<i64>()) else { continue };
        let said = half.or(next);
        if !(after_at || said.is_some() || number.contains(':')) || h > 23 || m > 59 || (said.is_some() && !(1..=12).contains(&h)) {
            continue;
        }
        let h = match said.map(|s| s.starts_with('p')) {
            Some(true) => h % 12 + 12,
            Some(false) => h % 12,
            // "At 3" is in the afternoon.
            None if (1..7).contains(&h) && !number.starts_with('0') => h + 12,
            None => h,
        };
        return Some((h * 3600 + m * 60, i, 1 + usize::from(next.is_some())));
    }
    None
}

/// Reads what's typed for a new event: what it's called, when it starts and ends, and whether it's all day.
pub fn read(typed: &str, slot: Option<i64>, now: i64) -> Option<(String, i64, i64, bool)> {
    let plain: Vec<String> = typed.split_whitespace().map(|w| w.to_lowercase().trim_matches([',', '.', ';']).to_string()).collect();
    let shown: Vec<&str> = typed.split_whitespace().collect();
    let mut used = vec![false; shown.len()];
    // How long: "for 30 minutes", "for 2 hours", "for an hour".
    let mut long = 3600;
    for i in 0..plain.len() {
        if plain[i] == "for" && let (Some(n), Some(unit)) = (plain.get(i + 1), plain.get(i + 2)) {
            let n: Option<f64> = match n.as_str() { "a" | "an" | "one" => Some(1.0), "half" => None, n => n.parse().ok() };
            let each = if unit.starts_with("min") { 60.0 } else if unit.starts_with("hour") || unit.starts_with("hr") { 3600.0 } else { 0.0 };
            if let Some(n) = n.filter(|n| *n > 0.0 && *n * each <= 86_400.0 && each > 0.0) {
                long = (n * each) as i64;
                used[i..i + 3].fill(true);
            }
        }
    }
    let left: Vec<String> = plain.iter().zip(&used).map(|(w, u)| if *u { String::new() } else { w.clone() }).collect();
    let time = time_in(&left);
    let mut after = None;
    if let Some((from, i, n)) = time {
        used[i..i + n].fill(true);
        if i > 0 && matches!(plain[i - 1].as_str(), "at" | "from") {
            used[i - 1] = true;
        }
        // Until when: "to 3pm", "- 3pm", "until 3".
        if let Some(w) = plain.get(i + n).filter(|w| matches!(w.as_str(), "to" | "until" | "-" | "–")) {
            let _ = w;
            let mut rest = vec!["at".to_string()];
            rest.extend(plain[i + n + 1..].iter().take(2).cloned());
            if let Some((to, at, m)) = time_in(&rest).filter(|(_, at, _)| *at == 1) {
                let to = if to <= from && to + 12 * 3600 > from { to + 12 * 3600 } else { to };
                if to > from && to <= DAY {
                    after = Some(to - from);
                    used[i + n..(i + n + at + m).min(shown.len())].fill(true);
                }
            }
        }
    }
    // The day it says, and the words that said so.
    let mut day = None;
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let today = midnight(now);
    for i in 0..plain.len() {
        if used[i] || day.is_some() {
            continue;
        }
        let w = plain[i].as_str();
        let named = WEEK.iter().position(|d| w.len() >= 3 && ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"].iter().any(|f| f.starts_with(&d.to_lowercase()) && (*f == w || w.len() <= 5 && f.starts_with(w))));
        let mut n = 1;
        if w == "today" || w == "tonight" {
            day = Some(today);
        } else if w == "tomorrow" {
            day = Some(plus(today, 1));
        } else if let Some(d) = named {
            let ahead = (d as i64 - weekday(today)).rem_euclid(7);
            day = Some(plus(today, if ahead == 0 { 7 } else { ahead }));
        } else if let Some(m) = MONTHS.iter().position(|m| w.starts_with(m) && (w.len() <= 4 || ["january", "february", "march", "april", "june", "july", "august", "september", "october", "november", "december"].contains(&w)))
            && let Some(d) = plain.get(i + 1).and_then(|d| d.trim_end_matches(|c: char| c.is_alphabetic()).parse::<i64>().ok()).filter(|d| (1..=31).contains(d))
        {
            let year = i64::from(LocalTime::at(now * 1000).year);
            let at = |y: i64| midnight(crate::imap::days(y, m as i64 + 1, d) * DAY + DAY / 2 - i64::from(LocalTime::at(now * 1000).offset));
            day = Some(if at(year) < today { at(year + 1) } else { at(year) });
            n = 2;
        }
        if day.is_some() {
            used[i..i + n].fill(true);
            if i > 0 && matches!(plain[i - 1].as_str(), "on" | "this" | "next") {
                used[i - 1] = true;
            }
        }
    }
    let title = shown.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect::<Vec<_>>().join(" ").trim_matches([',', ' ', '-']).to_string();
    if title.is_empty() {
        return None;
    }
    let long = after.unwrap_or(long);
    let base = day.unwrap_or_else(|| slot.map_or(today, midnight));
    Some(match (time, slot) {
        (Some((t, ..)), _) => {
            // A time that's gone by today is tomorrow's.
            let mut at = base + t;
            if day.is_none() && slot.is_none() && at < now {
                at = plus(today, 1) + t;
            }
            (title, at, at + long, false)
        }
        (None, Some(s)) if day.is_none() => (title, s, s + long, false),
        _ => (title, base, base + DAY, true),
    })
}

/// The way into a meeting, from what an event says.
pub fn join(words: &str) -> Option<String> {
    const WAYS: [&str; 9] = ["zoom.us/j", "zoom.us/my", "meet.google.com/", "teams.microsoft.com/l/meetup", "teams.microsoft.com/meet", "teams.live.com/meet", "webex.com/", "whereby.com/", "facetime.apple.com/join"];
    words.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '(' | ')')).find_map(|w| {
        let w = &w[w.find("https://")?..];
        let place = w.strip_prefix("https://")?;
        let host = place.split('/').next()?;
        // The service has to be the site itself, not something further along the address.
        WAYS.iter().any(|way| {
            let (site, path) = way.split_once('/').unwrap_or((way, ""));
            (host == site || host.ends_with(&format!(".{site}"))) && place[host.len()..].trim_start_matches('/').starts_with(path) && place.len() > host.len() + 1
        }).then(|| w.trim_end_matches(['.', ',', ';']).to_string())
    })
}

/// Side by side, for events at the same time: which place each has, and out of how many.
pub fn lanes(all: &[(i64, i64)]) -> Vec<(usize, usize)> {
    let mut out = vec![(0, 1); all.len()];
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|i| (all[*i].0, -all[*i].1));
    let (mut run, mut ends): (Vec<usize>, Vec<i64>) = (Vec::new(), Vec::new());
    for i in order {
        let (from, to) = (all[i].0, all[i].1.max(all[i].0 + 1200));
        if ends.iter().all(|e| *e <= from) {
            for r in run.drain(..) {
                out[r].1 = ends.len();
            }
            ends.clear();
        }
        let lane = ends.iter().position(|e| *e <= from).unwrap_or(ends.len());
        if lane == ends.len() { ends.push(to) } else { ends[lane] = to }
        out[i].0 = lane;
        run.push(i);
    }
    for r in run {
        out[r].1 = ends.len();
    }
    out
}

/// Three hours that are free, on working days from tomorrow, one a day, morning and afternoon by turns.
pub fn free(all: &[Busy], now: i64) -> Vec<i64> {
    let mut out = Vec::new();
    for n in 1..=14 {
        let day = plus(midnight(now), n);
        if matches!(weekday(day), 0 | 6) {
            continue;
        }
        let hours: [i64; 7] = if out.len() % 2 == 0 { [10, 11, 9, 13, 14, 15, 16] } else { [14, 15, 13, 16, 10, 11, 9] };
        let clear = |h: &&i64| {
            let at = day + **h * 3600;
            all.iter().all(|b| b.free || b.whole || b.ends <= at || b.starts >= at + 3600)
        };
        if let Some(h) = hours.iter().find(clear) {
            out.push(day + h * 3600);
        }
        if out.len() == 3 {
            break;
        }
    }
    out
}

fn helper(args: &[String], input: Option<String>) -> Result<Vec<u8>, i32> {
    let mut c = Command::new(crate::web::helper().ok_or(-1)?);
    c.args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut c = c.spawn().map_err(|_| -1)?;
    if let (Some(said), Some(mut to)) = (input, c.stdin.take()) {
        to.write_all(said.as_bytes()).map_err(|_| -1)?;
    }
    let o = c.wait_with_output().map_err(|_| -1)?;
    if o.status.success() { Ok(o.stdout) } else { Err(o.status.code().unwrap_or(-1)) }
}

impl App {
    pub fn open_agenda(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Agenda, tx);
        self.stop_pointing();
        if self.agenda.at == 0 {
            self.agenda.at = now();
            self.agenda.view = match self.store.setting("calendar view").as_deref() { Some("day") => View::Day, Some("month") => View::Month, _ => View::Week };
            self.agenda.into = self.store.setting("calendar into").unwrap_or_default();
        }
        self.read_agenda();
        // The working day is what's looked at first.
        tx.scroll_to_instant(GRID, 0.0, 7.4 * HOUR);
    }

    pub fn read_agenda(&mut self) {
        if !self.uses_calendar() {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        let (from, n) = self.agenda.view.days(self.agenda.at);
        let to = plus(from, n);
        let names = self.agenda.places.is_empty();
        self.agenda.looking = true;
        std::thread::spawn(move || {
            let said = crate::cal::ask(from, to);
            let places: Vec<Place> = if names { helper(&["calendars".into()], None).ok().and_then(|o| serde_json::from_slice(&o).ok()).unwrap_or_default() } else { Vec::new() };
            handle.update(move |s, _| {
                s.agenda.looking = false;
                if !places.is_empty() {
                    s.agenda.places = places;
                }
                match said {
                    // Another week may have been turned to since.
                    Asked::Is(all) => if s.agenda.view.days(s.agenda.at).0 == from { s.agenda.all = once(all) },
                    Asked::Refused => {
                        s.use_calendar(false);
                        s.say("macOS didn’t let Letters see your calendar. You can allow it in System Settings, under Privacy & Security");
                    }
                    Asked::Failed => s.say("Your calendar couldn’t be read. Try again in a moment"),
                }
            });
        });
    }

    pub fn turn_agenda(&mut self, view: View, at: i64) {
        self.agenda.at = at;
        self.agenda.view = view;
        self.store.set_setting("calendar view", match view { View::Day => "day", View::Week => "week", View::Month => "month" }).ok();
        self.read_agenda();
    }

    fn change_agenda(&mut self, c: Change, done: String) {
        let Some(handle) = self.handle.clone() else { return };
        self.agenda.looking = true;
        std::thread::spawn(move || {
            let said = helper(&["change".into()], serde_json::to_string(&c).ok());
            handle.update(move |s, _| {
                s.say(&match said {
                    Ok(_) => done,
                    Err(7) => "macOS didn’t let Letters change your calendar. You can allow it in System Settings, under Privacy & Security".into(),
                    Err(10) => "Nothing can be added to that calendar. Choose another".into(),
                    Err(11) => "That event isn’t on your calendar any more".into(),
                    Err(12) => "Other people are on that event, or it repeats. Change it in Calendar, which can tell them".into(),
                    Err(_) => "Your calendar didn’t take that. Try again in a moment".into(),
                });
                s.agenda.looked = 0;
                s.read_agenda();
            });
        });
    }

    pub fn new_event(&mut self, words: &str, slot: Option<i64>, tx: &mut Tx) {
        self.agenda.adding = Some((TextEdit::new(words), slot));
        tx.focus("event", false);
    }

    pub fn add_event(&mut self) {
        let Some((e, slot)) = &self.agenda.adding else { return };
        let Some((title, starts, ends, whole)) = read(&e.text, *slot, now()) else { return self.say("Say what it is, and when. For example: Lunch with Ann Friday at 1") };
        self.agenda.adding = None;
        self.agenda.at = starts;
        let done = format!("Added {title}, {}", said(starts, ends, whole));
        let calendar = self.agenda.into.clone();
        self.change_agenda(Change { what: "add", title, starts, ends, whole, calendar, ..Change::default() }, done);
    }

    pub fn move_event(&mut self, b: &Busy, by: i64) {
        if by == 0 || !b.alone {
            return;
        }
        let (starts, ends) = (b.starts + by, b.ends + by);
        // It shows where it was put right away, and is read again once it's there.
        if let Some(x) = self.agenda.all.iter_mut().find(|x| x.id == b.id && x.starts == b.starts) {
            (x.starts, x.ends) = (starts, ends);
        }
        self.change_agenda(Change { what: "move", id: b.id.clone(), starts, ends, ..Change::default() }, format!("Moved {} to {}", b.title, said(starts, ends, b.whole)));
    }

    /// What can be done with an event.
    fn event_menu(b: &Busy, at: &str, tx: &mut Tx) {
        let mut menu = PopupMenu::new();
        let link = join(&b.words);
        if link.is_some() {
            menu = menu.item(PopupItem::new("join", "Join"));
        }
        menu = menu.item(PopupItem::new("app", "Open in Calendar"));
        if b.alone {
            menu = menu.separator().submenu("Move", PopupMenu::new()
                .item(PopupItem::new("move 3600", "An Hour Later")).item(PopupItem::new("move -3600", "An Hour Earlier"))
                .item(PopupItem::new("move 86400", "To the Next Day")).item(PopupItem::new("move 604800", "To the Next Week")))
                .submenu("Delete", PopupMenu::new().item(PopupItem::new("delete", format!("Delete {}", b.title))));
        }
        let b = b.clone();
        tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
            Some("join") => if let Some(l) = &link { tx.open_url(l).ok(); },
            Some("app") => s.show_in_calendar(&b),
            Some("delete") => s.change_agenda(Change { what: "delete", id: b.id.clone(), ..Change::default() }, format!("Deleted {}", b.title)),
            Some(m) => if let Some(by) = m.strip_prefix("move ").and_then(|n| n.parse::<i64>().ok()) {
                // A day is a day, even when the clocks change.
                let by = if by % DAY == 0 { let d = midnight(b.starts); plus(d, by / DAY) - d } else { by };
                s.move_event(&b, by);
            },
            None => {}
        });
    }

    fn show_in_calendar(&mut self, b: &Busy) {
        let id: String = b.id.bytes().map(|c| if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.') { (c as char).to_string() } else { format!("%{c:02X}") }).collect();
        if !cfg!(test) && Command::new("/usr/bin/open").arg(format!("ical://ekevent/{id}?method=show&options=more")).spawn().is_err() {
            self.say("Your calendar app didn’t open");
        }
    }

    /// Reads what's coming now and then, for the menu bar.
    pub fn look_ahead(&mut self, now: i64) {
        if !self.uses_calendar() || now - self.agenda.looked < LOOK {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        self.agenda.looked = now;
        std::thread::spawn(move || {
            if let Asked::Is(all) = crate::cal::ask(now - 4 * 3600, now + DAY) {
                handle.update(move |s, _| {
                    s.agenda.coming = all;
                    s.set_menu_bar();
                });
            }
        });
    }

    /// The meeting that's on or about to be, and the way in.
    pub fn next_meeting(&self, now: i64) -> Option<(String, String)> {
        let near = self.agenda.coming.iter().filter(|b| !b.whole && b.starts - EARLY <= now && b.ends > now);
        near.filter_map(|b| Some((b, join(&b.words)?))).min_by_key(|(b, _)| (b.starts - now).abs())
            .map(|(b, l)| (format!("Join {}, {}", b.title, clock(&LocalTime::at(b.starts * 1000))), l))
    }

    /// Puts three free times in the message being written.
    pub fn offer_times(&mut self) {
        if self.writing.is_none() {
            return;
        }
        if !self.uses_calendar() {
            return self.say("Open Calendar on the left first, and let Letters see yours");
        }
        let Some(handle) = self.handle.clone() else { return };
        let (from, id) = (now(), self.writing.as_ref().map(|w| w.draft.id));
        std::thread::spawn(move || {
            let said = crate::cal::ask(from, from + 16 * DAY);
            handle.update(move |s, _| match said {
                Asked::Is(all) if s.writing.as_ref().map(|w| w.draft.id) == id => s.put_times(&free(&all, from)),
                Asked::Is(_) => {}
                _ => s.say("Your calendar couldn’t be read. Try again in a moment"),
            });
        });
    }

    pub fn put_times(&mut self, times: &[i64]) {
        if times.is_empty() {
            return self.say("There’s no free hour in the next two weeks");
        }
        let lines: Vec<String> = times.iter().map(|at| {
            let t = LocalTime::at(at * 1000);
            format!("- {}, {} {} at {}", WEEK[weekday(*at) as usize], month(t.month), t.day, clock(&t))
        }).collect();
        if let Some(w) = &mut self.writing {
            w.body.insert(&format!("Would one of these work?\n\n{}\n", lines.join("\n")));
        }
    }
}

/// The same event on several calendars, such as a holiday, once. One that can be changed is kept over one that can't.
pub fn once(mut all: Vec<Busy>) -> Vec<Busy> {
    let mut seen = std::collections::HashSet::new();
    all.sort_by_key(|b| !b.alone);
    // Apostrophes are straight on one calendar and curly on another.
    all.retain(|b| seen.insert((b.title.trim().to_lowercase().replace('’', "'"), b.starts, b.ends)));
    all.sort_by_key(|b| (b.starts, b.ends));
    all
}

/// When an event is, as a sentence says it.
fn said(starts: i64, ends: i64, whole: bool) -> String {
    let t = LocalTime::at(starts * 1000);
    let day = format!("{}, {} {}", WEEK[weekday(starts) as usize], month(t.month), t.day);
    if whole { format!("{day}, all day") } else { format!("{day}, {} – {}", clock(&t), clock(&LocalTime::at(ends * 1000))) }
}

fn hue(b: &Busy) -> Color {
    Color::srgb(if b.color == 0 { 0x3b82f6 } else { b.color })
}

/// The events on a day, the ones that last all of it apart.
fn on(all: &[Busy], day: i64) -> (Vec<&Busy>, Vec<&Busy>) {
    let next = plus(day, 1);
    let here = all.iter().filter(|b| b.starts < next && b.ends > day);
    here.partition(|b| b.whole || b.ends - b.starts >= DAY)
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let a = &app.agenda;
    let main = col().key("main").grow(1.0).min_w(0.0).h_full().fill(t.bg);
    if !app.uses_calendar() {
        return main.child(el().w_full().h(BAR_H).window_drag()).child(col().w_full().grow(1.0).center().gap(14.0)
            .child(icon(&icons::CALENDAR, 40.0).color(t.accent))
            .child(text("Your calendar, beside your mail").font(font(17.0, 700.0)).color(t.text))
            .child(text("Letters shows the calendars this Mac has. For Google, add the account in System Settings, under Internet Accounts, and turn Calendars on.").font(crate::theme::leaded(13.5, 400.0, 20.0)).color(t.soft).wrap().max_w(420.0))
            .child(button(t, "agenda-on", "Show My Calendar", true).on_press(|s: &mut App| {
                s.use_calendar(true);
                s.read_agenda();
            })));
    }
    let (first, n) = a.view.days(a.at);
    let d = LocalTime::at(a.at * 1000);
    let name = match a.view {
        View::Day => format!("{}, {} {}", WEEK[weekday(a.at) as usize], month(d.month), d.day),
        _ => format!("{} {}", ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(d.month as usize).clamp(1, 12) - 1], d.year),
    };
    let views = [(View::Day, "agenda-day", "Day"), (View::Week, "agenda-week", "Week"), (View::Month, "agenda-month", "Month")];
    let bar = row().w_full().h(BAR_H + 8.0).px(18.0).gap(8.0).items_center().window_drag()
        .child(text(name).key("agenda-name").font(font(19.0, 700.0)).color(t.text).truncate())
        .children(a.looking.then(|| text("Looking…").font(font(12.5, 400.0)).color(t.soft)))
        .child(el().grow(1.0))
        .child(button(t, "agenda-back", "‹", false).label("Earlier").on_press(|s: &mut App| s.turn_agenda(s.agenda.view, s.agenda.view.step(s.agenda.at, -1))))
        .child(button(t, "agenda-now", "Today", false).on_press(|s: &mut App| s.turn_agenda(s.agenda.view, now())))
        .child(button(t, "agenda-next", "›", false).label("Later").on_press(|s: &mut App| s.turn_agenda(s.agenda.view, s.agenda.view.step(s.agenda.at, 1))))
        .child(el().w(6.0))
        .children(views.map(|(v, id, name)| button(t, id, name, v == a.view).on_press(move |s: &mut App| s.turn_agenda(v, s.agenda.at))))
        .child(el().w(6.0))
        .child(button(t, "event-new", "New Event", true).on_press(|s: &mut App, tx: &mut Tx| s.new_event("", None, tx)));
    let mut out = main.child(bar);
    if let Some((e, slot)) = &a.adding {
        out = out.child(adding(app, t, e, *slot));
    }
    let today = midnight(now());
    let wide = (app.space.get().0 - SIDE_W - if n == 1 || a.view == View::Week { SIDE } else { 0.0 } - 12.0).max(320.0);
    if a.view == View::Month {
        let each = wide / 7.0;
        let shown = LocalTime::at(a.at * 1000).month;
        let tall = ((app.space.get().1 - BAR_H - 36.0 - if a.adding.is_some() { 92.0 } else { 0.0 }) / 6.0).max(64.0);
        let most = (((tall - 28.0) / 19.0) as usize).clamp(1, 6);
        let heads = row().w_full().px(6.0).children(WEEK.map(|w| text(w).font(font(12.0, 600.0)).color(t.soft).w(each).px(8.0)));
        let weeks = (0..6).map(|w| row().w_full().px(6.0).h(tall).children((0..7).map(|i| {
            let day = plus(first, w * 7 + i);
            let l = LocalTime::at(day * 1000);
            let (whole, some) = on(&a.all, day);
            let mut some: Vec<&Busy> = whole.into_iter().chain(some).collect();
            some.sort_by_key(|b| (!b.whole, b.starts));
            let more = some.len().saturating_sub(most);
            let lines = some.into_iter().take(if more > 0 { most - 1 } else { most }).map(|b| {
                row().w_full().h(18.0).px(5.0).gap(5.0).items_center().radius(4.0).fill(if b.whole { hue(b).alpha(0.22) } else { hue(b).alpha(0.0) })
                    .child(el().size(6.0, 6.0).radius(3.0).fill(hue(b)))
                    .child(text(b.title.clone()).font(font(11.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            }).collect::<Vec<_>>();
            col().key(format!("month-{w}-{i}")).role("button").label(format!("{} {}", month(l.month), l.day)).focusable(true).w(each).h_full().px(3.0).pt(4.0).gap(1.0).border(hair, t.edge).hover(t.hover)
                .child(row().h(20.0).items_center().child(el().h(20.0).min_w(20.0).px(4.0).center().radius(10.0).fill(if day == today { t.accent } else { t.accent.alpha(0.0) })
                    .child(text(l.day.to_string()).font(font(12.0, 600.0)).color(if day == today { t.on_accent } else if l.month == shown { t.text } else { t.faint }))))
                .children(lines)
                .children((more > 0).then(|| text(format!("{} more", more + 1)).font(font(11.5, 500.0)).color(t.soft).px(5.0)))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.turn_agenda(View::Day, day);
                    tx.scroll_to_instant(GRID, 0.0, 7.4 * HOUR);
                })
        })));
        return out.child(heads).child(col().w_full().children(weeks));
    }
    let each = wide / n as f32;
    let days: Vec<i64> = (0..n).map(|i| plus(first, i)).collect();
    let heads = row().w_full().pl(SIDE).children(days.iter().map(|day| {
        let (l, day) = (LocalTime::at(day * 1000), *day);
        let now = day == today;
        row().key(format!("head-{day}")).role("button").label(format!("{} {}", month(l.month), l.day)).focusable(true).w(each).h(30.0).gap(6.0).center().radius(8.0).hover(t.hover)
            .child(text(WEEK[weekday(day) as usize]).font(font(12.5, 500.0)).color(if now { t.accent } else { t.soft }))
            .child(el().h(22.0).min_w(22.0).px(5.0).center().radius(11.0).fill(if now { t.accent } else { t.accent.alpha(0.0) }).child(text(l.day.to_string()).font(font(13.0, 700.0)).color(if now { t.on_accent } else { t.text })))
            .on_press(move |s: &mut App| s.turn_agenda(View::Day, day))
    }));
    let whole: Vec<Vec<&Busy>> = days.iter().map(|d| on(&a.all, *d).0).collect();
    let rows = whole.iter().map(Vec::len).max().unwrap_or(0).min(4);
    let alls = (rows > 0).then(|| row().w_full().py(4.0).child(text("All day").font(font(11.0, 500.0)).color(t.soft).w(SIDE).px(8.0)).children(whole.iter().enumerate().map(|(i, some)| {
        col().w(each).px(2.0).gap(2.0).children(some.iter().take(4).enumerate().map(|(j, b)| {
            let (key, b2) = (format!("all-{i}-{j}"), (*b).clone());
            let at = key.clone();
            row().key(key).role("button").label(b.title.clone()).focusable(true).w_full().h(20.0).px(6.0).items_center().radius(5.0).fill(hue(b).alpha(if t.dark { 0.35 } else { 0.2 })).hover(t.hover)
                .child(text(b.title.clone()).font(font(11.5, 600.0)).color(t.text).truncate().w_full())
                .on_press(move |_: &mut App, tx: &mut Tx| App::event_menu(&b2, &at, tx))
        }))
    })));
    let tall = 24.0 * HOUR;
    let hours = col().w(SIDE).h(tall).children((0..24).map(|h| el().w_full().h(HOUR).px(8.0).child(text(if h == 0 { String::new() } else { format!("{} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }) }).font(font(11.0, 500.0)).color(t.soft).offset(0.0, -7.0))));
    let columns = days.iter().enumerate().map(|(i, day)| {
        let day = *day;
        let (_, some) = on(&a.all, day);
        let spans: Vec<(i64, i64)> = some.iter().map(|b| (b.starts, b.ends)).collect();
        let lanes = lanes(&spans);
        let y = |at: i64| {
            let l = LocalTime::at(at.clamp(day, plus(day, 1) - 1) * 1000);
            (l.hour as f32 + l.minute as f32 / 60.0) * HOUR
        };
        let mut c = el().key(format!("col-{i}")).label(format!("{} {}", WEEK[weekday(day) as usize], LocalTime::at(day * 1000).day)).w(each).h(tall)
            .fill(if matches!(weekday(day), 0 | 6) { t.field.alpha(if t.dark { 0.03 } else { 0.025 }) } else { t.bg })
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| if d.phase == Phase::Up && d.dx.abs() + d.dy.abs() < 5.0 {
                let half = (d.y / HOUR * 2.0).floor().clamp(0.0, 47.0) as i64;
                s.new_event("", Some(day + half * 1800), tx);
            })
            .children((0..24).map(|h| el().pin(Some(0.0), Some(h as f32 * HOUR), None, None).size(each, hair).fill(t.edge)))
            .child(el().pin(Some(0.0), Some(0.0), None, None).size(hair, tall).fill(t.edge));
        for (j, (b, (lane, of))) in some.iter().zip(lanes).enumerate() {
            let (top, mut end) = (y(b.starts), if b.ends >= plus(day, 1) { tall } else { y(b.ends) });
            end = end.max(top + 20.0);
            let w = (each - 6.0) / of as f32;
            let pulled = a.moving.as_ref().filter(|(id, at, ..)| *id == b.id && *at == b.starts).map_or((0.0, 0.0), |(_, _, x, y)| (*x, *y));
            let key = format!("event-{i}-{j}");
            let (at, b2, c2) = (key.clone(), (*b).clone(), hue(b));
            let l = LocalTime::at(b.starts * 1000);
            c = c.child(row().key(key).role("button").label(format!("{}, {}", b.title, clock(&l))).focusable(true)
                .pin(Some(3.0 + lane as f32 * w), Some(top + 1.0), None, None).size(w - 2.0, end - top - 2.0).offset(pulled.0, pulled.1).clip_rounded(6.0).radius(6.0)
                .fill(t.bg).child(row().w_full().h_full().fill(c2.alpha(if t.dark { 0.34 } else { 0.18 }))
                    .child(el().w(3.0).h_full().fill(c2))
                    .child(col().grow(1.0).min_w(0.0).px(6.0).pt(2.0)
                        .child(text(b.title.clone()).font(font(12.0, 600.0)).color(t.text).truncate().w_full())
                        .children((end - top > 34.0).then(|| text(if b.place.is_empty() || b.place.contains("://") { clock(&l) } else { format!("{} · {}", clock(&l), b.place.lines().next().unwrap_or_default()) }).font(font(11.0, 400.0)).color(t.soft).truncate().w_full()))))
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    let far = d.dx.abs() + d.dy.abs() >= 5.0;
                    if d.phase != Phase::Up {
                        s.agenda.moving = (far && b2.alone).then(|| (b2.id.clone(), b2.starts, if n > 1 { (d.dx / each).round() * each } else { 0.0 }, (d.dy / HOUR * 4.0).round() * HOUR / 4.0));
                        return;
                    }
                    s.agenda.moving = None;
                    if !far || d.escaped {
                        if !far {
                            App::event_menu(&b2, &at, tx);
                        }
                    } else if b2.alone {
                        let days = if n > 1 { (d.dx / each).round() as i64 } else { 0 };
                        let from = midnight(b2.starts);
                        s.move_event(&b2, plus(from, days) - from + (d.dy / HOUR * 4.0).round() as i64 * SNAP);
                    } else {
                        s.say("Other people are on that event, or it repeats. Change it in Calendar, which can tell them");
                    }
                }));
        }
        if day == today {
            let at = y(now());
            c = c.child(row().pin(Some(0.0), Some(at - 4.0), None, None).w(each).h(8.0).items_center().child(el().size(8.0, 8.0).radius(4.0).fill(t.danger)).child(el().grow(1.0).h(1.5).fill(t.danger)));
        }
        c
    });
    out.child(heads).children(alls).child(el().w_full().h(hair).fill(t.edge))
        .child(col().key(GRID).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(row().w_full().pt(8.0).pb(12.0).child(hours).children(columns)).scroll_bar(kit))
}

/// The line a new event is typed on, with how it was read.
fn adding(app: &App, t: &Theme, e: &TextEdit, slot: Option<i64>) -> El {
    let read = read(&e.text, slot, now());
    let told = match &read {
        Some((title, from, to, whole)) => format!("{title}: {}", said(*from, *to, *whole)),
        None => slot.map_or("For example: Lunch with Ann Friday at 1 for 2 hours".into(), |s| format!("{}. Say what it is", said(s, s + 3600, false))),
    };
    let a = &app.agenda;
    let into = a.places.iter().find(|p| p.id == a.into).or_else(|| a.places.first());
    col().key("event-box").w_full().px(18.0).pb(10.0).gap(6.0)
        .child(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).min_w(0.0).h(34.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(e, font(14.0, 500.0)).key("event").label("New event").placeholder("What, and when", t.faint)
                .on_edit_opt(|s: &mut App| s.agenda.adding.as_mut().map(|(e, _)| e)).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().on_submit(|s: &mut App, _: &mut Tx| s.add_event())))
            .children(into.map(|p| button(t, "event-into", &p.name, false).help("The calendar it goes on").on_press(|s: &mut App, tx: &mut Tx| {
                let on = if s.agenda.into.is_empty() { s.agenda.places.first().map(|p| p.id.clone()).unwrap_or_default() } else { s.agenda.into.clone() };
                let menu = s.agenda.places.iter().fold(PopupMenu::new(), |m, p| m.item(PopupItem::new(p.id.clone(), if p.from.is_empty() { p.name.clone() } else { format!("{} ({})", p.name, p.from) }).checked(p.id == on)));
                tx.popup_menu(menu, "event-into", |s: &mut App, picked, _| if let Some(p) = picked {
                    s.agenda.into = p.into();
                    s.store.set_setting("calendar into", p).ok();
                });
            })))
            .child(button(t, "event-add", "Add", true).on_press(|s: &mut App| s.add_event()))
            .child(button(t, "event-drop", "Cancel", false).on_press(|s: &mut App| s.agenda.adding = None)))
        .child(soft(t, &told))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tuesday, December 29, 2026, at noon by this machine's clock.
    fn noon() -> i64 {
        midnight(1_798_545_600) + 12 * 3600
    }

    #[test]
    fn new_events_are_read_from_a_line() {
        let now = noon();
        let day = |n: i64| plus(midnight(now), n);
        let to = |w: i64| (w - weekday(now)).rem_euclid(7);
        let r = |s: &str| read(s, None, now).unwrap();
        assert_eq!(r("Lunch with Ann Friday at 1"), ("Lunch with Ann".into(), day(to(5)) + 13 * 3600, day(to(5)) + 14 * 3600, false));
        assert_eq!(r("Dentist tomorrow 9:30am for 30 minutes"), ("Dentist".into(), day(1) + 34_200, day(1) + 36_000, false));
        assert_eq!(r("Call at 3 pm to 5pm"), ("Call".into(), day(0) + 15 * 3600, day(0) + 17 * 3600, false));
        assert_eq!(r("Breakfast at 8am"), ("Breakfast".into(), day(1) + 8 * 3600, day(1) + 9 * 3600, false), "that hour has gone by today");
        let (title, from, _, whole) = r("Trip to Mesa on Jan 9");
        assert_eq!((title.as_str(), whole, LocalTime::at(from * 1000).day), ("Trip to Mesa", true, 9));
        assert_eq!(r("Buy 3 tiles tomorrow").0, "Buy 3 tiles", "a number is only a time when it says so");
        assert_eq!(read("Lunch", Some(day(2) + 36_000), now), Some(("Lunch".into(), day(2) + 36_000, day(2) + 39_600, false)));
        assert!(read("tomorrow at 3", None, now).is_none() && read("", None, now).is_none());
        // Words with letters of more than one byte.
        assert_eq!(r("Café à 5 tomorrow at 5").0, "Café à 5");
    }

    #[test]
    fn a_meeting_is_joined_only_at_the_services_own_sites() {
        assert_eq!(join("Notes\nhttps://us02web.zoom.us/j/8123?pwd=x.\nBye"), Some("https://us02web.zoom.us/j/8123?pwd=x".into()));
        assert_eq!(join("<https://meet.google.com/abc-defg-hij>"), Some("https://meet.google.com/abc-defg-hij".into()));
        assert!(join("https://evil.test/zoom.us/j/1").is_none() && join("https://zoom.us.evil.test/j/1").is_none() && join("Room 4").is_none());
    }

    #[test]
    fn a_holiday_on_three_calendars_shows_once() {
        let b = |title: &str, starts: i64, alone: bool| Busy { title: title.into(), starts, ends: starts + DAY, whole: true, alone, ..Busy::default() };
        let all = once(vec![b("New Year's Day", 0, false), b("New Year’s Day", 0, true), b("new year's day ", 0, false), b("New Year's Day", DAY, false), b("Trip", 0, true)]);
        assert_eq!(all.len(), 3);
        assert!(all.iter().any(|x| x.starts == 0 && x.title.starts_with("New") && x.alone));
    }

    #[test]
    fn events_at_the_same_time_sit_side_by_side() {
        let h = |a: i64, b: i64| (a * 3600, b * 3600);
        assert_eq!(lanes(&[h(9, 10), h(9, 11), h(10, 11), h(12, 13)]), [(1, 2), (0, 2), (1, 2), (0, 1)]);
        assert!(lanes(&[]).is_empty());
    }

    #[test]
    fn views_turn_by_their_own_length() {
        let now = noon();
        let (from, n) = View::Week.days(now);
        assert!((weekday(from), n) == (0, 7) && from <= now && now < plus(from, 7));
        let next = View::Month.step(now, 1);
        assert_eq!((LocalTime::at(next * 1000).month, LocalTime::at(next * 1000).day), (1, 1));
        assert_eq!(LocalTime::at(View::Month.step(now, -1) * 1000).month, 11);
        let (from, _) = View::Month.days(now);
        assert!(weekday(from) == 0 && LocalTime::at(from * 1000).month == 11);
    }

    #[test]
    fn free_times_miss_what_is_on() {
        let now = noon();
        let none = free(&[], now);
        assert_eq!(none.len(), 3);
        assert!(none.iter().all(|t| !matches!(weekday(*t), 0 | 6)) && LocalTime::at(none[0] * 1000).hour == 10 && LocalTime::at(none[1] * 1000).hour == 14);
        let b = Busy { starts: none[0], ends: none[0] + 1800, ..Busy::default() };
        assert_eq!(free(&[b.clone()], now)[0], none[0] + 3600);
        assert_eq!(free(&[Busy { free: true, ..b }], now), none);
        assert!(free(&[Busy { starts: now, ends: now + 30 * DAY, ..Busy::default() }], now).is_empty());
    }
}
