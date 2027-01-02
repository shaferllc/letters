//! The calendar: a day, a week or a month of what's on this Mac's calendars, adding to them, the
//! next meeting to join, and times that are free to offer someone.

use std::io::Write as _;
use std::process::{Command, Stdio};

use rune::{Color, Drag, El, LocalTime, Phase, PointerPress, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};
use serde::{Deserialize, Serialize};

use crate::app::{App, Page, now};
use crate::cal::{Asked, Busy, midnight};
use crate::pages::{button, soft};
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{BAR_H, clock, month};

pub const DAY: i64 = 86_400;
/// How tall an hour is, and how wide the hours are written.
const HOUR: f32 = 46.0;
const SIDE: f32 = 58.0;
/// The hours that show even with nothing on. The rest fold away.
const MORNING: i64 = 6;
const EVENING: i64 = 22;
/// What moves and new events snap to.
const SNAP: i64 = 900;
/// How often what's next is looked at.
const LOOK: i64 = 600;
/// How long before a meeting it can be joined.
const EARLY: i64 = 900;
const WEEK: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// How wide the week is beside a message, and the narrowest window it fits in.
const STRIP: f32 = 226.0;
pub const ROOM: f32 = 1140.0;
pub const GRID: &str = "agenda-grid";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    Day,
    #[default]
    Week,
    Month,
    /// What's coming, one after another.
    List,
}

impl View {
    pub const EACH: [(Self, &str, &str); 4] = [(Self::Day, "agenda-day", "Day"), (Self::Week, "agenda-week", "Week"), (Self::Month, "agenda-month", "Month"), (Self::List, "agenda-list", "List")];

    fn word(self) -> &'static str {
        match self { Self::Day => "day", Self::Week => "week", Self::Month => "month", Self::List => "list" }
    }

    fn of(word: &str) -> Self {
        Self::EACH.into_iter().map(|(v, ..)| v).find(|v| v.word() == word).unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub from: String,
    pub color: u32,
    /// Whether it can be added to.
    pub can: bool,
}

/// What the helper is asked to change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
    /// When it starts now, which says which one of several is meant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// Whether every one after it changes too.
    pub later: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alert: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub every: Option<String>,
    /// Where it came from, such as a message.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub link: String,
}

impl Default for Change {
    fn default() -> Self {
        Self { what: "", id: String::new(), title: String::new(), starts: 0, ends: 0, whole: false, calendar: String::new(), place: String::new(), notes: String::new(), at: None, later: false, alert: None, every: None, link: String::new() }
    }
}

#[derive(Default)]
pub struct Agenda {
    /// An event that was copied, and the change that takes the last one back with what it says.
    pub kept: Option<Busy>,
    pub back: Option<(Change, String)>,
    /// Whether the hours before morning and late at night show with nothing in them.
    pub night: bool,
    /// Whether a week is shown without its weekend.
    pub short: bool,
    pub seek: Option<crate::slate::Seek>,
    /// Everything read, with what's on calendars that are hidden.
    pub every: Vec<Busy>,
    pub hidden: Vec<String>,
    /// The event in the panel, and what's being changed about it.
    pub open: Option<Busy>,
    pub edit: Option<crate::date::Edit>,
    /// An event whose end is being dragged, and how far.
    pub pulling: Option<(String, i64, f32)>,
    /// A time being drawn on a day for a new event: the day, where from and to.
    pub drawing: Option<(i64, f32, f32)>,
    /// For a new event: how often, and how long before it says so.
    pub repeat: String,
    pub alert: i64,
    /// What was asked for last, so an answer about another month is told apart.
    pub asked: (i64, i64),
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
    /// What to read before the event in the panel.
    pub prep: crate::diary::Prep,
    pub todo: Vec<crate::diary::Todo>,
    pub finding: Option<crate::spare::Finding>,
    pub drive: Option<crate::spare::Drive>,
    /// Where someone leaves from, while it's typed.
    pub home: Option<TextEdit>,
    /// Whether mail is being held over the calendar in the sidebar.
    pub held: bool,
}

/// Midnight some days on, whatever the clocks do in between.
pub fn plus(day: i64, n: i64) -> i64 {
    midnight(day + n * DAY + DAY / 2)
}

pub fn weekday(at: i64) -> i64 {
    // 1970 began on a Thursday.
    ((at + i64::from(LocalTime::at(at * 1000).offset)).div_euclid(DAY) + 4).rem_euclid(7)
}

/// How many days into the week a day is, whichever day it begins on.
fn into_week(at: i64) -> i64 {
    (weekday(at) - i64::from(crate::ui::is_monday_first())).rem_euclid(7)
}

impl View {
    /// The first day shown, and how many.
    pub fn days(self, at: i64) -> (i64, i64) {
        let day = midnight(at);
        match self {
            Self::Day => (day, 1),
            Self::Week => (plus(day, -into_week(day)), 7),
            Self::Month => {
                let first = plus(day, 1 - i64::from(LocalTime::at(day * 1000).day));
                (plus(first, -into_week(first)), 42)
            }
            Self::List => (day, 28),
        }
    }

    pub fn step(self, at: i64, n: i64) -> i64 {
        match self {
            Self::Day => plus(midnight(at), n),
            Self::Week => plus(midnight(at), 7 * n),
            Self::Month => {
                let first = plus(midnight(at), 1 - i64::from(LocalTime::at(at * 1000).day));
                let near = if n > 0 { plus(first, 40) } else { plus(first, -10) };
                plus(near, 1 - i64::from(LocalTime::at(near * 1000).day))
            }
            Self::List => plus(midnight(at), 28 * n),
        }
    }
}

