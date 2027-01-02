//! Everything with one person: what was said, the files, what was promised and what's coming up.

use rune::Tx;

use crate::app::{App, Page};
use crate::promise::Promise;
use crate::shelf::Filed;
use crate::store::Mail;

/// A conversation with someone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Talk {
    pub newest: Mail,
    pub messages: usize,
    /// Whether the last word was yours.
    pub yours: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    /// What was asked for: an address, or a card in Contacts that has none.
    pub key: String,
    /// The address to write to, or empty.
    pub address: String,
    /// Every address that's theirs.
    pub addresses: Vec<String>,
    pub name: String,
    pub talks: Vec<Talk>,
    pub files: Vec<Filed>,
    pub promises: Vec<Promise>,
    /// Events they're part of: the message, what it is, and when.
    pub events: Vec<(i64, String, i64)>,
    /// And what they're on in the calendar.
    pub dates: Vec<crate::cal::Busy>,
    pub theirs: usize,
    pub yours: usize,
    pub first: i64,
    /// When each of you last wrote.
    pub last_theirs: i64,
    pub last_yours: i64,
    /// What their signature says.
    pub card: crate::folk::Card,
}

impl App {
    pub fn open_person(&mut self, address: &str, tx: &mut Tx) {
        self.turn_to(Page::Person, tx);
        self.stop_pointing();
        self.person = self.read_person(address);
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Everything with someone, from all the addresses on their card.
    pub fn read_person(&self, key: &str) -> Person {
        let key = if key.starts_with("card ") { key.to_string() } else { key.to_lowercase() };
        let card = self.book.of(&key);
        let mut addresses: Vec<String> = if key.starts_with("card ") { Vec::new() } else { vec![key.clone()] };
        for e in card.iter().flat_map(|c| &c.emails) {
            let e = e.value.to_lowercase();
            if !addresses.contains(&e) {
                addresses.push(e);
            }
        }
        let address = addresses.first().cloned().unwrap_or_default();
        let mut p = Person { key, address: address.clone(), name: card.map(crate::book::Contact::name).unwrap_or_default(), ..Person::default() };
        let mut threads: Vec<i64> = Vec::new();
        let mut mail: Vec<Mail> = addresses.iter().flat_map(|a| self.store.mail_with(a, 1000).unwrap_or_default()).collect();
        if addresses.len() > 1 {
            mail.sort_by_key(|m| (std::cmp::Reverse(m.received), std::cmp::Reverse(m.id)));
            mail.dedup_by_key(|m| m.id);
        }
        let own = self.all_own();
        for m in mail {
            let mine = own.has(&m.account, &m.address);
            let theirs = addresses.iter().any(|a| m.address.eq_ignore_ascii_case(a));
            if !theirs && !mine {
                continue;
            }
            if theirs {
                p.theirs += 1;
                p.last_theirs = p.last_theirs.max(m.received);
                if p.name.is_empty() {
                    p.name.clone_from(&m.name);
                }
            } else {
                p.yours += 1;
                p.last_yours = p.last_yours.max(m.received);
            }
            p.first = m.received;
            let (names, event) = if theirs { self.store.held_in(m.id) } else { Default::default() };
            if !names.is_empty() {
                p.files.extend(names.into_iter().filter(|n| crate::shelf::is_worth(n, m.bulk)).map(|name| Filed {
                    id: m.id, name, who: m.name.clone(), address: m.address.clone(), subject: m.subject.clone(), received: m.received,
                }));
            }
            if let Some(e) = event.filter(|e| !e.cancelled)
                && let Some(at) = e.starts.as_ref().map(crate::event::Time::moment)
                && p.events.iter().all(|(_, n, _)| *n != e.title)
            {
                p.events.push((m.id, e.title.clone(), at));
            }
            match threads.iter().position(|t| *t == m.thread) {
                Some(i) => p.talks[i].messages += 1,
                None => {
                    threads.push(m.thread);
                    p.talks.push(Talk { yours: mine, newest: m, messages: 1 });
                }
            }
        }
        if p.name.is_empty() {
            p.name = self.contacts.iter().find(|(_, a)| *a == address).map_or_else(|| address.clone(), |(n, _)| n.clone());
        }
        p.card = if address.is_empty() { crate::folk::Card::default() } else { self.card_of(&address, &p.name) };
        p.dates = self.events_with(&addresses);
        let now = crate::app::now();
        p.events.retain(|(_, _, at)| *at > now);
        p.events.sort_by_key(|(_, _, at)| *at);
        let to = |x: &Promise| addresses.iter().any(|a| x.to.to_lowercase().contains(a)) || (!p.name.contains('@') && x.to.eq_ignore_ascii_case(&p.name));
        p.promises = self.promises.iter().filter(|x| to(x)).cloned().collect();
        p.addresses = addresses;
        p
    }

    /// Looks on the servers for the rest of what they've written.
    pub fn look_for_person(&mut self) {
        let who = self.person.address.clone();
        self.gather(&[who.clone()], &[who]);
    }

    /// Has the servers find mail by some words, for a page that's made from it. Gmail takes its own kind.
    pub fn gather(&mut self, gmail: &[String], others: &[String]) {
        let mut out = Vec::new();
        for a in self.accounts.iter().filter(|a| a.can_tell()) {
            for w in if a.kind == crate::provider::Kind::Google { gmail } else { others } {
                a.tell(crate::sync::Job::Gather(w.clone()));
                out.push(w.clone());
            }
        }
        if out.is_empty() {
            return self.say("None of your accounts can be searched right now");
        }
        self.gathering.extend(out);
    }

    /// Takes in what a search found, for the page it's for. True when that search was one of these.
    pub fn gathered(&mut self, words: &str, last: bool) -> bool {
        let Some(i) = self.gathering.iter().position(|w| w == words) else { return false };
        if last {
            self.gathering.swap_remove(i);
        }
        match self.page {
            Page::Person => self.person = self.read_person(&self.person.key.clone()),
            Page::Subs => self.read_subs(),
            Page::Trips => self.read_trips(),
            Page::Purse => {
                self.find_money();
                self.read_purse();
            }
            Page::Folk => {
                if self.book.picked.is_some() {
                    self.person = self.read_person(&self.person.key.clone());
                }
                self.look_for_days();
                self.look_for_lost(crate::app::now());
            }
            _ => {}
        }
        true
    }
}
