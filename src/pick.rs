//! Picking several conversations, and acting on them together.

use std::collections::HashSet;

use rune::Tx;

use crate::app::{App, Page, Row, Shelf, plural};
use crate::store::Change;

/// How a press picks: only this one, this one as well, or everything up to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Only,
    Also,
    Through,
}

impl App {
    /// Picks a row by its key. `Only` opens it and drops what was picked.
    pub fn pick(&mut self, key: &str, how: How, tx: &mut Tx) {
        // The conversation being read counts as picked once another joins it.
        if self.picked.is_empty() && how != How::Only {
            let open = self.rows.iter().find(|r| Some(r.thread) == self.open).map(|r| r.key.clone());
            if let Some(open) = open {
                self.anchor = Some(open.clone());
                self.picked.insert(open);
            }
        }
        match how {
            How::Only => {
                self.unpick();
                self.anchor = Some(key.into());
                return;
            }
            How::Also => {
                if !self.picked.remove(key) {
                    self.picked.insert(key.into());
                }
                self.anchor = Some(key.into());
            }
            How::Through => {
                let rows: Vec<&Row> = self.shown_rows().collect();
                let at = |k: &str| rows.iter().position(|r| r.key == k);
                let Some(to) = at(key) else { return };
                let from = self.anchor.as_deref().and_then(at).unwrap_or(to);
                let run = rows[from.min(to)..=from.max(to)].iter().map(|r| r.key.clone());
                let run: std::collections::BTreeSet<String> = run.collect();
                self.picked = run.into_iter().collect();
            }
        }
        if self.writing.is_some() {
            self.stop_writing(tx);
        }
        self.page = Page::Read;
        self.close_reader();
        tx.blur();
    }

    /// With Shift or Command down, a press on something in a row picks the row. True when it did.
    pub fn picked_instead(&mut self, thread: i64, tx: &mut Tx) -> bool {
        let how = match tx.mods() {
            m if m.shift => How::Through,
            m if m.cmd => How::Also,
            _ => return false,
        };
        let Some(key) = self.rows.iter().find(|r| r.thread == thread).map(|r| r.key.clone()) else { return false };
        self.pick(&key, how, tx);
        true
    }

    pub fn unpick(&mut self) {
        self.picked.clear();
        self.anchor = None;
    }

    pub fn pick_all(&mut self, tx: &mut Tx) {
        self.picked = self.rows.iter().map(|r| r.key.clone()).collect();
        self.page = Page::Read;
        self.close_reader();
        tx.blur();
    }

    /// Grows or shrinks what's picked by a row, as Shift with an arrow does.
    pub fn pick_step(&mut self, by: isize, tx: &mut Tx) {
        let rows: Vec<&Row> = self.shown_rows().collect();
        let at = |k: &String| rows.iter().position(|r| r.key == *k);
        let from = self.anchor.as_ref().and_then(at).or_else(|| rows.iter().position(|r| Some(r.thread) == self.open));
        let Some(from) = from else { return };
        let picked: Vec<usize> = self.picked.iter().filter_map(at).collect();
        // The end that moves is the one away from where it began.
        let end = match (picked.iter().min(), picked.iter().max()) {
            (Some(a), Some(b)) => if *a < from { *a } else { *b },
            _ => from,
        };
        let to = end.saturating_add_signed(by).min(rows.len() - 1);
        let (anchor, key) = (rows[from].key.clone(), rows[to].key.clone());
        self.pick(&key, How::Through, tx);
        self.anchor = Some(anchor);
        tx.scroll_into_view_in(crate::app::LIST, key);
    }

    pub fn picked_rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| self.picked.contains(&r.key))
    }

    /// The conversations picked, or the open one when none are.
    pub fn meant(&self) -> Vec<i64> {
        if self.picked.is_empty() {
            return self.open.into_iter().collect();
        }
        self.picked_rows().map(|r| r.thread).collect()
    }

    /// Marks conversations read or unread. Unread marks only the newest message, as mail apps do.
    pub fn mark(&mut self, threads: &[i64], seen: bool) {
        let mut once = HashSet::new();
        let ids: Vec<i64> = (self.pool().iter())
            .filter(|m| threads.contains(&m.thread) && m.seen != seen && (seen || once.insert(m.thread)))
            .map(|m| m.id)
            .collect();
        if !seen && self.open.is_some_and(|t| threads.contains(&t)) {
            self.close_reader();
        }
        self.change(&ids, if seen { Change::Read } else { Change::Unread });
        self.unpick();
        self.refresh();
        if !ids.is_empty() {
            self.did(&format!("Marked {} as {}", plural(ids.len(), "message"), if seen { "read" } else { "unread" }), move |s, _| {
                s.change(&ids, if seen { Change::Unread } else { Change::Read });
                s.refresh();
            });
        }
    }

    /// Marks messages read, which can be taken back.
    pub fn read_these(&mut self, ids: Vec<i64>) {
        if ids.is_empty() {
            return;
        }
        self.change(&ids, Change::Read);
        self.refresh();
        self.did(&format!("Marked {} as read", plural(ids.len(), "message")), move |s, _| {
            s.change(&ids, Change::Unread);
            s.refresh();
        });
    }

    /// Snoozes several conversations, or wakes them.
    pub fn snooze_all(&mut self, threads: &[i64], until: Option<i64>, tx: &mut Tx) {
        if let [one] = threads {
            self.unpick();
            return self.snooze(*one, until, tx);
        }
        self.did_snooze(threads, until);
        for t in threads {
            self.store.set_asleep(*t, until).ok();
        }
        self.asleep = self.store.asleep().unwrap_or_default();
        self.unpick();
        self.close_reader();
        if self.asleep.is_empty() {
            self.shelf = Shelf::Inbox;
        }
        self.refresh();
        let n = plural(threads.len(), "conversation");
        self.done(&match until {
            Some(t) => format!("Snoozed {n} until {}", crate::tidy::until(t)),
            None => format!("{n} back in the inbox"),
        });
    }
}