/// A time of day in some words: "at 1", "1:30pm", "13:00", "noon". Seconds after midnight.
pub fn time_in(words: &[String]) -> Option<(i64, usize, usize)> {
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

/// The first thing a message says that has a time to it, from now on.
pub fn time_said(body: &str, now: i64) -> Option<i64> {
    // A day and a time said outright come before "Friday at 3".
    if let Some((at, _)) = crate::visit::when(&crate::claude::own_words(body), true, now) {
        return Some(at);
    }
    crate::claude::own_words(body).split(['.', '!', '?', '\n', ';']).filter(|s| s.chars().count() < 300)
        .filter_map(|s| read(&format!("x {s}"), None, now)).find(|(_, at, _, whole)| !whole && *at > now).map(|(_, at, ..)| at)
}

/// An invitation others' calendars can read.
pub fn invitation(uid: &str, title: &str, starts: i64, ends: i64, whole: bool, from: (&str, &str), guests: &[String], now: i64) -> String {
    let utc = |at: i64| { let t = LocalTime::at_offset(at * 1000, 0); format!("{:04}{:02}{:02}T{:02}{:02}{:02}Z", t.year, t.month, t.day, t.hour, t.minute, t.second) };
    let date = |at: i64| { let t = LocalTime::at(at * 1000); format!("{:04}{:02}{:02}", t.year, t.month, t.day) };
    let plain = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
    let safe = |s: &str| plain(s).replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;");
    let mut lines = vec!["BEGIN:VCALENDAR".to_string(), "PRODID:-//Letters//EN".into(), "VERSION:2.0".into(), "METHOD:REQUEST".into(), "BEGIN:VEVENT".into(), format!("UID:{uid}"), format!("DTSTAMP:{}", utc(now))];
    if whole {
        lines.extend([format!("DTSTART;VALUE=DATE:{}", date(starts)), format!("DTEND;VALUE=DATE:{}", date(ends))]);
    } else {
        lines.extend([format!("DTSTART:{}", utc(starts)), format!("DTEND:{}", utc(ends))]);
    }
    lines.push(format!("SUMMARY:{}", safe(title)));
    lines.push(format!("ORGANIZER;CN=\"{}\":mailto:{}", plain(from.0).replace('"', ""), plain(from.1)));
    lines.extend(guests.iter().map(|g| format!("ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{}", plain(g))));
    lines.extend(["SEQUENCE:0".into(), "STATUS:CONFIRMED".into(), "END:VEVENT".into(), "END:VCALENDAR".into()]);
    lines.iter().map(|l| crate::event::fold(l) + "\r\n").collect()
}

/// The way into a meeting, from what an event says.
pub fn join(words: &str) -> Option<String> {
    const WAYS: [&str; 15] = ["zoom.us/j", "zoom.us/my", "meet.google.com/", "teams.microsoft.com/l/meetup", "teams.microsoft.com/meet", "teams.live.com/meet", "webex.com/", "whereby.com/", "facetime.apple.com/join",
        "app.slack.com/huddle/", "call.whatsapp.com/", "signal.link/call", "t.me/call/", "discord.gg/", "meet.jit.si/"];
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

pub fn helper(args: &[String], input: Option<String>) -> Result<Vec<u8>, i32> {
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
            self.agenda.view = View::of(&self.store.setting("calendar view").unwrap_or_default());
            self.agenda.hidden = self.hidden_calendars();
            self.agenda.into = self.store.setting("calendar into").unwrap_or_default();
            self.agenda.night = self.store.setting("calendar night").as_deref() == Some("shown");
            self.agenda.short = self.store.setting("calendar weekends").as_deref() == Some("hidden");
        }
        self.read_agenda();
        self.to_now(tx);
    }

    /// Scrolls to what's on about now, or to the working day when another is showing.
    pub fn to_now(&self, tx: &mut Tx) {
        let (first, n) = self.agenda.view.days(self.agenda.at);
        let now = now();
        let t = LocalTime::at(now * 1000);
        let at = if (first..plus(first, n)).contains(&now) { (t.hour as f32 + t.minute as f32 / 60.0 - 2.0).clamp(0.0, 14.0) } else { 7.4 };
        tx.scroll_to_instant(GRID, 0.0, self.grid_at(at));
    }

    /// How far down the days an hour is, past the night that's folded away.
    pub fn grid_at(&self, hour: f32) -> f32 {
        ((hour - if self.agenda.night { 0.0 } else { MORNING as f32 }) * HOUR).max(0.0)
    }

    pub fn read_agenda(&mut self) {
        if !self.uses_calendar() {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        // The month is read with it, for the small one.
        let ((a, n), (b, m)) = (self.agenda.view.days(self.agenda.at), View::Month.days(self.agenda.at));
        let (from, to) = (a.min(b), plus(a, n).max(plus(b, m)));
        self.agenda.asked = (from, to);
        self.read_todos(from, to);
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
                    Asked::Is(all) => if s.agenda.asked == (from, to) {
                        s.agenda.every = all;
                        s.sift_agenda();
                    },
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
        self.store.set_setting("calendar view", view.word()).ok();
        self.read_agenda();
    }

    pub fn change_agenda(&mut self, c: Change, done: String) {
        self.change_agenda_back(c, done, None);
    }

    /// Changes something, and offers the change that takes it back.
    fn change_agenda_back(&mut self, c: Change, done: String, back: Option<(Change, String)>) {
        self.agenda.back = None;
        let told = done.clone();
        self.change_agenda_then(c, done, move |s| if back.is_some() {
            s.agenda.back = back;
            s.say_with(&told, crate::app::Undo::Event);
        });
    }

    /// Adds something, and does what follows once the calendar has it.
    pub fn add_to_calendar(&mut self, title: &str, starts: i64, ends: i64, place: &str, notes: String, then: impl FnOnce(&mut Self) + Send + 'static) {
        let c = Change { what: "add", title: title.into(), starts, ends, place: place.into(), notes, calendar: self.store.setting("calendar into").unwrap_or_default(), ..Change::default() };
        self.change_agenda_then(c, format!("Added {title}, {}", said(starts, ends, false)), then);
    }

    fn change_agenda_then(&mut self, c: Change, done: String, then: impl FnOnce(&mut Self) + Send + 'static) {
        let Some(handle) = self.handle.clone() else {
            // Only tests and pictures have no window to come back to.
            return then(self);
        };
        self.agenda.looking = true;
        std::thread::spawn(move || {
            let said = helper(&["change".into()], serde_json::to_string(&c).ok());
            handle.update(move |s, _| {
                let fine = said.is_ok();
                let told = match said {
                    Ok(_) => done,
                    Err(7) => "macOS didn’t let Letters change your calendar. You can allow it in System Settings, under Privacy & Security".into(),
                    Err(10) => "Nothing can be added to that calendar. Choose another".into(),
                    Err(11) => "That event isn’t on your calendar any more".into(),
                    Err(12) => "Other people are on that event. Change it in Calendar, which can tell them".into(),
                    Err(_) => "Your calendar didn’t take that. Try again in a moment".into(),
                };
                s.say(&told);
                if fine {
                    then(s);
                }
                s.agenda.looked = 0;
                s.read_agenda();
            });
        });
    }

    pub fn new_event(&mut self, words: &str, slot: Option<i64>, tx: &mut Tx) {
        self.agenda.adding = Some((TextEdit::new(words), slot));
        (self.agenda.repeat, self.agenda.alert) = (String::new(), -1);
        tx.focus("event", false);
    }

    /// What's typed for a new event, as it's read.
    pub fn typed_event(&self) -> Option<(String, i64, i64, bool)> {
        let (e, slot) = self.agenda.adding.as_ref()?;
        let (title, from, to, whole) = read(&e.text, *slot, now())?;
        Some((title, from, to, whole))
    }

    /// Starts an event from the open conversation: its subject, the time it names, and who's on it.
    pub fn event_from_mail(&mut self, tx: &mut Tx) {
        let Some(l) = self.letters.last() else { return };
        let (account, me) = (l.mail.account.clone(), |a: &str| self.is_mine(&l.mail.account, a));
        let mut guests: Vec<String> = Vec::new();
        // The newest message may be yours, so everyone in the conversation counts.
        for a in self.letters.iter().rev().flat_map(|l| std::iter::once(&l.mail.address).chain(&l.extra.to).chain(&l.extra.cc)).map(|a| a.to_lowercase()) {
            if crate::provider::is_address(&a) && !me(&a) && !guests.contains(&a) && !crate::tabs::is_machine(&a) {
                guests.push(a);
            }
        }
        let subject = crate::diary::bare(if l.mail.subject.trim().is_empty() { &l.mail.name } else { &l.mail.subject }).to_string();
        let slot = self.letters.iter().rev().find_map(|l| time_said(&l.body, now()));
        let notes = format!("From mail with {}: {}", guests.iter().take(12).cloned().collect::<Vec<_>>().join(", "), l.mail.subject);
        let link = format!("letters://message/{}", l.mail.id);
        self.plan(crate::diary::Seed { title: subject, notes, link, account, guests, place: String::new() }, slot.map(|a| (a, false)), tx);
    }

    /// Leaves an invitation to an event in a message, for them to look over and send.
    pub fn write_invitation(&mut self, account: &str, guests: &[String], title: &str, starts: i64, ends: i64, whole: bool, tx: &mut Tx) {
        let uid = format!("{:x}-{starts}@letters", crate::provider::id(account, &format!("{title} {}", now())));
        let file = std::env::temp_dir().join(format!("letters-invite-{}", std::process::id())).join("invite.ics");
        let ics = invitation(&uid, title, starts, ends, whole, (&self.my_name(account), account), guests, now());
        let made = file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&file, ics).is_ok();
        self.write_new(tx);
        self.write_from(account);
        if let Some(w) = &mut self.writing {
            w.to = TextEdit::new(guests.join(", "));
            w.subject = TextEdit::new(format!("Invitation: {title}"));
            w.body = TextEdit::new(format!("{title}\n{}\n", said(starts, ends, whole)));
        }
        if made {
            self.attach_files(&[file.clone()]);
        }
        file.parent().map(std::fs::remove_dir_all);
        self.say("Here’s the invitation. It goes when you press Send");
    }

    /// Puts a reminder in Apple's Reminders, which has it on every device.
    pub fn remind(&mut self, thread: i64, due: i64) {
        let Some(m) = self.store.threads(&[thread]).unwrap_or_default().into_iter().next() else { return };
        let subject = self.called.get(&thread).cloned().unwrap_or_else(|| if m.subject.is_empty() { m.name.clone() } else { m.subject.clone() });
        let Some(handle) = self.handle.clone() else { return };
        let c = Change { what: "remind", title: subject, starts: due, notes: format!("From {} <{}>, in Letters", m.name, m.address), ..Change::default() };
        std::thread::spawn(move || {
            let done = helper(&["remind".into()], serde_json::to_string(&c).ok());
            handle.update(move |s, _| s.say(&match done {
                Ok(_) => format!("Added to Reminders for {}", crate::ui::moment(due)),
                Err(7) => "macOS didn’t let Letters add to Reminders. You can allow it in System Settings, under Privacy & Security".into(),
                Err(_) => "Reminders didn’t take that. Try again in a moment".into(),
            }));
        });
    }

    pub fn add_event(&mut self) {
        if self.agenda.adding.is_none() {
            return;
        }
        let Some((title, starts, ends, whole)) = self.typed_event() else { return self.say("Say what it is, and when. For example: Lunch with Ann Friday at 1") };
        self.agenda.adding = None;
        self.agenda.at = starts;
        let done = format!("Added {title}, {}", said(starts, ends, whole));
        let calendar = self.agenda.into.clone();
        self.change_agenda(Change { what: "add", title: title.clone(), starts, ends, whole, calendar, alert: Some(self.agenda.alert), every: Some(self.agenda.repeat.clone()), ..Change::default() }, done);
    }

    pub fn move_event(&mut self, b: &Busy, by: i64) {
        if by == 0 || !b.alone {
            return;
        }
        if b.id.is_empty() {
            return self.redraft(b.starts + by, b.ends + by);
        }
        let (starts, ends) = (b.starts + by, b.ends + by);
        // It shows where it was put right away, and is read again once it's there.
        if let Some(x) = self.agenda.all.iter_mut().find(|x| x.id == b.id && x.starts == b.starts) {
            (x.starts, x.ends) = (starts, ends);
        }
        self.change_agenda_back(Change { what: "move", id: b.id.clone(), at: Some(b.starts), starts, ends, ..Change::default() }, format!("Moved {}{} to {}", b.title, if b.every.is_empty() { "" } else { ", only this one," }, said(starts, ends, b.whole)), put_back(b, starts));
    }

    /// Makes an event longer or shorter.
    pub fn stretch_event(&mut self, b: &Busy, by: i64) {
        let ends = (b.ends + by).max(b.starts + SNAP);
        if ends == b.ends || !b.alone {
            return;
        }
        if b.id.is_empty() {
            return self.redraft(b.starts, ends);
        }
        if let Some(x) = self.agenda.all.iter_mut().find(|x| x.id == b.id && x.starts == b.starts) {
            x.ends = ends;
        }
        self.change_agenda_back(Change { what: "move", id: b.id.clone(), at: Some(b.starts), starts: b.starts, ends, ..Change::default() }, format!("{} is {} now", b.title, said(b.starts, ends, false)), put_back(b, b.starts));
    }

    pub fn delete_event(&mut self, b: &Busy, later: bool) {
        (self.agenda.open, self.agenda.edit) = (None, None);
        // It's off the days at once, and read again once it's gone.
        self.agenda.all.retain(|x| !(x.id == b.id && (x.starts == b.starts || later && x.starts > b.starts)));
        // Only one can be put back: a rhythm of someone's own isn't known here.
        let again = Change { what: "add", title: b.title.clone(), starts: b.starts, ends: b.ends, whole: b.whole, calendar: b.list.clone(), place: b.place.clone(), notes: b.notes.clone(), alert: Some(b.alert), link: b.link.clone(), ..Change::default() };
        let back = (!later).then(|| (again, format!("{} is back", b.title)));
        self.change_agenda_back(Change { what: "delete", id: b.id.clone(), at: Some(b.starts), later, ..Change::default() }, format!("Deleted {}{}", b.title, if later { " and every one after it" } else { "" }), back);
    }

    pub fn show_in_calendar(&mut self, b: &Busy) {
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
            if let Asked::Is(all) = crate::cal::ask(midnight(now), plus(midnight(now), 7)) {
                handle.update(move |s, _| {
                    s.agenda.coming = once(s.unhidden(all));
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

    /// Opens the way into the meeting that's on, or about to be.
    pub fn join_next(&mut self, tx: &mut Tx) {
        match self.next_meeting(now()) {
            Some((said, link)) => {
                tx.open_url(&link).ok();
                self.done(&said);
            }
            None if !self.uses_calendar() => self.say("Open Calendar on the left first, and let Letters see yours"),
            None => self.say("No meeting with a link is on or about to start"),
        }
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
                Asked::Is(all) if s.writing.as_ref().map(|w| w.draft.id) == id => {
                    // What was offered to someone else isn’t free.
                    let all: Vec<Busy> = all.into_iter().chain(s.held_hours()).collect();
                    s.put_times(&free(&all, from));
                },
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
        self.hold(times);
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

/// The change that puts an event back where it was. One of several that was moved is an event of its own
/// from then on, under a name only the calendar knows, so that isn't offered.
fn put_back(b: &Busy, now_at: i64) -> Option<(Change, String)> {
    b.every.is_empty().then(|| (Change { what: "move", id: b.id.clone(), at: Some(now_at), starts: b.starts, ends: b.ends, ..Change::default() }, format!("{} is back where it was", b.title)))
}

/// Ways to delete an event, which is asked about first.
pub fn deletes(b: &Busy) -> PopupMenu {
    if b.every.is_empty() { PopupMenu::new().item(PopupItem::new("delete", format!("Delete {}", b.title))) } else {
        PopupMenu::new().item(PopupItem::new("delete", "Delete Only This One")).item(PopupItem::new("delete later", "Delete This and All Later Ones"))
    }
}

/// When an event is, as a sentence says it.
pub fn said(starts: i64, ends: i64, whole: bool) -> String {
    let t = LocalTime::at(starts * 1000);
    let year = if t.year == LocalTime::at(now() * 1000).year { String::new() } else { format!(", {}", t.year) };
    let day = format!("{}, {} {}{year}", WEEK[weekday(starts) as usize], month(t.month), t.day);
    if whole { format!("{day}, all day") } else { format!("{day}, {} – {}", clock(&t), clock(&LocalTime::at(ends * 1000))) }
}

pub fn hue(b: &Busy) -> Color {
    Color::srgb(if b.color == 0 { 0x3b82f6 } else { b.color })
}

/// The events on a day, the ones that last all of it apart.
pub fn on(all: &[Busy], day: i64) -> (Vec<&Busy>, Vec<&Busy>) {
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
            .child(text("Letters shows the calendars this Mac has. For Google, add the account in System Settings, under Internet Accounts, and turn Calendars on.").font(leaded(13.5, 400.0, 20.0)).color(t.soft).wrap().align(rune::Align::Center).max_w(420.0))
            .child(button(t, "agenda-on", "Show My Calendar", true).on_press(|s: &mut App| {
                s.use_calendar(true);
                s.read_agenda();
            })));
    }
    let d = LocalTime::at(a.at * 1000);
    let name = match a.view {
        View::Day => format!("{}, {} {}", WEEK[weekday(a.at) as usize], month(d.month), d.day),
        _ => format!("{} {}", ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(d.month as usize).clamp(1, 12) - 1], d.year),
    };
    let bar = row().w_full().h(BAR_H + 8.0).px(18.0).gap(8.0).items_center().window_drag()
        .child(text(name).key("agenda-name").font(font(19.0, 700.0)).color(t.text).truncate())
        .children(a.looking.then(|| text("Looking…").font(font(12.5, 400.0)).color(t.soft)))
        .child(el().grow(1.0))
        .child(crate::pages::choices(t, View::EACH.map(|(v, id, name)| crate::pages::choice(t, id.into(), "radio", name.into(), name, v == a.view).on_press(move |s: &mut App| s.turn_agenda(v, s.agenda.at))).into()))
        .child(el().w(6.0))
        .child(button(t, "agenda-back", "‹", false).label("Earlier").on_press(|s: &mut App| s.turn_agenda(s.agenda.view, s.agenda.view.step(s.agenda.at, -1))))
        .child(button(t, "agenda-now", "Today", false).on_press(|s: &mut App, tx: &mut Tx| {
            s.turn_agenda(s.agenda.view, now());
            s.to_now(tx);
        }))
        .child(button(t, "agenda-next", "›", false).label("Later").on_press(|s: &mut App| s.turn_agenda(s.agenda.view, s.agenda.view.step(s.agenda.at, 1))))
        .child(crate::ui::icon_button(t, "event-seek", "Find an Event (/)", &icons::SEARCH).on_press(|s: &mut App, tx: &mut Tx| s.seek_event(tx)))
        .children((app.space.get().0 >= 940.0).then(|| button(t, "find-time", "Find Time", false).on_press(crate::ui::command("find-time"))))
        .child(button(t, "event-new", "New Event", true).on_press(|s: &mut App, tx: &mut Tx| s.new_event("", None, tx)));
    let mut out = main.child(bar);
    if let Some((e, slot)) = &a.adding {
        out = out.child(adding(app, t, e, *slot));
    }
    // Beside the days: one event, or the small month and the calendars. There isn't room for both.
    let space = app.space.get().0;
    let panel = a.open.as_ref().map(|b| crate::date::panel(app, t, kit, hair, b)).or_else(|| a.finding.as_ref().map(|f| crate::spare::finder(app, t, kit, f))).or_else(|| a.seek.as_ref().map(|k| crate::slate::seeker(t, kit, k)));
    if space < crate::date::SLIM && let Some(p) = panel {
        return out.child(p.w_full().grow(1.0).min_h(0.0));
    }
    let side = if panel.is_some() { crate::date::PANEL } else if space >= crate::date::RAIL_FITS { crate::date::RAIL } else { 0.0 };
    let side_el = panel.map(|p| p.w(side)).or_else(|| (side > 0.0).then(|| crate::date::rail(app, t, kit).w(side)));
    let days = days_shown(app, t, kit, hair, side);
    out.child(row().w_full().grow(1.0).min_h(0.0).child(days).children(side_el.map(|e| row().h_full().child(el().w(hair).h_full().fill(t.edge)).child(e.h_full()))))
}

/// The first hour to show and the one after the last, so nothing that's on is folded away.
pub fn hours(all: &[Busy], days: &[i64], now: i64) -> (i64, i64) {
    let (mut from, mut to) = (MORNING, EVENING);
    for day in days {
        let end = plus(*day, 1);
        let hour = |at: i64| i64::from(LocalTime::at(at * 1000).hour);
        for b in on(all, *day).1 {
            from = from.min(if b.starts < *day { 0 } else { hour(b.starts) });
            to = to.max(if b.ends >= end { 24 } else { hour((b.ends - 1).max(b.starts.max(*day))) + 1 });
        }
        if (*day..end).contains(&now) {
            (from, to) = (from.min(hour(now)), to.max(hour(now) + 1));
        }
    }
    (from, to)
}

/// The days themselves, in the room beside what's `side` wide.
fn days_shown(app: &App, t: &Theme, kit: &Kit, hair: f32, side: f32) -> El {
    let a = &app.agenda;
    let out = col().grow(1.0).min_w(0.0).h_full();
    // One being made is there too, where it will be.
    let extra: Vec<Busy> = app.held_hours().into_iter().chain(app.drafted()).collect();
    let all: std::borrow::Cow<[Busy]> = if extra.is_empty() { a.all.as_slice().into() } else { a.all.iter().cloned().chain(extra).collect::<Vec<_>>().into() };
    if a.view == View::List {
        return out.child(crate::date::list(app, t, kit, hair));
    }
    let (first, n) = a.view.days(a.at);
    let marks = crate::diary::by_day(app.marks(first, plus(first, n)));
    let today = midnight(now());
    let wide = (app.space.get().0 - crate::shape::side_w(app) - side - if n == 1 || a.view == View::Week { SIDE } else { 0.0 } - 12.0).max(260.0);
    if a.view == View::Month {
        let each = wide / 7.0;
        let shown = LocalTime::at(a.at * 1000).month;
        let tall = ((app.space.get().1 - BAR_H - 36.0 - if a.adding.is_some() { 92.0 } else { 0.0 }) / 6.0).max(64.0);
        let most = (((tall - 28.0) / 19.0) as usize).clamp(1, 6);
        let heads = row().w_full().px(6.0).children((0..7).map(|i| text(WEEK[(i + usize::from(crate::ui::is_monday_first())) % 7]).font(font(12.0, 600.0)).color(t.soft).w(each).px(8.0)));
        let weeks = (0..6).map(|w| row().w_full().px(6.0).h(tall).children((0..7).map(|i| {
            let day = plus(first, w * 7 + i);
            let l = LocalTime::at(day * 1000);
            let (whole, some) = on(&all, day);
            let mut some: Vec<&Busy> = whole.into_iter().chain(some).collect();
            some.sort_by_key(|b| (!b.whole, b.starts));
            let marks = marks.get(&day).map_or(&[][..], Vec::as_slice);
            let more = (some.len() + marks.len()).saturating_sub(most);
            let room = if more > 0 { most - 1 } else { most };
            let small: Vec<El> = marks.iter().take(room.saturating_sub(some.len())).enumerate().map(|(j, m)| crate::diary::chip(t, m, format!("mark-{w}-{i}-{j}")).h(18.0)).collect();
            let lines = some.into_iter().take(room).enumerate().map(|(j, b)| {
                let (b2, b3) = (b.clone(), b.clone());
                row().key(format!("month-{w}-{i}-{j}")).role("button").label(b.title.clone()).focusable(true).hover(t.hover).on_press(move |s: &mut App| s.look_at_event(&b2)).on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.event_menu(&b3, at, tx)).w_full().h(18.0).px(5.0).gap(5.0).items_center().radius(4.0).fill(if b.whole { hue(b).alpha(0.22) } else { hue(b).alpha(0.0) })
                    .child(el().size(6.0, 6.0).radius(3.0).fill(hue(b)))
                    .child(text(b.title.clone()).font(font(11.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            }).collect::<Vec<_>>();
            col().key(format!("month-{w}-{i}")).role("button").label(format!("New event on {} {}, {}", WEEK[weekday(day) as usize], l.day, month(l.month))).focusable(true).w(each).h_full().px(3.0).pt(4.0).gap(1.0).border(hair, t.edge).hover(t.hover)
                .child(row().h(20.0).items_center().child(el().key(format!("month-{w}-{i}-day")).role("button").label(format!("Show {} {}", month(l.month), l.day)).help("Show this day").focusable(true).h(20.0).min_w(20.0).px(4.0).center().radius(10.0).fill(if day == today { t.accent } else { t.accent.alpha(0.0) })
                    .child(text(l.day.to_string()).font(font(12.0, 600.0)).color(if day == today { t.on_accent } else if l.month == shown { t.text } else { t.faint }))
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.turn_agenda(View::Day, day);
                        tx.scroll_to_instant(GRID, 0.0, s.grid_at(7.4));
                    })))
                .children(lines).children(small)
                .on_payload_drop_as(move |s: &mut App, d: &crate::diary::Dragged, _, tx: &mut Tx| s.plan_mail(d.0, Some((day, true)), tx))
                .children((more > 0).then(|| text(format!("{} more", more + 1)).font(font(11.5, 500.0)).color(t.soft).px(5.0)))
                .on_press(move |s: &mut App, tx: &mut Tx| s.draft_event(day, plus(day, 1), true, tx))
                .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.time_menu(day, true, at, tx))
        })));
        return out.child(heads).child(col().w_full().children(weeks));
    }
    let days: Vec<i64> = (0..n).map(|i| plus(first, i)).filter(|d| !(a.short && a.view == View::Week && matches!(weekday(*d), 0 | 6))).collect();
    let n = days.len() as i64;
    let each = wide / n as f32;
    let heads = row().w_full().pl(SIDE).children(days.iter().map(|day| {
        let (l, day) = (LocalTime::at(day * 1000), *day);
        let now = day == today;
        row().key(format!("head-{day}")).role("button").label(format!("{} {}", month(l.month), l.day)).focusable(true).w(each).h(30.0).gap(6.0).center().radius(8.0).hover(t.hover)
            .child(text(WEEK[weekday(day) as usize]).font(font(12.5, 500.0)).color(if now { t.accent } else { t.soft }))
            .child(el().h(22.0).min_w(22.0).px(5.0).center().radius(11.0).fill(if now { t.accent } else { t.accent.alpha(0.0) }).child(text(l.day.to_string()).font(font(13.0, 700.0)).color(if now { t.on_accent } else { t.text })))
            .on_press(move |s: &mut App| s.turn_agenda(View::Day, day))
            .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.time_menu(day, true, at, tx))
    }));
    let whole: Vec<Vec<&Busy>> = days.iter().map(|d| on(&all, *d).0).collect();
    let alls = Some(row().w_full().py(4.0).child(text("All day").font(font(11.0, 500.0)).color(t.soft).w(SIDE).px(8.0)).children(whole.iter().enumerate().map(|(i, some)| {
        let day = days[i];
        col().key(format!("all-{i}")).role("button").label(format!("New event all day {} {}", month(LocalTime::at(day * 1000).month), LocalTime::at(day * 1000).day)).focusable(true).radius(5.0).hover(t.hover)
            .on_press(move |s: &mut App, tx: &mut Tx| s.draft_event(day, plus(day, 1), true, tx))
            .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.time_menu(day, true, at, tx))
            .w(each).min_h(22.0).px(2.0).gap(2.0).children(some.iter().take(4).enumerate().map(|(j, b)| {
            let (key, b2, b3) = (format!("all-{i}-{j}"), (*b).clone(), (*b).clone());
            row().key(key).role("button").label(b.title.clone()).focusable(true).w_full().h(20.0).px(6.0).items_center().radius(5.0).fill(hue(b).alpha(if t.dark { 0.35 } else { 0.2 })).hover(t.hover)
                .child(text(b.title.clone()).font(font(11.5, 600.0)).color(t.text).truncate().w_full())
                .on_press(move |s: &mut App| s.look_at_event(&b2))
                .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.event_menu(&b3, at, tx))
        }))
        .children(marks.get(&day).into_iter().flatten().take(4).enumerate().map(|(j, m)| crate::diary::chip(t, m, format!("mark-{i}-{j}"))))
        .on_payload_drop_as(move |s: &mut App, d: &crate::diary::Dragged, _, tx: &mut Tx| s.plan_mail(d.0, Some((day, true)), tx))
    })));
    let folds = hours(&all, &days, now());
    let (from_h, to_h) = if a.night { (0, 24) } else { folds };
    // Where the first hour shown would be if the night weren't folded away.
    let up = from_h as f32;
    let tall = (to_h - from_h) as f32 * HOUR;
    let hours = col().w(SIDE).h(tall).children((from_h..to_h).map(|h| el().w_full().h(HOUR).px(8.0).child(text(if h == from_h { String::new() } else { crate::ui::hour(h) }).font(font(11.0, 500.0)).color(t.soft).offset(0.0, -7.0))));
    let columns = days.iter().enumerate().map(|(i, day)| {
        let day = *day;
        let (_, some) = on(&all, day);
        let spans: Vec<(i64, i64)> = some.iter().map(|b| (b.starts, b.ends)).collect();
        let lanes = lanes(&spans);
        let y = |at: i64| {
            let l = LocalTime::at(at.clamp(day, plus(day, 1) - 1) * 1000);
            (l.hour as f32 + l.minute as f32 / 60.0 - up) * HOUR
        };
        let mut c = el().key(format!("col-{i}")).label(format!("{} {}", WEEK[weekday(day) as usize], LocalTime::at(day * 1000).day)).w(each).h(tall)
            .fill(if matches!(weekday(day), 0 | 6) { t.field.alpha(if t.dark { 0.03 } else { 0.025 }) } else { t.bg })
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                // Drawn from where it was pressed to where it is, a quarter of an hour at a time.
                let snap = |y: f32| (y / HOUR * 4.0).round().clamp(0.0, tall / HOUR * 4.0) * HOUR / 4.0;
                let (from, to) = (snap(d.y - d.dy), snap(d.y));
                if d.phase != Phase::Up {
                    s.agenda.drawing = (d.dy.abs() >= 8.0).then_some((day, from.min(to), from.max(to)));
                    return;
                }
                s.agenda.drawing = None;
                if d.escaped {
                    return;
                }
                if d.dx.abs() + d.dy.abs() < 5.0 {
                    let half = ((d.y / HOUR + up) * 2.0).floor().clamp(0.0, 47.0) as i64;
                    s.draft_event(day + half * 1800, day + half * 1800 + 3600, false, tx);
                } else if (to - from).abs() >= HOUR / 4.0 {
                    let at = |y: f32| day + ((y / HOUR + up) * 3600.0).round() as i64;
                    s.draft_event(at(from.min(to)), at(from.max(to)), false, tx);
                }
            })
            .on_secondary_press_local(move |s: &mut App, p: rune::PointerEvent, tx: &mut Tx| {
                let half = ((p.y / HOUR + up) * 2.0).floor().clamp(0.0, 47.0) as i64;
                s.time_menu(day + half * 1800, false, p.window(), tx);
            })
            // Mail held over a day shows where it would go.
            .on_payload_drop_as(move |s: &mut App, d: &crate::diary::Dragged, p: rune::PointerEvent, tx: &mut Tx| {
                s.agenda.drawing = None;
                s.plan_mail(d.0, Some((day + ((p.y / HOUR + up) * 2.0).floor().clamp(0.0, 47.0) as i64 * 1800, false)), tx);
            })
            .on_payload_hover(move |s: &mut App, h: &rune::PayloadHover, _: &mut Tx| {
                s.agenda.drawing = h.point().filter(|_| h.over()).map(|p| {
                    let top = (p.y / HOUR * 2.0).floor().clamp(0.0, tall / HOUR * 2.0 - 2.0) * HOUR / 2.0;
                    (day, top, top + HOUR)
                });
            })
            .child(el().pin(Some(0.0), Some(0.0), None, None).size(hair, tall).fill(t.edge));
        // The ones after go over the ones before, so each name has the most room there is.
        let over = |j: usize| some.iter().zip(&spans).enumerate().any(|(k, (b, _))| k != j && b.starts < some[j].ends && some[j].starts < b.ends && (b.starts - some[j].starts).abs() < 1800);
        for (j, (b, (lane, of))) in some.iter().zip(&lanes).enumerate() {
            let (lane, of) = (*lane, *of);
            let (top, mut end) = (y(b.starts), if b.ends >= plus(day, 1) { tall } else { y(b.ends) });
            end = end.max(top + 20.0);
            if let Some((_, _, by)) = a.pulling.as_ref().filter(|(id, at, _)| *id == b.id && *at == b.starts) {
                end = (end + by).max(top + HOUR / 4.0);
            }
            let picked = a.open.as_ref().is_some_and(|o| o.id == b.id && o.starts == b.starts);
            let w = (each - 6.0) / of as f32;
            let broad = if lane + 1 < of && !over(j) { (w * 1.7).min(each - 6.0 - lane as f32 * w) } else { w };
            let high = end - top - 2.0;
            let (tells, lines) = (high > 32.0, ((high - if high > 32.0 { 18.0 } else { 2.0 }) / 15.0).floor().clamp(1.0, 3.0) as usize);
            let pulled = a.moving.as_ref().filter(|(id, at, ..)| *id == b.id && *at == b.starts).map_or((0.0, 0.0), |(_, _, x, y)| (*x, *y));
            let key = format!("event-{i}-{j}");
            let (b2, b3, b4, c2) = ((*b).clone(), (*b).clone(), (*b).clone(), hue(b));
            let pull = format!("{key}-end");
            let l = LocalTime::at(b.starts * 1000);
            c = c.child(row().key(key).role("button").label(format!("{}, {}", b.title, clock(&l))).focusable(true)
                .pin(Some(3.0 + lane as f32 * w), Some(top + 1.0), None, None).size(broad - 2.0, high).offset(pulled.0, pulled.1).clip_rounded(6.0).radius(6.0)
                .fill(t.bg).border(if of > 1 { 1.0 } else { 0.0 }, t.bg).paint_order(lane as i16).child(row().w_full().h_full().fill(c2.alpha(if picked { 0.5 } else if t.dark { 0.34 } else { 0.18 }))
                    .child(el().w(3.0).h_full().fill(c2))
                    .child(col().grow(1.0).min_w(0.0).px(if broad < 60.0 { 4.0 } else { 6.0 }).pt(2.0)
                        .child(text(b.title.clone()).font(leaded(if broad < 60.0 { 11.0 } else { 12.0 }, 600.0, 15.0)).color(t.text).wrap().max_lines(lines).w_full())
                        .children(tells.then(|| text(if b.place.is_empty() || b.place.contains("://") { clock(&l) } else { format!("{} · {}", clock(&l), b.place.lines().next().unwrap_or_default()) }).font(font(11.0, 400.0)).color(t.soft).truncate().w_full()))))
                .on_secondary_press(move |s: &mut App, at: PointerPress, tx: &mut Tx| s.event_menu(&b3, at, tx))
                .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| {
                    let far = d.dx.abs() + d.dy.abs() >= 5.0;
                    if d.phase != Phase::Up {
                        s.agenda.moving = (far && b2.alone).then(|| (b2.id.clone(), b2.starts, if n > 1 { (d.dx / each).round() * each } else { 0.0 }, (d.dy / HOUR * 4.0).round() * HOUR / 4.0));
                        return;
                    }
                    s.agenda.moving = None;
                    if !far || d.escaped {
                        if !far {
                            s.look_at_event(&b2);
                        }
                    } else if b2.alone {
                        let days = if n > 1 { (d.dx / each).round() as i64 } else { 0 };
                        let from = midnight(b2.starts);
                        s.move_event(&b2, plus(from, days) - from + (d.dy / HOUR * 4.0).round() as i64 * SNAP);
                    } else {
                        s.say("Other people are on that event. Change it in Calendar, which can tell them");
                    }
                })
                .children((b.alone && end - top > 26.0).then(|| el().key(pull).pin(Some(0.0), None, Some(0.0), Some(0.0)).h(7.0).cursor(rune::Cursor::ResizeRow).on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| {
                    let by = (d.dy / HOUR * 4.0).round();
                    if d.phase != Phase::Up {
                        s.agenda.pulling = Some((b4.id.clone(), b4.starts, by * HOUR / 4.0));
                        return;
                    }
                    s.agenda.pulling = None;
                    if !d.escaped {
                        s.stretch_event(&b4, by as i64 * SNAP);
                    }
                }))));
        }
        if let Some((_, from, to)) = a.drawing.filter(|(d, ..)| *d == day) {
            c = c.child(el().pin(Some(3.0), Some(from), None, None).size(each - 6.0, (to - from).max(4.0)).radius(6.0).fill(t.accent.alpha(0.22)).border(1.0, t.accent));
        }
        if day == today {
            let at = y(now());
            c = c.child(row().pin(Some(0.0), Some(at - 4.0), None, None).w(each).h(8.0).items_center().child(el().size(8.0, 8.0).radius(4.0).fill(t.danger)).child(el().grow(1.0).h(1.5).fill(t.danger)));
        }
        c
    });
    out.child(heads).children(alls).child(el().w_full().h(hair).fill(t.edge))
        .child(col().key(GRID).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).children(band(t, "night-before", from_h > 0 || a.night && folds.0 > 0, a.night, 0, if a.night { folds.0 } else { from_h }))
            .child(row().w_full().pt(8.0).pb(8.0).child(hours).children(columns)
            .children((0..=to_h - from_h).map(|h| el().pin(Some(SIDE), Some(8.0 + h as f32 * HOUR), None, None).size(wide, hair).fill(t.edge))))
            .children(band(t, "night-after", to_h < 24 || a.night && folds.1 < 24, a.night, if a.night { folds.1 } else { to_h }, 24)).scroll_bar(kit))
}

