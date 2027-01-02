//! What a message is about, so mail that isn't from people sorts itself.

use std::collections::HashMap;

use rune::Tx;

use crate::app::{App, Shelf, plural};
use crate::store::{Change, Mail, Store};
use crate::tabs::Tab;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    Orders,
    Deliveries,
    Bills,
    Travel,
    SignIns,
    Systems,
    Social,
    Letters,
    Offers,
    Updates,
    /// One someone made, by its name.
    Own(&'static str),
}

/// A name kept for as long as the app runs, once however often it's asked for.
fn kept(name: &str) -> &'static str {
    static ALL: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(n) = all.iter().find(|n| **n == name) {
        return n;
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    all.push(n);
    n
}

impl Sort {
    pub const EACH: [Self; 10] = [
        Self::Orders, Self::Deliveries, Self::Bills, Self::Travel, Self::SignIns, Self::Systems, Self::Social, Self::Letters, Self::Offers,
        Self::Updates,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Orders => "Orders",
            Self::Deliveries => "Deliveries",
            Self::Bills => "Bills",
            Self::Travel => "Travel",
            Self::SignIns => "Sign-ins",
            Self::Systems => "Systems",
            Self::Social => "Social",
            Self::Letters => "Newsletters",
            Self::Offers => "Offers",
            Self::Updates => "Updates",
            Self::Own(name) => name,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Orders => "orders",
            Self::Deliveries => "deliveries",
            Self::Bills => "bills",
            Self::Travel => "travel",
            Self::SignIns => "signins",
            Self::Systems => "systems",
            Self::Social => "social",
            Self::Letters => "newsletters",
            Self::Offers => "offers",
            Self::Updates => "updates",
            Self::Own(name) => name,
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        // One's own begins with a capital, which none of these does.
        Self::EACH.into_iter().find(|s| s.word() == word).or_else(|| word.starts_with(char::is_uppercase).then(|| Self::Own(kept(word))))
    }

    /// Days this kind stays in the inbox to begin with. The rest stay until someone says.
    fn days(self) -> i64 {
        if matches!(self, Self::Offers | Self::Social | Self::Deliveries) { 7 } else { 0 }
    }
}

const SOCIAL: [&str; 14] = [
    "facebookmail.com", "facebook.com", "linkedin.com", "instagram.com", "x.com", "twitter.com", "reddit.com", "redditmail.com",
    "nextdoor.com", "pinterest.com", "tiktok.com", "youtube.com", "discord.com", "meetup.com",
];
/// Whether a name is a carrier's, not a shop's.
pub fn is_carrier(name: &str) -> bool {
    let n = name.to_lowercase();
    ["ups", "fedex", "usps", "dhl", "ontrac", "lasership"].iter().any(|c| n.split(|c: char| !c.is_alphanumeric()).any(|w| w == *c))
}

const SHIPPERS: [&str; 6] = ["ups.com", "fedex.com", "usps.com", "dhl.com", "ontrac.com", "lasership.com"];
const TRAVEL: [&str; 14] = [
    "airbnb.com", "vrbo.com", "booking.com", "expedia.com", "aa.com", "southwest.com", "delta.com", "united.com", "alaskaair.com",
    "marriott.com", "hilton.com", "hyatt.com", "tripit.com", "amtrak.com",
];
const SYSTEMS: [&str; 16] = [
    "github.com", "gitlab.com", "sentry.io", "flareapp.io", "laravel.com", "vercel.com", "netlify.com", "digitalocean.com",
    "pingdom.com", "uptimerobot.com", "ohdear.app", "bugsnag.com", "circleci.com", "npmjs.com", "statuspage.io", "atlassian.net",
];

fn from(domain: &str, all: &[&str]) -> bool {
    all.iter().any(|d| domain == *d || domain.strip_suffix(d).is_some_and(|rest| rest.ends_with('.')))
}

