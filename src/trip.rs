//! Trips: the flights, hotels and cars that mail confirms, in order. Airlines and hotels put what they
//! confirm in a form for programs to read inside their mail, and that's what this goes by. Times are
//! the ones on the ticket, by the clock where each thing happens.

use rune::{Color, El, LocalTime, Tx, col, el, icon, row, text};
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
    let mut body = col().w_full().gap(10.0).child(crate::hero::top(app, crate::hero::Scene::Trips, "Trips", match app.trips.len() { 0 => "No trips coming up".to_string(), 1 => "1 trip coming up".into(), n => format!("{n} trips coming up") }));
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
            .children(trip.iter().enumerate().map(|(i, p)| ticket(t, &format!("trip-{n}-{i}"), p, now)));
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

/// One leg or stay as a ticket: where and when on the big part, and the booking code on the stub.
fn ticket(t: &Theme, key: &str, p: &Part, now: i64) -> El {
    let (glyph, c, what) = match p.kind {
        Kind::Flight => (&icons::PLANE, 0x2468B8, "Flight"),
        Kind::Train => (&icons::PLANE, 0x1B7A5C, "Train"),
        Kind::Hotel => (&icons::KEY, 0x8A3FB5, "Stay"),
        Kind::Car => (&icons::KEY, 0xA8540F, "Car"),
    };
    let c = Color::srgb(c);
    let small = |s: String| text(s).font(font(12.0, 500.0)).color(t.soft).truncate();
    let big = |s: String| text(s).font(font(24.0, 750.0)).color(t.text).truncate();
    let at = |s: i64| format!("{}{}", day(s), clock(s));
    let moves = matches!(p.kind, Kind::Flight | Kind::Train);
    let about = match p.kind {
        // Most airlines open check-in a day before.
        Kind::Flight if p.starts > now => format!("Check in from {}", at(p.starts - DAY)),
        Kind::Hotel => p.place.clone(),
        Kind::Car if !p.place.is_empty() => format!("Pick up at {}", p.place),
        _ => String::new(),
    };
    let ends = |from: String, to: String, a: String, b: String| {
        row().w_full().gap(14.0).items_center()
            .child(col().min_w(0.0).gap(1.0).child(big(from)).child(small(a)))
            .child(row().grow(1.0).min_w(40.0).gap(6.0).items_center().a11y_hidden()
                .child(el().grow(1.0).h(2.0).radius(1.0).fill(t.edge)).child(icon(glyph, 20.0).color(t.readable(c))).child(el().grow(1.0).h(2.0).radius(1.0).fill(t.edge)))
            .child(col().min_w(0.0).gap(1.0).items_end().child(big(to)).child(small(b)))
    };
    let (from, to) = p.place.split_once(" to ").unwrap_or((&p.place, ""));
    let main = if moves && !to.is_empty() {
        ends(from.into(), to.into(), at(p.starts), at(p.ends))
    } else {
        let nights = (p.ends.div_euclid(DAY) - p.starts.div_euclid(DAY)).max(0) as usize;
        let hour = |s: i64, or: &str| { let c = clock(s); if c.is_empty() { or.to_string() } else { format!("{or}{}", c.replacen(',', " at", 1)) } };
        col().w_full().gap(8.0).child(big(p.name.clone()).w_full()).child(row().w_full().gap(28.0)
            .child(col().gap(1.0).child(text(day(p.starts)).font(font(15.0, 650.0)).color(t.text)).child(small(hour(p.starts, if p.kind == Kind::Car { "Pick up" } else { "Check in" }))))
            .children((p.ends > p.starts).then(|| col().gap(1.0).child(text(day(p.ends)).font(font(15.0, 650.0)).color(t.text)).child(small(hour(p.ends, if p.kind == Kind::Car { "Back" } else { "Out" })))))
            .children((p.kind == Kind::Hotel && nights > 0).then(|| col().gap(1.0).child(text(nights.to_string()).font(font(15.0, 650.0)).color(t.text)).child(small(if nights == 1 { "night" } else { "nights" }.into())))))
    };
    let code = p.code.clone();
    let id = p.mail;
    // A bite out of the top and the bottom, where the stub tears off.
    let bite = |top: bool| el().pin(Some(-9.0), top.then_some(-9.0), None, (!top).then_some(-9.0)).size(18.0, 18.0).radius(9.0).fill(t.bg).border(1.0, t.edge);
    let stub = (!code.is_empty()).then(|| {
        let (key, code) = (format!("{key}-code"), code.clone());
        row().w(142.0).h_full()
            .child(el().w(1.0).h_full().child(bite(true)).child(bite(false)).child(col().pin(Some(-0.5), Some(16.0), None, Some(16.0)).w(1.5).gap(5.0).clip_rounded(0.0).children((0..14).map(|_| el().size(1.5, 5.0).fill(t.edge)))))
            .child(col().grow(1.0).h_full().center().gap(6.0).child(small("Booking code".into())).child(button(t, &key, &code.clone(), false).help("Copy the booking code").on_press(move |s: &mut App, tx: &mut Tx| {
                tx.copy(code.clone());
                s.say("Copied the booking code");
            })))
    });
    row().key(key.to_string()).role("button").label(format!("{}, {}, {}", p.name, p.place, at(p.starts))).focusable(true).w_full().radius(14.0).clip_rounded(14.0).fill(t.bg).border(1.0, t.edge).hover(t.hover).press_scale(0.995)
        .child(el().w(6.0).h_full().fill(c))
        .child(col().grow(1.0).min_w(0.0).px(18.0).py(14.0).gap(9.0)
            .child(row().w_full().gap(7.0).items_center().child(icon(glyph, 15.0).color(t.readable(c))).child(text(if moves { format!("{what} {}", p.name.trim_start_matches(what).trim()) } else { what.into() }).font(font(12.5, 650.0)).color(t.readable(c))).children((!about.is_empty()).then(|| small(format!("· {about}")).grow(1.0).min_w(0.0))))
            .child(main))
        .children(stub)
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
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