/// A thin line where hours with nothing on are folded away, and the way to fold them again.
fn band(t: &Theme, key: &'static str, there: bool, open: bool, from: i64, to: i64) -> Option<El> {
    let said = |h: i64| match h { 0 | 24 => "Midnight".to_string(), h => crate::ui::hour(h) };
    there.then(|| {
        let name = format!("{} to {}", said(from), said(to).replace("Midnight", "midnight"));
        row().key(key).role("button").expanded(open).label(format!("{}: {name}", if open { "Fold" } else { "Show" })).focusable(true).w_full().h(24.0).pl(SIDE).gap(6.0).items_center().fill(t.field.alpha(if t.dark { 0.04 } else { 0.03 })).hover(t.hover)
            .child(icon(if open { &icons::DOWN } else { &icons::CHEVRON }, 12.0).color(t.soft))
            .child(text(if open { format!("Fold {name}") } else { name }).font(font(11.5, 550.0)).color(t.soft))
            .on_press(move |s: &mut App| {
                s.agenda.night = !open;
                s.store.set_setting("calendar night", if open { "" } else { "shown" }).ok();
            })
    })
}

/// The next seven days, narrow enough to stand beside a message.
pub fn strip(app: &App, t: &Theme, kit: &Kit) -> El {
    let first = midnight(now());
    let days = (0..7).map(|i| {
        let day = plus(first, i);
        let l = LocalTime::at(day * 1000);
        let (whole, some) = on(&app.agenda.coming, day);
        let none = whole.is_empty() && some.is_empty();
        let lines: Vec<El> = whole.into_iter().chain(some).enumerate().map(|(j, b)| {
            let key = format!("strip-{i}-{j}");
            let (at, b2, gone) = (key.clone(), b.clone(), b.ends <= now());
            row().key(key).role("button").label(b.title.clone()).focusable(true).w_full().px(8.0).py(5.0).gap(8.0).radius(7.0).hover(t.hover).opacity(if gone { 0.5 } else { 1.0 })
                .child(el().w(3.0).h(30.0).radius(2.0).fill(hue(b)))
                .child(col().grow(1.0).min_w(0.0)
                    .child(text(b.title.clone()).font(font(12.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(if b.whole { "All day".to_string() } else { format!("{} – {}", clock(&LocalTime::at(b.starts * 1000)), clock(&LocalTime::at(b.ends * 1000))) }).font(font(11.5, 400.0)).color(t.soft).truncate().w_full()))
                .on_press(move |s: &mut App, tx: &mut Tx| s.event_menu(&b2, at.as_str(), tx))
        }).collect();
        col().w_full().gap(1.0).pb(8.0)
            .on_payload_drop_as(move |s: &mut App, d: &crate::diary::Dragged, _, tx: &mut Tx| {
                let at = crate::diary::next_free(&s.agenda.coming, day.max(now()), 3600).filter(|a| midnight(*a) == day);
                s.plan_mail(d.0, Some(at.map_or((day, true), |a| (a, false))), tx);
            })
            .child(row().key(format!("strip-day-{i}")).role("button").label(format!("New event on {} {}", month(l.month), l.day)).focusable(true).w_full().px(8.0).py(4.0).gap(6.0).items_center().radius(6.0).hover(t.hover)
                .child(text(match i { 0 => "Today".to_string(), 1 => "Tomorrow".into(), _ => WEEK[weekday(day) as usize].to_string() }).font(font(12.5, 700.0)).color(if i == 0 { t.accent } else { t.text }))
                .child(text(format!("{} {}", month(l.month), l.day)).font(font(12.0, 400.0)).color(t.soft).grow(1.0))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.open_agenda(tx);
                    s.turn_agenda(View::Day, day);
                }))
            .children(none.then(|| text("Nothing on").font(font(12.0, 400.0)).color(t.faint).px(8.0)))
            .children(lines)
    });
    col().key("strip").w(STRIP).h_full().fill(t.list)
        .child(row().w_full().h(BAR_H).pl(16.0).pr(8.0).items_center().window_drag().child(text("This week").font(font(13.5, 700.0)).color(t.text).grow(1.0))
            .child(crate::ui::icon_button(t, "week-beside", "Hide the Week", &icons::CLOSE).size(26.0, 26.0)))
        .child(col().key("strip-list").w_full().grow(1.0).min_h(0.0).px(8.0).scroll(ScrollSpec { stick_bottom: false }).children(days).scroll_bar(kit))
}

