//! Money and home: what's owed back, what can still be returned, trials about to charge, warranties,
//! balances, and the papers for the house, the car and taxes. All found in mail by what it says, here
//! on the Mac. Most mail with these words in it is an advert, so the rules lean toward saying nothing.

use std::collections::{HashMap, HashSet};

use rune::{El, LocalTime, PopupItem, PopupMenu, Tx, col, icon, row, text};
use rune_kit::Kit;

use crate::app::{App, Page, now, plural};
use crate::home::wide;
use crate::imap::days;
use crate::pages::{button, group, opens, soft, title};
use crate::sorts::Sort;
use crate::store::Mail;
use crate::theme::{Theme, font, icons};
use crate::today::Soon;

const DAY: i64 = 86_400;
const BACK: i64 = 420 * DAY;
/// What's kept for a message that says nothing about money.
const NOTHING: &str = "0";
/// How many messages are read before anything is shown. The rest are read a few at a time.
const AT_ONCE: usize = 60;
/// How many days ahead a trial is told of, and how many a return or a trial shows on Today.
const WARN: i64 = 2;
const SHOWS: i64 = 4;
/// Which way mail is read for this. A change to `read` needs another number, or what's kept stays as it was.
const READER: &str = "1";

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Refund,
    Return,
    Trial,
    /// A trial that's over, which hides what was said before it.
    TrialOver,
    Warranty,
    Card,
    House,
    Car,
    Tax,
}

/// Something one message says.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Said {
    pub kind: Kind,
    /// A sum, or how many points.
    pub sum: String,
    /// A day, counted from 1970.
    pub by: Option<i64>,
    /// Whether the day was worked out, not stated.
    pub about: bool,
}

/// That, with the message it's from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    pub mail: Mail,
    pub said: Said,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Bills,
    Owed,
    Trials,
    Boxes,
    Cards,
    Warranties,
    House,
    Car,
    Tax,
}

const TABS: [(Tab, &str); 9] = [
    (Tab::Bills, "Bills"), (Tab::Owed, "Owed Back"), (Tab::Trials, "Trials"), (Tab::Boxes, "Packages"), (Tab::Cards, "Points and Cards"),
    (Tab::Warranties, "Warranties"), (Tab::House, "House"), (Tab::Car, "Vehicle"), (Tab::Tax, "Taxes"),
];

#[derive(Default)]
pub struct Purse {
    pub tab: Tab,
    /// What each message said. A message doesn't change, so it's read once, and kept.
    seen: HashMap<i64, Vec<Said>>,
    loaded: bool,
    /// Messages that say nothing about money, which needn't be fetched again, and what each bill came to.
    dull: HashSet<i64>,
    /// The newest message looked at, and the ones up to there that may still say something.
    upto: i64,
    /// How much is thrown out and how many accounts are locked. When that changes, what was passed over may count again.
    away: (i64, i64),
    live: Vec<i64>,
    sums: HashMap<i64, Option<i64>>,
    /// Just read, and not kept yet.
    fresh: Vec<(i64, String)>,
    /// Older mail that hasn't been read yet.
    pub later: Vec<Mail>,
    pub all: Vec<Thing>,
    /// What each sender's bills have come to, the newest first.
    pub history: HashMap<String, Vec<i64>>,
}

/// Text to go by: lowercase, without links, in sentences.
fn sentences(s: &str) -> Vec<String> {
    let plain: String = s.chars().take(12_000).collect::<String>().to_lowercase().replace('’', "'");
    let plain = plain.split_inclusive(char::is_whitespace).filter(|w| !w.contains("://") && !w.contains("](")).collect::<String>();
    let mut out = Vec::new();
    for line in plain.lines() {
        // A full stop inside a sum or a date doesn't end anything.
        out.extend(line.split(['!', '?', ';']).flat_map(|p| p.split(". ")).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()));
    }
    out
}

/// The first date near the start of some words, as a day counted from 1970.
fn day_in(low: &str, received: i64) -> Option<i64> {
    let year = i64::from(LocalTime::at(received * 1000).year);
    let came = received.div_euclid(DAY);
    let words: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '*')).filter(|w| !w.is_empty()).take(7).collect();
    for (i, w) in words.iter().enumerate() {
        let parts: Vec<Option<i64>> = w.trim_matches('.').split('/').map(|p| p.parse().ok()).collect();
        let (y, m, d) = if let [Some(m), Some(d), rest @ ..] = parts.as_slice() {
            (rest.first().copied().flatten().map(|y| if y < 100 { y + 2000 } else { y }), *m, *d)
        } else {
            let Some(m) = MONTHS.iter().position(|m| w.starts_with(m) && w.len() <= 9 && w.trim_end_matches('.').bytes().all(|b| b.is_ascii_alphabetic())) else { continue };
            let Some(d) = words.get(i + 1).and_then(|d| d.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<i64>().ok()) else { continue };
            (words.get(i + 2).and_then(|y| y.trim_matches('.').parse().ok()).filter(|y| (2000..2100).contains(y)), m as i64 + 1, d)
        };
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            continue;
        }
        let at = days(y.unwrap_or(year), m, d);
        return Some(if y.is_none() && at < came - 60 { days(year + 1, m, d) } else { at });
    }
    None
}

/// The day after the first of some phrases that has one.
fn after(s: &str, phrases: &[&str], received: i64) -> Option<i64> {
    phrases.iter().find_map(|p| s.match_indices(p).find_map(|(i, _)| day_in(&s[i + p.len()..], received)))
}

/// The number just before some words: "30 days", "30-day", "2-year".
fn count(s: &str, unit: &str) -> Option<i64> {
    s.match_indices(unit).find_map(|(i, _)| {
        let before = s[..i].trim_end_matches([' ', '-']);
        let n = &before[before.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |j| j + before[j..].chars().next().map_or(1, char::len_utf8))..];
        n.parse().ok().filter(|n| (1..=400).contains(n))
    })
}

