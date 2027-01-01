//! Time itself: finding some for a thing to do, holding what was offered to someone, and how long it takes
//! to get somewhere.

use rune::{El, LocalTime, ScrollSpec, TextEdit, Tx, col, row, text, text_input};
use rune_kit::{Kit, ScrollBar};
use serde::{Deserialize, Serialize};

use crate::agenda::{Change, DAY, helper, plus, read, said, weekday};
use crate::app::{App, now, plural};
use crate::cal::{Asked, Busy, midnight};
use crate::diary::Seed;
use crate::pages::{button, soft};
use crate::theme::{Theme, font, leaded};
use crate::ui::clock;

// Finding time

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Any,
    Morning,
    Afternoon,
}

/// Something to find time for.
pub struct Finding {
    pub what: TextEdit,
    /// What's been pressed, over what the words say: seconds, until when, which part of the day.
    pub long: Option<i64>,
    pub by: Option<i64>,
    pub part: Option<Part>,
    /// An hour here and there, when it's more than one.
    pub split: bool,
    /// What's on for the next month.
    pub all: Option<Vec<Busy>>,
}

/// What's wanted, from the words and the buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub title: String,
    pub long: i64,
    pub by: i64,
    pub part: Part,
}

/// Reads "3 hours for the magazine site this week, mornings".
pub fn wanted(typed: &str, now: i64) -> Wanted {
    let today = midnight(now);
    let words: Vec<&str> = typed.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase().trim_matches([',', '.']).to_string()).collect();
    let mut used = vec![false; words.len()];
    let (mut long, mut by, mut part) = (3600, plus(today, 14), Part::Any);
    for i in 0..low.len() {
        let next = low.get(i + 1).map_or("", String::as_str);
        let each = if next.starts_with("hour") || next == "hr" || next == "hrs" { 3600.0 } else if next.starts_with("min") { 60.0 } else { 0.0 };
        let n = match low[i].as_str() { "a" | "an" | "one" => Some(1.0), "two" => Some(2.0), "three" => Some(3.0), "four" => Some(4.0), "half" => None, n => n.parse::<f64>().ok() };
        if let Some(n) = n.filter(|n| *n > 0.0 && each > 0.0 && n * each <= 40.0 * 3600.0) {
            long = (n * each) as i64;
            used[i..i + 2].fill(true);
            if low.get(i + 2).is_some_and(|w| w == "for" || w == "of" || w == "to") {
                used[i + 2] = true;
            }
        }
        // The end of Saturday, since a week's work may spill over.
        let week = plus(today, 7 - weekday(today));
        match (low[i].as_str(), next) {
            ("this", "week") => (by, used[i], used[i + 1]) = (week, true, true),
            ("next", "week") => (by, used[i], used[i + 1]) = (plus(week, 7), true, true),
            ("this", "month") => (by, used[i], used[i + 1]) = (plus(today, 30), true, true),
            ("today", _) => (by, used[i]) = (plus(today, 1), true),
            ("tomorrow", _) => (by, used[i]) = (plus(today, 2), true),
            ("by" | "before", day) => if let Some((_, at, ..)) = read(&format!("x {day} {}", low.get(i + 2).map_or("", String::as_str)), None, now).filter(|(_, _, _, whole)| *whole) {
                by = plus(at, i64::from(low[i] == "by"));
                let n = if day.chars().all(char::is_alphabetic) && low.get(i + 2).is_some_and(|d| d.starts_with(|c: char| c.is_ascii_digit())) { 3 } else { 2 };
                used[i..(i + n).min(words.len())].fill(true);
            },
            ("morning" | "mornings", _) => (part, used[i]) = (Part::Morning, true),
            ("afternoon" | "afternoons", _) => (part, used[i]) = (Part::Afternoon, true),
            _ => {}
        }
        if used[i] && i > 0 && matches!(low[i - 1].as_str(), "in" | "the") && (low[i].starts_with("morning") || low[i].starts_with("afternoon")) {
            used[i - 1] = true;
        }
    }
    let title = words.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect::<Vec<_>>().join(" ").trim_matches([',', ' ']).to_string();
    // A name begins with a capital.
    let mut c = title.chars();
    let title = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    Wanted { title, long, by, part }
}

