//! Bills and deliveries, found in mail by what it says. It's a guess made here on the Mac, so
//! each one leads to its message.

use crate::app::{App, now};
use crate::imap::days;

const BACK: i64 = 45 * 86_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub id: i64,
    pub name: String,
    pub amount: Option<String>,
    /// Seconds since 1970, at the start of the day.
    pub due: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub state: &'static str,
    pub tracking: Option<(String, String)>,
    /// The day it's said to come, at its start.
    pub arrives: Option<i64>,
    /// What mail has said about it and when, oldest first.
    pub steps: Vec<(i64, &'static str)>,
}

impl Delivery {
    pub fn is_here(&self) -> bool {
        self.state == "Delivered"
    }

    /// How it's going, for a line about it: "Arrives Fri, Jan 2", or that it's late.
    pub fn going(&self, now: i64) -> String {
        let today = crate::cal::midnight(now);
        match self.arrives.filter(|_| !self.is_here() && self.state != "Out for delivery") {
            Some(at) if at < today => format!("Late, was due {}", crate::ui::when(at)),
            Some(at) if at == today => "Arrives today".into(),
            Some(at) if at == crate::agenda::plus(today, 1) => "Arrives tomorrow".into(),
            Some(at) => format!("Arrives {}", crate::agenda::said(at, at, true).trim_end_matches(", all day")),
            None => self.state.into(),
        }
    }
}

/// The day a message says a package will come. A range gives its last day.
pub fn arrives(low: &str, received: i64) -> Option<i64> {
    const SAYS: [&str; 16] = ["delivery est", "est. delivery", "est delivery", "estimated delivery", "expected delivery", "scheduled delivery", "delivery date", "arriving", "arrives", "expected by", "get it by", "delivery by", "delivered by", "will be delivered", "expected on", "estimated arrival"];
    const WEEK: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    let came = crate::cal::midnight(received);
    // "Delivery", a word and a colon says it too, whatever the word.
    let named = low.match_indices("delivery ").filter_map(|(i, w)| { let rest = low.get(i + w.len()..)?; let c = rest.find(':').filter(|c| *c <= 10)?; Some(i + w.len() + c + 1) });
    SAYS.iter().filter_map(|s| low.find(s).map(|i| i + s.len())).chain(named).find_map(|from| {
        let near: String = low[from..].chars().take(90).collect();
        // The last day of a few, such as "jan 10th-13th".
        let near = near.split_whitespace().map(|w| {
            let day = |p: &str| (1..=4).contains(&p.len()) && p.starts_with(|c: char| c.is_ascii_digit()) && p.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().is_ok_and(|n| n < 32);
            match w.trim_matches(|c: char| !c.is_alphanumeric()).split_once(['-', '–']) { Some((a, b)) if day(a) && day(b) => b.to_string(), _ => w.to_string() }
        }).collect::<Vec<_>>().join(" ");
        let words: Vec<String> = near.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).filter(|w| !w.is_empty()).take(9).collect();
        let day = (0..words.len()).rev().find_map(|i| crate::visit::day_in(&words[i..], true, received)).map(|(y, m, d, _)| crate::visit::at(y, m, d));
        day.or_else(|| words.iter().take(3).find_map(|w| match w.as_str() {
            "today" => Some(came),
            "tomorrow" => Some(crate::agenda::plus(came, 1)),
            w => WEEK.iter().position(|d| *d == w).map(|d| crate::agenda::plus(came, (d as i64 - crate::agenda::weekday(came)).rem_euclid(7))),
        }))
    }).filter(|at| (0..60 * 86_400).contains(&(at - came)))
}

/// The first dollar amount after some words that announce one, or the first at all.
pub fn amount(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let after = ["amount due", "total due", "balance due", "payment due", "minimum payment", "statement balance", "total"];
    let from = after.iter().filter_map(|w| low.find(w)).find(|i| low[*i..].chars().take(120).any(|c| c == '$'));
    let rest = text.get(from.unwrap_or(0)..).unwrap_or(text);
    let at = rest.find('$')?;
    let sum: String = rest[at + 1..].trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).collect();
    let sum = sum.trim_end_matches(['.', ',']);
    (sum.chars().any(|c| c.is_ascii_digit())).then(|| format!("${sum}"))
}

