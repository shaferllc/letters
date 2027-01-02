//! Who gets in. Everyone is out until they're allowed: mail from anyone else waits, untouched, on a
//! page where letting people in is a card at a time. Letters learns as it goes: whoever someone
//! writes to, brings back from junk or sorts is allowed without asking.

use std::collections::{HashMap, HashSet};

use rune::{Drag, KeyEvent, Key, TextEdit, Tx};

use crate::app::{App, Page, now};
use crate::door::Caller;
use crate::spam::{domain, is_free};

/// One line of the lists. `who` is an address, or @ and a place's name for everyone there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub who: String,
    pub allowed: bool,
    pub why: String,
    pub at: i64,
}

/// How far a card has to be moved to decide, and how long one takes to leave.
pub const FAR: f32 = 130.0;
const LEAVES: f64 = 0.55;

/// A card on its way out.
#[derive(Clone, Debug)]
pub struct Leaving {
    pub caller: Caller,
    pub allowed: bool,
    pub until: Option<f64>,
}

#[derive(Default)]
pub struct Deck {
    /// How far the top card has been dragged.
    pub x: f32,
    pub y: f32,
    pub held: bool,
    pub leaving: Option<Leaving>,
    /// Goes up with each one let in, to set off the burst.
    pub bursts: usize,
    pub bursting: bool,
    /// Put off until the page is opened again.
    pub later: Vec<String>,
    /// Whose card is set the other way from usual: only them, or everyone where they are.
    pub turned: HashSet<String>,
    /// Let in since the page was opened, newest first, with their names.
    pub inside: Vec<(String, String)>,
    /// Whether the allowed or the blocked are listed, and what they're narrowed to.
    pub blocked: bool,
    pub find: TextEdit,
    pub entries: Vec<Entry>,
    /// Senders whose mail keeps being deleted unread, and how many times.
    pub tiring: Vec<(String, String, usize)>,
}

/// An address or a place someone typed, as it's kept.
pub fn named(typed: &str) -> Option<String> {
    let t = typed.trim().trim_start_matches("mailto:").to_lowercase();
    if crate::provider::is_address(&t) {
        return Some(t);
    }
    let place = t.trim_start_matches('@');
    let whole = crate::provider::is_address(&format!("x@{place}"));
    whole.then(|| format!("@{place}"))
}

/// Whether it's a place where anyone can have an address. It can be blocked, but allowing it would let
/// anyone in.
pub fn is_anyones(who: &str) -> bool {
    who.strip_prefix('@').is_some_and(|p| is_free(&format!("x@{p}")))
}

/// The places an address is at, the nearest first: news.shop.com, then shop.com.
fn places(address: &str) -> Vec<String> {
    let mut d = domain(address);
    let mut out = Vec::new();
    while d.contains('.') {
        out.push(format!("@{d}"));
        d = d.split_once('.').map_or("", |(_, r)| r);
    }
    out
}

/// What the lists say about an address. The address itself counts for more than where it is.
pub fn says(lists: &HashMap<String, bool>, address: &str) -> Option<bool> {
    lists.get(address).copied().or_else(|| places(address).iter().find_map(|p| lists.get(p).copied()))
}

impl App {
    /// Whether only the allowed get in.
    pub fn is_strict(&self) -> bool {
        self.prefs.door && self.prefs.strict
    }

    pub fn is_blocked(&self, address: &str) -> bool {
        self.blocked.contains(address) || says(&self.lists_say, address) == Some(false)
    }

    /// Whether someone was blocked on purpose, rather than their mail marked as junk.
    pub fn is_turned_away(&self, address: &str) -> bool {
        says(&self.lists_say, address) == Some(false)
    }

    /// Puts someone on a list, or everyone at a place.
    pub fn set_gate(&mut self, who: &str, allowed: bool, why: &str) {
        if !allowed {
            self.ask_to_stop(who);
        }
        self.store.set_gate(who, allowed, why, now()).ok();
        self.lists_say.insert(who.into(), allowed);
        if allowed {
            // Someone allowed isn't junk any more.
            crate::junk::set_blocked(&self.store, who, false);
            self.blocked.remove(who);
        } else {
            self.store.trust(who, false).ok();
        }
    }