/// Open stretches for it: one a day, or enough hours here and there to make it up.
pub fn spots(all: &[Busy], now: i64, w: &Wanted, split: bool) -> Vec<(i64, i64)> {
    let (open, shut) = match w.part { Part::Any => (8, 18), Part::Morning => (8, 12), Part::Afternoon => (12, 18) };
    let long = if split { w.long.min(3600) } else { w.long };
    let most = if split { ((w.long + 3599) / 3600) as usize } else { 6 };
    let mut out = Vec::new();
    let mut day = midnight(now);
    while day < w.by && out.len() < most {
        let mut at = (day + open * 3600).max((now + 900 + 1799).div_euclid(1800) * 1800);
        while at + long <= day + shut * 3600 {
            match all.iter().filter(|b| !b.whole && !b.free && b.starts < at + long && b.ends > at).map(|b| b.ends).max() {
                Some(end) => at = (end.max(at + 1) + 1799).div_euclid(1800) * 1800,
                None => {
                    out.push((at, at + long));
                    break;
                }
            }
        }
        day = plus(day, 1);
    }
    out
}

impl App {
    pub fn find_time(&mut self, tx: &mut Tx) {
        if self.page != crate::app::Page::Agenda {
            self.open_agenda(tx);
        }
        if !self.uses_calendar() {
            return;
        }
        self.leave_event();
        self.leave_event();
        (self.agenda.adding, self.agenda.seek) = (None, None);
        self.agenda.finding = Some(Finding { what: TextEdit::default(), long: None, by: None, part: None, split: false, all: cfg!(any(test, debug_assertions)).then(|| self.agenda.all.clone()) });
        tx.focus("find-what", false);
        let Some(handle) = self.handle.clone() else { return };
        let from = now();
        std::thread::spawn(move || {
            let got = crate::cal::ask(from, from + 32 * DAY);
            handle.update(move |s, _| if let (Asked::Is(all), Some(f)) = (got, &mut s.agenda.finding) {
                f.all = Some(all);
            });
        });
    }

    fn asked_for(&self) -> Option<Wanted> {
        let f = self.agenda.finding.as_ref()?;
        let w = wanted(&f.what.text, now());
        Some(Wanted { long: f.long.unwrap_or(w.long), by: f.by.unwrap_or(w.by), part: f.part.unwrap_or(w.part), ..w })
    }

    /// Puts every one of the hours on the calendar.
    fn take_all(&mut self, all: &[(i64, i64)], title: &str) {
        for (starts, ends) in all {
            self.add_to_calendar(title, *starts, *ends, "", String::new(), |_| {});
        }
        self.agenda.finding = None;
        self.say(&format!("Adding {title}, {}", plural(all.len(), "time")));
    }
}

