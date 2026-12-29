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
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        Self::EACH.into_iter().find(|s| s.word() == word)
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
    if from(&domain, &SHIPPERS) || says(&["shipped", "out for delivery", "delivered", "tracking number", "on its way", "on the way", "your package", "arriving", "delivery update"]) {
        return Sort::Deliveries;
    }
    if from(&domain, &SYSTEMS) || says(&["exception", "error", "failed", "failure", "is down", "is back up", "cron", "incident", "outage", "deploy", "build ", "alert:", "critical", "expires", "ssl certificate"]) {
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
    if says(&["flight", "boarding", "itinerary", "your trip", "reservation", "hotel", "check-in", "booking"]) || from(&domain, &TRAVEL) && !list {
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

impl App {
    pub fn kept_sorts(store: &Store) -> HashMap<String, String> {
        store.setting("sorts").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// A message's category. Mail from people and invitations have none.
    pub fn sort_of(&self, m: &Mail) -> Option<Sort> {
        if self.invites.contains_key(&m.id) {
            return None;
        }
        if let Some(s) = self.sorted.get(&m.address).and_then(|w| Sort::of(w)) {
            return Some(s);
        }
        (m.bulk && self.tab_of(m) != Tab::People).then(|| guess(&m.subject, &m.snippet, &m.address, self.leavable.contains(&m.id)))
    }

    /// Puts a sender's mail in one category from now on, or lets it sort itself again.
    pub fn sort_sender(&mut self, address: &str, sort: Option<Sort>) {
        match sort {
            Some(s) => self.sorted.insert(address.into(), s.word().into()),
            None => self.sorted.remove(address),
        };
        self.store.set_setting("sorts", &serde_json::to_string(&self.sorted).unwrap_or_default()).ok();
        self.refresh();
    }

    /// How many conversations each category has.
    pub fn count_sorts(&mut self) {
        let now = crate::app::now();
        let mut out: HashMap<Sort, Vec<i64>> = HashMap::new();
        for m in self.mail.iter().filter(|m| !self.is_aside(m, now)) {
            if let Some(s) = self.sort_of(m) {
                let threads = out.entry(s).or_default();
                if !threads.contains(&m.thread) {
                    threads.push(m.thread);
                }
            }
        }
        self.sort_counts = out.into_iter().map(|(s, t)| (s, t.len())).collect();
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
        let spared = self.store.spared().unwrap_or_default();
        let ids: Vec<i64> = (self.mail.iter())
            .filter(|m| !spared.contains(&m.id) && self.open != Some(m.thread) && !self.asleep.contains_key(&m.thread) && !self.watched.contains(&m.address))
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
