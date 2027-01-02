//! Pointing at something in the list, so a key acts on it without opening it first.

use rune::{Key, KeyEvent, Tx};

use crate::app::{App, Shelf};
use crate::groups::Line;
use crate::store::Change;
use crate::ui;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Row(i64),
    /// A group's heading, which stands for everything in it.
    Group(String),
}

/// Where the mouse is over the list, and whether it's the mouse that was used last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aim {
    over: Option<Target>,
    /// Moving through the list by keys scrolls rows under a mouse that's only resting there.
    mouse: bool,
    /// When the mouse came to it, and whether it's rested there long enough to want its buttons.
    since: Option<std::time::Instant>,
    rested: bool,
}

/// How long the mouse rests on a message before its buttons show. A quick press is always to open it.
pub const REST: f64 = 0.4;

impl App {
    /// The conversation being pointed at in the list.
    pub fn pointed_row(&self) -> Option<i64> {
        match self.target()?.0 {
            Target::Row(t) => Some(t),
            Target::Group(_) => None,
        }
    }

    /// What's being pointed at, and where in the list it is.
    fn target(&self) -> Option<(Target, usize)> {
        let over = self.aim.over.as_ref().filter(|_| self.prefs.points && self.aim.mouse && self.picked.is_empty())?;
        let at = self.lines.iter().position(|l| self.target_of(l) == *over)?;
        Some((over.clone(), at))
    }

    fn target_of(&self, l: &Line) -> Target {
        match l {
            Line::Row(i) => Target::Row(self.rows[*i].thread),
            Line::Group(g) => Target::Group(g.key.clone()),
            // A button, not something a key acts on.
            Line::More(k, _) => Target::Group(format!("{k} more")),
        }
    }

    pub fn aims_at(&self, t: &Target) -> bool {
        self.aim.over.as_ref() == Some(t) && self.target().is_some()
    }

    pub fn point(&mut self, t: Target) {
        self.comes_to(t);
        self.aim.mouse = true;
    }

    fn comes_to(&mut self, t: Target) {
        if self.aim.over.as_ref() != Some(&t) {
            self.aim = Aim { over: Some(t), mouse: self.aim.mouse, since: Some(std::time::Instant::now()), rested: false };
        }
    }

    /// Whether the mouse has rested on something, so a press on one of its buttons is meant.
    pub fn is_rested(&self, t: &Target) -> bool {
        self.aim.rested && self.aims_at(t)
    }

    /// Notices that it has. True when that's just happened.
    pub fn poll_rest(&mut self) -> bool {
        let now = !self.aim.rested && self.aim.over.is_some() && self.aim.since.is_some_and(|s| s.elapsed().as_secs_f64() >= REST);
        self.aim.rested |= now;
        now
    }

    #[cfg(any(test, debug_assertions))]
    pub fn rest_now(&mut self) {
        self.aim.rested = true;
    }

    /// A press on something in a row that came too soon to be for that: it opens the conversation.
    pub fn opens_instead(&mut self, thread: i64, tx: &mut Tx) -> bool {
        if self.picked_instead(thread, tx) {
            return true;
        }
        // By keyboard there's no mouse to have rested.
        if !self.aim.mouse || self.aim.over != Some(Target::Row(thread)) || self.is_rested(&Target::Row(thread)) {
            return false;
        }
        self.show(thread, tx);
        true
    }

    /// Something came under the mouse, or left it, which can happen with the mouse at rest.
    pub fn point_change(&mut self, t: Target, over: bool, tx: &mut Tx) {
        if over {
            self.comes_to(t);
            tx.wake_at(tx.clock() + REST + 0.01);
        } else if self.aim.over.as_ref() == Some(&t) {
            self.aim.over = None;
        }
    }

    pub fn stop_pointing(&mut self) {
        self.aim.mouse = false;
    }

