//! What else is on the day of an invitation, from the calendars on this Mac. The helper asks macOS,
//! which asks the person once. Nothing here is kept or sent anywhere, and `agenda` is what changes things.

use std::process::{Command, Stdio};

use rune::{El, LocalTime, col, row, text};
use serde::Deserialize;

use crate::app::App;
use crate::event::Event;
use crate::theme::{Theme, font, leaded};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Busy {
    pub title: String,
    pub starts: i64,
    pub ends: i64,
    /// All day.
    pub whole: bool,
    /// Marked as not taking up the time.
    pub free: bool,
    pub calendar: String,
    pub color: u32,
    pub id: String,
    pub place: String,
    /// Where it may say how to join.
    pub words: String,
    /// Only yours, so it can be moved or deleted here.
    pub alone: bool,
    pub notes: String,
    pub link: String,
    /// How often it comes: day, week, weekday, month, year, other or nothing.
    pub every: String,
    /// Minutes before that it says so, or below 0 for never.
    pub alert: i64,
    /// The id of its calendar.
    pub list: String,
    pub people: Vec<Guest>,
}

/// Someone on an event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Guest {
    pub name: String,
    pub address: String,
    /// yes, no, maybe, or nothing yet.
    pub said: String,
    pub me: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Day {
    Asking,
    Is(Vec<Busy>),
}

/// Midnight before a moment, by this Mac's clock.
pub fn midnight(at: i64) -> i64 {
    let t = LocalTime::at(at * 1000);
    at - i64::from(t.hour) * 3600 - i64::from(t.minute) * 60 - i64::from(t.second)
}

/// The days an event is on, a week at most.
fn span(e: &Event) -> Option<(i64, i64)> {
    let (from, to) = (e.begins()?, e.finishes()?);
    let start = midnight(from);
    // The day after may be an hour longer or shorter.
    let end = midnight(midnight((to - 1).max(from)) + 30 * 3600);
    Some((start, end.min(start + 7 * 86_400)))
}

impl Busy {
    fn same(&self, e: &Event) -> bool {
        Some(self.starts) == e.begins() && self.title.trim().eq_ignore_ascii_case(e.title.trim())
    }

    pub fn clashes(&self, e: &Event) -> bool {
        let (Some(from), Some(to)) = (e.begins(), e.finishes()) else { return false };
        !self.whole && !self.free && !self.same(e) && self.starts < to.max(from + 60) && self.ends > from
    }
}

pub enum Asked {
    Is(Vec<Busy>),
    Refused,
    Failed,
}

