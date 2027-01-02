//! What ordinary mail is about, for a header of its own: a couple of hundred subjects, and a few dozen things that can have
//! happened to each. Both are lists of words in files beside this one, read on this Mac. When it isn't sure it says nothing.

use std::sync::OnceLock;

use crate::craft::{Card, Does, Shape};
use crate::store::Mail;

pub struct Topic {
    pub glyph: &'static str,
    pub name: &'static str,
    color: &'static str,
    scene: &'static str,
    says: Vec<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Plain,
    Good,
    Great,
    Bad,
}

pub struct Moment {
    pub said: &'static str,
    pub tone: Tone,
    says: Vec<&'static str>,
}

fn lines(file: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    file.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split('|').collect())
}

pub fn topics() -> &'static [Topic] {
    static ALL: OnceLock<Vec<Topic>> = OnceLock::new();
    ALL.get_or_init(|| lines(include_str!("scenarios.txt")).filter_map(|p| match p[..] {
        [glyph, name, color, scene, says] => Some(Topic { glyph, name, color, scene, says: says.split(',').collect() }),
        _ => None,
    }).collect())
}

pub fn moments() -> &'static [Moment] {
    static ALL: OnceLock<Vec<Moment>> = OnceLock::new();
    ALL.get_or_init(|| lines(include_str!("moments.txt")).filter_map(|p| match p[..] {
        [said, tone, says] => Some(Moment { said, tone: match tone { "good" => Tone::Good, "great" => Tone::Great, "bad" => Tone::Bad, _ => Tone::Plain }, says: says.split(',').collect() }),
        _ => None,
    }).collect())
}

/// Where whole words are in a text, in small letters. One more "s" still counts.
fn has(text: &str, w: &str) -> Option<usize> {
    text.match_indices(w).find(|(i, _)| {
        let before = text[..*i].chars().next_back();
        let mut after = text[i + w.len()..].chars();
        let next = after.next();
        let solid = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        !(solid(before) && w.starts_with(char::is_alphanumeric)) && (!w.ends_with(char::is_alphanumeric) || !solid(next) || (next == Some('s') && !solid(after.next())))
    }).map(|(i, _)| i)
}

/// Subjects that say little by themselves, so anything else that fits is better.
const VAGUE: [&str; 13] = ["Account", "Message", "Appointment", "Report", "Group", "Trip", "Talk", "Tickets", "Document", "Survey", "App", "City", "Subscription"];
/// What a thief pretends to be about. Only someone who's written before gets a header on one, and it never has a link.
const GUARDED: [&str; 13] = ["Account", "Account security", "Password", "Bank account", "Card", "Loan", "Mortgage", "Crypto", "Tax", "Social Security", "Gift card", "Payroll", "Investments"];

/// Things that run by themselves, and so can fail, go down or come back.
const RUNS: [&str; 20] = ["Code", "Deploy", "Error", "Server", "Backup", "Plugin", "App", "Domain", "Computer", "Storage", "Internet", "Home security", "Power outage", "Electricity", "Exam", "Safety inspection", "Report", "Payout", "Print order", "Charging"];
/// Things that run out.
const ENDS: [&str; 30] = ["Free trial", "Subscription", "Membership", "Rewards", "Insurance", "Domain", "Passport", "Car registration", "Parking", "Park pass", "Prescription", "Card", "Apartment", "Gift card", "Contest", "Auction", "Internet", "Phone plan", "Streaming", "Music plan", "Storage", "Library book", "Benefits", "Survey", "Permission slip", "Account", "Document", "Home security", "Fishing", "Job offer"];
/// Days people get together, which shops like to write about too.
const DAYS: [&str; 9] = ["Birthday", "Wedding", "Party", "Holiday", "Halloween", "Thanksgiving", "Graduation", "Baby", "Memorial"];

