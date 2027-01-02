//! An appointment, reservation or booking that a message confirms, read so it can go on the calendar with
//! one press. It's only offered when the message says a day and a time outright.

use std::sync::OnceLock;

use rune::{El, LocalTime, Tx, col, icon, row, text};

use crate::agenda::{DAY, said, time_in};
use crate::app::{App, now};
use crate::cal::midnight;
use crate::pages::button;
use crate::store::Mail;
use crate::theme::{Theme, font, icons};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub id: i64,
    pub title: String,
    pub starts: i64,
    pub ends: i64,
    pub place: String,
}

/// What such a message calls it, and what to call it on the calendar.
const KINDS: [(&str, &str); 12] = [
    ("appointment", "Appointment"), ("reservation", "Reservation"), ("consultation", "Consultation"), ("interview", "Interview"), ("booking", "Booking"), ("your visit", "Visit"), ("visit with", "Visit"),
    ("your session", "Session"), ("your class", "Class"), ("is scheduled for", "Appointment"), ("been scheduled for", "Appointment"), ("is booked for", "Booking"),
];
/// How far from the day its time can be, in words.
const NEAR: usize = 9;

/// Whether this Mac writes the month before the day.
fn month_first() -> bool {
    static FIRST: OnceLock<bool> = OnceLock::new();
    *FIRST.get_or_init(|| {
        if cfg!(test) {
            return true;
        }
        let out = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLocale"]).output();
        out.is_ok_and(|o| { let l = String::from_utf8_lossy(&o.stdout).trim().to_string(); l.contains("_US") || l.contains("_PH") })
    })
}

/// A day as it's written: 3/22/2027, 2027-03-22, March 22, 2027 or 22 March. Gives how many words it took.
pub fn day_in(words: &[String], first: bool, since: i64) -> Option<(i64, i64, i64, usize)> {
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let w = words.first()?.as_str();
    let good = |y: i64, m: i64, d: i64, n: usize| ((1..=12).contains(&m) && (1..=31).contains(&d) && (2000..2100).contains(&y)).then_some((y, m, d, n));
    let split: Vec<Option<i64>> = w.split(['/', '-', '.']).map(|n| n.parse().ok()).collect();
    if let [Some(a), Some(b), Some(c)] = split[..] {
        if a > 31 {
            return good(a, b, c, 1);
        }
        let y = if c < 100 { c + 2000 } else { c };
        // 5/6 is two different days, depending on where someone is.
        let (m, d) = if a > 12 || (!first && b <= 12) { (b, a) } else { (a, b) };
        return good(y, m, d, 1);
    }
    let month = |w: &str| MONTHS.iter().position(|m| *m == w || (w.len() >= 3 && w.len() <= 4 && m.starts_with(w))).map(|m| m as i64 + 1);
    let number = |w: &String| w.trim_end_matches(char::is_alphabetic).parse::<i64>().ok().filter(|d| (1..=31).contains(d));
    let (m, d) = match (month(w), words.first().and_then(number)) {
        (Some(m), _) => (m, number(words.get(1)?)?),
        (None, Some(d)) => (month(words.get(1)?)?, d),
        _ => return None,
    };
    if let Some(y) = words.get(2).and_then(|y| y.parse::<i64>().ok()).filter(|y| (2000..2100).contains(y)) {
        return good(y, m, d, 3);
    }
    // With no year, it's the next one after the message came.
    let year = i64::from(LocalTime::at(since * 1000).year);
    let y = if at(year, m, d) + DAY < since { year + 1 } else { year };
    good(y, m, d, 2)
}

pub fn at(y: i64, m: i64, d: i64) -> i64 {
    midnight(crate::imap::days(y, m, d) * DAY + DAY / 2 - i64::from(LocalTime::at(now() * 1000).offset))
}

/// Hours from Greenwich, for the zones that mail names.
fn zone(w: &str) -> Option<i64> {
    Some(match w {
        "est" => -5, "edt" => -4, "cst" => -6, "cdt" => -5, "mst" => -7, "mdt" => -6, "pst" => -8, "pdt" => -7, "akst" => -9, "akdt" => -8, "hst" => -10, "gmt" | "utc" => 0,
        _ => return None,
    })
}

