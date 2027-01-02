//! Less coming in: conversations that are muted, and senders whose mail comes together once a day.

use rune::{LocalTime, Tx};

use crate::app::{App, Undo, now, plural};
use crate::store::{Change, Mail};

pub const WHO: &str = "Muted";

/// One sender's part of the day's digest, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    pub address: String,
    pub name: String,
    pub mail: Vec<Mail>,
}

/// Whether what someone wrote speaks to a person by name.
fn names(body: &str, name: &str) -> bool {
    let Some(first) = name.split_whitespace().next().filter(|n| n.chars().count() > 1) else { return false };
    crate::claude::own_words(body).split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case(first))
}

impl App {
    pub fn muted(&self) -> Vec<i64> {
        self.store.setting("mutes").and_then(|m| serde_json::from_str(&m).ok()).unwrap_or_default()
    }

    pub fn is_muted(&self, thread: i64) -> bool {
        self.mutes.contains(&thread)
    }

    pub fn read_quiet(&mut self) {
        self.mutes = self.muted().into_iter().collect();
        self.digest = self.store.setting("digest").and_then(|d| serde_json::from_str(&d).ok()).unwrap_or_default();
    }

    /// Mutes conversations and archives them, or lets them speak again.
    pub fn mute(&mut self, threads: &[i64], tx: &mut Tx) {
        let (mut all, deeds) = (self.muted(), self.deed_mark());
        let was = serde_json::to_string(&all).unwrap_or_default();
        let on = threads.iter().any(|t| !all.contains(t));
        all.retain(|t| !threads.contains(t));
        if on {
            all.extend(threads);
            // The oldest ones have long gone quiet by themselves.
            let extra = all.len().saturating_sub(2000);
            all.drain(..extra);
        }
        self.store.set_setting("mutes", &serde_json::to_string(&all).unwrap_or_default()).ok();
        self.read_quiet();
        self.did_settings("Muted", vec![("mutes", was)], |s, _| s.read_quiet());
        if on {
            self.archive(threads, tx);
            self.did_as_one(deeds, "Muted a conversation");
            self.say_with("Muted. Answers go to the archive unless someone names you", Undo::Archive);
        } else {
            self.did_as_one(deeds, "Unmuted a conversation");
            self.done("No longer muted");
        }
    }

    pub fn unmute_all(&mut self) {
        self.store.set_setting("mutes", "[]").ok();
        self.read_quiet();
        self.say("Nothing is muted");
    }

    /// Archives what just came to a muted conversation, unless it speaks to the person by name.
    pub fn hush(&mut self, came: &[i64], now: i64) {
        if self.mutes.is_empty() {
            return;
        }
        let ids: Vec<i64> = came.iter().copied().filter(|id| {
            let Ok(Some(m)) = self.store.get(*id) else { return false };
            let body = self.store.body(*id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            self.mutes.contains(&m.thread) && !names(&body, &self.my_name(&m.account))
        }).collect();
        if !ids.is_empty() {
            self.change(&ids, Change::Archive);
            self.store.log(now, WHO, Change::Archive, &ids).ok();
        }
    }

    /// Whether a sender's mail waits for the day's digest.
    pub fn is_digested(&self, address: &str) -> bool {
        self.digest.iter().any(|a| a == address)
    }

    pub fn set_digest(&mut self, address: &str, on: bool) {
        let was = self.digest.clone();
        self.did(if on { "Put a sender in the digest" } else { "Took a sender out of the digest" }, move |s, _| {
            s.store.set_setting("digest", &serde_json::to_string(&was).unwrap_or_default()).ok();
            s.digest = was;
            s.refresh();
        });
        self.digest.retain(|a| a != address);
        if on {
            self.digest.push(address.into());
        }
        self.store.set_setting("digest", &serde_json::to_string(&self.digest).unwrap_or_default()).ok();
        self.refresh();
        self.done(if on { "Their mail comes together once a day, on Today" } else { "Their mail comes to the inbox again" });
    }

    /// When the newest digest was made up: the last time it was the hour for it.
    pub fn digest_at(&self, now: i64) -> i64 {
        let t = LocalTime::at(now * 1000);
        let today = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second) + self.prefs.digest_hour * 3600;
        if today <= now { today } else { today - 86_400 }
    }

    /// What's in the day's digest. Mail since then waits for the next one.
    pub fn bundles(&self, of: Option<&str>) -> Vec<Bundle> {
        let until = self.digest_at(now());
        let mut out: Vec<Bundle> = Vec::new();
        for m in self.mail.iter().filter(|m| m.received < until && self.is_digested(&m.address) && !self.suspects.contains_key(&m.id) && self.shows(of, &m.account)) {
            match out.iter_mut().find(|b| b.address == m.address) {
                Some(b) => b.mail.push(m.clone()),
                None => out.push(Bundle { address: m.address.clone(), name: m.name.clone(), mail: vec![m.clone()] }),
            }
        }
        out.sort_by_key(|b| std::cmp::Reverse(b.mail.len()));
        out
    }

    /// Archives the day's digest, or one sender's part of it.
    pub fn clear_digest(&mut self, address: Option<&str>) {
        let ids: Vec<i64> = self.bundles(self.today_of.as_deref()).iter().filter(|b| address.is_none_or(|a| a == b.address)).flat_map(|b| b.mail.iter().map(|m| m.id)).collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        self.put(ids, Change::Archive, "You");
        self.refresh();
        self.say_with(&format!("Archived {}", plural(n, "message")), Undo::Archive);
    }

    /// Bulk senders who write the most and aren't in the digest yet.
    pub fn noisy(&self) -> Vec<(String, String, usize)> {
        let since = now() - 30 * 86_400;
        let mut out: Vec<(String, String, usize)> = Vec::new();
        for m in self.store.lately(3000).unwrap_or_default().iter().filter(|m| m.bulk && m.received > since) {
            if self.is_digested(&m.address) || self.watched.contains(&m.address) || self.suspects.contains_key(&m.id) || self.is_mine(&m.account, &m.address) {
                continue;
            }
            match out.iter_mut().find(|(a, ..)| *a == m.address) {
                Some((.., n)) => *n += 1,
                None => out.push((m.address.clone(), m.name.clone(), 1)),
            }
        }
        out.retain(|(.., n)| *n >= 5);
        out.sort_by_key(|(.., n)| std::cmp::Reverse(*n));
        out.truncate(6);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn being_named_is_noticed_in_their_words_only() {
        assert!(names("Tom, can you look?", "Tom Shafer") && names("ask @tom", "Tom Shafer"));
        assert!(!names("See you tomorrow", "Tom Shafer") && !names("Fine by me\n\nOn Monday, Dana wrote:\n> Tom, can you look?", "Tom Shafer"));
    }
}