    /// Notes what the lists say about some senders, before it changes.
    pub fn did_gate(&mut self, who: &[String]) {
        let all = self.store.gate().unwrap_or_default();
        let was: Vec<_> = who.iter().map(|w| (w.clone(), all.iter().find(|e| e.who == *w).cloned(), self.blocked.contains(w), self.store.has_met(w))).collect();
        self.did("Changed who gets in", move |s, _| {
            for (w, listed, junked, met) in was {
                // A list that hasn't been asked yet isn't.
                s.leave.waiting.retain(|j| !(j.quiet && (j.address == w || w.strip_prefix('@') == Some(domain(&j.address)))));
                s.off_the_lists(&w);
                if let Some(e) = listed {
                    s.store.set_gate(&w, e.allowed, &e.why, e.at).ok();
                    s.lists_say.insert(w.clone(), e.allowed);
                }
                if junked {
                    crate::junk::set_blocked(&s.store, &w, true);
                    s.blocked.insert(w.clone());
                }
                if met {
                    s.store.meet(&w).ok();
                }
            }
            s.refresh();
            s.read_gate();
        });
    }

    /// Takes someone off the lists, so they wait again.
    pub fn off_the_lists(&mut self, who: &str) {
        self.store.drop_gate(who).ok();
        crate::junk::set_blocked(&self.store, who, false);
        self.store.trust(who, false).ok();
        self.blocked.remove(who);
        self.lists_say.remove(who);
        self.refresh();
        self.read_gate();
    }

    /// Starts the lists with what's known already: who's been written to, sorted or watched.
    pub fn start_gate(&mut self) {
        self.lists_say = self.store.gate().unwrap_or_default().into_iter().map(|e| (e.who, e.allowed)).collect();
        if self.store.setting("gate begun").is_some() {
            return;
        }
        self.store.set_setting("gate begun", "1").ok();
        for a in self.store.all_trusted().unwrap_or_default() {
            self.set_gate(&a, true, "You’ve written to them");
        }
        let sorted: Vec<String> = self.sorted.keys().chain(self.placed.keys()).chain(&self.watched).cloned().collect();
        for a in sorted {
            self.set_gate(&a, true, "You sorted their mail");
        }
    }

    /// Whether everyone an account has written to has been learned yet.
    pub fn knows_sent(&self, account: &str) -> bool {
        self.store.setting(&format!("wrote {account}")).is_some()
    }

    /// Whether it's known which messages have been answered from it, from any app.
    pub fn knows_answers(&self, account: &str) -> bool {
        self.store.setting(&format!("answers {account}")).is_some()
    }