    /// Does what a key says to what's being pointed at.
    pub fn aim_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some((t, _)) = self.target() else { return false };
        let what = match &e.key {
            Key::Backspace | Key::Delete => "delete",
            Key::Enter => "open",
            Key::Text(k) => match k.as_str() {
                "e" => "archive",
                "#" => "delete",
                "s" => "snooze",
                "u" => "mark",
                "!" if self.shelf == Shelf::Suspects => "yes-junk",
                "!" => "junk",
                "D" => "block-gone",
                "x" => "pick",
                "." => "pin",
                "b" => "to-board",
                "i" => "person",
                "n" if self.is_junky() => "junk",
                "U" => "leave",
                "n" => "mute",
                "d" => "aside",
                "q" => "later",
                "r" => "reply",
                "a" => "reply-all",
                "f" => "forward",
                "o" => "web",
                _ => return false,
            },
            _ => return false,
        };
        self.aim_does(&t, what, tx);
        true
    }

    pub fn aim_does(&mut self, t: &Target, what: &str, tx: &mut Tx) {
        let at = self.lines.iter().position(|l| self.target_of(l) == *t);
        self.aim_did(t, what, tx);
        // The next one slides under the mouse, which hasn't moved to say so.
        if self.lines.iter().all(|l| self.target_of(l) != *t) {
            self.aim.over = at.and_then(|i| self.lines.get(i)).map(|l| self.target_of(l));
            // Someone going down the list with one button has been resting all along.
        }
    }

    fn aim_did(&mut self, t: &Target, what: &str, tx: &mut Tx) {
        let threads = match t {
            Target::Row(t) => vec![*t],
            Target::Group(key) => self.group_of(key).map(|g| g.threads.clone()).unwrap_or_default(),
        };
        match (what, t) {
            ("archive", _) => self.archive(&threads, tx),
            ("delete", _) => self.go(&threads, Change::Trash, tx),
            ("mark", _) => {
                let unread = self.rows.iter().any(|r| threads.contains(&r.thread) && r.unread);
                self.mark(&threads, unread);
            }
            ("junk", _) if self.is_junky() => self.not_spam(&threads),
            ("yes-junk", _) => self.report_spam(&threads, tx),
            // A whole section opens the page, with its senders ticked. One sender's mail is one sender.
            ("leave", Target::Group(key)) if self.group_of(key).is_some_and(|g| g.address.is_none()) => self.quit_threads(&threads, tx),
            ("leave", _) => self.leave_threads(&threads, tx),
            ("junk", _) => self.report_spam(&threads, tx),
            ("block-gone", _) => self.block_senders(&threads, tx),
            ("snooze", _) if self.shelf == Shelf::Junk => {}
            ("snooze", _) => ui::snooze_from(self, t, threads, tx),
            ("pick", _) => self.picked = self.rows.iter().filter(|r| threads.contains(&r.thread)).map(|r| r.key.clone()).collect(),
            ("pin", Target::Row(t)) => self.pin(*t),
            ("more", Target::Row(_)) => self.menu_here(tx),
            ("mute", _) => self.mute(&threads, tx),
            ("aside", _) => self.to_pile(&threads, crate::piles::Pile::Aside, tx),
            ("later", _) => self.to_pile(&threads, crate::piles::Pile::Later, tx),
            ("to-board", Target::Row(t)) => {
                if let Some(id) = self.mail.iter().find(|m| m.thread == *t).map(|m| m.id) {
                    self.to_board(id, format!("t{t:x}"));
                }
            }
            ("open", Target::Group(key)) => self.fold(key),
            ("open", Target::Row(t)) => self.show(*t, tx),
            // Only one message can be answered at a time.
            (_, Target::Group(_)) => {}
            (other, Target::Row(t)) => {
                self.show(*t, tx);
                self.command(other, tx);
            }
        }
    }
}

impl App {
    /// What's offered for what's being pointed at: the action, its name, and its key.
    pub fn aim_offers(&self, t: &Target) -> Vec<(&'static str, &'static str, &'static str)> {
        let threads = match t {
            Target::Row(t) => vec![*t],
            Target::Group(key) => self.group_of(key).map(|g| g.threads.clone()).unwrap_or_default(),
        };
        // Blocking has a button of its own, so this is only for lists that can be asked.
        let list = threads.first().is_some_and(|t| self.leave_name(*t) == Some("Unsubscribe"));
        let leave = list.then_some(("leave", "Unsubscribe", "⇧U"));
        let unread = self.rows.iter().any(|r| r.unread && threads.contains(&r.thread));
        let mut out = match self.shelf {
            Shelf::Junk => vec![("junk", "Not Junk", "N"), ("delete", "Delete", "⌫")],
            Shelf::Suspects => vec![("junk", "Not Junk", "N"), ("yes-junk", "Junk", "!"), ("delete", "Delete", "⌫")],
            _ => {
                let mut all = vec![("archive", "Archive", "E"), ("delete", "Delete", "⌫"), ("block-gone", "Delete and Block", "⇧D"), ("snooze", "Snooze", "S"), ("mark", if unread { "Read" } else { "Unread" }, "U"), ("later", "Reply Later", "Q"), ("aside", "Set Aside", "D")];
                all.extend(leave);
                // These are for one conversation.
                if matches!(t, Target::Row(_)) {
                    all.extend([("pin", if threads.first().is_some_and(|t| self.pins.contains(t)) { "Unpin" } else { "Pin" }, "."), ("reply", "Reply", "R"), ("more", "More", "X")]);
                }
                return self.arranged("hover", all.into_iter().map(|o| (o.0, o)).collect());
            }
        };
        out.extend(leave);
        out
    }

    /// Whether what's listed is junk, or thought to be.
    pub fn is_junky(&self) -> bool {
        matches!(self.shelf, Shelf::Junk | Shelf::Suspects)
    }
}