/// The panel that finds time.
pub fn finder(app: &App, t: &Theme, kit: &Kit, f: &Finding) -> El {
    let w = app.asked_for().unwrap_or(Wanted { title: String::new(), long: 3600, by: 0, part: Part::Any });
    let pill = |key: String, name: &str, on: bool| button(t, &key, name, on).h(28.0);
    let label = |s: &str| text(s.to_string()).font(font(12.5, 600.0)).color(t.soft).mt(8.0);
    let today = midnight(now());
    let week = plus(today, 7 - weekday(today));
    let longs = [(1800, "30 min"), (3600, "1 hour"), (7200, "2 hours"), (10_800, "3 hours"), (14_400, "4 hours")];
    let bys = [(week, "This week"), (plus(week, 7), "Next week"), (plus(today, 30), "A month")];
    let parts = [(Part::Any, "Any time"), (Part::Morning, "Mornings"), (Part::Afternoon, "Afternoons")];
    let title = if w.title.is_empty() { "Time set aside".to_string() } else { w.title.clone() };
    let found = f.all.as_ref().map(|all| spots(all, now(), &w, f.split));
    let mut body = col().w_full().gap(6.0)
        .child(row().w_full().h(40.0).items_center()
            .child(text("Find time").role("heading").font(font(18.0, 700.0)).color(t.text).grow(1.0))
            .child(crate::ui::icon_button(t, "find-close", "Close (Esc)", &crate::theme::icons::CLOSE).on_press(|s: &mut App| s.agenda.finding = None)))
        .child(row().w_full().h(36.0).px(12.0).radius(8.0).fill(t.field).items_center().child(text_input(&f.what, font(14.0, 400.0)).key("find-what").label("What to find time for").placeholder("3 hours for the site this week", t.faint)
            .on_edit_opt(|s: &mut App| s.agenda.finding.as_mut().map(|f| &mut f.what)).single_line().align_y(rune::Align::Center).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full()))
        .child(label("How long")).child(row().w_full().gap(6.0).flex_wrap().children(longs.map(|(n, name)| pill(format!("find-long-{n}"), name, w.long == n).on_press(move |s: &mut App| if let Some(f) = &mut s.agenda.finding { f.long = Some(n) }))))
        .child(label("By")).child(row().w_full().gap(6.0).flex_wrap().children(bys.into_iter().enumerate().map(|(i, (at, name))| pill(format!("find-by-{i}"), name, w.by == at).on_press(move |s: &mut App| if let Some(f) = &mut s.agenda.finding { f.by = Some(at) }))))
        .child(label("When")).child(row().w_full().gap(6.0).flex_wrap().children(parts.into_iter().enumerate().map(|(i, (p, name))| pill(format!("find-part-{i}"), name, w.part == p).on_press(move |s: &mut App| if let Some(f) = &mut s.agenda.finding { f.part = Some(p) }))));
    if w.long > 3600 {
        body = body.child(label("In")).child(row().gap(6.0)
            .child(pill("find-whole".into(), "One go", !f.split).on_press(|s: &mut App| if let Some(f) = &mut s.agenda.finding { f.split = false }))
            .child(pill("find-split".into(), "An hour a day", f.split).on_press(|s: &mut App| if let Some(f) = &mut s.agenda.finding { f.split = true })));
    }
    body = body.child(label("Open spots"));
    body = match found {
        None => body.child(soft(t, "Looking at your calendar…")),
        Some(all) if all.is_empty() => body.child(soft(t, if w.long > 4 * 3600 && !f.split { "Nothing that long is open. Try an hour a day." } else { "Nothing’s open by then." })),
        Some(all) => {
            let short = f.split && (all.len() as i64) * 3600 < w.long;
            let split = f.split;
            let lines = all.iter().enumerate().map(|(i, (a, b))| {
                let (a, b, title) = (*a, *b, title.clone());
                let e = row().key(format!("spot-{i}")).w_full().px(12.0).h(36.0).gap(10.0).items_center().radius(8.0).fill(t.field)
                    .child(text(said(a, b, false)).font(font(13.0, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0));
                if split { e } else {
                    e.role("button").focusable(true).label(format!("{title}, {}", said(a, b, false))).hover(t.hover).on_press(move |s: &mut App, tx: &mut Tx| {
                        s.agenda.finding = None;
                        s.plan(Seed { title: title.clone(), ..Seed::default() }, Some((a, false)), tx);
                        s.redraft(a, b);
                    })
                }
            }).collect::<Vec<_>>();
            let take = all.clone();
            body.children(lines)
                .children(short.then(|| soft(t, &format!("Only {} are open by then.", plural(all.len(), "hour")))))
                .children(split.then(|| row().mt(6.0).child(button(t, "find-take", &format!("Add {}", if all.len() == 1 { "It".to_string() } else { format!("All {}", all.len()) }), true).on_press(move |s: &mut App| s.take_all(&take, &title)))))
        }
    };
    col().key("find-panel").fill(t.bg)
        .on_key_preview(|s: &mut App, e: &rune::KeyEvent, tx: &mut Tx| e.key == rune::Key::Escape && s.agenda.finding.take().is_some() && { tx.blur(); true })
        .child(col().key("find-in").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body.px(20.0).pt(6.0).pb(40.0)).scroll_bar(kit))
}

// Times that were offered

/// Times offered to someone, kept until one is picked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hold {
    /// The message they're in, until it's sent.
    pub draft: i64,
    pub to: String,
    pub subject: String,
    pub account: String,
    pub times: Vec<i64>,
}

/// An hour that was offered, as the calendar shows it.
pub const HELD: &str = "held ";

/// Which of the times offered a message picks.
pub fn picked(h: &Hold, body: &str, at: i64) -> Option<i64> {
    if let Some(said) = crate::agenda::time_said(body, at).filter(|a| h.times.contains(a)) {
        return Some(said);
    }
    // Or a day that only one of them is on.
    let low = crate::claude::own_words(body).to_lowercase();
    let on = |t: &i64| {
        let day = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"][weekday(*t) as usize];
        low.split(|c: char| !c.is_alphanumeric()).any(|w| w == day || (w.len() > 2 && w.len() < 6 && w != "sat" && w != "sun" && w != "wed" && day.starts_with(w)))
    };
    let no = ["can't", "cannot", "can’t", "won't", "won’t", "doesn't", "doesn’t", "not ", "none of"].iter().any(|w| low.contains(w));
    let mut hits = h.times.iter().filter(|t| on(t));
    hits.next().copied().filter(|_| hits.next().is_none() && !no)
}