pub fn ask(from: i64, to: i64) -> Asked {
    let Some(helper) = crate::web::helper() else { return Asked::Failed };
    let out = Command::new(helper).arg("day").args([from.to_string(), to.to_string()]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    match out {
        Ok(o) if o.status.success() => serde_json::from_slice(&o.stdout).map_or(Asked::Failed, Asked::Is),
        Ok(o) if o.status.code() == Some(7) => Asked::Refused,
        _ => Asked::Failed,
    }
}

impl App {
    pub fn uses_calendar(&self) -> bool {
        self.store.setting("calendar").as_deref() == Some("on")
    }

    pub fn use_calendar(&mut self, on: bool) {
        self.store.set_setting("calendar", if on { "on" } else { "off" }).ok();
        self.days.clear();
        self.look_at_day();
    }

    /// Reads the day of the open invitation again.
    pub fn look_at_day(&mut self) {
        if !self.uses_calendar() {
            return;
        }
        let Some((from, to)) = self.letters.last().and_then(|l| l.extra.event.as_ref()).filter(|e| !e.cancelled).and_then(span) else { return };
        let Some(handle) = self.handle.clone() else { return };
        self.days.entry(from).or_insert(Day::Asking);
        std::thread::spawn(move || {
            let said = ask(from, to);
            handle.update(move |app, _| match said {
                Asked::Is(all) => {
                    app.days.insert(from, Day::Is(all));
                }
                Asked::Refused => {
                    app.use_calendar(false);
                    app.say("macOS didn’t let Letters see your calendar. You can allow it in System Settings, under Privacy & Security");
                }
                Asked::Failed => {
                    app.days.remove(&from);
                }
            });
        });
    }
}

/// The day beside an invitation: what it runs into, then what else is on.
pub fn beside(app: &App, t: &Theme, e: &Event) -> Option<El> {
    let (from, _) = span(e).filter(|(_, to)| *to > crate::app::now())?;
    if !app.uses_calendar() {
        return (crate::web::can_draw() || cfg!(any(test, debug_assertions))).then(|| {
            row().w_full().mt(8.0).child(
                text("Show my calendar for that day").key("see-day").align_y(rune::Align::Center).h(24.0).role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent).on_press(|s: &mut App| s.use_calendar(true)),
            )
        });
    }
    let all = match app.days.get(&from)? {
        Day::Asking => return Some(text("Looking at your calendar…").font(font(12.5, 400.0)).color(t.soft).mt(8.0)),
        Day::Is(all) => all,
    };
    let mut others: Vec<&Busy> = all.iter().filter(|b| !b.same(e)).collect();
    others.sort_by_key(|b| (!b.whole, b.starts));
    let hits: Vec<&&Busy> = others.iter().filter(|b| b.clashes(e)).collect();
    let (said, color) = match hits.as_slice() {
        [] if others.is_empty() => ("Nothing else on your calendar that day".to_string(), t.good),
        [] => ("You’re free then".to_string(), t.good),
        [one] => (format!("At the same time as {}", one.title), t.danger),
        many => (format!("At the same time as {} other things", many.len()), t.danger),
    };
    let clock = |at: i64| crate::ui::clock(&LocalTime::at(at * 1000));
    let lines = others.iter().take(8).map(|b| {
        let hit = b.clashes(e);
        row().w_full().gap(10.0).items_center()
            .child(text(if b.whole { "All day".to_string() } else { format!("{} – {}", clock(b.starts), clock(b.ends)) }).font(font(12.5, 400.0)).color(t.soft).w(132.0))
            .child(text(b.title.clone()).font(font(12.5, if hit { 600.0 } else { 450.0 })).color(if hit { t.danger } else { t.text }).truncate().grow(1.0).min_w(0.0))
    });
    Some(col().key("your-day").w_full().mt(10.0).pt(10.0).gap(5.0)
        .child(text(said).font(leaded(13.0, 600.0, 19.0)).color(color).wrap().w_full())
        .children(lines)
        .children((others.len() > 8).then(|| text(format!("and {} more", others.len() - 8)).font(font(12.5, 400.0)).color(t.soft))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Time;

    #[test]
    fn clashes_are_told_from_what_only_shares_the_day() {
        let e = Event { title: "Design review".into(), starts: Some(Time::Moment(36_000)), ends: Some(Time::Moment(39_600)), ..Event::default() };
        let b = |starts, ends| Busy { title: "Lunch".into(), starts, ends, ..Busy::default() };
        assert!(b(37_000, 38_000).clashes(&e) && b(30_000, 36_001).clashes(&e) && b(30_000, 50_000).clashes(&e));
        assert!(!b(39_600, 40_000).clashes(&e) && !b(30_000, 36_000).clashes(&e), "one after the other is fine");
        assert!(!Busy { whole: true, ..b(0, 86_400) }.clashes(&e) && !Busy { free: true, ..b(37_000, 38_000) }.clashes(&e));
        assert!(!Busy { title: "design review ".into(), ..b(36_000, 39_600) }.clashes(&e), "it may be on the calendar already");
        let (from, to) = span(&e).unwrap();
        assert!(from <= 36_000 && to >= 39_600 && to - from <= 25 * 3600);
    }
}