/// What a message that isn't from a person is about. `list` says it can be unsubscribed from.
pub fn guess(subject: &str, snippet: &str, address: &str, list: bool) -> Sort {
    let subject = subject.to_lowercase();
    let domain = crate::provider::domain(address).to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| subject.contains(w));
    // Selling comes first, because it borrows the words of everything else.
    let deal = |s: &str| {
        ["% off", "sale", "deal", "save $", "save up to", "coupon", "promo", "last chance", "limited time", "free shipping", "free delivery", "ends tonight", "ends today", "bogo", "gift guide", "clearance"]
            .iter()
            .any(|w| s.contains(w))
    };
    let own = says(&["your order", "order #", "your receipt", "your bill", "invoice", "statement", "shipped", "delivered", "confirmation"]);
    if list && !own && deal(&subject) {
        return Sort::Offers;
    }
    if says(&["verification code", "security code", "sign-in", "sign in", "log in", "login", "password", "passcode", "verify your", "two-factor", "2fa", "new device", "security alert", "one-time"]) {
        return Sort::SignIns;
    }
    // Money that's on its way isn't a package.
    if !from(&domain, &SHIPPERS) && !subject.contains("domain") && says(&["your transfer", "scheduled transfer", "transfer is", "direct deposit", "deposit is", "deposited", "withdrawal", "zelle", "ach transfer", "wire transfer"]) {
        return Sort::Bills;
    }
    // Something to watch or sign up for borrows the words of whatever it's about.
    if list && says(&["webinar", "[on demand]", "on-demand", "webcast", "register now", "save your seat", "virtual event", "ebook", "e-book", "whitepaper"]) {
        return Sort::Letters;
    }
    if from(&domain, &SHIPPERS) || says(&["shipped", "out for delivery", "delivered", "tracking number", "on its way", "on the way", "your package", "arriving", "delivery update"]) {
        return Sort::Deliveries;
    }
    if from(&domain, &SYSTEMS) || says(&["exception", "error", "failed", "failure", "is down", "is back up", "not reaching", "not responding", "unreachable", "timed out", "cron", "incident", "outage", "deploy", "build ", "alert:", "critical", "expires", "ssl certificate"]) {
        // A payment that failed is about money.
        if !says(&["payment", "invoice", "receipt", "billing"]) {
            return Sort::Systems;
        }
    }
    if says(&["invoice", "your bill", "bill is", "statement", "payment due", "past due", "autopay", "payment", "amount due", "renewal", "subscription will", "billing"]) {
        return Sort::Bills;
    }
    if says(&["order", "receipt", "refund", "purchase", "you paid", "your return"]) {
        return Sort::Orders;
    }
    // Whole words, or a TestFlight invitation is a trip.
    let words: Vec<&str> = subject.split(|c: char| !c.is_alphanumeric() && c != '-').collect();
    let trip = ["flight", "flights", "boarding", "itinerary", "reservation", "reservations", "hotel", "check-in", "booking"].iter().any(|w| words.contains(w)) || says(&["your trip"]);
    if trip || from(&domain, &TRAVEL) && !list {
        return Sort::Travel;
    }
    if from(&domain, &SOCIAL) {
        return Sort::Social;
    }
    match list {
        true if deal(&snippet.to_lowercase()) => Sort::Offers,
        true => Sort::Letters,
        false => Sort::Updates,
    }
}

/// A category being named, and what goes in it.
pub struct Naming {
    pub name: rune::TextEdit,
    pub address: String,
    pub ids: Vec<i64>,
    /// Only these messages, and not whatever else their sender writes.
    pub one: bool,
}

