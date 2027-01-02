//! Today: who's waiting, what's coming up, what's broken and what's on its way, on one page.

use std::collections::HashSet;

use rune::{LocalTime, Tx};

use crate::app::{App, Page, now, plural};
use crate::lists::{alike, is_trouble};
use crate::money::Delivery;
use crate::sorts::{Sort, guess};
use crate::store::Mail;
use crate::tabs::Tab;

const WAITS: i64 = 21 * 86_400;
const AHEAD: i64 = 14;
const LATE: i64 = 14;
const TROUBLE: i64 = 2 * 86_400;
const MOST: usize = 6;
/// How long bills and deliveries stay as found before mail is looked through again.
const FRESH: i64 = 600;

/// Something with a day to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Soon {
    pub id: i64,
    /// Days from today. Less than none is late.
    pub days: i64,
    pub order: i64,
    pub title: String,
    pub about: String,
    pub bill: bool,
}

impl Soon {
    pub fn day(&self, now: i64) -> String {
        match self.days {
            n if n < 0 => format!("{} late", plural(n.unsigned_abs() as usize, "day")),
            0 => "Today".into(),
            1 => "Tomorrow".into(),
            n => {
                let d = LocalTime::at((now + n * 86_400) * 1000);
                if n < 7 { WEEK[weekday(now + n * 86_400)].into() } else { format!("{} {}", crate::ui::month(d.month), d.day) }
            }
        }
    }
}

pub const WEEK: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];

pub fn weekday(at: i64) -> usize {
    // 1970 began on a Thursday.
    (at + i64::from(LocalTime::at(at * 1000).offset)).div_euclid(86_400).rem_euclid(7) as usize
}

/// The day, written out.
pub fn date(now: i64) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let t = LocalTime::at(now * 1000);
    format!("{}, {} {}", WEEK[weekday(now)], MONTHS[(t.month as usize).clamp(1, 12) - 1], t.day)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Today {
    pub waiting: Vec<Mail>,
    pub more: usize,
    /// People who asked something a while ago, in mail that has left the inbox, the longest first.
    pub slow: Vec<Mail>,
    pub soon: Vec<Soon>,
    /// Trouble, with how many times it was said.
    pub trouble: Vec<(Mail, usize)>,
    pub boxes: Vec<Delivery>,
    /// How many alerts put themselves away today.
    pub fixed: usize,
    /// How each app is, by its alerts.
    pub health: Vec<crate::health::Health>,
    /// How many people are waiting to be let in.
    pub callers: usize,
    /// How many promises are due.
    pub owed: usize,
    pub looked: i64,
}

impl Today {
    /// The page in a line.
    pub fn told(&self) -> String {
        let mut out = Vec::new();
        let n = self.waiting.len() + self.more;
        if n > 0 {
            out.push(format!("{n} {} waiting on you", if n == 1 { "person is" } else { "people are" }));
        }
        if !self.slow.is_empty() {
            out.push(format!("{} still waiting for an answer", if self.slow.len() == 1 { "1 person".to_string() } else { format!("{} people", self.slow.len()) }));
        }
        if self.owed > 0 {
            out.push(format!("{} to keep", plural(self.owed, "promise")));
        }
        let bills = self.soon.iter().filter(|s| s.bill).count();
        if bills > 0 {
            out.push(format!("{} due", plural(bills, "bill")));
        }
        let events = self.soon.iter().filter(|s| !s.bill && s.days == 0).count();
        if events > 0 {
            out.push(format!("{} today", plural(events, "event")));
        }
        if self.callers > 0 {
            out.push(plural(self.callers, "new sender"));
        }
        let down = self.health.iter().flat_map(|h| &h.things).filter(|t| !t.up).count();
        if down > 0 {
            out.push(format!("{} down", plural(down, "thing")));
        }
        if !self.trouble.is_empty() {
            out.push(format!("{} to look at", plural(self.trouble.len(), "problem")));
        }
        match out.as_slice() {
            [] => "Nothing needs you right now.".into(),
            [one] => format!("{one}."),
            [rest @ .., last] => format!("{} and {last}.", rest.join(", ")),
        }
    }
}

