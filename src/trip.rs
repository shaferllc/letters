//! Trips: the flights, hotels and cars that mail confirms, in order. Airlines and hotels put what they
//! confirm in a form for programs to read inside their mail, and that's what this goes by. Times are
//! the ones on the ticket, by the clock where each thing happens.

use rune::{El, LocalTime, Tx, col, icon, row, text};
use rune_kit::Kit;
use serde_json::Value;

use crate::app::{App, Page, now, plural};
use crate::home::wide;
use crate::pages::{button, group, opens, soft, title};
use crate::sorts::Sort;
use crate::theme::{Theme, font, icons};

const DAY: i64 = 86_400;
/// A gap this long ends one trip and begins another.
const APART: i64 = 2 * DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Flight,
    Hotel,
    Car,
    Train,
}

/// One leg or stay. Times are clock readings there, as seconds since 1970 if that clock were UTC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub mail: i64,
    pub kind: Kind,
    pub name: String,
    pub place: String,
    pub code: String,
    pub starts: i64,
    pub ends: i64,
}

/// Reads "2027-01-08T15:00:00-07:00" or "2027-01-08" as the clock there says it.
pub fn reading(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r).filter(|w| w.bytes().all(|b| b.is_ascii_digit()))?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    if s.as_bytes()[4] != b'-' || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let clock = match s.as_bytes().get(10) {
        Some(b'T' | b' ') => n(11..13)? * 3600 + n(14..16)? * 60,
        _ => 0,
    };
    (clock < DAY).then(|| crate::imap::days(y, m, d) * DAY + clock)
}

fn word<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    path.iter().try_fold(v, |v, k| match v.get(k) { Some(Value::Array(a)) => a.first(), x => x }).and_then(Value::as_str).unwrap_or_default()
}

/// What a reservation is, whether it says "FlightReservation" or a whole address ending in it.
fn kind(v: &Value) -> Option<Kind> {
    let of = |s: &str| match s.rsplit('/').next()? {
        "FlightReservation" => Some(Kind::Flight),
        "LodgingReservation" => Some(Kind::Hotel),
        "RentalCarReservation" => Some(Kind::Car),
        "TrainReservation" => Some(Kind::Train),
        _ => None,
    };
    match v.get("@type")? {
        Value::String(s) => of(s),
        Value::Array(a) => a.iter().filter_map(Value::as_str).find_map(of),
        _ => None,
    }
}

fn part(v: &Value, k: Kind, mail: i64) -> Option<Part> {
    if word(v, &["reservationStatus"]).ends_with("Cancelled") {
        return None;
    }
    let first = |all: &[&[&str]]| all.iter().map(|p| word(v, p)).find(|s| !s.is_empty()).unwrap_or_default().to_string();
    let code = first(&[&["reservationNumber"], &["reservationId"]]);
    let (name, place, from, to) = match k {
        Kind::Flight => {
            let line = first(&[&["reservationFor", "airline", "iataCode"], &["reservationFor", "airline", "name"]]);
            let number = first(&[&["reservationFor", "flightNumber"]]);
            let number = number.trim_start_matches(line.as_str()).trim();
            let port = |w: &str| first(&[&["reservationFor", w, "iataCode"], &["reservationFor", w, "name"]]);
            (format!("{line} {number}").trim().to_string(), format!("{} to {}", port("departureAirport"), port("arrivalAirport")), first(&[&["reservationFor", "departureTime"]]), first(&[&["reservationFor", "arrivalTime"]]))
        }
        Kind::Train => (first(&[&["reservationFor", "trainName"], &["reservationFor", "trainNumber"]]), format!("{} to {}", first(&[&["reservationFor", "departureStation", "name"]]), first(&[&["reservationFor", "arrivalStation", "name"]])),
            first(&[&["reservationFor", "departureTime"]]), first(&[&["reservationFor", "arrivalTime"]])),
        Kind::Hotel => (first(&[&["reservationFor", "name"]]), [first(&[&["reservationFor", "address", "streetAddress"], &["reservationFor", "address"]]), first(&[&["reservationFor", "address", "addressLocality"]])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
            first(&[&["checkinTime"], &["checkinDate"]]), first(&[&["checkoutTime"], &["checkoutDate"]])),
        Kind::Car => (first(&[&["reservationFor", "rentalCompany", "name"], &["provider", "name"], &["reservationFor", "name"]]), first(&[&["pickupLocation", "name"], &["pickupLocation", "address", "addressLocality"]]), first(&[&["pickupTime"]]), first(&[&["dropoffTime"]])),
    };
    let starts = reading(&from)?;
    let name = if name.is_empty() { match k { Kind::Flight => "Flight", Kind::Hotel => "Hotel", Kind::Car => "Car", Kind::Train => "Train" }.to_string() } else { name };
    Some(Part { mail, kind: k, name, place, code, starts, ends: reading(&to).filter(|e| *e >= starts).unwrap_or(starts) })
}

fn walk(v: &Value, mail: i64, out: &mut Vec<Part>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| walk(x, mail, out)),
        Value::Object(o) => match kind(v) {
            Some(k) => out.extend(part(v, k, mail)),
            None => o.get("@graph").into_iter().for_each(|x| walk(x, mail, out)),
        },
        _ => {}
    }
}

