//! Taking back the last thing done, and the ones before it. Everything that changes mail, or what Letters makes of
//! it, notes here what it did and how to put it as it was.

use rune::{PopupItem, PopupMenu, Tx};

use crate::app::{App, Page, Undo, now};

/// How many things can be taken back.
const MOST: usize = 100;
/// How many the menu lists.
const LISTED: usize = 10;

type Put = Box<dyn FnOnce(&mut App, &mut Tx)>;

enum How {
    /// A move in the log, by its number there.
    Move(i64),
    /// Something with a way back of its own.
    Own(Undo),
    Put(Put),
}

pub struct Deed {
    /// Counts up, so what came after a moment can be told.
    n: u64,
    pub said: String,
    pub at: i64,
    how: How,
}

impl App {
    fn note(&mut self, said: &str, how: How) {
        self.deeds.push(Deed { n: self.deed_mark() + 1, said: said.into(), at: now(), how });
        if self.deeds.len() > MOST {
            self.deeds.remove(0);
        }
    }

    /// Notes something that was done, and how to put it back.
    pub fn did(&mut self, said: &str, back: impl FnOnce(&mut Self, &mut Tx) + 'static) {
        self.note(said, How::Put(Box::new(back)));
    }

    pub fn did_move(&mut self, said: &str, logged: i64) {
        self.note(said, How::Move(logged));
    }

    /// Notes something whose way back is kept elsewhere. Only the latest of each can be.
    pub fn did_own(&mut self, said: &str, undo: Undo) {
        self.deeds.retain(|d| !matches!(&d.how, How::Own(u) if *u == undo));
        self.note(said, How::Own(undo));
    }

    /// A moment, for what's noted after it.
    pub fn deed_mark(&self) -> u64 {
        self.deeds.last().map_or(0, |d| d.n)
    }

    /// Forgets what was noted since a moment: it was taken back some other way, or wasn't the person's doing.
    pub fn forget_deeds(&mut self, since: u64) {
        self.deeds.retain(|d| d.n <= since);
    }

    /// Forgets a move that was taken back in Activity.
    pub fn forget_move(&mut self, logged: i64) {
        self.deeds.retain(|d| !matches!(d.how, How::Move(n) if n == logged));
    }

    /// Makes everything noted since a moment one thing, so it's taken back at once.
    pub fn did_as_one(&mut self, since: u64, said: &str) {
        let first = self.deeds.iter().position(|d| d.n > since).unwrap_or(self.deeds.len());
        let all: Vec<Deed> = self.deeds.drain(first..).collect();
        if all.len() == 1 {
            self.deeds.extend(all.into_iter().map(|d| Deed { said: said.into(), ..d }));
        } else if !all.is_empty() {
            self.did(said, move |s, tx| all.into_iter().rev().for_each(|d| { s.take_back(d, tx); }));
        }
    }

    /// Notes that some of Letters' own settings changed, which go back to what they were.
    pub fn did_settings(&mut self, said: &str, was: Vec<(&'static str, String)>, then: impl FnOnce(&mut Self, &mut Tx) + 'static) {
        self.did(said, move |s, tx| {
            for (k, v) in &was {
                s.store.set_setting(k, v).ok();
            }
            then(s, tx);
        });
    }

    /// Puts one thing back. False when it was already, some other way.
    fn take_back(&mut self, d: Deed, tx: &mut Tx) -> bool {
        match d.how {
            How::Move(n) => self.take_back_move(n, tx),
            How::Put(f) => {
                f(self, tx);
                true
            }
            How::Own(Undo::Event) => self.undo_event(),
            How::Own(Undo::Freed) => {
                let some = !self.freed.is_empty();
                if some {
                    self.unfree(tx);
                }
                some
            }
            How::Own(Undo::Folder) => {
                let some = self.places.moved.is_some();
                self.unmove();
                some
            }
            How::Own(_) => false,
        }
    }

    /// What would be taken back next.
    pub fn last_deed(&self) -> Option<&str> {
        if self.is_leaving() { Some("Sending a message") } else { self.deeds.last().map(|d| d.said.as_str()) }
    }

    pub fn can_undo(&self) -> bool {
        !self.deeds.is_empty() || self.is_leaving()
    }

    /// Takes back the last thing done, or calls back a message that's about to go.
    pub fn undo(&mut self, tx: &mut Tx) {
        // These two ask again about what they showed.
        match self.page {
            Page::Sweep => return self.sweep_back(tx),
            Page::Pass => return self.pass_back(),
            _ => {}
        }
        // Nothing is more pressing than a message leaving.
        if self.unsend(tx) {
            return;
        }
        self.undo_deed(tx);
    }

    /// Takes back the last thing done here.
    pub fn undo_deed(&mut self, tx: &mut Tx) {
        self.notice = None;
        while let Some(d) = self.deeds.pop() {
            let said = d.said.clone();
            let moves = matches!(d.how, How::Move(_));
            if self.take_back(d, tx) {
                // What has its own word for it has said it. A move is there to see.
                if self.notice.is_none() && !moves {
                    self.say(&format!("Took back: {said}"));
                }
                tx.animated();
                return;
            }
        }
        self.say("There’s nothing to take back");
    }

    /// Takes back everything down to one thing, counted from the last.
    fn undo_to(&mut self, n: usize, tx: &mut Tx) {
        let n = (n + 1).min(self.deeds.len());
        for _ in 0..n {
            if let Some(d) = self.deeds.pop() {
                self.take_back(d, tx);
            }
        }
        self.say(&format!("Took back {}", crate::app::plural(n, "thing")));
    }

    /// Lists what can be taken back. Picking one takes back what came after it too.
    pub fn undo_menu(&mut self, at: impl Into<rune::PopupAnchor>, tx: &mut Tx) {
        if self.deeds.is_empty() {
            return self.undo(tx);
        }
        let time = |at: i64| crate::ui::clock(&rune::LocalTime::at(at * 1000));
        let menu = self.deeds.iter().rev().take(LISTED).enumerate().fold(PopupMenu::new(), |m, (i, d)| {
            m.item(PopupItem::new(i.to_string(), if i == 0 { format!("Undo: {} ({})", d.said, time(d.at)) } else { format!("And: {} ({})", d.said, time(d.at)) }))
        });
        tx.popup_menu(menu, at, |s: &mut App, picked, tx| if let Some(n) = picked.and_then(|p| p.parse().ok()) { s.undo_to(n, tx) });
    }
}