/// The first day and time some words say outright, from `since` on, and when it ends if they say.
pub fn when(body: &str, first: bool, since: i64) -> Option<(i64, Option<i64>)> {
    let words: Vec<String> = body.split_whitespace().take(900).map(|w| w.to_lowercase().trim_matches(['(', ')', ',', '.', ';', ':', '*', '|']).to_string()).filter(|w| !w.is_empty()).collect();
    (0..words.len()).find_map(|i| {
        let (y, m, d, n) = day_in(&words[i..], first, since)?;
        let near = &words[i + n..(i + n + NEAR).min(words.len())];
        // After the day, or else just before it: "at 1 PM on March 22".
        let (time, rest) = match time_in(near) {
            Some((t, j, k)) => (t, near[j + k..].to_vec()),
            None => {
                let before = &words[i.saturating_sub(5)..i];
                let (t, j, k) = time_in(before)?;
                (t, before[j + k..].to_vec())
            }
        };
        let day = at(y, m, d);
        let mut starts = day + time;
        let mut rest = rest.as_slice();
        let mut ends = None;
        if rest.first().is_some_and(|w| matches!(w.as_str(), "to" | "-" | "–" | "until")) {
            let mut to = vec!["at".to_string()];
            to.extend(rest[1..].iter().take(2).cloned());
            if let Some((t, 1, k)) = time_in(&to).filter(|(t, ..)| *t > time) {
                ends = Some(day + t);
                rest = &rest[(1 + k).min(rest.len())..];
            }
        }
        // Said in a zone, it's that zone's time and not this Mac's.
        if let Some(z) = rest.first().and_then(|w| zone(w)) {
            let there = crate::imap::days(y, m, d) * DAY + time - z * 3600;
            ends = ends.map(|e| e + there - starts);
            starts = there;
        }
        (starts > since).then_some((starts, ends))
    })
}

/// A subject without what's only for the mail: "Re:", and "(No Reply)".
fn title(subject: &str, kind: &str) -> String {
    let mut s = subject.trim();
    while let Some((_, rest)) = s.split_once(':').filter(|(a, _)| matches!(a.to_lowercase().as_str(), "re" | "fwd" | "fw")) {
        s = rest.trim();
    }
    let low = s.to_lowercase();
    let s = ["(no reply)", "(no-reply)", "(do not reply)", "- do not reply"].iter().find_map(|x| low.find(x).and_then(|i| s.get(..i))).unwrap_or(s).trim();
    // "Appointment Scheduled with Desert Clinic" is an appointment with them.
    match s.to_lowercase().find(" with ").and_then(|i| s.get(i + 6..)).map(str::trim).filter(|w| !w.is_empty() && w.chars().count() < 60) {
        Some(who) => format!("{kind} with {}", who.trim_end_matches(['!', '.'])),
        None => s.chars().take(90).collect(),
    }
}

/// Where it says it is, on a line of its own.
pub fn place(body: &str) -> String {
    body.lines().find_map(|l| {
        let (what, rest) = l.trim().split_once(':')?;
        (matches!(what.trim_matches('*').to_lowercase().as_str(), "where" | "location" | "address") && rest.trim().chars().count() > 3).then(|| rest.trim().trim_matches('*').chars().take(160).collect())
    }).unwrap_or_default()
}

/// What a message confirms, if it's for something still to come.
pub fn read(m: &Mail, body: &str, first: bool, now: i64) -> Option<Visit> {
    let own = crate::claude::own_words(body);
    let (subject, low) = (m.subject.to_lowercase(), own.to_lowercase());
    let off = |s: &str| ["cancel", "no longer", "missed", "request"].iter().any(|w| s.contains(w));
    if off(&subject) || low.contains("has been cancel") || low.contains("was cancel") {
        return None;
    }
    let kind = KINDS.iter().find(|(w, _)| subject.contains(w)).or_else(|| KINDS.iter().find(|(w, _)| low.contains(w)))?.1;
    let (starts, ends) = when(&own, first, m.received).or_else(|| when(&m.subject, first, m.received))?;
    (starts > now).then(|| Visit { id: m.id, title: title(&m.subject, kind), starts, ends: ends.unwrap_or(starts + 3600), place: place(&own) })
}

impl App {
    /// Reads the open conversation for one, newest message first.
    pub fn look_for_visit(&mut self) {
        use crate::sorts::Sort;
        self.visit = self.letters.last().filter(|l| l.extra.event.is_none() && !matches!(self.sort_of(&l.mail), Some(Sort::Offers | Sort::Letters | Sort::Social)) && !self.suspects.contains_key(&l.mail.id))
            .and_then(|l| read(&l.mail, &l.body, month_first(), now()));
    }