/// The first date after the word "due", such as `January 14, 2027`, `Jan 14` or `1/14/2027`.
pub fn due(text: &str, received: i64) -> Option<i64> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let low = text.to_lowercase();
    let year = i64::from(rune::LocalTime::at_offset(received * 1000, 0).year);
    for (i, _) in low.match_indices("due") {
        let near: String = low[i..].chars().take(70).collect();
        let words: Vec<&str> = near.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect();
        for (n, w) in words.iter().enumerate() {
            let parts: Vec<i64> = w.trim_matches(|c: char| !c.is_ascii_digit()).split('/').filter_map(|p| p.parse().ok()).collect();
            let found = if let [m, d, rest @ ..] = parts.as_slice() {
                Some((rest.first().map(|y| if *y < 100 { y + 2000 } else { *y }), *m, *d))
            } else {
                let month = MONTHS.iter().position(|m| w.starts_with(m) && w.len() <= 10);
                let day = words.get(n + 1).and_then(|d| d.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok());
                let said = words.get(n + 2).and_then(|y| y.trim_matches('.').parse().ok()).filter(|y| (2000..2100).contains(y));
                month.zip(day).map(|(m, d)| (said, m as i64 + 1, d))
            };
            let Some((y, m, d)) = found.filter(|(_, m, d)| (1..=12).contains(m) && (1..=31).contains(d)) else { continue };
            let at = days(y.unwrap_or(year), m, d) * 86_400;
            // One with no year that's long past means next year's.
            return Some(if y.is_none() && at < received - 60 * 86_400 { days(year + 1, m, d) * 86_400 } else { at });
        }
    }
    None
}

/// A tracking number and the page that follows it.
pub fn tracking(text: &str) -> Option<(String, String)> {
    let low = text.to_lowercase();
    // The Postal Service writes its numbers in groups of four.
    let mut joined: Vec<String> = Vec::new();
    let mut run = false;
    for w in text.split(|c: char| !c.is_ascii_alphanumeric() && c != ' ' && c != '\u{a0}').flat_map(|s| s.split([' ', '\u{a0}']).chain([""])) {
        let four = (2..=4).contains(&w.len()) && w.chars().all(|c| c.is_ascii_digit());
        match joined.last_mut() {
            Some(l) if run && four && l.len() < 22 => l.push_str(w),
            _ => joined.push(w.to_string()),
        }
        run = four && w.len() == 4;
    }
    joined.iter().map(String::as_str).find_map(|w| {
        let digits = w.chars().all(|c| c.is_ascii_digit());
        let page = if w.len() == 18 && w.starts_with("1Z") {
            "https://www.ups.com/track?tracknum="
        } else if digits && (20..=22).contains(&w.len()) && w.starts_with('9') {
            "https://tools.usps.com/go/TrackConfirmAction?tLabels="
        } else if digits && (w.len() == 12 || w.len() == 15) && low.contains("fedex") {
            "https://www.fedex.com/fedextrack/?trknbr="
        } else if digits && w.len() == 10 && low.contains("dhl") {
            "https://www.dhl.com/us-en/home/tracking.html?tracking-id="
        } else {
            return None;
        };
        Some((w.to_string(), format!("{page}{w}")))
    })
}

const PAID: [&str; 10] = ["payment processed", "payment receipt", "received your payment", "thank you for your payment", "payment received", "payment confirmation", "we received your payment", "your payment was received", "payment was successful", "payment successful"];

/// Whether words in small letters say that something's been paid, and isn't owed.
pub fn is_paid(low: &str) -> bool {
    PAID.iter().chain(&["you paid", "successfully charged", "your payment has been", "payment has been processed", "payment has been received", "paid in full", "amount paid"]).any(|w| low.contains(w))
        || low.match_indices("payment of $").any(|(i, _)| { let near: String = low[i..].chars().take(110).collect(); ["posted", "received", "credited", "processed", "was made"].iter().any(|w| near.contains(w)) })
}