fn dollars(s: &str) -> String {
    let Some(i) = s.find('$') else { return String::new() };
    let n: String = s[i + 1..].trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).collect();
    let n = n.trim_end_matches(['.', ',']);
    if n.chars().any(|c| c.is_ascii_digit()) { format!("${n}") } else { String::new() }
}

fn has(s: &str, any: &[&str]) -> bool {
    any.iter().any(|w| s.contains(w))
}

/// Whether some words are in there as words, not inside others.
fn says(s: &str, any: &[&str]) -> usize {
    let bounded = |i: usize, w: &str| !s[..i].ends_with(char::is_alphanumeric) && !s[i + w.len()..].starts_with(char::is_alphanumeric);
    any.iter().filter(|w| s.match_indices(**w).any(|(i, _)| bounded(i, w))).count()
}

/// How many points or how much a balance says there is.
fn balance(all: &[String]) -> Option<String> {
    for s in all {
        for p in ["points balance", "rewards balance", "reward balance", "gift card balance", "available points", "points available", "current points", "miles balance"] {
            for (i, _) in s.match_indices(p) {
                // Only a number that comes straight after: "can take up to 48 hours" isn't one.
                let rest = s[i + p.len()..].trim_start_matches([' ', ':', '*', '|', '\u{a0}']);
                let rest = rest.strip_prefix("is ").unwrap_or(rest).trim_start_matches([' ', '*']);
                let (money, rest) = rest.strip_prefix('$').map_or((false, rest), |r| (true, r));
                let n: String = rest.chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).collect();
                let n = n.trim_end_matches(['.', ',']);
                if n.bytes().any(|b| b.is_ascii_digit()) {
                    return Some(if money { format!("${n}") } else { format!("{n} {}", if p.starts_with("miles") { "miles" } else { "points" }) });
                }
            }
        }
        if let Some(i) = s.find("you have ") {
            let mut w = s[i + 9..].split_whitespace();
            if let (Some(n), Some(unit)) = (w.next(), w.next())
                && n.bytes().all(|b| b.is_ascii_digit() || b == b',')
                && matches!(unit.trim_end_matches(['.', ',']), "points" | "miles" | "stars")
            {
                return Some(format!("{n} {}", unit.trim_end_matches(['.', ','])));
            }
        }
    }
    None
}

const HOUSE: [&str; 27] = [
    "contractor", "building permit", "permit", "plumber", "plumbing", "roof", "roofing", "hvac", "air conditioning", "hoa", "homeowners", "homeowner's", "home insurance", "mortgage", "escrow",
    "property tax", "landscaping", "driveway", "pool service", "pest control", "water heater", "electrician", "home warranty", "home inspection", "gutters", "remodel", "garage door",
];
const CAR: [&str; 20] = [
    "oil change", "vehicle registration", "registration renewal", "auto insurance", "car insurance", "auto policy", "vehicle service", "service appointment", "tire rotation", "new tires", "smog", "emissions test",
    "license plate", "odometer", "vin", "roadside assistance", "vehicle title", "safety recall", "brake", "alignment",
];
const TAX: [&str; 13] = ["1099", "1099-int", "1099-nec", "1099-misc", "1099-div", "1099-b", "1099-k", "1098", "w-2", "k-1", "tax document", "tax documents", "tax form"];