/// The line a new event is typed on, with how it was read.
fn adding(app: &App, t: &Theme, e: &TextEdit, slot: Option<i64>) -> El {
    let read = app.typed_event();
    let told = match &read {
        Some((title, from, to, whole)) => format!("{title}: {}", said(*from, *to, *whole)),
        None => slot.map_or("For example: Lunch with Ann Friday at 1 for 2 hours".into(), |s| format!("{}. Say what it is", said(s, s + 3600, false))),
    };
    let a = &app.agenda;
    let into = a.places.iter().find(|p| p.id == a.into && p.can).or_else(|| a.places.iter().find(|p| p.can));
    col().key("event-box").w_full().px(18.0).pb(10.0).gap(6.0)
        .child(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).min_w(0.0).h(34.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(e, font(14.0, 500.0)).key("event").label("New event").placeholder("What, and when", t.faint)
                .on_edit_opt(|s: &mut App| s.agenda.adding.as_mut().map(|(e, _)| e)).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.add_event())))
            .children(into.map(|p| button(t, "event-into", &p.name, false).help("The calendar it goes on").on_press(|s: &mut App, tx: &mut Tx| {
                let on = if s.agenda.into.is_empty() { s.agenda.places.iter().find(|p| p.can).map(|p| p.id.clone()).unwrap_or_default() } else { s.agenda.into.clone() };
                let menu = s.agenda.places.iter().filter(|p| p.can).fold(PopupMenu::new(), |m, p| m.item(PopupItem::new(p.id.clone(), if p.from.is_empty() { p.name.clone() } else { format!("{} ({})", p.name, p.from) }).checked(p.id == on)));
                tx.popup_menu(menu, "event-into", |s: &mut App, picked, _| if let Some(p) = picked {
                    s.agenda.into = p.into();
                    s.store.set_setting("calendar into", p).ok();
                });
            })))
            .child(button(t, "event-add", "Add", true).on_press(|s: &mut App| s.add_event()))
            .child(button(t, "event-drop", "Cancel", false).on_press(|s: &mut App| s.agenda.adding = None)))
        .child(row().w_full().gap(10.0).items_center()
            .child(soft(t, &told).grow(1.0).flex_basis(0.0))
            .child(crate::date::repeats(t, "event-repeat", &a.repeat, |s, w| s.agenda.repeat = w.into()))
            .child(crate::date::alerts(t, "event-alert", a.alert, |s, n| s.agenda.alert = n)))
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
    fn a_message_names_a_time_and_an_invitation_says_it() {
        let now = noon();
        assert_eq!(time_said("Hi Tom,\nGood to talk. Could we meet tomorrow at 2pm? Thanks", now), Some(plus(midnight(now), 1) + 14 * 3600));
        assert_eq!(time_said("We raised 3 million in 2019. See you soon", now), None);
        assert_eq!(time_said("Sure.\nOn Monday, Tom wrote:\n> tomorrow at 2pm?", now), None);
        let i = invitation("u1", "Lunch, with Ann; maybe\r\nATTENDEE:x", 1_798_599_960, 1_798_603_560, false, ("Tom \"T\" Shafer", "tom@a.test"), &["ann@b.test".into()], now);
        let e = crate::event::read(&i).unwrap();
        assert_eq!((e.method.as_str(), e.begins(), e.finishes(), e.organizer.as_str(), e.guests.len()), ("REQUEST", Some(1_798_599_960), Some(1_798_603_560), "tom@a.test", 1), "{i}");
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
    fn the_night_folds_away_around_what_is_on() {
        let day = midnight(noon());
        let b = |from: i64, to: i64| Busy { starts: day + from * 1800, ends: day + to * 1800, ..Busy::default() };
        let of = |all: &[Busy]| hours(all, &[day], day + 40 * DAY);
        assert_eq!(of(&[]), (6, 22));
        assert_eq!(of(&[b(18, 20)]), (6, 22));
        assert_eq!(of(&[b(9, 11)]), (4, 22), "one at 4:30 opens from 4");
        assert_eq!(of(&[b(42, 46)]), (6, 23), "one that ends at 11 needs no more");
        assert_eq!(of(&[b(42, 47)]), (6, 24));
        assert_eq!(of(&[b(44, 60)]), (6, 24), "one into the next day");
        assert_eq!(of(&[b(-4, 3)]), (0, 22), "one from the day before");
        assert_eq!(hours(&[], &[day], day + 3 * 3600), (3, 22), "the line for now is never hidden");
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