/// Whether a subject says it's a bill.
pub fn is_bill(subject: &str) -> bool {
    const YES: [&str; 8] = ["bill is", "statement is", "invoice", "payment due", "amount due", "bill for", "payment reminder", "balance due"];
    let s = subject.to_lowercase();
    YES.iter().any(|w| s.contains(w)) && !PAID.iter().any(|w| s.contains(w))
}

fn state(text: &str) -> Option<&'static str> {
    let has = |any: &[&str]| any.iter().any(|w| text.contains(w));
    if has(&["was delivered", "has been delivered", "been delivered", "delivered:"]) {
        Some("Delivered")
    } else if has(&["out for delivery", "arriving today", "arrives today"]) {
        Some("Out for delivery")
    } else if has(&["has shipped", "have shipped", "is on its way", "is on the way", "shipped:", "your package", "shipment"]) {
        Some("On its way")
    } else {
        None
    }
}

/// What a message says about a package: its number and page, how it's going, and the day it comes.
pub fn ships(m: &crate::store::Mail, body: &str) -> Option<(Option<(String, String)>, &'static str, Option<i64>)> {
    Tells::of(m, body).ships
}

/// What a message says about money and packages. It doesn't change, so it's read once.
#[derive(Clone, Debug)]
pub struct Tells {
    paid: bool,
    /// What it asks for, and by when.
    owes: Option<(Option<String>, Option<i64>)>,
    ships: Option<(Option<(String, String)>, &'static str, Option<i64>)>,
}

impl Tells {
    fn is_nothing(&self) -> bool {
        !self.paid && self.owes.is_none() && self.ships.is_none()
    }

