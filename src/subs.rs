//! What renews: subscriptions found in receipts, what each costs a year and when it's next.

use rune::Tx;

use crate::app::{App, Page, now};
use crate::receipts::{is_receipt, total};

const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    Week,
    Month,
    Quarter,
    Year,
}

impl Every {
    pub fn word(self) -> &'static str {
        match self {
            Self::Week => "week",
            Self::Month => "month",
            Self::Quarter => "3 months",
            Self::Year => "year",
        }
    }

    fn days(self) -> i64 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 91,
            Self::Year => 365,
        }
    }

    fn times(self) -> f64 {
        match self {
            Self::Week => 52.0,
            Self::Month => 12.0,
            Self::Quarter => 4.0,
            Self::Year => 1.0,
        }
    }

    /// How often, going by the days between two charges.
    fn between(days: i64) -> Option<Self> {
        match days {
            6..=8 => Some(Self::Week),
            26..=35 => Some(Self::Month),
            84..=98 => Some(Self::Quarter),
            350..=380 => Some(Self::Year),
            _ => None,
        }
    }

    /// How often, going by what a receipt says.
    fn said(low: &str) -> Option<Self> {
        let has = |all: &[&str]| all.iter().any(|w| low.contains(w));
        if has(&["per year", "/year", "/yr", "annual", "yearly", "1 year", "every year", "12 months"]) {
            Some(Self::Year)
        } else if has(&["per month", "/month", "/mo", "monthly", "1 month", "every month", "each month"]) {
            Some(Self::Month)
        } else if has(&["quarterly", "every 3 months", "3 months"]) {
            Some(Self::Quarter)
        } else if has(&["per week", "/week", "weekly"]) {
            Some(Self::Week)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sub {
    /// What tells it from the others. A shop that bills for many sends them all from one address.
    pub key: String,
    pub address: String,
    pub name: String,
    /// The newest charge.
    pub id: i64,
    pub at: i64,
    pub cents: i64,
    /// What the one before cost, when that was different.
    pub was: Option<i64>,
    pub every: Every,
    pub next: i64,
    pub charges: usize,
    /// Its time to renew has passed without another receipt.
    pub stopped: bool,
}

impl Sub {
    pub fn a_year(&self) -> i64 {
        (self.cents as f64 * self.every.times()).round() as i64
    }
}

/// A charge: the message, when, how much, and what the message says in lowercase.
#[derive(Clone, Debug)]
pub struct Charge {
    pub id: i64,
    pub at: i64,
    pub cents: i64,
    pub low: String,
}

pub fn cents(sum: &str) -> Option<i64> {
    let n: f64 = sum.trim_start_matches('$').replace(',', "").parse().ok()?;
    (n > 0.0 && n < 100_000.0).then(|| (n * 100.0).round() as i64)
}

pub fn dollars(cents: i64) -> String {
    let whole = (cents / 100).to_string();
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if cents % 100 == 0 { format!("${out}") } else { format!("${out}.{:02}", cents % 100) }
}

/// What a charge goes by: its sender, and the sum too when that sender bills for other people's things.
fn key(address: &str, cents: i64) -> String {
    let d = crate::provider::domain(address);
    let many = ["apple.com", "google.com", "paypal.com"].iter().any(|s| d == *s || d.ends_with(&format!(".{s}")));
    if many { format!("{address} {cents}") } else { address.into() }
}

/// What a sender's charges, newest first, add up to: how often, how much and when next. None when they're just purchases.
fn read(address: &str, name: &str, charges: &[Charge], now: i64) -> Option<Sub> {
    let last = charges.first()?;
    let speaks = ["subscription", "renew", "membership", "your plan", "auto-pay", "autopay", "recurring", "billing period"].iter().any(|w| last.low.contains(w));
    // Two charges near the same size, evenly apart, are a pattern whatever they say.
    let pair = charges[1..].iter().find_map(|c| {
        let every = Every::between((last.at - c.at + DAY / 2) / DAY)?;
        let near = (last.cents - c.cents).abs() * 10 <= last.cents.max(c.cents) * if speaks { 5 } else { 2 };
        near.then_some((every, c))
    });
    let every = match pair {
        Some((e, _)) => e,
        None if speaks => Every::said(&last.low)?,
        None => return None,
    };
    let said = ["renews on", "renews", "next payment", "next billing", "next charge", "renewal date"].iter().find_map(|w| {
        let i = last.low.find(w)?;
        let near: String = last.low[i + w.len()..].chars().take(60).collect();
        // That's midnight in Greenwich, which is still the day before in America. Noon is the same day in both.
        crate::money::due(&format!("due {near}"), last.at).map(|d| d + DAY / 2)
    });
    let next = said.filter(|n| *n > last.at + DAY && *n < last.at + (every.days() + 40) * DAY).unwrap_or(last.at + every.days() * DAY);
    Some(Sub {
        key: key(address, last.cents), address: address.into(), name: name.into(), id: last.id, at: last.at, cents: last.cents,
        was: pair.map(|(_, c)| c.cents).filter(|c| *c != last.cents),
        every, next, charges: charges.len(), stopped: now > next + (every.days() / 5).max(7) * DAY,
    })
}

impl App {
    pub fn open_subs(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Subs, tx);
        self.stop_pointing();
        self.read_subs();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    fn not_subs(&self) -> Vec<String> {
        self.store.setting("not subscriptions").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Goes through the receipts in the mail kept here.
    pub fn read_subs(&mut self) {
        let (now, no, blocked) = (now(), self.not_subs(), crate::junk::blocked(&self.store));
        let mut from: Vec<(String, String, String, Vec<Charge>)> = Vec::new();
        const ABOUT: [&str; 9] = ["receipt", "invoice", "order", "payment", "you paid", "purchase", "billing", "renew", "cancel"];
        let mut ended: Vec<(String, i64)> = Vec::new();
        // A receipt that's been thrown away was still paid.
        for m in self.store.about(&ABOUT, now - 420 * DAY).unwrap_or_default() {
            if self.suspects.contains_key(&m.id) || self.held.contains(&m.id) || blocked.contains(&m.address) || self.is_mine(&m.account, &m.address) {
                continue;
            }
            let subject = m.subject.to_lowercase();
            if subject.contains("cancel") && ["subscription", "membership", "plan"].iter().any(|w| subject.contains(w)) {
                ended.push((m.address.clone(), m.received));
                continue;
            }
            if !is_receipt(&m.subject) && !["has renewed", "was renewed", "has been renewed", "subscription renewed", "renewal confirm"].iter().any(|w| subject.contains(w)) {
                continue;
            }
            let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            let text: String = format!("{}\n{body}", m.subject).chars().take(8000).collect();
            // Money that comes back isn't a charge.
            if subject.contains("refund") {
                continue;
            }
            let Some(cents) = total(&text).as_deref().and_then(cents) else { continue };
            let sent = crate::message::Parsed { name: m.name.clone(), address: m.address.clone(), subject: m.subject.clone(), body, extra: self.store.extra(m.id), bulk: m.bulk, ..Default::default() };
            // One that was thrown away may have been a fake.
            if crate::spam::weigh(&self.store, m.id, &sent).is_some() {
                continue;
            }
            let c = Charge { id: m.id, at: m.received, cents, low: text.to_lowercase() };
            let key = key(&m.address, cents);
            if no.contains(&key) {
                continue;
            }
            match from.iter_mut().find(|(k, ..)| *k == key) {
                Some((.., all)) => all.push(c),
                None => from.push((key, m.address.clone(), m.name.clone(), vec![c])),
            }
        }
        self.subs = from.iter().filter_map(|(_, a, n, all)| read(a, n, all, now)).filter(|s| !ended.iter().any(|(a, at)| *a == s.address && *at > s.at)).collect();
        self.subs.sort_by_key(|s| (s.stopped, s.next));
    }

    /// What the ones still going cost a year.
    pub fn subs_a_year(&self) -> i64 {
        self.subs.iter().filter(|s| !s.stopped).map(Sub::a_year).sum()
    }

    pub fn not_a_sub(&mut self, key: &str) {
        let was = self.store.setting("not subscriptions").unwrap_or_default();
        self.did_settings("Left out a subscription", vec![("not subscriptions", was)], |s, _| s.read_subs());
        let mut all = self.not_subs();
        all.push(key.into());
        self.store.set_setting("not subscriptions", &serde_json::to_string(&all).unwrap_or_default()).ok();
        self.read_subs();
        self.done("Left out from now on");
    }

    /// Finds receipts from the last year on the servers.
    pub fn look_for_subs(&mut self) {
        let raw = |w: &str| format!("subject:({w}) newer_than:400d");
        let gmail = [raw("receipt OR invoice"), raw("renewed OR renewal OR subscription"), raw("payment")];
        self.gather(&gmail, &["receipt".into(), "invoice".into(), "subscription".into()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charge(at: i64, sum: &str, low: &str) -> Charge {
        Charge { id: at, at: at * DAY, cents: cents(sum).unwrap(), low: low.into() }
    }

    #[test]
    fn charges_evenly_apart_are_a_subscription() {
        let s = read("a", "Host", &[charge(100, "$12.00", "receipt"), charge(70, "$10.00", ""), charge(40, "$10.00", "")], 101 * DAY).unwrap();
        assert_eq!((s.every, s.cents, s.was, s.next, s.a_year(), s.stopped), (Every::Month, 1200, Some(1000), 130 * DAY, 14_400, false));
        assert!(read("a", "Shop", &[charge(100, "$12", "receipt"), charge(70, "$90", "")], 101 * DAY).is_none(), "purchases a month apart");
        assert!(read("a", "Shop", &[charge(100, "$12", "order"), charge(88, "$12", "")], 101 * DAY).is_none());
    }

    #[test]
    fn one_receipt_is_enough_when_it_says_so() {
        let s = read("a", "App", &[charge(100, "$99", "your subscription is billed annually. renews on apr 20")], 101 * DAY).unwrap();
        assert_eq!((s.every, s.a_year()), (Every::Year, 9900));
        assert!(read("a", "Shop", &[charge(100, "$99", "thank you for your order. monthly deals inside")], 101 * DAY).is_none());
        let s = read("a", "App", &[charge(100, "$5", "membership, $5 per month")], 160 * DAY).unwrap();
        assert!(s.stopped, "nothing came when it should have");
    }

    #[test]
    fn a_shop_that_bills_for_many_has_each_apart() {
        assert_ne!(key("no_reply@email.apple.com", 1299), key("no_reply@email.apple.com", 299));
        assert_eq!(key("a@pineapple.com", 1299), key("a@pineapple.com", 299));
        let apple = "receipt monthly renews january 28, 2027 $12.99 subtotal $12.99 tax $1.16 apple card $14.15";
        let at = 1_798_480_000 / DAY;
        let s = read("no_reply@email.apple.com", "Apple", &[charge(at, "$14.15", apple)], (at + 1) * DAY).unwrap();
        assert_eq!((s.every, s.next), (Every::Month, crate::imap::days(2027, 1, 28) * DAY + DAY / 2));
    }

    #[test]
    fn money_reads_as_money() {
        assert_eq!([dollars(123_456), dollars(9900), dollars(1_234_500), dollars(5)], ["$1,234.56", "$99", "$12,345", "$0.05"]);
        assert_eq!(cents("$1,215.60"), Some(121_560));
    }
}