/// Everything one message says about money and home. `offer` is for adverts and newsletters, where
/// only a balance means anything.
pub fn read(subject: &str, body: &str, received: i64, offer: bool) -> Vec<Said> {
    let own = crate::claude::own_words(body);
    let all = sentences(&format!("{subject}\n{own}"));
    let top = subject.to_lowercase().replace('’', "'");
    let mut out = Vec::new();
    let mut add = |kind: Kind, sum: String, by: Option<i64>, about: bool| out.push(Said { kind, sum, by, about });
    if let Some(b) = balance(&all) {
        add(Kind::Card, b, None, false);
    }
    if offer {
        return out;
    }
    let came = received.div_euclid(DAY);

    // Money on its way back.
    const PROMISE: [&str; 15] = [
        "refund of $", "we'll refund", "we will refund", "have refunded", "we've refunded", "been refunded", "refund has been", "refund was issued", "refund is on", "issued a refund", "issued you a refund",
        "refund to your", "processing your refund", "will be refunded to", "receive your refund",
    ];
    const UNLESS: [&str; 17] = [
        "if ", " may ", "would", "non-refundable", "nonrefundable", "not refundable", "policy", "money-back", "money back", "guarantee", "eligible for", "request a refund", "up to", "tax refund", "can be", "unless", "no refund",
    ];
    let promised = all.iter().find(|s| has(s, &PROMISE) && !has(s, &UNLESS));
    if let Some(s) = promised {
        let sum = Some(dollars(s)).filter(|d| !d.is_empty()).or_else(|| all.iter().filter(|s| s.contains("refund")).map(|s| dollars(s)).find(|d| !d.is_empty())).unwrap_or_default();
        if (!sum.is_empty() || top.contains("refund")) && sum.trim_start_matches('$').replace(',', "").parse::<f64>().map_or(true, |n| n > 0.0) {
            add(Kind::Refund, sum, None, false);
        }
    }

    // How long something can go back.
    if promised.is_none() && (crate::receipts::is_receipt(subject) || has(&top, &["order", "deliver", "shipped", "purchase"])) {
        const BY: [&str; 12] = ["return by", "returned by", "return window closes on", "return window closes", "return window ends", "eligible for return until", "eligible for return through", "returnable until", "returns accepted until", "returns accepted through", "last day to return", "return it by"];
        let stated = all.iter().find_map(|s| after(s, &BY, received));
        let counted = || all.iter().filter(|s| s.contains("return") && !s.contains("business day")).find_map(|s| count(s, "days of").or_else(|| count(s, "days to return")).or_else(|| count(s, "day return")).or_else(|| count(s, "days from")));
        match stated {
            Some(d) => add(Kind::Return, String::new(), Some(d), false),
            None => if let Some(n) = counted() { add(Kind::Return, String::new(), Some(came + n), true) },
        }
    }

    // A trial that charges when it ends.
    if says(&top, &["trial"]) > 0 || all.iter().any(|s| has(s, &["your trial", "your free trial"])) {
        let over = ["trial has ended", "trial ended", "trial has expired", "trial is over"];
        if has(&top, &over) {
            add(Kind::TrialOver, String::new(), None, false);
        } else {
            let ends = ["trial ends on", "trial ends", "trial will end on", "trial will end", "trial expires on", "trial expires", "trial period ends on", "trial period ends"];
            let stated = all.iter().find_map(|s| after(s, &ends, received).or_else(|| if s.contains("trial") { after(s, &["until"], received) } else { None }));
            let left = || all.iter().filter(|s| has(s, &ends) || s.contains("left in your")).find_map(|s| count(s, "day"));
            let begun = || has(&top, &["started", "begins", "begun", "welcome", "activated"]).then(|| all.iter().filter(|s| s.contains("trial")).find_map(|s| count(s, "day"))).flatten();
            let sum = all.iter().filter(|s| has(s, &["charged", "will be billed", "then $", "per month", "/month", "a month", "/year", "per year"])).map(|s| dollars(s)).find(|d| !d.is_empty()).unwrap_or_default();
            if let Some((d, about)) = stated.map(|d| (d, false)).or_else(|| left().or_else(begun).map(|n| (came + n, true))) {
                add(Kind::Trial, sum, Some(d), about);
            }
        }
    }

    // How long something is covered.
    let covers = all.iter().find(|s| s.contains("warranty") && (count(s, "year").is_some() || has(s, &["expires", "valid until", "valid through", "coverage ends", "lifetime"])));
    if says(&top, &["warranty", "protection plan"]) > 0 || (covers.is_some() && crate::receipts::is_receipt(subject)) {
        let stated = covers.and_then(|s| after(s, &["expires on", "expires", "valid until", "valid through", "coverage ends"], received));
        let years = covers.and_then(|s| count(s, "year")).filter(|n| *n <= 50);
        let sum = if covers.is_some_and(|s| s.contains("lifetime")) && years.is_none() { "Lifetime".into() } else { String::new() };
        add(Kind::Warranty, sum, stated.or_else(|| years.map(|n| came + n * 365 + n / 4)), stated.is_none());
    }

    // Papers. The subject says so, or the message does more than once.
    let start = all.iter().take(60).cloned().collect::<Vec<_>>().join("\n");
    for (kind, list) in [(Kind::House, &HOUSE[..]), (Kind::Car, &CAR[..])] {
        // "Griffin Plumbing LLC" is a business someone's writing about.
        let company = says(&top, &["llc", "inc", "corp"]) > 0;
        if (says(&top, list) > 0 && !company) || says(&start, list) >= 3 {
            add(kind, dollars(&top), None, false);
        }
    }
    // Thanks for a gift that was made, and not a campaign asking for one, whose gifts don't count anyway.
    let given = has(&start, &["tax-deductible", "tax deductible"]) && !has(&start, &["not tax", "not deductible", "aren't tax", "are not tax"])
        && has(&start, &["for your donation", "for your gift", "for your contribution", "for your generous", "donation receipt", "your donation of", "your gift of"]);
    if says(&top, &TAX) > 0 || given {
        add(Kind::Tax, all.iter().filter(|s| has(s, &["donation", "contribution", "gift", "amount"])).map(|s| dollars(s)).find(|d| !d.is_empty()).unwrap_or_default(), None, false);
    }
    out
}

/// The year a tax paper is for. Those that come by April are for the year before.
pub fn tax_year(received: i64) -> i32 {
    let t = LocalTime::at(received * 1000);
    t.year as i32 - i32::from(t.month <= 4)
}

/// What a sender's bills usually come to, when the newest is well above it.
pub fn usual(history: &[i64]) -> Option<i64> {
    let (now, before) = history.split_first()?;
    if before.len() < 2 {
        return None;
    }
    let mut b = before.to_vec();
    b.sort_unstable();
    let mid = b[b.len() / 2];
    (*now > mid + mid / 4 && *now >= mid + 1000).then_some(mid)
}

fn day_name(d: i64) -> String {
    let t = LocalTime::at_offset(d * DAY * 1000, 0);
    let year = if t.year == LocalTime::at(now() * 1000).year { String::new() } else { format!(", {}", t.year) };
    format!("{} {}{year}", crate::ui::month(t.month), t.day)
}

pub fn today() -> i64 {
    let n = now();
    (n + i64::from(LocalTime::at(n * 1000).offset)).div_euclid(DAY)
}