impl App {
    pub fn open_today(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Today, tx);
        self.stop_pointing();
        self.look_at_today();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Shows one mailbox's day, or every one's.
    pub fn today_for(&mut self, account: Option<String>, tx: &mut Tx) {
        self.today_of = account;
        self.quick = None;
        self.look_at_today();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Stops saying that a message is waiting for an answer.
    pub fn no_answer_needed(&mut self, id: i64) {
        let message = self.store.extra(id).message_id;
        self.store.set_answered(&message).ok();
        self.look_at_today();
    }

    pub fn look_at_today(&mut self) {
        let now = now();
        if now - self.today.looked >= FRESH {
            self.find_money();
            self.read_purse();
            self.today.looked = now;
        }
        self.look_for_drops(now);
        let here = now + i64::from(LocalTime::at(now * 1000).offset);
        let day = here.div_euclid(86_400);

        // Someone waits when the last word in a conversation is theirs and hasn't been answered.
        let mut seen: HashSet<i64> = HashSet::new();
        let mut waiting: Vec<Mail> = Vec::new();
        let going = self.being_answered();
        let of = self.today_of.clone().filter(|o| self.accounts.iter().any(|a| a.email == *o));
        self.today_of.clone_from(&of);
        let mine = |m: &Mail| self.shows(of.as_deref(), &m.account);
        let from = |id: i64| of.is_none() && self.profile().is_none() || self.store.get(id).ok().flatten().is_some_and(|m| mine(&m));
        for m in self.mail.iter().filter(|m| mine(m) && m.received > now - WAITS && !self.is_aside(m, now)) {
            if !seen.insert(m.thread) || self.tab_of(m) != Tab::People || self.is_mine(&m.account, &m.address) {
                continue;
            }
            // A bill or a notice that looks like a letter isn't someone waiting, unless they ask something or are known.
            let notice = guess(&m.subject, &m.snippet, &m.address, false) != Sort::Updates;
            if notice && !self.store.is_trusted(&m.address) && !format!("{} {}", m.subject, m.snippet).contains('?') {
                continue;
            }
            let message = self.store.extra(m.id).message_id;
            if !self.store.is_answered(&message) && !going.contains(&message) {
                waiting.push(m.clone());
            }
        }
        let mut asked: HashSet<i64> = HashSet::new();
        let slow: Vec<Mail> = self.store.slow(now - 60 * 86_400, now - 2 * 86_400).unwrap_or_default().into_iter()
            .filter(|m| mine(m) && self.knows_answers(&m.account) && !self.is_mine(&m.account, &m.address) && asked.insert(m.thread))
            .filter(|m| {
                let message = self.store.extra(m.id).message_id;
                let own = self.store.body(m.id).ok().flatten().map(|(b, _)| crate::claude::own_words(&b)).unwrap_or_default();
                own.contains('?') && !message.is_empty() && !self.store.is_answered(&message) && !going.contains(&message)
            })
            .take(MOST).collect();
        waiting.sort_by_key(|m| (m.seen, std::cmp::Reverse(m.received)));
        let more = waiting.len().saturating_sub(MOST);
        waiting.truncate(MOST);

        let mut soon: Vec<Soon> = Vec::new();
        for b in self.bills.iter().filter(|b| from(b.id)) {
            if let Some(d) = b.due.map(|d| d.div_euclid(86_400) - day).filter(|d| (-LATE..=AHEAD).contains(d)) {
                soon.push(Soon { id: b.id, days: d, order: 0, title: b.name.clone(), about: b.amount.clone().unwrap_or_else(|| "A bill".into()), bill: true });
            }
        }
        let mut events: HashSet<&str> = HashSet::new();
        // The newest word on an event is the one that counts, and mail is newest first.
        for (id, i) in self.mail.iter().filter(|m| mine(m)).filter_map(|m| self.invites.get(&m.id).map(|i| (m.id, i))) {
            if !events.insert(&i.uid) || i.cancelled || i.is_past(now) {
                continue;
            }
            let Some(at) = i.begins else { continue };
            let d = (at + i64::from(LocalTime::at(at * 1000).offset)).div_euclid(86_400) - day;
            if (0..=AHEAD).contains(&d) {
                let place = if i.place.is_empty() { String::new() } else { format!(" · {}", i.place.lines().next().unwrap_or_default()) };
                soon.push(Soon { id, days: d, order: at, title: i.title.clone(), about: format!("{}{place}", crate::ui::clock(&LocalTime::at(at * 1000))), bill: false });
            }
        }
        if of.is_none() {
            soon.extend(self.days_soon(now));
            soon.extend(self.ends_soon());
        }
        // What the brief found that this didn't.
        if let Some(b) = self.brief_of(of.as_deref()) {
            for i in &b.due {
                if let Some(m) = i.id.parse().ok().and_then(|id: i64| self.mail.iter().find(|m| m.id == id)).filter(|m| soon.iter().all(|s| s.id != m.id)) {
                    soon.push(Soon { id: m.id, days: AHEAD, order: i64::MAX, title: m.name.clone(), about: i.text.clone(), bill: false });
                }
            }
        }
        soon.sort_by_key(|s| (s.days, s.order));

        let mut trouble: Vec<(Mail, usize)> = Vec::new();
        for m in self.mail.iter().filter(|m| mine(m) && m.received > now - TROUBLE && !self.is_aside(m, now) && self.tab_of(m) != Tab::People && is_trouble(&m.subject)) {
            match trouble.iter_mut().find(|(t, _)| t.address == m.address && alike(&t.subject) == alike(&m.subject)) {
                Some((_, n)) => *n += 1,
                None => trouble.push((m.clone(), 1)),
            }
        }
        let health = self.read_health(of.as_deref());
        // What an app's own line says needn't be said twice.
        trouble.retain(|(m, _)| !crate::closes::state(&m.subject).is_some_and(|(_, w)| health.iter().flat_map(|h| &h.things).any(|x| x.what == w)));
        trouble.truncate(MOST);
        let boxes = self.boxes.iter().filter(|b| b.state != "Delivered" && from(b.id)).take(MOST).cloned().collect();
        let midnight = now - here.rem_euclid(86_400);
        let fixed = self.store.logged().unwrap_or_default().iter().filter(|l| l.who == crate::closes::WHO && !l.undone && l.at >= midnight).flat_map(|l| &l.ids).filter(|id| from(**id)).count();
        let owed = self.promises.iter().filter(|p| p.due <= now).count();
        let callers = self.callers(of.as_deref()).len();
        self.today = Today { health, callers, fixed, owed, waiting, more, slow, soon, trouble, boxes, looked: self.today.looked };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_the_line_on_top_read_well() {
        let now = 1_798_506_000; // Monday, December 28, 2026 in Arizona
        let s = |days| Soon { id: 1, days, order: 0, title: String::new(), about: String::new(), bill: true };
        assert_eq!((s(-2).day(now), s(1).day(now)), ("2 days late".into(), "Tomorrow".into()));
        assert!(date(now).contains("December 2"));
        assert_eq!(Today::default().told(), "Nothing needs you right now.");
        let t = Today { more: 3, soon: vec![s(1)], ..Today::default() };
        assert_eq!(t.told(), "3 people are waiting on you and 1 bill due.");
    }
}