impl App {
    pub fn read_holds(&mut self) {
        self.holds = self.store.setting("holds").and_then(|h| serde_json::from_str(&h).ok()).unwrap_or_default();
    }

    pub fn keep_holds(&mut self) {
        let now = now();
        self.holds.retain(|h| h.times.iter().any(|t| *t + 3600 > now));
        self.store.set_setting("holds", &serde_json::to_string(&self.holds).unwrap_or_default()).ok();
    }

    /// Keeps the times put in the message being written.
    pub fn hold(&mut self, times: &[i64]) {
        let Some(d) = self.writing.as_ref().map(|w| (w.draft.id, w.to.text.to_string(), w.subject.text.to_string(), w.draft.from.clone())) else { return };
        self.holds.retain(|h| h.draft != d.0 || d.0 == 0);
        self.holds.push(Hold { draft: d.0, to: d.1, subject: d.2, account: d.3, times: times.to_vec() });
        self.keep_holds();
    }

    /// Once it's sent, who it went to is settled.
    pub fn sent_holds(&mut self, d: &crate::compose::Draft) {
        if let Some(h) = self.holds.iter_mut().find(|h| h.draft == d.id && d.id != 0) {
            (h.draft, h.to, h.subject) = (0, d.to.clone(), d.subject.clone());
            self.keep_holds();
        }
    }

    pub fn drop_holds(&mut self, draft: i64) {
        if self.holds.iter().any(|h| h.draft == draft && draft != 0) {
            self.holds.retain(|h| h.draft != draft);
            self.keep_holds();
        }
    }

    /// The hours that are held, as the calendar shows them.
    pub fn held_hours(&self) -> Vec<Busy> {
        self.holds.iter().enumerate().flat_map(|(i, h)| {
            let who = crate::compose::people(&h.to).ok().and_then(|p| p.into_iter().next()).map_or_else(|| "someone".to_string(), |(n, a)| if n.is_empty() { self.called(&a) } else { n });
            h.times.iter().map(move |t| Busy { id: format!("{HELD}{i}"), title: format!("Maybe: {who}"), starts: *t, ends: *t + 3600, color: 0x64748b, alert: -1, calendar: "Offered".into(), ..Busy::default() })
        }).collect()
    }

    /// Lets go of what was offered with an hour, and starts the event when it was picked.
    pub fn settle(&mut self, n: usize, at: Option<i64>, tx: &mut Tx) {
        if n >= self.holds.len() {
            return;
        }
        let h = self.holds.remove(n);
        self.keep_holds();
        self.agenda.open = None;
        let Some(at) = at else { return self.say("Those hours are yours again") };
        let guests: Vec<String> = crate::compose::people(&h.to).unwrap_or_default().into_iter().map(|(_, a)| a.to_lowercase()).collect();
        let title = crate::diary::bare(&h.subject).to_string();
        self.plan(Seed { title: if title.is_empty() { format!("Meet with {}", guests.first().map(|a| self.called(a)).unwrap_or_default()) } else { title }, account: h.account, guests, ..Seed::default() }, Some((at, false)), tx);
    }

    /// The offer the open message answers, and the hour it picks.
    pub fn offer_taken(&self) -> Option<(usize, i64)> {
        if self.holds.is_empty() {
            return None;
        }
        let l = self.letters.last().filter(|l| !self.is_mine(&l.mail.account, &l.mail.address))?;
        let who = l.mail.address.to_lowercase();
        self.holds.iter().enumerate().filter(|(_, h)| h.draft == 0 && h.to.to_lowercase().contains(&who)).find_map(|(i, h)| Some((i, picked(h, &l.body, l.mail.received)?)))
    }
}

/// Over an answer that picks one of the times offered.
pub fn card(app: &App, t: &Theme) -> Option<El> {
    let (n, at) = app.offer_taken()?;
    Some(row().key("picked-time").w_full().mt(14.0).px(16.0).py(12.0).gap(12.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.08 }))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text("They picked a time you offered").font(font(13.5, 700.0)).color(t.text).truncate().w_full())
            .child(text(said(at, at + 3600, false)).font(font(13.0, 400.0)).color(t.soft).truncate().w_full()))
        .child(button(t, "picked-add", "Make the Event", true).on_press(move |s: &mut App, tx: &mut Tx| s.settle(n, Some(at), tx))))
}