impl App {
    pub fn open_purse(&mut self, tab: Tab, tx: &mut Tx) {
        self.turn_to(Page::Purse, tx);
        self.stop_pointing();
        self.purse.tab = tab;
        self.find_money();
        self.read_purse();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    fn purse_done(&self) -> HashSet<String> {
        self.store.setting("money done").and_then(|d| serde_json::from_str(&d).ok()).unwrap_or_default()
    }

    /// Marks something as dealt with, so it isn't brought up again.
    pub fn done_with(&mut self, what: &str, id: i64) {
        let was = self.store.setting("money done").unwrap_or_default();
        self.did_settings(if what == "Bill" { "Marked a bill paid" } else { "Took something off Money and Home" }, vec![("money done", was)], |s, _| {
            s.find_money();
            s.read_purse();
            s.today.looked = 0;
            s.refresh();
        });
        let mut all: Vec<String> = self.store.setting("money done").and_then(|d| serde_json::from_str(&d).ok()).unwrap_or_default();
        all.push(format!("{what} {id}"));
        let from = all.len().saturating_sub(2000);
        self.store.set_setting("money done", &serde_json::to_string(&all[from..]).unwrap_or_default()).ok();
        self.find_money();
        self.read_purse();
        self.today.looked = 0;
    }

    pub fn is_done_with(&self, what: &str, id: i64) -> bool {
        self.purse_done().contains(&format!("{what} {id}"))
    }

    fn read_for_purse(&mut self, m: &Mail) {
        let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
        let offer = matches!(self.sort_of(m), Some(Sort::Offers | Sort::Letters | Sort::Social));
        let said = read(&m.subject, &body, m.received, offer);
        self.purse.fresh.push((m.id, if said.is_empty() { String::new() } else { serde_json::to_string(&said).unwrap_or_default() }));
        self.purse.seen.insert(m.id, said);
    }

    fn keep_read(&mut self) {
        let fresh = std::mem::take(&mut self.purse.fresh);
        if !fresh.is_empty() {
            self.store.keep_purse(&fresh).ok();
        }
    }

    /// Reads some of the older mail that was left for later, and works everything out again after the last of it.
    pub fn read_later(&mut self, tx: &mut Tx) -> bool {
        if self.purse.later.is_empty() {
            return false;
        }
        let from = std::time::Instant::now();
        while from.elapsed().as_millis() < 5 && let Some(m) = self.purse.later.pop() {
            self.read_for_purse(&m);
        }
        self.keep_read();
        let done = self.purse.later.is_empty();
        if done {
            self.read_purse();
            if self.page == Page::Today {
                self.look_at_today();
            }
        }
        tx.wake_at_unix(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) + 40);
        done
    }

    /// Reads what mail says about money and home. Only messages that are new are read.
    pub fn read_purse(&mut self) {
        let now = now();
        let done = self.purse_done();
        if !self.purse.loaded {
            self.purse.loaded = true;
            self.purse.seen = self.store.purse_read(READER).unwrap_or_default().into_iter().filter(|(_, s)| s != NOTHING).map(|(id, s)| (id, if s.is_empty() { Vec::new() } else { serde_json::from_str(&s).unwrap_or_default() })).collect();
        }
        let own = self.all_own();
        let mut things: Vec<Thing> = Vec::new();
        let mut bills: HashMap<String, Vec<i64>> = HashMap::new();
        let (mut new, mut later) = (0, Vec::new());
        // Whatever hasn't been found to say nothing, the first time. After that, only what's new and what had something to say.
        let newest = self.store.newest_id();
        let away = self.store.away();
        if away != self.purse.away {
            (self.purse.away, self.purse.upto) = (away, 0);
        }
        let all = self.store.telling(now - BACK, (self.purse.upto > 0).then_some((self.purse.upto, self.purse.live.as_slice()))).unwrap_or_default();
        self.purse.upto = newest;
        self.purse.live = all.iter().map(|m| m.id).collect();
        for m in all {
            if self.suspects.contains_key(&m.id) || self.held.contains(&m.id) || own.has(&m.account, &m.address) {
                continue;
            }
            if !self.purse.seen.contains_key(&m.id) {
                if new == AT_ONCE {
                    later.push(m);
                    continue;
                }
                new += 1;
                self.read_for_purse(&m);
            }
            if crate::money::is_bill(&m.subject) {
                let store = &self.store;
                let sum = *self.purse.sums.entry(m.id).or_insert_with(|| store.body(m.id).ok().flatten().and_then(|(b, _)| crate::money::amount(&format!("{}\n{b}", m.subject))).as_deref().and_then(crate::subs::cents));
                if let Some(c) = sum {
                    bills.entry(m.name.clone()).or_default().push(c);
                }
            } else if self.purse.seen[&m.id].is_empty() {
                if self.purse.dull.insert(m.id) {
                    self.purse.fresh.push((m.id, NOTHING.into()));
                }
                continue;
            }
            for s in &self.purse.seen[&m.id] {
                things.push(Thing { mail: m.clone(), said: s.clone() });
            }
        }
        self.keep_read();
        self.purse.live.retain(|id| !self.purse.dull.contains(id));
        self.purse.later = later;
        // Mail is newest first, so the first word on each is the one that counts.
        let mut seen: HashSet<String> = HashSet::new();
        things.retain(|t| {
            let (m, s) = (&t.mail, &t.said);
            let key = match s.kind {
                Kind::Trial | Kind::TrialOver => format!("trial {}", m.address),
                Kind::Card => format!("card {}", m.address),
                Kind::Refund => format!("refund {} {}", m.address, if s.sum.is_empty() { &m.subject } else { &s.sum }),
                k => format!("{k:?} {}", m.thread),
            };
            seen.insert(key) && !done.contains(&format!("{:?} {}", s.kind, m.id))
        });
        let day = today();
        things.retain(|t| match t.said.kind {
            Kind::TrialOver => false,
            Kind::Trial | Kind::Return => t.said.by.is_some_and(|d| d >= day),
            Kind::Refund => t.mail.received > now - 120 * DAY,
            _ => true,
        });
        self.purse.all = things;
        self.purse.history = bills;
    }

    /// Trials and returns about to run out, for Today.
    pub fn ends_soon(&self) -> Vec<Soon> {
        let day = today();
        self.purse.all.iter().filter(|t| matches!(t.said.kind, Kind::Trial | Kind::Return)).filter_map(|t| {
            let days = t.said.by? - day;
            let trial = t.said.kind == Kind::Trial;
            (days <= SHOWS).then(|| Soon {
                id: t.mail.id, days, order: 0,
                title: if trial { format!("{}: trial ends", t.mail.name) } else { format!("{}: last day to return", t.mail.name) },
                about: if trial && !t.said.sum.is_empty() { format!("Then {}", t.said.sum) } else { t.mail.subject.clone() }, bill: true,
            })
        }).collect()
    }