/// Whether something like that can happen to it. A birthday doesn't end soon, and a house doesn't fail.
fn fits(t: &Topic, m: &Moment) -> bool {
    let (t, m) = (t.name, m.said);
    if DAYS.contains(&t) {
        return ["invitation", "confirmed", "cancelled", "moved to another day", "postponed", "today", "tomorrow", "coming up", "thank you", "changed"].contains(&m);
    }
    if t == "Weather" || t == "Emergency" {
        return ["warning", "extended", "today", "tomorrow"].contains(&m);
    }
    match m {
        "failed" | "down" | "working again" | "merged" | "published" => RUNS.contains(&t),
        "passed" => RUNS.contains(&t) || t == "Lesson" || t == "Martial arts",
        "ends soon" | "ended" | "renewed" | "renews soon" => ENDS.contains(&t),
        "sold" => ["Sale you made", "Auction", "Home for sale", "Investments"].contains(&t),
        "you were outbid" | "you won" => ["Auction", "Contest"].contains(&t),
        "final score" => ["Soccer", "Football", "Basketball", "Baseball", "Hockey", "Game tickets", "Bowling"].contains(&t),
        "check in now" => ["Flight", "Hotel stay", "Place to stay", "Cruise", "Trip"].contains(&t),
        _ => true,
    }
}

/// What a message is about, and what happened. Its subject counts most, then who wrote it, then how it begins.
pub fn find(name: &str, subject: &str, body: &str) -> Option<(&'static Topic, Option<&'static Moment>)> {
    let (subject, name) = (subject.to_lowercase().replace('’', "'"), name.to_lowercase());
    let start: String = body.chars().take(700).collect::<String>().to_lowercase().replace('’', "'");
    // The longest words say the most. Some only count in the subject, since the start of a message says so much.
    let moment = |text: &str, least: usize, t: Option<&Topic>| moments().iter().filter(|m| t.is_none_or(|t| fits(t, m))).flat_map(|m| m.says.iter().map(move |w| (m, *w))).filter(|(_, w)| w.len() >= least)
        .filter(|(_, w)| has(text, w).is_some_and(|i| !["free ", "if ", "or "].iter().any(|b| text[..i].ends_with(b)))).max_by_key(|(_, w)| w.len()).map(|(m, _)| m);
    let in_subject = moment(&subject, 0, None);
    let best = topics().iter().filter_map(|t| {
        let score = t.says.iter().map(|w| {
            let n = w.len() as i32;
            if has(&subject, w).is_some() { 100 + n } else if has(&name, w).is_some() { 70 + n } else if in_subject.is_some() && w.len() > 8 && has(&start, w).is_some_and(|i| i < 320) { 40 + n } else { 0 }
        }).max().unwrap_or(0);
        (score > 0).then(|| (score - if VAGUE.contains(&t.name) { 35 } else { 0 }, t))
    }).max_by_key(|(s, _)| *s)?;
    (best.0 > 30).then(|| (best.1, moment(&subject, 0, Some(best.1)).or_else(|| moment(&start, 10, Some(best.1)))))
}

/// The header's words: "Dentist visit confirmed", "Auction: you won".
fn title(t: &Topic, m: &Moment) -> String {
    let (name, said) = (t.name, m.said);
    match said {
        "failed" if name == "Error" => return "Something broke".into(),
        "welcome" => return "Welcome".into(),
        "thank you" => return "Thank you".into(),
        _ => {}
    }
    if said.starts_with("you ") || said.starts_with("how ") || said.starts_with("a ") || said.starts_with("new") {
        return format!("{name}: {said}");
    }
    // "Lab results in", not "Lab results results in".
    let first = said.split(' ').next().unwrap_or_default();
    let said = if name.to_lowercase().ends_with(first) { said[first.len()..].trim_start() } else { said };
    format!("{name} {said}").trim_end().to_string()
}

fn number(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    ["confirmation number", "confirmation code", "confirmation #", "reference number", "claim number", "case number", "ticket number", "booking number", "booking reference", "reservation number", "application number", "order number", "order #"].iter().find_map(|w| {
        let at = low.find(w)? + w.len();
        let near: String = low.get(at..)?.chars().take(44).collect();
        near.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).find(|p| (5..=24).contains(&p.len()) && p.chars().filter(char::is_ascii_digit).count() >= 2).map(|s| s.trim_matches('-').to_uppercase())
    })
}