/// What can be done with an hour that's held.
pub fn held(t: &Theme, b: &Busy) -> Option<El> {
    let n: usize = b.id.strip_prefix(HELD)?.parse().ok()?;
    let at = b.starts;
    Some(col().w_full().gap(8.0)
        .child(soft(t, "You offered this hour. It’s only held in Letters, until they pick one."))
        .child(row().gap(8.0).flex_wrap()
            .child(button(t, "held-pick", "They Picked This", true).on_press(move |s: &mut App, tx: &mut Tx| s.settle(n, Some(at), tx)))
            .child(button(t, "held-drop", "Let Go of Them All", false).on_press(move |s: &mut App, tx: &mut Tx| s.settle(n, None, tx)))))
}

// Getting there

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drive {
    Asking,
    /// Minutes.
    Is(i64),
    Failed,
}

/// Whether a place can be driven to: an address, not a room or a link.
pub fn is_address(place: &str) -> bool {
    let p = place.trim();
    !p.is_empty() && !p.contains("://") && !p.contains('@') && (p.contains(',') || p.contains('\n') || p.chars().any(|c| c.is_ascii_digit()) && p.split_whitespace().count() > 2)
}

impl App {
    pub fn home(&self) -> Option<String> {
        self.store.setting("home address").filter(|h| !h.trim().is_empty())
    }

    /// Asks Apple Maps how long the drive to the event in the panel takes, once there's somewhere to leave from.
    pub fn look_at_drive(&mut self) {
        self.agenda.drive = None;
        let Some(home) = self.home() else { return };
        let Some(b) = self.agenda.open.clone().filter(|b| !b.whole && b.starts > now() && is_address(&b.place)) else { return };
        self.agenda.drive = Some(Drive::Asking);
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let ask = serde_json::json!({ "from": home, "to": b.place.lines().collect::<Vec<_>>().join(", "), "arrive": b.starts });
            let said = helper(&["drive".into()], Some(ask.to_string())).ok().and_then(|o| serde_json::from_slice::<serde_json::Value>(&o).ok()).and_then(|v| v["minutes"].as_i64())
                // A name Apple Maps took for somewhere else is days away.
                .filter(|m| *m <= 360);
            handle.update(move |s, _| if s.agenda.open.as_ref().is_some_and(|o| o.id == b.id && o.starts == b.starts) {
                s.agenda.drive = Some(said.map_or(Drive::Failed, Drive::Is));
            });
        });
    }

    pub fn keep_home(&mut self) {
        let Some(h) = self.agenda.home.take() else { return };
        self.store.set_setting("home address", h.text.trim()).ok();
        self.look_at_drive();
    }

    /// Puts a reminder to leave in Apple's Reminders.
    fn remind_to_leave(&mut self, b: &Busy, at: i64) {
        let Some(handle) = self.handle.clone() else { return };
        let c = Change { what: "remind", title: format!("Leave for {}", b.title), starts: at - 600, notes: b.place.clone(), ..Change::default() };
        std::thread::spawn(move || {
            let done = helper(&["remind".into()], serde_json::to_string(&c).ok());
            handle.update(move |s, _| s.say(&match done {
                Ok(_) => format!("Reminders will say so at {}", clock(&LocalTime::at((at - 600) * 1000))),
                Err(7) => "macOS didn’t let Letters add to Reminders. You can allow it in System Settings, under Privacy & Security".into(),
                Err(_) => "Reminders didn’t take that. Try again in a moment".into(),
            }));
        });
    }
}