/// The reservations a designed message holds.
pub fn found(html: &str, mail: i64) -> Vec<Part> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find("application/ld+json") {
        rest = &rest[i..];
        let Some(from) = rest.find('>') else { break };
        rest = &rest[from + 1..];
        let end = rest.find("</").unwrap_or(rest.len());
        if let Ok(v) = serde_json::from_str::<Value>(rest[..end].trim()) {
            walk(&v, mail, &mut out);
        }
        rest = &rest[end..];
    }
    out
}

/// Puts parts in order, the newest word on each, in one trip until there's a gap. Parts come newest mail first.
pub fn trips(all: Vec<Part>) -> Vec<Vec<Part>> {
    let mut once: Vec<Part> = Vec::new();
    for p in all {
        // A later message about the same booking is the one that counts.
        let same = |x: &Part| x.kind == p.kind && x.mail != p.mail && !p.code.is_empty() && x.code == p.code && (x.name == p.name || p.kind != Kind::Flight);
        let twin = |x: &Part| x.kind == p.kind && x.name == p.name && x.starts == p.starts;
        if !once.iter().any(|x| same(x) || twin(x)) {
            once.push(p);
        }
    }
    once.sort_by_key(|p| (p.starts, p.ends));
    let mut out: Vec<Vec<Part>> = Vec::new();
    let mut end = i64::MIN;
    for p in once {
        if out.is_empty() || p.starts > end.saturating_add(APART) {
            out.push(Vec::new());
            end = p.ends;
        }
        end = end.max(p.ends);
        if let Some(t) = out.last_mut() {
            t.push(p);
        }
    }
    out
}

/// Now, by this Mac's clock read as if it were UTC, to hold beside the times on a ticket.
fn here(now: i64) -> i64 {
    now + i64::from(LocalTime::at(now * 1000).offset)
}

fn day(at: i64) -> String {
    let t = LocalTime::at_offset(at * 1000, 0);
    format!("{} {}", crate::ui::month(t.month), t.day)
}

fn clock(at: i64) -> String {
    if at.rem_euclid(DAY) == 0 { String::new() } else { format!(", {}", crate::ui::clock(&LocalTime::at_offset(at * 1000, 0))) }
}

