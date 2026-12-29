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
    pub address: String,
    pub name: String,
    pub talks: Vec<Talk>,
    pub files: Vec<Filed>,
    pub promises: Vec<Promise>,
    /// Events they're part of: the message, what it is, and when.
    pub events: Vec<(i64, String, i64)>,
    pub theirs: usize,
    pub yours: usize,
    pub first: i64,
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

    pub fn read_person(&self, address: &str) -> Person {
        let address = address.to_lowercase();
        let mut p = Person { address: address.clone(), ..Person::default() };
        let mut threads: Vec<i64> = Vec::new();
        for m in self.store.mail_with(&address, 1000).unwrap_or_default() {
            let mine = self.is_mine(&m.account, &m.address);
            let theirs = m.address.eq_ignore_ascii_case(&address);
            if !theirs && !mine {
                continue;
            }
            if theirs {
                p.theirs += 1;
                if p.name.is_empty() {
                    p.name.clone_from(&m.name);
                }
            } else {
                p.yours += 1;
            }
            p.first = m.received;
            if let Some((names, true)) = self.store.body(m.id).ok().flatten().map(|(_, n)| (n, theirs)) {
                p.files.extend(names.into_iter().filter(|n| crate::shelf::is_worth(n, m.bulk)).map(|name| Filed {
                    id: m.id, name, who: m.name.clone(), address: m.address.clone(), subject: m.subject.clone(), received: m.received,
                }));
            }
            if let Some(e) = self.store.extra(m.id).event.filter(|e| theirs && !e.cancelled)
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
        p.card = self.card_of(&address, &p.name);
        let now = crate::app::now();
        p.events.retain(|(_, _, at)| *at > now);
        p.events.sort_by_key(|(_, _, at)| *at);
        let to = |x: &Promise| x.to.to_lowercase().contains(&address) || (!p.name.contains('@') && x.to.eq_ignore_ascii_case(&p.name));
        p.promises = self.promises.iter().filter(|x| to(x)).cloned().collect();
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
            Page::Person => self.person = self.read_person(&self.person.address.clone()),
            Page::Subs => self.read_subs(),
            Page::Trips => self.read_trips(),
            Page::Purse => {
                self.find_money();
                self.read_purse();
            }
            Page::Folk => {
                self.look_for_days();
                self.look_for_lost(crate::app::now());
            }
            _ => {}
        }
        true
    }
}