/// Every category, to pick one. `what` begins what a pick says.
pub fn menu(app: &App, what: &str, now: Option<Sort>) -> rune::PopupMenu {
    let own = app.own_sorts.len();
    let mut m = rune::PopupMenu::new();
    for (i, s) in app.sorts().into_iter().enumerate() {
        if i == own && own > 0 {
            m = m.separator();
        }
        m = m.item(rune::PopupItem::new(format!("{what} {}", s.word()), s.name()).checked(Some(s) == now));
    }
    m.separator().item(rune::PopupItem::new(format!("{what} new"), "New Category…"))
}

/// Categories for a sender, with just the one message below.
pub fn whole_menu(app: &App, m: &Mail) -> rune::PopupMenu {
    let now = app.sort_of(m);
    let one = app.sorted_one.contains_key(&m.id);
    let mut out = menu(app, "sort", now.filter(|_| !one)).separator().submenu("Only This Message", menu(app, "sort-one", now.filter(|_| one)));
    if one || app.sorted.contains_key(&m.address) {
        out = out.item(rune::PopupItem::new("sort auto", "Let Letters Decide"));
    }
    out
}

/// Does what was picked in one of these. False when it was something else.
pub fn picked(s: &mut App, m: &Mail, what: &str, tx: &mut Tx) -> bool {
    let (one, word) = match (what.strip_prefix("sort-one "), what.strip_prefix("sort ")) {
        (Some(w), _) => (true, w),
        (_, Some(w)) => (false, w),
        _ => return false,
    };
    match word {
        "new" => {
            s.show(m.thread, tx);
            s.naming = Some(Naming { name: rune::TextEdit::new(""), address: m.address.clone(), ids: vec![m.id], one });
            tx.focus("naming", false);
        }
        "auto" => {
            s.sort_these(&[m.id], None);
            s.sort_sender(&m.address, None);
        }
        w if one => s.sort_these(&[m.id], Sort::of(w)),
        w => {
            s.sorted_one.remove(&m.id);
            s.sort_sender(&m.address, Sort::of(w));
        }
    }
    true
}