impl App {
    pub fn open_trips(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Trips, tx);
        self.stop_pointing();
        self.read_trips();
    }

    pub fn read_trips(&mut self) {
        let mail = self.all_in(Sort::Travel);
        let from = here(now()) - DAY;
        let parts = mail.iter().filter_map(|m| Some(found(&self.store.html(m.id)?, m.id))).flatten().collect();
        self.trips = trips(parts).into_iter().filter(|t| t.iter().any(|p| p.ends >= from)).collect();
        // Whatever says nothing a program can read is still travel mail.
        let told: std::collections::HashSet<i64> = self.trips.iter().flatten().map(|p| p.mail).collect();
        self.travel = mail.into_iter().filter(|m| !told.contains(&m.id) && m.received > now() - 90 * DAY).take(12).collect();
    }
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let mut body = col().w_full().gap(10.0).child(crate::pages::top(t, "Trips", match app.trips.len() { 0 => "No trips coming up".to_string(), 1 => "1 trip coming up".into(), n => format!("{n} trips coming up") }));
    if app.trips.is_empty() {
        body = body.child(soft(t, "No trip is coming up in the mail kept here. Flights, hotels and cars show here in order once an airline or hotel confirms them."));
    }
    let now = here(now());
    for (n, trip) in app.trips.iter().enumerate() {
        let (from, to) = (trip.first().map_or(0, |p| p.starts), trip.iter().map(|p| p.ends).max().unwrap_or(0));
        let place = trip.iter().find(|p| p.kind == Kind::Hotel).map(|p| p.place.rsplit(", ").next().unwrap_or_default().to_string()).filter(|s| !s.is_empty())
            .or_else(|| trip.iter().find(|p| p.kind == Kind::Flight).and_then(|p| Some(p.place.split_once(" to ")?.1.to_string()))).unwrap_or_else(|| "Trip".into());
        let away = (from - now).div_euclid(DAY);
        let soon = if now >= from { "Now".to_string() } else if away == 0 { "Within a day".into() } else { format!("In {}", plural(away as usize, "day")) };
        body = body.child(title(t, &icons::PLANE, &format!("{place}, {} – {}", day(from), day(to))).child(text(soon).font(font(12.5, 600.0)).color(t.accent)))
            .child(group(t, hair, trip.iter().enumerate().map(|(i, p)| {
                let (glyph, what) = match p.kind {
                    Kind::Flight => (&icons::PLANE, format!("{}{}", day(p.starts), clock(p.starts))),
                    Kind::Train => (&icons::PLANE, format!("{}{}", day(p.starts), clock(p.starts))),
                    Kind::Hotel => (&icons::BOX, format!("{} – {}", day(p.starts), day(p.ends))),
                    Kind::Car => (&icons::KEY, format!("{}{}", day(p.starts), clock(p.starts))),
                };
                let more = match p.kind {
                    // Most airlines open check-in a day before.
                    Kind::Flight if p.starts > now => format!("Check in from {}{}", day(p.starts - DAY), clock(p.starts - DAY)),
                    Kind::Hotel => {
                        let (a, b) = (clock(p.starts), clock(p.ends));
                        [(!a.is_empty()).then(|| format!("Check in from{}", a.trim_start_matches(','))), (!b.is_empty()).then(|| format!("out by{}", b.trim_start_matches(',')))].into_iter().flatten().collect::<Vec<_>>().join(", ")
                    }
                    Kind::Car if p.ends > p.starts => format!("Back by {}{}", day(p.ends), clock(p.ends)),
                    _ => String::new(),
                };
                let about = [&p.place, &more].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
                let code = p.code.clone();
                let l = row().key(format!("trip-{n}-{i}")).w_full().px(14.0).py(11.0).gap(14.0).items_center()
                    .child(el_round(t, glyph))
                    .child(col().grow(1.0).min_w(0.0).gap(1.0)
                        .child(text(p.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                        .child(text(about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                    .children((!code.is_empty()).then(|| button(t, &format!("trip-code-{n}-{i}"), &code.clone(), false).help("Copy the booking code").on_press(move |s: &mut App, tx: &mut Tx| {
                        tx.copy(code.clone());
                        s.say("Copied the booking code");
                    })))
                    .child(text(what).font(font(13.0, 600.0)).color(t.text));
                opens(t, l, p.mail, format!("{}, {}", p.name, p.place))
            }).collect()));
    }
    if !app.travel.is_empty() {
        body = body.child(title(t, &icons::LETTER, "Other travel mail")).child(group(t, hair, app.travel.iter().enumerate().map(|(i, m)| {
            opens(t, row().key(format!("travel-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 28.0))
                .child(text(m.subject.clone()).font(font(13.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(crate::ui::when(m.received)).font(font(12.5, 400.0)).color(t.soft)), m.id, m.subject.clone())
        }).collect()));
    }
    let looking = !app.gathering.is_empty();
    body = body.child(row().w_full().mt(8.0).gap(12.0).items_center()
        .child(soft(t, "Times are the ones on the ticket, by the clock there.").grow(1.0).flex_basis(0.0))
        .child(button(t, "trips-look", if looking { "Looking…" } else { "Look Through Older Mail" }, false).on_press(|s: &mut App| if s.gathering.is_empty() {
            s.gather(&["newer_than:1y (itinerary OR \"booking confirmation\" OR \"reservation confirmed\" OR \"check-in\")".into()], &["itinerary".into(), "reservation".into()]);
        })));
    wide(t, kit, "page", body, 760.0)
}

fn el_round(t: &Theme, glyph: &'static rune::Icon) -> El {
    rune::el().size(32.0, 32.0).center().radius(9.0).fill(t.accent.alpha(if t.dark { 0.18 } else { 0.1 })).child(icon(glyph, 17.0).color(t.accent))
}

/// Mail from an airline and a hotel, for the sample and the tests.
#[cfg(any(test, debug_assertions))]
pub fn sample(from: i64) -> (String, String) {
    let iso = |at: i64| {
        let t = LocalTime::at_offset(at * 1000, 0);
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:00-07:00", t.year, t.month, t.day, t.hour, t.minute)
    };
    let flight = |n: &str, a: &str, b: &str, at: i64| format!(r#"{{"@context":"http://schema.org","@type":"FlightReservation","reservationNumber":"K7QX2M","reservationStatus":"http://schema.org/ReservationConfirmed","reservationFor":{{"@type":"Flight","flightNumber":"{n}","airline":{{"@type":"Airline","name":"Sonoran Air","iataCode":"SQ"}},"departureAirport":{{"iataCode":"{a}"}},"arrivalAirport":{{"iataCode":"{b}"}},"departureTime":"{}","arrivalTime":"{}"}}}}"#, iso(at), iso(at + 7200));
    let air = format!("<html><script type=\"application/ld+json\">[{},{}]</script><p>Your trip</p></html>", flight("218", "PHX", "DEN", from + 9 * 3600), flight("SQ 231", "DEN", "PHX", from + 3 * DAY + 17 * 3600));
    let hotel = format!(r#"<div><script type="application/ld+json">{{"@type":"LodgingReservation","reservationNumber":"88120","reservationFor":{{"@type":"LodgingBusiness","name":"Larimer House","address":{{"streetAddress":"1400 Larimer St","addressLocality":"Denver"}}}},"checkinDate":"{}","checkoutDate":"{}"}}</script></div>"#, iso(from + 15 * 3600), iso(from + 3 * DAY + 11 * 3600));
    (air, hotel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trip_is_put_together_from_what_mail_confirms() {
        let from = crate::imap::days(2027, 1, 8) * DAY;
        let (air, hotel) = sample(from);
        let mut all = found(&hotel, 2);
        all.extend(found(&air, 1));
        // The airline says it again.
        all.extend(found(&air, 9));
        let got = trips(all);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].iter().map(|p| (p.kind, p.name.as_str(), p.place.as_str())).collect::<Vec<_>>(), [
            (Kind::Flight, "SQ 218", "PHX to DEN"), (Kind::Hotel, "Larimer House", "1400 Larimer St, Denver"), (Kind::Flight, "SQ 231", "DEN to PHX"),
        ]);
        assert_eq!(got[0][0].starts, from + 9 * 3600, "the clock on the ticket, wherever this runs");
        let far = Part { starts: from + 40 * DAY, ends: from + 40 * DAY, code: "Z".into(), ..got[0][0].clone() };
        assert_eq!(trips(vec![got[0][0].clone(), far]).len(), 2);
    }

    #[test]
    fn what_is_cancelled_or_broken_is_left_out() {
        assert!(found(r#"<script type="application/ld+json">{"@type":"FlightReservation","reservationStatus":"http://schema.org/ReservationCancelled","reservationFor":{"departureTime":"2027-01-08T09:00:00"}}</script>"#, 1).is_empty());
        assert!(found("<script type=\"application/ld+json\">{oops</script>", 1).is_empty() && found("application/ld+json", 1).is_empty() && found("", 1).is_empty());
        assert_eq!((reading("2027-01-08"), reading("Jan 8"), reading("2027-13-08"), reading("é027-01-08T")), (Some(crate::imap::days(2027, 1, 8) * DAY), None, None, None));
    }
}