/// The header for a message, or nothing when it isn't clear what it's about.
pub fn card(m: &Mail, body: &str, html: &str, known: bool, now: i64) -> Option<Card> {
    let (t, moment) = find(&m.name, &m.subject, body)?;
    let guarded = GUARDED.contains(&t.name);
    if guarded && !known {
        return None;
    }
    let own: String = crate::claude::own_words(body).chars().take(3000).collect();
    let quiet = t.name == "Memorial" || t.name == "Emergency";
    let when = crate::visit::when(&own, false, m.received).or_else(|| crate::visit::when(&m.subject, false, m.received)).filter(|(s, _)| (m.received - 86_400..m.received + 400 * 86_400).contains(s));
    // A name alone is worth a header only with a day to go with it.
    if moment.is_none() && (when.is_none() || DAYS.contains(&t.name)) {
        return None;
    }
    let tone = moment.map_or(Tone::Plain, |m| m.tone);
    let title = match moment { _ if quiet => m.subject.clone(), Some(x) => title(t, x), None => t.name.into() };
    let color = |n: &str| crate::kinds::COLORS.iter().find(|c| c.0.eq_ignore_ascii_case(n)).map_or(0x1d4ed8, |c| c.1);
    let (a, b) = match tone {
        _ if quiet => (0x3F4754, 0x262B34),
        Tone::Bad => (0x9F2A2A, 0x4A1F33),
        _ => { let a = crate::craft::readable(color(t.color)); (a, crate::craft::darker(a, 0.55)) }
    };
    let mut facts: Vec<(String, String)> = Vec::new();
    if let Some((s, _)) = when {
        facts.push(("When".into(), crate::ui::moment(s)));
        let d = (crate::cal::midnight(s) - crate::cal::midnight(now)).div_euclid(86_400);
        facts.push(("That’s".into(), match d { 0 => "today".into(), 1 => "tomorrow".into(), -1 => "yesterday".into(), d if d > 0 => format!("in {d} days"), d => format!("{} days ago", -d) }));
    }
    let place = crate::visit::place(&own);
    if when.is_some() && !place.is_empty() {
        facts.push(("Where".into(), place));
    }
    let text = format!("{}\n{own}", m.subject);
    if let Some(sum) = crate::money::amount(&text).filter(|_| !quiet) {
        facts.push(("Amount".into(), sum));
    }
    let code = number(&text);
    if let Some(n) = &code {
        facts.push(("Number".into(), n.clone()));
    }
    let mut buttons = Vec::new();
    if let Some(u) = (!guarded).then(|| crate::hat::link_saying(html, &["view details", "view appointment", "see details", "view reservation", "view booking", "manage", "view ticket", "view order", "details", "view"], &m.address)).flatten() {
        buttons.push(("Open on Their Site".to_string(), Does::Open(u)));
    }
    if let Some(n) = code {
        buttons.push(("Copy Number".into(), Does::Copy(n)));
    }
    let seed = m.address.bytes().fold(7_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let place = crate::provider::domain(&m.address);
    Some(Card {
        title, about: if m.name.is_empty() { place.into() } else { format!("{} · {place}", m.name) },
        icon: t.glyph.into(), motion: match tone { _ if quiet => "", Tone::Great => "confetti", Tone::Good => "sway", Tone::Plain => "bob", Tone::Bad => "" }.into(),
        color: (a, b), day: when.map(|(s, _)| s).filter(|_| !quiet), facts, buttons, behind: true,
        scene: (!quiet && tone != Tone::Bad).then(|| (190.0, scene(t.scene, seed))),
        ..Card::default()
    })
}

/// What moves behind a header. Each sender's begins a little differently.
pub fn scene(what: &str, seed: u32) -> Vec<Shape> {
    let r = |i: u32, n: u32| (seed.rotate_left(i % 29).wrapping_mul(2_654_435_761).wrapping_add(i.wrapping_mul(40_503)) >> 7) % n;
    let f = |i: u32, a: f32, b: f32| a + (b - a) * r(i, 1000) as f32 / 1000.0;
    let dot = |i: u32, x: f32, y: f32, size: f32, fade: f32| Shape { what: "circle".into(), x, y, size, fade, seconds: f64::from(f(i + 90, 3.0, 7.0)), ..Shape::default() };
    let falls = |n: u32, to: f32, size: (f32, f32), fade: f32, side: f32| -> Vec<Shape> {
        (0..n).map(|i| Shape { does: "drift".into(), to: [f(i + 40, -side, side), to], seconds: f64::from(f(i + 60, 4.0, 9.0)), ..dot(i, (i as f32 + f(i, 0.0, 0.9)) * 100.0 / n as f32, if to > 0.0 { f(i + 20, -50.0, -10.0) } else { 195.0 + f(i + 20, 0.0, 20.0) }, f(i + 80, size.0, size.1), fade) }).collect()
    };
    let says = |mut s: Shape, what: &str| { s.what = "text".into(); s.says = what.into(); s };
    match what {
        "bubbles" => falls(14, -230.0, (4.0, 15.0), 0.16, 14.0),
        "rain" => falls(26, 250.0, (2.0, 3.5), 0.4, 3.0).into_iter().map(|mut s| { s.seconds *= 0.35; s }).collect(),
        "snow" => falls(24, 240.0, (2.5, 6.0), 0.4, 26.0),
        "leaves" => falls(10, 240.0, (7.0, 12.0), 0.22, 70.0).into_iter().map(|mut s| { s.what = "square".into(); s }).collect(),
        "hearts" => falls(9, -230.0, (12.0, 22.0), 0.32, 18.0).into_iter().map(|s| says(s, "♥")).collect(),
        "notes" => falls(9, -230.0, (15.0, 26.0), 0.34, 26.0).into_iter().enumerate().map(|(i, s)| says(s, if i % 2 == 0 { "♪" } else { "♫" })).collect(),
        "coins" => falls(12, 240.0, (7.0, 13.0), 0.5, 8.0).into_iter().map(|mut s| { s.color = Some(0xFACC15); s }).collect(),
        "balloons" => falls(8, -250.0, (18.0, 30.0), 0.55, 20.0).into_iter().enumerate().map(|(i, mut s)| { s.color = Some([0xFACC15, 0x67E8F9, 0xF9A8D4, 0xA3E635][i % 4]); s }).collect(),
        "confetti" => falls(18, 240.0, (4.0, 8.0), 0.8, 40.0).into_iter().enumerate().map(|(i, mut s)| { s.what = "square".into(); s.color = Some([0xFACC15, 0x67E8F9, 0xF9A8D4, 0xA3E635][i % 4]); s }).collect(),
        "stars" => (0..26).map(|i| Shape { does: "pulse".into(), ..dot(i, f(i, 0.0, 100.0), f(i + 20, 4.0, 180.0), f(i + 80, 1.5, 4.0), 0.6) }).collect(),
        "sparks" => (0..11).map(|i| Shape { does: if i % 2 == 0 { "pulse" } else { "sway" }.into(), ..says(dot(i, f(i, 30.0, 97.0), f(i + 20, 0.0, 150.0), f(i + 80, 9.0, 20.0), 0.35), "✦") }).collect(),
        "sun" => (0..4).map(|i| Shape { does: "pulse".into(), color: Some(0xFACC15), seconds: 4.0 + f64::from(i), ..dot(0, 84.0 - i as f32 * 3.6, 26.0 - i as f32 * 26.0, 46.0 + i as f32 * 52.0, [0.5, 0.17, 0.1, 0.06][i as usize]) }).collect(),
        "rings" => (0..4).map(|i| Shape { does: "pulse".into(), seconds: 3.0 + f64::from(i) * 0.7, ..dot(0, 80.0 - i as f32 * 4.4, 50.0 - i as f32 * 32.0, 40.0 + i as f32 * 64.0, 0.11) }).collect(),
        "waves" => (0..13).map(|i| Shape { does: "bob".into(), ..dot(0, i as f32 * 9.0 - 8.0, 142.0 + (i % 3) as f32 * 9.0, 96.0, 0.09) }).collect(),
        "sky" => (0..5).flat_map(|i| {
            let (x, y, s) = (-14.0, f(i + 20, 6.0, 120.0), f64::from(f(i + 60, 16.0, 30.0)));
            (0..3).map(move |k| Shape { what: "circle".into(), x: x + k as f32 * 2.6, y: y + [5.0, 0.0, 6.0][k as usize], size: [20.0, 28.0, 18.0][k as usize], fade: 0.13, does: "drift".into(), to: [880.0, 0.0], seconds: s, ..Shape::default() })
        }).collect(),
        "road" => (0..9).map(|i| Shape { what: "square".into(), x: i as f32 * 13.0 - 6.0, y: 176.0, size: 5.0, fade: 0.5, does: "drift".into(), to: [-78.0, 0.0], seconds: 1.6, ..Shape::default() }).collect(),
        "beat" => (0..16).map(|i| Shape { what: "square".into(), x: 46.0 + i as f32 * 3.4, y: 96.0 + f(i, 0.0, 40.0), size: f(i + 30, 12.0, 22.0), fade: 0.13, does: "pulse".into(), seconds: f64::from(f(i + 50, 1.2, 2.6)), ..Shape::default() }).collect(),
        "gears" => [(88.0, 20.0, 74.0, 14.0), (78.0, 92.0, 52.0, 10.0), (95.0, 112.0, 38.0, 8.0)].into_iter().map(|(x, y, size, seconds)| Shape { does: "spin".into(), seconds, ..says(dot(0, x, y, size, 0.16), "✹") }).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_whole() {
        let bad = |f: &'static str, n: usize| lines(f).filter(|p| p.len() != n || p.iter().any(|s| s.trim().is_empty())).count();
        assert_eq!((bad(include_str!("scenarios.txt"), 5), bad(include_str!("moments.txt"), 3)), (0, 0));
        let real = topics().iter().map(|t| moments().iter().filter(|m| fits(t, m)).count()).sum::<usize>();
        println!("{real} headers");
        assert!(real > 9_000, "{real}");
        for t in topics() {
            assert!(crate::kinds::COLORS.iter().any(|c| c.0.eq_ignore_ascii_case(t.color)), "{}", t.color);
            assert!(t.scene == "calm" || !scene(t.scene, 9).is_empty(), "{}", t.scene);
            assert!(t.says.iter().all(|s| *s == s.to_lowercase() && s.trim() == *s && !s.contains('’')), "{}", t.name);
        }
    }

    #[test]
    fn each_one_is_found_by_its_own_words() {
        for t in topics() {
            let (got, _) = find("", &format!("About {}", t.says[0]), "").unwrap();
            assert!(got.says.iter().any(|w| has(t.says[0], w).is_some()), "{} got {}", t.name, got.name);
        }
    }

    #[test]
    fn mail_gets_the_right_one() {
        let of = |from: &str, subject: &str, body: &str| find(from, subject, body).map(|(t, m)| m.map_or(t.name.to_string(), |m| title(t, m)));
        for (from, subject, body, is) in [
            ("Smile Co", "Your dentist appointment is confirmed", "", "Dentist visit confirmed"),
            ("Mesa Schools", "Early release: your school bus is delayed", "", "Bus delayed"),
            ("Labs", "Your lab results are ready", "", "Lab results in"),
            ("City Auctions", "You won! Lot number 48", "", "Auction: you won"),
            ("Desert Gym", "Welcome to the gym", "", "Welcome"),
            ("Canyon Vet", "Reminder: vet visit tomorrow at 9", "", "Vet visit tomorrow"),
            ("Insure", "Your claim has been approved", "", "Insurance approved"),
            ("Rentals", "Lease renewal", "", "Apartment renews soon"),
            ("Band", "Tickets are now on sale", "", ""),
            ("Ann", "lunch?", "see you there", ""),
            ("Shop", "Your birthday treat ends soon", "", "Birthday"),
            ("Homes", "Home for sale: your search failed", "", "Home for sale"),
            // A word inside another word isn't it, and neither is a promise in the small print.
            ("Shop", "Our newest plans", "Free cancellation on every booking", ""),
        ] {
            assert_eq!(of(from, subject, body).unwrap_or_default(), is, "{subject}");
        }
    }

    #[test]
    fn what_thieves_copy_needs_someone_known_and_has_no_link() {
        let m = Mail { name: "Your Bank".into(), address: "help@bank.test".into(), subject: "Your bank account is on hold".into(), received: 1_798_000_000, ..Mail::default() };
        let page = "<a href='https://bank.test/x'>View details</a>";
        assert!(card(&m, "", page, false, m.received).is_none());
        let c = card(&m, "", page, true, m.received).unwrap();
        assert!(c.buttons.is_empty() && c.about.ends_with("bank.test"));
        // Nothing dances at a funeral.
        let m = Mail { subject: "Memorial service for Ruth is confirmed".into(), ..m };
        let c = card(&m, "", page, true, m.received).unwrap();
        assert!(c.scene.is_none() && c.motion.is_empty() && c.title == m.subject);
    }
}