    pub fn on_calendar(&self) -> Vec<i64> {
        self.store.setting("visits added").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn show_visit(&mut self, tx: &mut Tx) {
        let Some(at) = self.visit.as_ref().map(|v| v.starts) else { return };
        self.open_agenda(tx);
        self.agenda.at = at;
        self.read_agenda();
    }

    pub fn add_visit(&mut self) {
        let Some(v) = self.visit.clone() else { return };
        if !self.uses_calendar() {
            self.use_calendar(true);
        }
        let mut all = self.on_calendar();
        all.retain(|i| *i != v.id);
        all.push(v.id);
        let from = all.len().saturating_sub(300);
        let from_who = self.letters.last().map(|l| format!("From mail with {}: {}", l.mail.address, l.mail.subject)).unwrap_or_default();
        self.add_to_calendar(&v.title, v.starts, v.ends, &v.place, from_who, move |s: &mut Self| {
            s.store.set_setting("visits added", &serde_json::to_string(&all[from..]).unwrap_or_default()).ok();
        });
    }

    /// Opens the calendar's own line for it, to change before it's added.
    pub fn change_visit(&mut self, tx: &mut Tx) {
        let Some(v) = self.visit.clone() else { return };
        let m = self.letters.last().map(|l| l.mail.clone());
        let (notes, account) = m.map(|m| (format!("From mail with {}: {}", m.address, m.subject), m.account)).unwrap_or_default();
        self.plan(crate::diary::Seed { title: v.title, notes, link: format!("letters://message/{}", v.id), account, place: v.place, guests: Vec::new() }, Some((v.starts, false)), tx);
        self.redraft(v.starts, v.ends);
    }
}

/// The appointment, over the message that says so.
pub fn card(app: &App, t: &Theme) -> Option<El> {
    let v = app.visit.as_ref().filter(|v| app.letters.last().is_some_and(|l| l.mail.id == v.id))?;
    // Its header has the day and the buttons.
    if matches!(app.hats.get(&v.id), Some(Some(crate::hat::Hat::Else(_)))) {
        return None;
    }
    let there = app.on_calendar().contains(&v.id);
    let line = [said(v.starts, v.ends, false), v.place.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let buttons = if there {
        row().gap(8.0).items_center().child(icon(&icons::TICK, 15.0).color(t.good)).child(text("On your calendar").font(font(13.0, 600.0)).color(t.soft))
            .child(button(t, "visit-show", "Show", false).on_press(|s: &mut App, tx: &mut Tx| s.show_visit(tx)))
    } else {
        row().gap(8.0).items_center()
            .child(button(t, "visit-add", "Add to Calendar", true).on_press(|s: &mut App| s.add_visit()))
            .child(button(t, "visit-change", "Change First…", false).on_press(|s: &mut App, tx: &mut Tx| s.change_visit(tx)))
    };
    Some(col().key("visit").w_full().mt(14.0).px(16.0).py(13.0).gap(10.0).radius(10.0).fill(t.field)
        .child(row().w_full().gap(11.0).items_center()
            .child(icon(&icons::CALENDAR, 19.0).color(t.accent))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(v.title.clone()).font(font(14.0, 650.0)).color(t.text).truncate().w_full())
                .child(text(line).font(font(13.0, 400.0)).color(t.soft).truncate().w_full())))
        .child(buttons))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(at: i64) -> (i32, u32, u32, u32, u32) {
        let t = LocalTime::at(at * 1000);
        (t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32)
    }

    #[test]
    fn days_and_times_are_read_as_mail_writes_them() {
        let since = at(2026, 12, 29) + 8 * 3600;
        let r = |s: &str| when(s, true, since).map(|(a, e)| (local(a), e.map(|e| (e - a) / 60)));
        for s in ["you have an appointment on 03/22/2027 at 01:00 PM with Dr. Reyes", "Monday, March 22, 2027 at 1:00 PM", "Date: Mar 22nd\nTime: 1pm", "2027-03-22 13:00", "See you at 1:00 PM on March 22.", "22 March 2027, 13:00", "3/22/27 (Mon) 1:00 pm"] {
            assert_eq!(r(s), Some(((2027, 3, 22, 13, 0), None)), "{s}");
        }
        assert_eq!(r("March 22, 2027 1:00 PM to 2:30 PM"), Some(((2027, 3, 22, 13, 0), Some(90))));
        // A zone it names is that zone's time.
        let (a, _) = when("on 03/22/2027 at 01:00 PM MST with", true, since).unwrap();
        assert_eq!(a, crate::imap::days(2027, 3, 22) * DAY + 20 * 3600);
        assert_eq!(when("5/6/2027 at 9:00", false, since).map(|(a, _)| local(a)), Some((2027, 6, 5, 9, 0)));
        for s in ["Paid 12/20/2026 at 1:00 PM", "Call 602-555-0100 at 1:00 PM", "March 22 is the last day", "In 1/2 the time", "Order 03/22/2027"] {
            assert_eq!(r(s), None, "{s}");
        }
    }

    #[test]
    fn only_what_is_confirmed_and_still_to_come_is_offered() {
        let since = at(2026, 12, 29);
        let mail = |subject: &str| Mail { id: 7, account: String::new(), thread: 7, name: String::new(), address: "no-reply@clinic.test".into(), to: String::new(), subject: subject.into(), snippet: String::new(), received: since, seen: true, bulk: false, link: String::new() };
        let body = "Hello,\n\nThis is confirmation that you have scheduled an appointment on 03/22/2027 at 01:00 PM with Dr.\nReyes at Desert Dental.\n\nLocation: 12 Main St, Mesa";
        let v = read(&mail("Appointment Scheduled with Desert Dental (No Reply)"), body, true, since).unwrap();
        assert_eq!((v.title.as_str(), v.place.as_str(), v.ends - v.starts), ("Appointment with Desert Dental", "12 Main St, Mesa", 3600));
        assert_eq!(read(&mail("Your table is set"), "Your reservation: March 3, 2027 at 7:00 PM", true, since).unwrap().title, "Your table is set");
        assert!(read(&mail("Your appointment was canceled"), body, true, since).is_none());
        assert!(read(&mail("Your receipt"), "Paid on 03/22/2027 at 1:00 PM", true, since).is_none());
        assert!(read(&mail("Appointment"), body, true, at(2027, 3, 23)).is_none(), "it's over");
    }
}