    /// Says once when a trial is about to charge.
    pub fn tell_trials(&mut self) {
        if !self.is_told("bills") || self.prefs.hushed(LocalTime::at(now() * 1000).hour) {
            return;
        }
        let day = today();
        let near: Vec<Thing> = self.purse.all.iter().filter(|t| t.said.kind == Kind::Trial && t.said.by.is_some_and(|d| (0..=WARN).contains(&(d - day)))).cloned().collect();
        let mut told: Vec<i64> = self.store.setting("trials told").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let had = told.len();
        for t in near {
            if !told.contains(&t.mail.id) {
                told.push(t.mail.id);
                let when = match t.said.by.unwrap_or(day) - day { 0 => "It ends today".to_string(), 1 => "It ends tomorrow".into(), n => format!("It ends in {n} days") };
                let then = if t.said.sum.is_empty() { String::new() } else { format!(", then {}", t.said.sum) };
                crate::app::post_notice(&format!("trial {}", t.mail.id), &format!("Trial with {}", t.mail.name), &format!("{when}{then}"), t.mail.thread);
            }
        }
        if told.len() > had {
            let from = told.len().saturating_sub(200);
            self.store.set_setting("trials told", &serde_json::to_string(&told[from..]).unwrap_or_default()).ok();
        }
    }

    /// Whether a message is a tax paper, and for which year.
    pub fn tax_of(&self, id: i64) -> Option<i32> {
        self.purse.all.iter().find(|t| t.mail.id == id && t.said.kind == Kind::Tax).map(|t| tax_year(t.mail.received))
    }

    /// Saves a year's tax papers beside its receipts, with a list of them.
    pub fn make_tax_folder(&mut self, year: i32) {
        let Some(dir) = self.receipts_dir() else { return };
        let papers: Vec<Thing> = self.purse.all.iter().filter(|t| t.said.kind == Kind::Tax && tax_year(t.mail.received) == year).cloned().collect();
        let known: Vec<i64> = self.store.receipts().unwrap_or_default().iter().map(|r| r.id).collect();
        let mut rows = Vec::new();
        for t in &papers {
            let r = crate::receipts::Receipt { id: t.mail.id, at: t.mail.received, vendor: t.mail.name.clone(), amount: t.said.sum.clone(), subject: t.mail.subject.clone(), account: t.mail.account.clone(), ..Default::default() };
            if !known.contains(&t.mail.id) {
                self.store.set_receipt(&r).ok();
            }
            rows.push(r);
        }
        let to = dir.join(format!("{year:04}")).join("Tax");
        let made = std::fs::create_dir_all(&to).and_then(|()| std::fs::write(to.join(format!("Tax papers {year}.csv")), crate::receipts::list(&rows)));
        if made.is_err() {
            return self.say("The folder couldn’t be made");
        }
        self.next_receipt();
        if !cfg!(test) {
            std::process::Command::new("/usr/bin/open").arg(&to).spawn().ok();
        }
        self.say(&format!("Saving {} beside your {year} receipts", plural(papers.len(), "tax paper")));
    }

    /// Finds a year of mail about what the open part shows.
    pub fn look_for_money(&mut self) {
        let (gmail, others): (&str, &[&str]) = match self.purse.tab {
            Tab::Bills => ("subject:(bill OR statement OR invoice OR \"payment due\")", &["statement", "bill"]),
            Tab::Owed => ("refund OR \"return window\" OR \"return by\"", &["refund", "return by"]),
            Tab::Trials => ("subject:trial OR \"your trial\"", &["your trial"]),
            Tab::Boxes => ("subject:(shipped OR delivered OR delivery)", &["shipped"]),
            Tab::Cards => ("\"points balance\" OR \"rewards balance\" OR \"gift card balance\"", &["points balance", "gift card balance"]),
            Tab::Warranties => ("subject:warranty OR \"year warranty\"", &["warranty"]),
            Tab::House => ("subject:(contractor OR permit OR roof OR hvac OR hoa OR mortgage OR plumbing OR homeowners)", &["mortgage", "contractor", "hoa"]),
            Tab::Car => ("subject:(registration OR \"auto insurance\" OR \"oil change\" OR \"service appointment\" OR recall)", &["vehicle registration", "auto insurance"]),
            Tab::Tax => ("subject:(1099 OR 1098 OR \"W-2\" OR \"tax document\" OR \"tax form\") OR \"tax-deductible\"", &["1099", "tax document", "tax-deductible"]),
        };
        self.gather(&[format!("({gmail}) newer_than:400d")], &others.iter().map(ToString::to_string).collect::<Vec<_>>());
    }
}

/// The parts of the page, with subscriptions among them, which have a page of their own. The first few are always
/// there, and the rest are behind a button, except the one that's open.
pub fn tabs(app: &App, t: &Theme) -> El {
    use crate::pages::tab as tab_;
    let few = if app.space.get().0 < 960.0 { 3 } else { 4 };
    let on = (app.page == Page::Purse).then_some(app.purse.tab);
    let one = |i: usize| {
        let (tab, name) = TABS[i];
        tab_(t, &format!("purse-{i}"), name, on == Some(tab)).on_press(move |s: &mut App, tx: &mut Tx| s.open_purse(tab, tx))
    };
    let mut all: Vec<El> = (0..TABS.len()).filter(|i| *i < few || on == Some(TABS[*i].0)).map(one).collect();
    all.insert(3, tab_(t, "purse-subs", "Subscriptions", on.is_none()).on_press(|s: &mut App, tx: &mut Tx| s.open_subs(tx)));
    all.push(row().key("purse-more").role("button").label("More kinds").focusable(true).h(28.0).pl(13.0).pr(9.0).gap(4.0).center().radius(7.0).hover(t.hover)
        .child(text("More").font(font(13.0, 600.0)).color(t.soft)).child(icon(&icons::DOWN, 11.0).color(t.soft))
        .on_press(move |_: &mut App, tx: &mut Tx| {
            let menu = TABS.iter().enumerate().skip(few).fold(PopupMenu::new(), |m, (i, (tab, name))| m.item(PopupItem::new(i.to_string(), *name).checked(on == Some(*tab))));
            tx.popup_menu(menu, "purse-more", |s: &mut App, picked, tx| {
                if let Some((tab, _)) = picked.and_then(|p| p.parse::<usize>().ok()).and_then(|i| TABS.get(i)) {
                    s.open_purse(*tab, tx);
                }
            });
        }));
    crate::pages::tabs(t, all)
}

