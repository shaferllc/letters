//! Two piles outside the inbox: what's set aside to have at hand, and what needs an answer when
//! there's time to sit down. They're only here. The mail stays where it is at the mail service.

use std::collections::HashSet;

use rune::Tx;

use crate::app::{App, Shelf, now, plural};
use crate::store::Mail;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pile {
    Aside,
    Later,
}

impl App {
    /// The pile a message is in. Something newer in the conversation brings it back to the inbox.
    pub fn pile_of(&self, m: &Mail) -> Option<Pile> {
        self.piles.get(&m.thread).filter(|(_, at)| self.newest.get(&m.thread).is_none_or(|n| n <= at)).map(|(p, _)| *p)
    }

    pub fn in_pile(&self, pile: Pile) -> usize {
        if self.piles.is_empty() {
            return 0;
        }
        self.mail.iter().filter(|m| self.pile_of(m) == Some(pile)).map(|m| m.thread).collect::<HashSet<_>>().len()
    }

    /// Puts conversations on a pile, or takes them off when they're all on it already.
    pub fn to_pile(&mut self, threads: &[i64], pile: Pile, tx: &mut Tx) {
        let threads: Vec<i64> = threads.iter().copied().filter(|t| self.mail.iter().any(|m| m.thread == *t)).collect();
        if threads.is_empty() {
            return self.say("Only mail in the inbox can go there");
        }
        let on = threads.iter().all(|t| self.mail.iter().any(|m| m.thread == *t && self.pile_of(m) == Some(pile)));
        let next = self.open.filter(|o| threads.contains(o)).and_then(|_| self.after(&threads));
        let at = now().max(threads.iter().filter_map(|t| self.newest.get(t)).copied().max().unwrap_or_default());
        let was: Vec<(i64, Option<(Pile, i64)>)> = threads.iter().map(|t| (*t, self.piles.get(t).copied())).collect();
        self.did(match (on, pile) { (true, _) => "Took mail off a pile", (_, Pile::Aside) => "Set mail aside", _ => "Put mail on Reply Later" }, move |s, _| {
            for (t, at) in was {
                s.store.set_pile(t, at.map(|(p, n)| (p == Pile::Later, n))).ok();
            }
            s.piles = s.store.piles().unwrap_or_default();
            s.leave_empty_pile();
            s.refresh();
        });
        for t in &threads {
            self.store.set_pile(*t, (!on).then_some((pile == Pile::Later, at))).ok();
        }
        self.piles = self.store.piles().unwrap_or_default();
        if self.open.is_some_and(|o| threads.contains(&o)) {
            self.close_reader();
        }
        self.unpick();
        self.leave_empty_pile();
        self.refresh();
        self.done(&match (on, pile) {
            (true, _) => "Back in the inbox".to_string(),
            (_, Pile::Aside) => format!("Set {} aside", plural(threads.len(), "conversation")),
            (_, Pile::Later) => "On the Reply Later pile".into(),
        });
        if let Some(n) = next {
            self.show(n, tx);
        }
    }

    /// A pile with nothing on it isn't a place to be.
    fn leave_empty_pile(&mut self) {
        if (self.shelf == Shelf::Aside && self.in_pile(Pile::Aside) == 0) || (self.shelf == Shelf::Later && self.in_pile(Pile::Later) == 0) {
            self.shelf = Shelf::Inbox;
        }
    }

    /// Goes through the Reply Later pile, one answer after another, the oldest first.
    pub fn answer_all(&mut self, tx: &mut Tx) {
        self.answering = Some(HashSet::new());
        self.answer_next(tx);
    }

    /// The next one to answer. What was passed over isn't brought up twice.
    pub fn answer_next(&mut self, tx: &mut Tx) {
        let Some(done) = &self.answering else { return };
        let mut left: Vec<(i64, i64)> = self.mail.iter().filter(|m| self.pile_of(m) == Some(Pile::Later) && !done.contains(&m.thread)).map(|m| (m.received, m.thread)).collect();
        left.sort_unstable();
        let Some((_, t)) = left.first().copied() else {
            self.answering = None;
            self.leave_empty_pile();
            self.refresh();
            return self.say("That’s all of them");
        };
        if let Some(done) = &mut self.answering {
            done.insert(t);
        }
        self.shelf = Shelf::Later;
        self.refresh();
        self.show(t, tx);
        self.reply(false, tx);
    }

    /// An answer is on its way: its conversation comes off the pile, and the next one is brought up.
    pub fn answered_one(&mut self, thread: Option<i64>, tx: &mut Tx) {
        let Some(t) = thread.filter(|t| self.piles.get(t).is_some_and(|(p, _)| *p == Pile::Later)) else { return };
        self.store.set_pile(t, None).ok();
        self.piles = self.store.piles().unwrap_or_default();
        self.leave_empty_pile();
        self.refresh();
        if self.answering.is_some() {
            self.answer_next(tx);
        }
    }
}