/// When to leave for an event, with a reminder and the drive itself to add.
pub fn leaving(app: &App, t: &Theme, b: &Busy) -> Option<El> {
    if b.whole || b.starts < now() || !is_address(&b.place) {
        return None;
    }
    if let Some(h) = &app.agenda.home {
        return Some(col().w_full().gap(6.0)
            .child(row().w_full().h(36.0).px(12.0).radius(8.0).fill(t.field).items_center().child(text_input(h, font(14.0, 400.0)).key("home-address").label("Where you leave from").placeholder("Your address", t.faint)
                .on_edit_opt(|s: &mut App| s.agenda.home.as_mut()).single_line().align_y(rune::Align::Center).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().on_submit(|s: &mut App, _: &mut Tx| s.keep_home())))
            .child(soft(t, "Apple Maps is asked how long the drive is, with this and the event’s place. Nothing else goes."))
            .child(row().gap(8.0).child(button(t, "home-save", "Save", true).on_press(|s: &mut App| s.keep_home())).child(button(t, "home-cancel", "Cancel", false).on_press(|s: &mut App| s.agenda.home = None))));
    }
    let change = || button(t, "drive-home", if app.home().is_some() { "Leaving From…" } else { "When to Leave…" }, false).h(28.0).on_press(|s: &mut App, tx: &mut Tx| {
        s.agenda.home = Some(TextEdit::new(s.home().unwrap_or_default()));
        tx.focus("home-address", false);
    });
    Some(match &app.agenda.drive {
        None => row().child(change()),
        Some(Drive::Asking) => row().child(soft(t, "Asking Apple Maps how long the drive is…")),
        Some(Drive::Failed) => col().w_full().gap(6.0).child(soft(t, "Apple Maps didn’t find a way there.")).child(row().child(change())),
        Some(Drive::Is(n)) => {
            let at = b.starts - n * 60;
            let (b2, b3) = (b.clone(), b.clone());
            col().key("drive").w_full().gap(6.0)
                .child(text(format!("Leave by {}. It’s a {} drive.", clock(&LocalTime::at(at * 1000)), plural(*n as usize, "minute").trim_end_matches('s'))).font(leaded(13.5, 600.0, 20.0)).color(t.text).wrap().w_full())
                .child(row().gap(6.0).flex_wrap()
                    .child(button(t, "drive-remind", "Remind Me", false).h(28.0).on_press(move |s: &mut App| s.remind_to_leave(&b2, at)))
                    .child(button(t, "drive-block", "Block the Drive", false).h(28.0).on_press(move |s: &mut App| s.add_to_calendar(&format!("Drive to {}", b3.title), at, b3.starts, "", String::new(), |_| {})))
                    .child(change()))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_time_is_wanted_is_read_and_found() {
        // Tuesday, December 29, 2026, at noon by this machine's clock.
        let today = midnight(1_798_545_600);
        let now = today + 12 * 3600;
        let w = wanted("3 hours for the magazine site this week, mornings", now);
        assert_eq!((w.title.as_str(), w.long, w.part), ("The magazine site", 10_800, Part::Morning));
        assert_eq!(w.by, plus(today, 7 - weekday(today)));
        let w = wanted("Taxes 90 minutes by Friday", now);
        assert_eq!((w.title.as_str(), w.long, weekday(w.by)), ("Taxes", 5400, 6), "Friday counts");
        assert_eq!(wanted("", now).long, 3600);
        let b = |day: i64, a: i64, z: i64| Busy { starts: plus(today, day) + a * 3600, ends: plus(today, day) + z * 3600, ..Busy::default() };
        let all = [b(0, 12, 17), b(1, 8, 16)];
        let want = Wanted { title: String::new(), long: 2 * 3600, by: plus(today, 3), part: Part::Any };
        let s = spots(&all, now, &want, false);
        assert_eq!(s, [(plus(today, 1) + 16 * 3600, plus(today, 1) + 18 * 3600), (plus(today, 2) + 8 * 3600, plus(today, 2) + 10 * 3600)]);
        let s = spots(&all, now, &want, true);
        assert_eq!((s.len(), s[0].0), (2, today + 17 * 3600), "an hour a day, and only as many as it takes");
        assert!(spots(&all, now, &Wanted { long: 12 * 3600, ..want }, false).is_empty());
    }

    #[test]
    fn an_answer_picks_one_of_the_times() {
        let today = midnight(1_798_545_600);
        let h = Hold { times: vec![plus(today, 1) + 10 * 3600, plus(today, 2) + 14 * 3600, plus(today, 3) + 9 * 3600], ..Hold::default() };
        assert_eq!(picked(&h, "Thursday works for me!", today + 3600), Some(h.times[1]));
        assert_eq!(picked(&h, "Let's do tomorrow at 10", today + 3600), Some(h.times[0]));
        assert_eq!(picked(&h, "Thursday doesn’t work, sorry", today + 3600), None);
        assert_eq!(picked(&h, "Any of them", today + 3600), None);
    }

    #[test]
    fn only_an_address_can_be_driven_to() {
        assert!(is_address("Mesa Cantina, 12 Main St") && is_address("12 Main St") && !is_address("Room 4") && !is_address("https://zoom.us/j/1") && !is_address("Kitchen"));
    }
}