impl App {
    /// What's due and what renews, by the day it will be.
    pub fn money_ahead(&self) -> Vec<crate::hero::Due> {
        let here = crate::cal::midnight(now());
        let bills = self.bills.iter().filter_map(|b| {
            let n = b.due?.div_euclid(DAY) - today();
            (n >= 0).then(|| crate::hero::Due { at: crate::agenda::plus(here, n), cents: b.amount.as_deref().and_then(crate::subs::cents).unwrap_or(0), name: b.name.clone(), renews: false })
        });
        let subs = self.subs.iter().filter(|s| !s.stopped && s.next >= here).map(|s| crate::hero::Due { at: s.next, cents: s.cents, name: s.name.clone(), renews: true });
        bills.chain(subs).collect()
    }
}

/// A line about a message, with what it comes to and something to do.
fn line(app: &App, t: &Theme, key: String, m: &Mail, about: String, aside: (String, bool), then: Option<(&'static str, &'static str, bool)>) -> El {
    let id = m.id;
    let l = row().key(key.clone()).w_full().px(14.0).py(11.0).gap(14.0).items_center()
        .child(crate::ui::avatar(app, &m.address, &m.name, true, 32.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(m.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
            .child(text(about.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
        .children((!aside.0.is_empty()).then(|| text(aside.0).font(font(13.5, 600.0)).color(if aside.1 { t.danger } else { t.text })))
        .children(then.map(|(what, name, strong)| button(t, &format!("{key}-do"), name, strong).on_press(move |s: &mut App| s.done_with(what, id))));
    opens(t, l, id, format!("{}, {about}", m.name))
}

fn left(by: i64, about: bool) -> (String, bool) {
    let n = by - today();
    let said = match n { 0 => "Today".to_string(), 1 => "Tomorrow".into(), n if n < 15 => format!("{n} days left"), _ => day_name(by) };
    (if about { format!("About {said}") } else { said }, n <= WARN)
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let p = &app.purse;
    let of = |k: Kind| p.all.iter().filter(move |x| x.said.kind == k).collect::<Vec<&Thing>>();
    let mut body = col().w_full().gap(8.0);
    let empty = |b: El, s: &str| b.child(soft(t, s));
    match p.tab {
        Tab::Bills => {
            let due: Vec<&crate::money::Bill> = app.bills.iter().collect();
            let whole: i64 = due.iter().filter_map(|b| b.amount.as_deref().and_then(crate::subs::cents)).sum();
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if due.is_empty() { "No bills are waiting".into() } else { format!("{} waiting, {} in all", plural(due.len(), "bill"), crate::subs::dollars(whole)) })).child(tabs(app, t));
            let lines: Vec<El> = due.iter().enumerate().filter_map(|(i, b)| {
                let m = app.store.get(b.id).ok().flatten()?;
                let more = p.history.get(&b.name).and_then(|h| usual(h)).map(|u| format!(" · more than the usual {}", crate::subs::dollars(u))).unwrap_or_default();
                let days = b.due.map(|d| d.div_euclid(DAY) - today());
                let when = match days { None => "No date given".to_string(), Some(n) if n < 0 => format!("{} late", plural(n.unsigned_abs() as usize, "day")), Some(0) => "Due today".into(), Some(1) => "Due tomorrow".into(), Some(_) => format!("Due {}", day_name(b.due.unwrap_or(0).div_euclid(DAY))) };
                Some(line(app, t, format!("bill-{i}"), &m, format!("{when}{more}"), (b.amount.clone().unwrap_or_default(), !more.is_empty() || days.is_some_and(|n| n < 0)), Some(("Bill", "Paid", false))))
            }).collect();
            body = body.children(crate::hero::month_ahead(app, t, hair, &app.money_ahead()));
            body = if lines.is_empty() { empty(body, "Bills show here when mail says what’s due. Paid takes one off, and so does a message saying the payment came.") } else { body.child(group(t, hair, lines)) };
        }
        Tab::Owed => {
            let (back, returns) = (of(Kind::Refund), of(Kind::Return));
            let whole: i64 = back.iter().filter_map(|x| crate::subs::cents(&x.said.sum)).sum();
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if back.is_empty() { "No refunds are on their way".into() } else if whole > 0 { format!("{} on its way back to you", crate::subs::dollars(whole)) } else { format!("{} on the way", plural(back.len(), "refund")) })).child(tabs(app, t));
            if !back.is_empty() {
                body = body.child(group(t, hair, back.iter().enumerate().map(|(i, x)| {
                    let days = (now() - x.mail.received) / DAY;
                    // Banks take up to ten working days.
                    line(app, t, format!("refund-{i}"), &x.mail, format!("{} · promised {}", x.mail.subject, if days == 0 { "today".into() } else { format!("{} ago", plural(days as usize, "day")) }), (x.said.sum.clone(), days > 14), Some(("Refund", "Got It", days > 14)))
                }).collect()));
                body = body.child(soft(t, "Letters can’t see your bank. Press Got It once the money’s there. One that’s taken more than two weeks is in red."));
            }
            if !returns.is_empty() {
                let mut returns = returns;
                returns.sort_by_key(|x| x.said.by);
                body = body.child(title(t, &icons::BOX, "Can still go back")).child(group(t, hair, returns.iter().enumerate().map(|(i, x)| line(app, t, format!("return-{i}"), &x.mail, x.mail.subject.clone(), left(x.said.by.unwrap_or(0), x.said.about), Some(("Return", "Keeping It", false)))).collect()));
            } else if back.is_empty() {
                body = empty(body, "Refunds a shop has promised show here, and how long you have to send things back.");
            }
        }
        Tab::Trials => {
            let mut all = of(Kind::Trial);
            all.sort_by_key(|x| x.said.by);
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if all.is_empty() { "No trials are running".into() } else { format!("{} running", plural(all.len(), "trial")) })).child(tabs(app, t));
            body = if all.is_empty() { empty(body, "A trial shows here once mail says when it ends. You’re told two days before.") } else {
                body.child(group(t, hair, all.iter().enumerate().map(|(i, x)| line(app, t, format!("trial-{i}"), &x.mail, if x.said.sum.is_empty() { x.mail.subject.clone() } else { format!("Then {}", x.said.sum) }, left(x.said.by.unwrap_or(0), x.said.about), Some(("Trial", "Done", false)))).collect()))
            };
        }
        Tab::Boxes => {
            let coming = app.boxes.iter().filter(|b| b.state != "Delivered").count();
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if coming == 0 { "Nothing is on its way".into() } else { format!("{} on the way", plural(coming, "package")) })).child(tabs(app, t));
            let lines: Vec<El> = app.boxes.iter().enumerate().filter_map(|(i, b)| {
                let m = app.store.get(b.id).ok().flatten()?;
                let id = b.id;
                let l = row().key(format!("package-{i}")).w_full().px(14.0).py(11.0).gap(14.0).items_center()
                    .child(crate::ui::avatar(app, &m.address, &m.name, true, 32.0))
                    .child(col().grow(1.0).min_w(0.0).gap(1.0)
                        .child(text(b.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                        .child(row().w_full().py(4.0).child(crate::hero::way(t, b.state).max_w(300.0)))
                        .child(text(if b.steps.len() > 1 { b.steps.iter().map(|(at, s)| format!("{s} {}", crate::ui::when(*at))).collect::<Vec<_>>().join("  →  ") } else { format!("{} · {}", b.subject, crate::ui::when(m.received)) }).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                    .child(text(b.going(now())).font(font(13.0, 600.0)).color(if b.is_here() { t.soft } else { t.accent }))
                    .children(b.tracking.clone().map(|(number, url)| button(t, &format!("package-{i}-track"), "Track", false).help(number).on_press(move |_: &mut App, tx: &mut Tx| {
                        tx.open_url(&url).ok();
                    })));
                Some(opens(t, l, id, format!("{}, {}", b.name, b.state)))
            }).collect();
            body = if lines.is_empty() { empty(body, "Packages show here as shops and carriers write about them.") } else { body.child(group(t, hair, lines)) };
        }
        Tab::Cards => {
            let all = of(Kind::Card);
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if all.is_empty() { "No balances found" } else { "What you have to spend" })).child(tabs(app, t));
            body = if all.is_empty() { empty(body, "Points, miles and gift cards show here when a shop’s mail says how much you have.") } else {
                body.child(group(t, hair, all.iter().enumerate().map(|(i, x)| line(app, t, format!("card-{i}"), &x.mail, format!("As of {}", crate::ui::when(x.mail.received)), (x.said.sum.clone(), false), Some(("Card", "Leave Out", false)))).collect()))
            };
        }
        Tab::Warranties => {
            let all = of(Kind::Warranty);
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if all.is_empty() { "No warranties found".into() } else { plural(all.len(), "warranty").replace("warrantys", "warranties") })).child(tabs(app, t));
            body = if all.is_empty() { empty(body, "Receipts that say how long something is covered show here, and mail about a warranty.") } else {
                body.child(group(t, hair, all.iter().enumerate().map(|(i, x)| {
                    let until = match x.said.by { Some(d) if d < today() => ("Over".to_string(), false), Some(d) => (format!("{}{}", if x.said.about { "To about " } else { "To " }, day_name(d)), false), None => (x.said.sum.clone(), false) };
                    line(app, t, format!("warranty-{i}"), &x.mail, format!("{} · {}", x.mail.subject, crate::ui::when(x.mail.received)), until, Some(("Warranty", "Leave Out", false)))
                }).collect()))
            };
        }
        Tab::House | Tab::Car => {
            let house = p.tab == Tab::House;
            let all = of(if house { Kind::House } else { Kind::Car });
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", if house { "House papers" } else { "Vehicle papers" })).child(tabs(app, t));
            body = if all.is_empty() { empty(body, if house { "Contractors, permits, the mortgage, insurance and repairs gather here." } else { "Service, registration, insurance and recalls gather here." }) } else {
                let what = if house { "House" } else { "Car" };
                body.child(group(t, hair, all.iter().take(60).enumerate().map(|(i, x)| line(app, t, format!("paper-{i}"), &x.mail, x.mail.subject.clone(), (crate::ui::when(x.mail.received), false), Some((what, "Leave Out", false)))).collect()))
            };
        }
        Tab::Tax => {
            let all = of(Kind::Tax);
            let mut years: Vec<i32> = all.iter().map(|x| tax_year(x.mail.received)).collect();
            years.sort_unstable_by_key(|y| std::cmp::Reverse(*y));
            years.dedup();
            body = body.child(crate::hero::top(app, crate::hero::Scene::Money, "Money and Home", "Tax papers")).child(tabs(app, t));
            if years.is_empty() {
                body = empty(body, "W-2s, 1099s, 1098s and receipts for gifts gather here by year, ready to save in one folder.");
            }
            for y in years {
                let some: Vec<&&Thing> = all.iter().filter(|x| tax_year(x.mail.received) == y).collect();
                body = body.child(title(t, &icons::MONEY, &format!("For {y}")).child(button(t, &format!("tax-{y}"), "Save These to a Folder", true).on_press(move |s: &mut App| s.make_tax_folder(y))))
                    .child(group(t, hair, some.iter().enumerate().map(|(i, x)| line(app, t, format!("tax-{y}-{i}"), &x.mail, x.mail.subject.clone(), (x.said.sum.clone(), false), Some(("Tax", "Leave Out", false)))).collect()));
            }
        }
    }
    let looking = !app.gathering.is_empty();
    body = body.child(row().w_full().mt(10.0).gap(12.0).items_center()
        .child(soft(t, "Worked out on this Mac from what mail says, so check anything that matters.").grow(1.0).flex_basis(0.0))
        .child(button(t, "purse-look", if looking { "Looking…" } else { "Look Through a Year of Mail" }, false).on_press(|s: &mut App| if s.gathering.is_empty() { s.look_for_money() })));
    wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: i64 = 1_798_545_600; // December 29, 2026

    fn kinds(subject: &str, body: &str) -> Vec<Kind> {
        read(subject, body, AT, false).into_iter().map(|s| s.kind).collect()
    }

    #[test]
    fn refunds_are_told_from_the_small_print() {
        let r = |s: &str, b: &str| read(s, b, AT, false).into_iter().find(|x| x.kind == Kind::Refund).map(|x| x.sum);
        assert_eq!(r("Your return", "We've received your return. A refund of $42.10 is on its way to your Visa."), Some("$42.10".into()));
        assert_eq!(r("Refund issued", "Your refund has been processed. It can take 5 days.\nTotal: $18.00"), Some(String::new()));
        for no in [
            "Reward Certificates are not refundable or transferable for cash.", "Any charge made to your payment method will be fully refunded.", "This is a non-refundable fee towards your trip.",
            "https://www.stacksocial.test/help?a=Refund-Return-and-Cancellation-Policies", "If you cancel, we will refund $20 to your card.", "Refunds  $0.00 USD", "Sources such as IRS tax refunds do not qualify.",
            "The endpoint is not subscribed to charge.refunded, so nobody hears about them.",
        ] {
            assert_eq!(r("Payout for Dec 29", no), None, "{no}");
        }
    }

    #[test]
    fn returns_and_trials_have_their_day() {
        let day = AT.div_euclid(DAY);
        let by = |s: &str, b: &str, k: Kind| read(s, b, AT, false).into_iter().find(|x| x.kind == k).and_then(|x| Some((x.by?, x.about)));
        assert_eq!(by("Your order was delivered", "Return window closes on Jan 28, 2027.", Kind::Return), Some((days(2027, 1, 28), false)));
        assert_eq!(by("Thank you for your order", "You can return items within 30 days of delivery.", Kind::Return), Some((day + 30, true)));
        assert_eq!(by("New rugs", "You can return items within 30 days of delivery.", Kind::Return), None, "an advert isn't an order");
        assert_eq!(by("Your Observe trial ends in 3 days", "Trial update\nYour free trial ends on Jan 1, 2027. After that it moves to Free.", Kind::Trial), Some((days(2027, 1, 1), false)));
        assert_eq!(by("Your 5-day dply trial has started", "Hello!\nThe Workspace is on a 5-day trial of Pro, until Fri, Jan 2, 2027 6:33 PM.", Kind::Trial), Some((days(2027, 1, 2), false)));
        assert_eq!(by("Your trial has started", "Enjoy your 14-day trial.", Kind::Trial), Some((day + 14, true)));
        assert_eq!(kinds("Your Observe trial has ended", "Your account is now on the Free plan."), [Kind::TrialOver]);
        assert!(kinds("5 shortcuts for the busiest month", "That free trial from October renews on the 31st. Get a reminder.").is_empty());
        let s = read("Your trial is about to end", "Your trial ends January 3. You will be charged $12.99 per month.", AT, false);
        assert_eq!((s[0].kind, s[0].sum.as_str()), (Kind::Trial, "$12.99"));
    }

    #[test]
    fn balances_warranties_and_papers() {
        let b = |s: &str| read("Hi", s, AT, true).into_iter().next().map(|x| x.sum);
        assert_eq!(b("Points balance: 12,340"), Some("12,340 points".into()));
        assert_eq!(b("Your gift card balance is $25.50."), Some("$25.50".into()));
        assert_eq!(b("You have 85 stars."), Some("85 stars".into()));
        assert_eq!(b("Rewards balance can take up to 48 hours to update"), None);
        assert_eq!(b("Boost your points balance now!"), None);
        let w = read("Receipt for your order", "Water heater\nIncludes a 6-year warranty.", AT, false);
        assert!(w.iter().any(|x| x.kind == Kind::Warranty && x.by == Some(AT.div_euclid(DAY) + 6 * 365 + 1)));
        assert!(kinds("Fwd: form", "Include ship to details (needed for all warranty requests)").is_empty());
        assert!(kinds("Rainstamp Warranty Pamphlet", "Please find attached a warranty pamphlet").contains(&Kind::Warranty));
        assert_eq!(kinds("Building permit approved", "See attached."), [Kind::House]);
        assert_eq!(kinds("Vehicle registration renewal", "Due soon."), [Kind::Car]);
        assert!(kinds("City Guide change request: Griffin Plumbing LLC", "Please update the listing.").is_empty());
        assert!(kinds("I’m asking for your support", "Chip in before the deadline. Thank you! Contributions are not tax-deductible.").is_empty());
        assert_eq!(kinds("Thanks!", "Thank you for your gift of $50. It is tax-deductible."), [Kind::Tax]);
        assert!(kinds("Re: proofing the roofline story", "Looks good").is_empty(), "words inside others don't count");
        assert_eq!(kinds("Your 1099-INT is ready", "Sign in to see it."), [Kind::Tax]);
        assert!(read("Your 1099 discount", "Sale!", AT, true).is_empty());
        // January's papers are for the year before.
        assert_eq!((tax_year(AT), tax_year(AT + 30 * DAY)), (2026, 2026));
    }

    #[test]
    fn a_bill_is_unusual_only_against_its_own_past() {
        assert_eq!(usual(&[18_000, 12_000, 12_500, 11_900]), Some(12_000));
        assert_eq!(usual(&[12_600, 12_000, 12_500]), None);
        assert_eq!(usual(&[1_400, 900, 900]), None, "a few dollars isn't worth saying");
        assert_eq!(usual(&[18_000, 12_000]), None);
        assert!(read("", "", 0, false).is_empty() && count("day", "day").is_none() && count("é30 days", "days") == Some(30));
    }
}
