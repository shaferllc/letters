//! Calendar invitations: enough of iCalendar to show one and to answer it.

use rune::LocalTime;
use serde::{Deserialize, Serialize};

use crate::imap::days;

/// The most of a calendar file to keep, for handing on to a calendar app.
const LONGEST: usize = 64 << 10;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub uid: String,
    /// REQUEST, CANCEL, REPLY and so on.
    pub method: String,
    pub title: String,
    pub place: String,
    pub starts: Option<Time>,
    pub ends: Option<Time>,
    pub organizer: String,
    pub guests: Vec<Guest>,
    pub repeats: bool,
    pub cancelled: bool,
    /// The lines an answer has to repeat as they came.
    pub lines: Vec<String>,
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    pub address: String,
    pub name: String,
    /// ACCEPTED, DECLINED, TENTATIVE or NEEDS-ACTION.
    pub answer: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Time {
    /// Seconds since 1970, shown on this Mac's clock.
    Moment(i64),
    /// A clock reading somewhere, as seconds since 1970 if that clock were UTC, and its time zone.
    Clock(i64, String),
    Day(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Maybe,
    No,
}

impl Answer {
    pub fn word(self) -> &'static str {
        match self {
            Self::Yes => "Accepted",
            Self::Maybe => "Tentative",
            Self::No => "Declined",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Yes => "ACCEPTED",
            Self::Maybe => "TENTATIVE",
            Self::No => "DECLINED",
        }
    }
}

/// A line's name, its parameters and its value.
fn split(line: &str) -> Option<(String, Vec<(String, String)>, &str)> {
    let mut quoted = false;
    let end = line.char_indices().find(|(_, c)| {
        if *c == '"' {
            quoted = !quoted;
        }
        *c == ':' && !quoted
    })?;
    let (head, value) = (&line[..end.0], &line[end.0 + 1..]);
    // Separators inside quotes are part of a name.
    let mut within = false;
    let mut parts = head.split(|c| {
        within ^= c == '"';
        c == ';' && !within
    });
    let name = parts.next()?.to_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_uppercase(), v.trim_matches('"').to_string()))
        .collect();
    Some((name, params, value))
}

fn words(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    crate::message::tidy(&out)
}

fn time(params: &[(String, String)], value: &str) -> Option<Time> {
    let n = |a: usize, b: usize| value.get(a..b)?.parse::<i64>().ok();
    let day = days(n(0, 4)?, n(4, 6)?, n(6, 8)?);
    if value.len() == 8 {
        return Some(Time::Day(day * 86_400));
    }
    let at = day * 86_400 + n(9, 11)? * 3600 + n(11, 13)? * 60;
    let zone = params.iter().find(|(k, _)| k == "TZID").map(|(_, v)| v.clone());
    Some(if value.ends_with('Z') { Time::Moment(at) } else { Time::Clock(at, zone.unwrap_or_default()) })
}

fn mailbox(value: &str) -> String {
    let v = value.trim();
    let v = if v.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("mailto:")) { &v[7..] } else { v };
    v.to_lowercase()
}

/// Reads the first event in a calendar file.
pub fn read(file: &str) -> Option<Event> {
    // Long lines go on over the next ones, which start with a space.
    let flat = file.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut e = Event { file: file.chars().take(LONGEST).collect(), ..Event::default() };
    let mut within: Vec<String> = Vec::new();
    for line in flat.lines() {
        let Some((name, params, value)) = split(line) else { continue };
        match name.as_str() {
            "BEGIN" => within.push(value.to_uppercase()),
            "END" => {
                if within.pop().as_deref() == Some("VEVENT") {
                    break;
                }
            }
            "METHOD" if within.len() == 1 => e.method = value.trim().to_uppercase(),
            _ if within.last().map(String::as_str) != Some("VEVENT") => {}
            "UID" => {
                e.uid = value.trim().into();
                e.lines.push(line.into());
            }
            "SUMMARY" => e.title = words(value),
            "LOCATION" => e.place = words(value),
            "DTSTART" => {
                e.starts = time(&params, value.trim());
                e.lines.push(line.into());
            }
            "DTEND" => {
                e.ends = time(&params, value.trim());
                e.lines.push(line.into());
            }
            "SEQUENCE" | "RECURRENCE-ID" => e.lines.push(line.into()),
            "ORGANIZER" => {
                e.organizer = mailbox(value);
                e.lines.push(line.into());
            }
            "RRULE" => e.repeats = true,
            "STATUS" => e.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            "ATTENDEE" => {
                let of = |k: &str| params.iter().find(|(p, _)| p == k).map(|(_, v)| v.clone()).unwrap_or_default();
                e.guests.push(Guest { address: mailbox(value), name: words(&of("CN")), answer: of("PARTSTAT").to_uppercase() });
            }
            _ => {}
        }
    }
    e.cancelled |= e.method == "CANCEL";
    (!e.uid.is_empty()).then_some(e)
}

impl Event {
    /// Whether it's an invitation to answer.
    pub fn asks(&self) -> bool {
        self.method == "REQUEST" && !self.cancelled && self.organizer.contains('@')
    }