impl App {
    pub fn kept_sorts(store: &Store) -> HashMap<String, String> {
        store.setting("sorts").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// A message's category. Mail from people and invitations have none.
    pub fn sort_of(&self, m: &Mail) -> Option<Sort> {
        if self.invites.contains_key(&m.id) {
            return None;
        }
        if let Some(s) = self.sorted_one.get(&m.id).and_then(|w| Sort::of(w)) {
            return Some(s);
        }
        if let Some(s) = self.sorted.get(&m.address).and_then(|w| Sort::of(w)) {
            return Some(s);
        }
        (self.tab_of(m) == Tab::Rest).then(|| {
            if let Some(s) = self.taken(m) {
                return s;
            }
            // Read once for each message, since every list asks.
            let list = self.leavable.contains(&m.id);
            let key = (list, m.subject.len(), m.snippet.len());
            let mut kept = self.guessed.borrow_mut();
            match kept.get(&m.id) {
                Some((k, s)) if *k == key => *s,
                _ => {
                    let s = guess(&m.subject, &m.snippet, &m.address, list);
                    kept.insert(m.id, (key, s));
                    s
                }
            }
        })
    }

    /// The categories there are: one's own first, then the ones Letters knows.
    pub fn sorts(&self) -> Vec<Sort> {
        self.own_sorts.iter().filter_map(|n| Sort::of(n)).chain(Sort::EACH).collect()
    }

    pub fn read_sorts(&mut self) {
        self.own_sorts = self.store.setting("own sorts").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        self.sorted_one = self.store.setting("sorted one").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    }

    /// Makes a category, or finds the one with that name.
    pub fn new_sort(&mut self, name: &str) -> Option<Sort> {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
        let mut c = name.chars();
        // It's told from the ones Letters knows by its capital.
        let name = format!("{}{}", c.next().filter(|c| c.is_alphabetic())?.to_uppercase(), c.as_str());
        if let Some(s) = self.sorts().into_iter().find(|s| s.name().eq_ignore_ascii_case(&name)) {
            return Some(s);
        }
        self.own_sorts.push(name.clone());
        self.store.set_setting("own sorts", &serde_json::to_string(&self.own_sorts).unwrap_or_default()).ok();
        Sort::of(&name)
    }

    /// Takes one of one's own categories away. Its mail sorts itself again.
    pub fn drop_sort(&mut self, name: &str) {
        self.did_sort(&format!("Removed {name}"));
        self.own_sorts.retain(|n| n != name);
        self.sorted.retain(|_, w| w != name);
        self.sorted_one.retain(|_, w| w != name);
        self.keep_sorts();
        if self.sort.is_some_and(|s| s.name() == name) {
            self.sort = None;
        }
        self.refresh();
        self.done(&format!("{name} is gone. Its mail stays where it is"));
    }

    pub fn keep_sorts(&self) {
        for (key, v) in [("own sorts", serde_json::to_string(&self.own_sorts)), ("sorts", serde_json::to_string(&self.sorted)), ("sorted one", serde_json::to_string(&self.sorted_one))] {
            self.store.set_setting(key, &v.unwrap_or_default()).ok();
        }
    }

    /// Puts some messages in a category, and nothing else from their sender.
    /// Notes a change to what goes in which category.
    fn did_sort(&mut self, said: &str) {
        let (own, all, one) = (self.own_sorts.clone(), self.sorted.clone(), self.sorted_one.clone());
        self.did(said, move |s, _| {
            (s.own_sorts, s.sorted, s.sorted_one) = (own, all, one);
            s.keep_sorts();
            s.refresh();
        });
    }

    pub fn sort_these(&mut self, ids: &[i64], sort: Option<Sort>) {
        self.did_sort("Changed a category");
        for id in ids {
            match sort {
                Some(s) => self.sorted_one.insert(*id, s.word().into()),
                None => self.sorted_one.remove(id),
            };
        }
        self.keep_sorts();
        self.refresh();
        if let Some(s) = sort {
            self.done(&format!("In {}", s.name()));
        }
    }

    /// Everything kept here that's in a category, archived or not.
    pub fn all_in(&self, sort: Sort) -> Vec<Mail> {
        if let Sort::Own(name) = sort {
            // Mail is only in one of these because someone put it there, or its sender.
            let from: Vec<&String> = self.sorted.iter().filter(|(_, w)| *w == name).map(|(a, _)| a).collect();
            let ids: Vec<i64> = self.sorted_one.iter().filter(|(_, w)| *w == name).map(|(id, _)| *id).collect();
            return self.store.sorted_into(&from, &ids).unwrap_or_default().into_iter().filter(|m| self.sort_of(m) == Some(sort)).collect();
        }
        self.store.lately(20_000).unwrap_or_default().into_iter().filter(|m| self.sort_of(m) == Some(sort)).collect()
    }

    /// Puts what's being asked about in a category that's just been named.
    pub fn name_sort(&mut self, tx: &mut Tx) {
        let Some(n) = self.naming.take() else { return };
        tx.blur();
        let Some(sort) = self.new_sort(&n.name.text) else { return self.say("Give it a name that starts with a letter") };
        if n.one { self.sort_these(&n.ids, Some(sort)) } else { self.sort_sender(&n.address, Some(sort)) }
    }

    /// Puts a sender's mail in one category from now on, or lets it sort itself again.
    pub fn sort_sender(&mut self, address: &str, sort: Option<Sort>) {
        if let Some((m, to)) = self.mail.iter().find(|m| m.address == address).cloned().zip(sort) {
            let was = self.sort_of(&m).map_or("People", Sort::name);
            if was != to.name() {
                self.missed("category", &m, was, to.name());
            }
        }
        self.did_sort("Changed a sender’s category");
        self.store.read_again(address);
        match sort {
            Some(s) => self.sorted.insert(address.into(), s.word().into()),
            None => self.sorted.remove(address),
        };
        self.keep_sorts();
        self.refresh();
        if let Some(s) = sort {
            self.done(&format!("Mail from {address} goes in {} from now on", s.name()));
        }
    }

    pub fn show_sort(&mut self, sort: Sort, tx: &mut Tx) {
        self.only = None;
        self.shelf = Shelf::Inbox;
        self.search.clear();
        self.filter(None, tx);
        self.sort = Some(sort);
        self.list();
    }

    /// Days a category stays in the inbox, or 0 for as long as it likes.
    pub fn stays(&self, sort: Sort) -> i64 {
        self.prefs.stays.get(sort.word()).copied().unwrap_or(sort.days())
    }

    /// Archives what has been in the inbox for as long as its category stays there.
    pub fn tidy(&mut self, now: i64) -> usize {
        let spared = self.kept_put();
        let ids: Vec<i64> = (self.mail.iter())
            .filter(|m| !spared.contains(&m.id) && self.open != Some(m.thread) && !self.asleep.contains_key(&m.thread) && !self.watched.contains(&m.address) && !self.lasting.contains(&m.address))
            .filter(|m| !self.suspects.contains_key(&m.id))
            .filter(|m| self.sort_of(m).map(|s| self.stays(s)).is_some_and(|d| d > 0 && m.received < now - d * 86_400))
            .map(|m| m.id)
            .collect();
        if ids.is_empty() {
            return 0;
        }
        self.change(&ids, Change::Archive);
        self.store.log(now, "Tidying up", Change::Archive, &ids).ok();
        self.refresh();
        self.say(&format!("Tidied away {}. Activity can put them back", plural(ids.len(), "old message")));
        ids.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_sorts_itself() {
        for (subject, address, list, want) in [
            ("Your order #1182 is confirmed", "orders@shop.test", true, Sort::Orders),
            ("Your order has shipped", "orders@shop.test", true, Sort::Deliveries),
            ("Last chance: 30% off every order", "hi@shop.test", true, Sort::Offers),
            ("Your December bill is ready", "no-reply@srpnet.test", false, Sort::Bills),
            ("Payment failed for invoice 88", "billing@github.com", false, Sort::Bills),
            ("[app] Run failed: tests", "notifications@github.com", true, Sort::Systems),
            ("New sign-in from a Mac", "no-reply@accounts.test", false, Sort::SignIns),
            ("Your flight to Denver is on time", "trips@air.test", false, Sort::Travel),
            ("Tom invited you to test Observe in TestFlight", "no_reply@email.apple.com", false, Sort::Updates),
            ("Preflight Pro 9 is here", "news@callas.test", true, Sort::Letters),
            ("Your itinerary to Denver", "trips@air.test", false, Sort::Travel),
            ("Dana mentioned you", "notify@mail.linkedin.com", true, Sort::Social),
            ("December in review", "hello@letter.test", true, Sort::Letters),
            ("Terms have changed", "legal@site.test", false, Sort::Updates),
            ("You matrix.com friend", "a@matrix.com", false, Sort::Updates),
        ] {
            assert_eq!(guess(subject, "", address, list), want, "{subject}");
        }
    }
}

#[cfg(test)]
mod money_and_talks {
    use super::{Sort, guess};

    #[test]
    fn a_transfer_is_not_a_package_and_a_webinar_is_not_a_bill() {
        assert_eq!(guess("Your scheduled transfer is on the way", "", "no-reply@sofi.test", false), Sort::Bills);
        assert_eq!(guess("[On demand] Monetizing payments and improving revenue", "", "news@stripe.test", true), Sort::Letters);
        assert_eq!(guess("Your package is on the way", "", "a@shop.test", false), Sort::Deliveries);
        assert_eq!(guess("Your domain transfer is complete", "", "a@names.test", false), Sort::Updates);
        assert_eq!(guess("Your invoice from Acme", "", "a@acme.test", true), Sort::Bills);
    }
}