    /// Whether its sent mail has been looked at since yesterday.
    pub fn knows_sent_lately(&self, account: &str) -> bool {
        self.knows_answers(account) && self.store.setting(&format!("wrote {account}")).and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| now() - t < 20 * 3600)
    }

    /// Learns who an account has written to, from its sent mail.
    pub fn learned_sent(&mut self, account: &str, to: &[String]) {
        self.store.set_setting(&format!("wrote {account}"), &now().to_string()).ok();
        let new: Vec<&String> = to.iter().filter(|a| !self.lists_say.contains_key(*a) && !self.blocked.contains(*a)).collect();
        let mut one = HashSet::new();
        for a in new.into_iter().filter(|a| one.insert((*a).clone())).cloned().collect::<Vec<_>>() {
            self.set_gate(&a, true, "You’ve written to them");
        }
        self.refresh();
        self.read_gate();
    }

    pub fn open_gate(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Gate, tx);
        self.deck = Deck::default();
        self.read_gate();
    }

    pub fn read_gate(&mut self) {
        if self.page != Page::Gate {
            return;
        }
        let mut all = self.store.gate().unwrap_or_default();
        for a in &self.blocked {
            if !all.iter().any(|e| e.who == *a) {
                all.push(Entry { who: a.clone(), allowed: false, why: "You marked their mail as junk".into(), at: 0 });
            }
        }
        self.names = self.store.names().unwrap_or_default();
        self.deck.entries = all;
        let keep: Vec<String> = self.store.setting("gate keep").and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default();
        self.deck.tiring = self.store.tiring(now() - 45 * 86_400).unwrap_or_default().into_iter()
            .filter(|(a, _, _)| !keep.contains(a) && !self.is_blocked(a) && !self.lists_say.contains_key(a.as_str()).then(|| self.store.is_trusted(a)).unwrap_or(false)).take(5).collect();
    }

    /// The cards still to go through, without the one leaving.
    pub fn waiting_cards(&self) -> Vec<Caller> {
        let gone = self.deck.leaving.as_ref().map(|l| l.caller.address.clone());
        let mut all: Vec<Caller> = self.callers(None).into_iter().filter(|c| Some(&c.address) != gone.as_ref()).collect();
        // Those put off come round at the end, in the order they were.
        all.sort_by_key(|c| self.deck.later.iter().position(|l| *l == c.address).map_or(0, |i| i + 1));
        all
    }

    /// Whether letting someone in is for everyone where they are. That's usual for a company's
    /// mail, which comes from many addresses, and not for a person's.
    pub fn whole_place(&self, c: &Caller) -> bool {
        let could = !is_free(&c.address) && domain(&c.address).contains('.');
        could && (c.newest.bulk != self.deck.turned.contains(&c.address))
    }

    /// Lets the top card's sender in, or doesn't.
    pub fn decide(&mut self, allow: bool, _tx: &mut Tx) {
        let Some(c) = self.waiting_cards().into_iter().next() else { return };
        let whole = self.whole_place(&c);
        let who = if whole { format!("@{}", domain(&c.address)) } else { c.address.clone() };
        // Everything of theirs that's waiting goes the same way.
        let ids: Vec<i64> = self.mail.iter().filter(|m| self.held.contains(&m.id) && (m.address == c.address || (whole && domain(&m.address) == domain(&c.address)))).map(|m| m.id).collect();
        self.deck.leaving = Some(Leaving { caller: c.clone(), allowed: allow, until: None });
        (self.deck.x, self.deck.y, self.deck.held) = (0.0, 0.0, false);
        self.deck.later.retain(|l| *l != c.address);
        self.notice = None;
        // What the lists say about one address counts for more than about the place, so whoever's waiting and was
        // decided on alone before is decided on again, or their card would come straight back.
        let mut alone: Vec<String> = self.mail.iter().filter(|m| ids.contains(&m.id) && says(&self.lists_say, &m.address).is_some_and(|a| a != allow)).map(|m| m.address.clone()).collect();
        alone.sort_unstable();
        alone.dedup();
        alone.retain(|a| *a != who);
        let since = self.deed_mark();
        self.did_gate(&alone.iter().cloned().chain([who.clone()]).collect::<Vec<_>>());
        let address = c.address.clone();
        self.did("The card", move |s, _| s.deck.inside.retain(|(a, _)| *a != address));
        for a in &alone {
            self.set_gate(a, allow, if allow { "You let them in" } else { "You blocked them" });
        }
        if allow {
            self.set_gate(&who, true, "You let them in");
            self.deck.bursts += 1;
            self.deck.bursting = true;
            self.deck.inside.retain(|(a, _)| *a != c.address);
            self.deck.inside.insert(0, (c.address.clone(), c.name.clone()));
        } else {
            self.set_gate(&who, false, "You blocked them");
            let threads: Vec<i64> = self.mail.iter().filter(|m| ids.contains(&m.id)).map(|m| m.thread).collect();
            let all: Vec<i64> = self.mail.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.id).collect();
            if !all.is_empty() {
                self.put(all, crate::store::Change::Junk, "You");
            }
        }
        self.did_as_one(since, &format!("{} {}", if allow { "Let in" } else { "Blocked" }, who.trim_start_matches('@')));
        self.refresh();
        self.read_gate();
    }

    /// Puts the top card at the back.
    pub fn later_card(&mut self) {
        if let Some(c) = self.waiting_cards().first() {
            let a = c.address.clone();
            self.deck.later.retain(|l| *l != a);
            self.deck.later.push(a);
        }
        (self.deck.x, self.deck.y) = (0.0, 0.0);
    }

    pub fn drag_card(&mut self, d: &Drag, tx: &mut Tx) {
        use rune::Phase;
        match d.phase {
            Phase::Up => {
                let far = self.deck.x;
                self.deck.held = false;
                tx.animated();
                if !d.cancelled && far.abs() > FAR {
                    self.decide(far > 0.0, tx);
                } else {
                    (self.deck.x, self.deck.y) = (0.0, 0.0);
                }
            }
            _ => {
                self.deck.held = true;
                (self.deck.x, self.deck.y) = (d.dx, d.dy * 0.35);
            }
        }
    }

    pub fn gate_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        match &e.key {
            Key::Right => self.decide(true, tx),
            Key::Left => self.decide(false, tx),
            Key::Down | Key::Up => self.later_card(),
            Key::Enter => {
                let Some(c) = self.waiting_cards().into_iter().next() else { return false };
                self.open_caller(c.newest.id, tx);
            }
            Key::Text(k) if k == "z" => self.undo(tx),
            _ => return false,
        }
        true
    }

    /// Clears away what has finished moving. True when something changed.
    pub fn poll_deck(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(l) = &mut self.deck.leaving else { return false };
        let until = *l.until.get_or_insert(clock + LEAVES);
        if clock < until {
            tx.wake_at(until);
            return false;
        }
        self.deck.leaving = None;
        self.deck.bursting = false;
        true
    }

    /// Puts what was typed on the list that's showing.
    pub fn add_to_gate(&mut self, allow: bool) {
        let Some(who) = named(&self.deck.find.text) else {
            return self.say("Type an address, or a place like shop.com");
        };
        if allow && is_anyones(&who) {
            return self.say(&format!("Anyone can have an address at {}. Allow one address instead", &who[1..]));
        }
        let since = self.deed_mark();
        self.did_gate(std::slice::from_ref(&who));
        self.set_gate(&who, allow, if allow { "You allowed them" } else { "You blocked them" });
        self.deck.find.clear();
        self.deck.blocked = !allow;
        self.junk_the_blocked();
        self.read_gate();
        let said = format!("{} {who}", if allow { "Allowed" } else { "Blocked" });
        self.did_as_one(since, &said);
        self.done(&said);
    }

    /// Blocks someone, or everyone at a place, from wherever their mail is. What's here goes to
    /// junk, or to the trash.
    pub fn block_now(&mut self, who: &[String], delete: bool, tx: &mut Tx) {
        let who: Vec<String> = who.iter().filter(|w| !is_anyones(w)).cloned().collect();
        let Some(first) = who.first() else {
            return self.say("Anyone can have an address there. Block one address instead");
        };
        let name = if who.len() == 1 { first.trim_start_matches('@').to_string() } else { crate::app::plural(who.len(), "sender") };
        let since = self.deed_mark();
        self.did_gate(&who);
        for w in &who {
            self.set_gate(w, false, "You blocked them");
        }
        let mut threads: Vec<i64> = self.mail.iter().filter(|m| !self.is_mine(&m.account, &m.address) && self.is_blocked(&m.address)).map(|m| m.thread).collect();
        threads.sort_unstable();
        threads.dedup();
        self.unpick();
        if !threads.is_empty() {
            self.go(&threads, if delete { crate::store::Change::Trash } else { crate::store::Change::Junk }, tx);
        }
        self.read_gate();
        let moved = match threads.len() {
            0 => String::new(),
            n => format!(". {} {}", crate::app::plural(n, "conversation"), if delete { "deleted" } else { "went to Junk" }),
        };
        self.did_as_one(since, &format!("Blocked {name}"));
        self.done(&format!("Blocked {name}{moved}"));
    }

    /// Deletes conversations, and everything else in the inbox from who sent them, and blocks them.
    pub fn block_senders(&mut self, threads: &[i64], tx: &mut Tx) {
        // The last one to write in each, since others in a conversation did nothing.
        let mut who: Vec<String> = threads.iter().filter_map(|t| {
            let all = self.mail.iter().chain(&self.results).chain(&self.junk);
            all.filter(|m| m.thread == *t && !self.is_mine(&m.account, &m.address)).max_by_key(|m| m.received).map(|m| m.address.clone())
        }).collect();
        who.sort_unstable();
        who.dedup();
        if who.is_empty() {
            return self.say("That’s your own mail");
        }
        self.block_now(&who, true, tx);
    }

    /// Blocks someone and deletes everything from them that's kept here, the archive too.
    pub fn block_and_forget(&mut self, address: &str, tx: &mut Tx) {
        let ids = self.store.ids_from(address).unwrap_or_default();
        let since = self.deed_mark();
        self.did_gate(&[address.into()]);
        self.set_gate(address, false, "You blocked them");
        if !ids.is_empty() {
            self.put(ids.clone(), crate::store::Change::Trash, "You");
        }
        self.refresh();
        self.read_gate();
        self.did_as_one(since, &format!("Blocked {address}"));
        self.open_person(address, tx);
        self.done(&format!("Blocked {address}, and deleted {}", crate::app::plural(ids.len(), "message")));
    }

    /// Blocks who a rule was being written about, in place of the rule.
    pub fn block_from_rule(&mut self, who: &str, tx: &mut Tx) {
        let since = self.deed_mark();
        self.did_gate(&[who.into()]);
        self.set_gate(who, false, "You blocked them");
        self.junk_the_blocked();
        self.did_as_one(since, &format!("Blocked {}", who.trim_start_matches('@')));
        self.open_gate(tx);
        self.deck.blocked = true;
        self.done(&format!("Blocked {}. Their mail goes to Junk", who.trim_start_matches('@')));
    }

    /// Sends what's in the inbox from anyone who has just been blocked to junk.
    fn junk_the_blocked(&mut self) {
        let ids: Vec<i64> = self.mail.iter().filter(|m| !self.is_mine(&m.account, &m.address) && self.is_blocked(&m.address)).map(|m| m.id).collect();
        if !ids.is_empty() {
            self.put(ids, crate::store::Change::Junk, "You");
        }
        self.refresh();
    }

    /// What someone's called, if there's mail from them.
    pub fn name_of(&self, address: &str) -> Option<String> {
        self.names.get(address).cloned()
    }

    /// Moves someone from one list to the other.
    pub fn switch_gate(&mut self, who: &str, allow: bool) {
        let since = self.deed_mark();
        self.did_gate(&[who.into()]);
        self.set_gate(who, allow, if allow { "You allowed them" } else { "You blocked them" });
        self.junk_the_blocked();
        self.did_as_one(since, &format!("{} {who}", if allow { "Allowed" } else { "Blocked" }));
        self.read_gate();
    }

    /// Leaves off suggesting that someone be blocked.
    pub fn keep_them(&mut self, who: &str) {
        let mut keep: Vec<String> = self.store.setting("gate keep").and_then(|k| serde_json::from_str(&k).ok()).unwrap_or_default();
        keep.push(who.into());
        self.store.set_setting("gate keep", &serde_json::to_string(&keep).unwrap_or_default()).ok();
        self.read_gate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_places_are_told_apart() {
        assert_eq!(named(" Tom@Shop.com "), Some("tom@shop.com".into()));
        assert_eq!(named("@shop.com"), Some("@shop.com".into()));
        assert_eq!(named("shop.com"), Some("@shop.com".into()));
        assert_eq!(named("aol.com"), Some("@aol.com".into()));
        assert!(is_anyones("@aol.com") && !is_anyones("@shop.com") && !is_anyones("tom@aol.com"));
        for bad in ["shop", "", "a b.com"] {
            assert_eq!(named(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_nearest_word_counts() {
        let lists: HashMap<String, bool> = [("@shop.com".to_string(), true), ("deals@shop.com".to_string(), false), ("@bad.shop.com".to_string(), false)].into();
        assert_eq!(says(&lists, "help@shop.com"), Some(true));
        assert_eq!(says(&lists, "help@mail.shop.com"), Some(true));
        assert_eq!(says(&lists, "deals@shop.com"), Some(false));
        assert_eq!(says(&lists, "x@bad.shop.com"), Some(false));
        assert_eq!(says(&lists, "x@notshop.com"), None);
    }
}