    /// The calendar file that tells the organizer someone's answer.
    pub fn answer(&self, who: &str, name: &str, answer: Answer, now: i64) -> String {
        let t = LocalTime::at_offset(now * 1000, 0);
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_string(),
            "PRODID:-//Letters//EN".into(),
            "VERSION:2.0".into(),
            "METHOD:REPLY".into(),
            "BEGIN:VEVENT".into(),
        ];
        lines.extend(self.lines.iter().cloned());
        lines.push(format!("DTSTAMP:{:04}{:02}{:02}T{:02}{:02}{:02}Z", t.year, t.month, t.day, t.hour, t.minute, t.second));
        let name: String = name.chars().filter(|c| !c.is_control() && *c != '"').collect();
        lines.push(format!("ATTENDEE;PARTSTAT={};CN=\"{name}\":mailto:{who}", answer.code()));
        lines.push("END:VEVENT".into());
        lines.push("END:VCALENDAR".into());
        lines.iter().map(|l| fold(l) + "\r\n").collect()
    }

    /// When it is, in words.
    pub fn when(&self) -> String {
        let Some(from) = &self.starts else { return String::new() };
        let (day, clock, zone) = from.show();
        let mut out = day.clone();
        if !clock.is_empty() {
            out += &format!(", {clock}");
        }
        if let Some((to_day, to_clock, _)) = self.ends.as_ref().map(Time::show) {
            if to_day != day && !to_clock.is_empty() {
                out += &format!(" to {to_day}, {to_clock}");
            } else if !to_clock.is_empty() && to_clock != clock {
                out += &format!(" to {to_clock}");
            }
        }
        if !zone.is_empty() {
            out += &format!(" ({zone})");
        }
        if self.repeats {
            out += ", repeats";
        }
        out
    }
}

/// Splits a line longer than iCalendar allows.
pub fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in line.chars() {
        if n + c.len_utf8() > 73 {
            out += "\r\n ";
            n = 1;
        }
        out.push(c);
        n += c.len_utf8();
    }
    out
}

impl Event {
    pub fn begins(&self) -> Option<i64> {
        self.starts.as_ref().map(Time::moment)
    }

    /// When it's over, by this Mac's clock.
    pub fn finishes(&self) -> Option<i64> {
        let whole = matches!(self.starts, Some(Time::Day(_)));
        self.ends.as_ref().map(Time::moment).or_else(|| self.begins().map(|b| if whole { b + 86_400 } else { b }))
    }
}

impl Time {
    /// Seconds since 1970. A clock somewhere else is taken for one here, which is close enough
    /// to tell whether a day has passed.
    pub fn moment(&self) -> i64 {
        match self {
            Self::Moment(at) => *at,
            Self::Clock(at, _) | Self::Day(at) => at - i64::from(LocalTime::at(at * 1000).offset),
        }
    }

    /// Its day, its time, and its time zone when that isn't this Mac's.
    fn show(&self) -> (String, String, String) {
        let (t, timed, zone) = match self {
            Self::Moment(at) => (LocalTime::at(at * 1000), true, String::new()),
            Self::Clock(at, zone) => {
                let here = std::fs::read_link("/etc/localtime").is_ok_and(|p| p.to_string_lossy().ends_with(zone.as_str()));
                let city = zone.rsplit('/').next().unwrap_or_default().replace('_', " ");
                (LocalTime::at_offset(at * 1000, 0), true, if here { String::new() } else { format!("{city} time") })
            }
            Self::Day(at) => (LocalTime::at_offset(at * 1000, 0), false, String::new()),
        };
        const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
        let n = days(i64::from(t.year), i64::from(t.month), i64::from(t.day));
        let day = format!("{}, {} {}", DAYS[n.rem_euclid(7) as usize], crate::ui::month(t.month), t.day);
        let zone = if zone == " time" { String::new() } else { zone };
        (day, if timed { crate::ui::clock(&t) } else { String::new() }, zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INVITE: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:America/Phoenix\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nDTSTART;TZID=America/Phoenix:20261214T100000\r\nDTEND;TZID=America/Phoenix:20261214T110000\r\nORGANIZER;CN=Dana:mailto:Dana@a.test\r\nUID:abc@google.com\r\nATTENDEE;CN=\"Tom; S: Shafer\";PARTSTAT=NEEDS-ACTION;X=\r\n 0:mailto:tom@example.test\r\nLOCATION:12 Main St\\, Mesa\r\nSEQUENCE:2\r\nSUMMARY:Vet check\r\nBEGIN:VALARM\r\nSUMMARY:no\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn an_invitation_reads_and_can_be_answered() {
        let e = read(INVITE).unwrap();
        assert!(e.asks());
        assert_eq!((e.title.as_str(), e.place.as_str(), e.organizer.as_str()), ("Vet check", "12 Main St, Mesa", "dana@a.test"));
        assert_eq!(e.guests, [Guest { address: "tom@example.test".into(), name: "Tom; S: Shafer".into(), answer: "NEEDS-ACTION".into() }]);
        assert!(e.when().starts_with("Mon, Dec 14, 10:00 AM to 11:00 AM"), "{}", e.when());
        let back = e.answer("tom@example.test", "Tom \"T\r\n\" Shafer", Answer::Yes, 0);
        let r = read(&back).unwrap();
        assert_eq!((r.method.as_str(), r.uid.as_str(), &r.starts), ("REPLY", "abc@google.com", &e.starts));
        assert_eq!(r.guests[0].answer, "ACCEPTED");
        assert!(back.contains("SEQUENCE:2") && back.lines().all(|l| l.len() <= 75));
        assert!(read("BEGIN:VCALENDAR\r\nEND:VCALENDAR").is_none());
    }
}