    fn of(m: &crate::store::Mail, body: &str) -> Self {
        let start: String = body.chars().take(4000).collect();
        let text = format!("{}\n{start}", m.subject);
        let (low, subject) = (text.to_lowercase(), m.subject.to_lowercase());
        let any = |s: &str, words: &[&str]| words.iter().any(|w| s.contains(w));
        if any(&subject, &PAID) {
            return Self { paid: true, owes: None, ships: None };
        }
        let owes = (is_bill(&m.subject) || any(&low, &["amount due", "payment due date", "balance due"]))
            && !any(&low, &["thank you for your payment", "payment received", "you paid", "receipt", "payment was successful"]);
        let number = tracking(&text);
        let ships = (number.is_some() || (m.bulk && any(&subject, &["ship", "deliver", "package", "on its way", "arriv"]))).then(|| state(&low)).flatten();
        Self { paid: false, owes: owes.then(|| (amount(&text), due(&text, m.received))), ships: ships.map(|s| (number, s, arrives(&low, m.received))) }
    }
}

impl App {
    pub fn find_money(&mut self) {
        let now = now();
        let mut settled = std::collections::HashSet::new();
        let done: std::collections::HashSet<String> = self.store.setting("money done").and_then(|d| serde_json::from_str(&d).ok()).unwrap_or_default();
        let (mut bills, mut boxes): (Vec<Bill>, Vec<Delivery>) = (Vec::new(), Vec::new());
        let own = self.all_own();
        for (id, at) in self.store.lately_ids(1500).unwrap_or_default() {
            if at < now - BACK {
                break;
            }
            // Most mail says nothing of the kind, and is only looked at once.
            if self.tells.get(&id).is_some_and(Tells::is_nothing) {
                continue;
            }
            let Some(m) = self.store.get(id).ok().flatten() else { continue };
            if self.suspects.contains_key(&m.id) || own.has(&m.account, &m.address) {
                continue;
            }
            if !self.tells.contains_key(&m.id) {
                let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
                self.tells.insert(m.id, Tells::of(&m, &body));
            }
            let tells = &self.tells[&m.id];
            // Word that a payment came answers whatever was asked before it.
            if tells.paid {
                settled.insert(m.name.clone());
                continue;
            }
            if let Some((sum, day)) = &tells.owes
                && bills.iter().all(|b| b.name != m.name) && !settled.contains(&m.name) && !done.contains(&format!("Bill {}", m.id))
                // Without either there's nothing to go by.
                && (sum.is_some() || day.is_some()) && day.is_none_or(|d| d > now - 14 * 86_400)
            {
                bills.push(Bill { id: m.id, name: m.name.clone(), amount: sum.clone(), due: *day });
                continue;
            }
            if let Some((number, state, day)) = tells.ships.clone() {
                // Newest first, so what's there already is the latest word, and this is how it got there.
                match boxes.iter_mut().find(|b| b.tracking == number && (number.is_some() || b.name == m.name)) {
                    Some(b) => {
                        b.arrives = b.arrives.or(day);
                        if b.steps.first().is_none_or(|(_, s)| *s != state) {
                            b.steps.insert(0, (m.received, state));
                        } else if let Some(s) = b.steps.first_mut() {
                            s.0 = m.received;
                        }
                        // The shop's name says more than the carrier's.
                        if crate::sorts::is_carrier(&b.name) && !crate::sorts::is_carrier(&m.name) {
                            b.name.clone_from(&m.name);
                        }
                    }
                    None => boxes.push(Delivery { id: m.id, name: m.name.clone(), subject: m.subject.clone(), state, tracking: number, arrives: day, steps: vec![(m.received, state)] }),
                }
            }
        }
        bills.sort_by_key(|b| b.due.unwrap_or(i64::MAX));
        boxes.sort_by_key(|b| (b.is_here(), if b.is_here() { 0 } else { b.arrives.unwrap_or(i64::MAX) }));
        boxes.truncate(20);
        (self.bills, self.boxes) = (bills, boxes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_dates_and_tracking_numbers_are_found() {
        assert_eq!(amount("Save $5! Amount due: $1,064.12 by"), Some("$1,064.12".into()));
        assert_eq!(amount("Pay $20."), Some("$20".into()));
        assert_eq!(amount("cost $ none"), None);
        let at = days(2026, 12, 20) * 86_400;
        assert_eq!(due("Payment due January 14.", at), Some(days(2027, 1, 14) * 86_400));
        assert_eq!(due("Due date: 12/31/26", at), Some(days(2026, 12, 31) * 86_400));
        assert_eq!(due("due on Jan 5, 2027", at), Some(days(2027, 1, 5) * 86_400));
        assert_eq!(due("due to weather we maybe closed", at), None);
        assert!(tracking("UPS 1Z999AA10123456784 now").unwrap().1.contains("ups.com"));
        let on = |y, m, d| Some(crate::visit::at(y, m, d));
        let came = crate::visit::at(2026, 12, 30) + 9 * 3600;
        for (s, day) in [("estimated delivery: friday, january 2", on(2027, 1, 2)), ("arriving tomorrow by 8 pm", on(2026, 12, 31)), ("arriving friday", on(2027, 1, 1)), ("expected delivery jan 3 - jan 6", on(2027, 1, 6)), ("scheduled delivery 01/04/2027", on(2027, 1, 4)), ("your package was delivered by the door", None), ("arriving soon", None), ("delivery eta: jan 9th-12th x 2", on(2027, 1, 12)), ("delivery note: leave it by the door", None)] {
            assert_eq!(arrives(s, came), day, "{s}");
        }
        let mut b = Delivery { id: 1, name: "Shop".into(), subject: String::new(), state: "On its way", tracking: None, arrives: on(2027, 1, 2), steps: Vec::new() };
        // The year is said only when it isn't this one.
        assert!(b.going(came).starts_with("Arrives Sat, Jan 2"));
        assert_eq!((b.going(crate::visit::at(2027, 1, 2) + 60), b.going(crate::visit::at(2027, 1, 1) + 60)), ("Arrives today".to_string(), "Arrives tomorrow".to_string()));
        assert!(b.going(crate::visit::at(2027, 1, 4)).starts_with("Late"));
        b.state = "Delivered";
        assert_eq!(b.going(came), "Delivered");
        assert_eq!(tracking("USPS 9200 1900 0000 0000 0000 00, soon").unwrap().0, "9200190000000000000000");
        assert!(tracking("Call 9200 1900 or 9111 2222 3333").is_none());
        assert_eq!(arrives("delivery est: jan 10th-13th | 9 rooms", came), on(2027, 1, 13));
        assert!(is_paid("your payment of $20.00 was posted to your account") && !is_paid("your payment of $20.00 is due on friday"));
        assert!(tracking("order 123456789012").is_none() && tracking("FedEx 123456789012").is_some());
    }
}
