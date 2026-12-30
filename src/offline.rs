//! How much old mail is kept on this Mac, and moving mail from one account to another.
//!
//! Old mail is read on a connection of its own, newest first, a little at a time. It's only a copy:
//! nothing on the server changes, and nothing is taken off this Mac that can't be fetched again.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rune::{PopupItem, PopupMenu, Tx};
use serde::{Deserialize, Serialize};

use crate::app::{App, now, plural};
use crate::imap::{self, Imap};
use crate::store::Change;
use crate::sync::Arrived;

const YEAR: i64 = 366 * 86_400;
const BATCH: usize = 15;
/// How long to rest between batches, so mail services aren't leaned on.
const REST: Duration = Duration::from_millis(250);
/// How often to look for more to keep.
const EVERY: i64 = 6 * 3600;
/// How many pages of old mail go at once when there's too much.
const GO: usize = 300;

/// How far a folder has been gone through.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub validity: u32,
    /// Everything from this number up has been seen to. 0 for nothing yet.
    pub low: u32,
}

#[derive(Default)]
pub struct Offline {
    pub stop: Option<Arc<AtomicBool>>,
    /// Who's being read, how many have come, and how far back that is.
    pub who: String,
    pub came: usize,
    pub back_to: i64,
    pub full: bool,
}

/// Goes through one folder from where it was left. `kept` takes each batch, and says whether to go on.
pub fn go_through<S: Read + Write>(
    imap: &mut Imap<S>, account: &str, folder: &str, since: i64, place: &mut Place, known: &mut HashSet<i64>, stop: &AtomicBool, kept: &mut dyn FnMut(Vec<Arrived>, &Place) -> bool,
) -> imap::Result<bool> {
    let there = imap.select(folder)?;
    if there.validity != place.validity {
        *place = Place { validity: there.validity, low: 0 };
    }
    let mut uids = imap.since(since)?;
    uids.retain(|u| place.low == 0 || *u < place.low);
    uids.sort_unstable();
    uids.reverse();
    for some in uids.chunks(BATCH) {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let new: Vec<_> = imap.about(some)?.into_iter().filter(|e| known.insert(e.id)).collect();
        let came = if new.is_empty() { Vec::new() } else { crate::sync::fetch(imap, account, &new)? };
        place.low = some.last().copied().unwrap_or(place.low);
        if !kept(came, place) {
            return Ok(false);
        }
        if !cfg!(test) {
            std::thread::sleep(REST);
        }
    }
    Ok(true)
}

impl App {
    pub fn choose_offline(&mut self, years: i64, tx: &mut Tx) {
        self.stop_offline();
        if years > self.prefs.offline {
            // Further back than before begins again, skipping what's here.
            for a in &self.accounts {
                self.store.set_setting(&format!("offline {}", a.email), "").ok();
            }
        }
        self.prefer(move |p| p.offline = years, tx);
        self.store.set_setting("offline at", "0").ok();
        self.offline.full = false;
        self.offline_if_due(now());
    }

    pub fn stop_offline(&mut self) {
        if let Some(s) = self.offline.stop.take() {
            s.store(true, Ordering::Relaxed);
        }
    }

    fn most_kept(&self) -> i64 {
        self.prefs.offline_most.max(100) << 20
    }

    pub fn offline_if_due(&mut self, now: i64) {
        self.trim();
        let at: i64 = self.store.setting("offline at").and_then(|s| s.parse().ok()).unwrap_or(0);
        if self.prefs.offline <= 0 || self.offline.stop.is_some() || now - at < EVERY || self.offline.full {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        let since = now - self.prefs.offline * YEAR;
        let all: Vec<_> = self.accounts.iter().filter(|a| a.can_tell()).filter_map(|a| Some((self.login_of(a)?, self.store.known(&a.email).unwrap_or_default().into_keys().collect::<HashSet<i64>>(), self.places_of(&a.email)))).collect();
        let stop = Arc::new(AtomicBool::new(false));
        self.offline.stop = Some(stop.clone());
        self.offline.came = 0;
        std::thread::spawn(move || {
            for (who, mut known, mut places) in all {
                let email = who.email.clone();
                let went = crate::sync::on_its_own(&who).and_then(|mut imap| {
                    for folder in imap.worth_keeping()? {
                        let mut place = places.remove(&folder).unwrap_or_default();
                        let (h, e, f, s) = (handle.clone(), email.clone(), folder.clone(), stop.clone());
                        let on = go_through(&mut imap, &email, &folder, since, &mut place, &mut known, &stop, &mut |came, place| {
                            let (e, f, s, place) = (e.clone(), f.clone(), s.clone(), place.clone());
                            h.update(move |app: &mut Self, _| app.got_old(&e, &f, came, place, &s));
                            true
                        })?;
                        if !on {
                            break;
                        }
                    }
                    Ok(())
                });
                // One account that can't be read is no reason to leave out the others.
                drop(went);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
            }
            handle.update(move |app: &mut Self, _| {
                app.offline.stop = None;
                app.store.set_setting("offline at", &now.to_string()).ok();
            });
        });
    }

    fn places_of(&self, account: &str) -> std::collections::HashMap<String, Place> {
        self.store.setting(&format!("offline {account}")).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Keeps some old mail. It's never put in the inbox, and nothing tells about it.
    pub fn got_old(&mut self, account: &str, folder: &str, came: Vec<Arrived>, place: Place, stop: &AtomicBool) {
        if stop.load(Ordering::Relaxed) || self.accounts.iter().all(|a| a.email != account) {
            return;
        }
        let here = self.store.known(account).unwrap_or_default();
        let mut places = self.places_of(account);
        places.insert(folder.into(), place);
        self.store.together(|s| {
            for a in came.iter().filter(|a| !here.contains_key(&a.entry.id)) {
                s.add(account, &a.entry, a.received, &a.parsed, false)?;
            }
            s.set_setting(&format!("offline {account}"), &serde_json::to_string(&places).unwrap_or_default())
        }).ok();
        self.offline.who = account.into();
        self.offline.came += came.len();
        if let Some(a) = came.last() {
            self.offline.back_to = a.received;
        }
        if self.store.size() > self.most_kept() {
            stop.store(true, Ordering::Relaxed);
            self.offline.stop = None;
            self.offline.full = true;
        }
    }

    /// When there's more than was asked for, the pages of the oldest archived mail go. Their text stays,
    /// and the page is fetched again when one is opened.
    pub fn trim(&mut self) {
        if self.store.size() > self.most_kept() {
            self.store.drop_pages(GO).ok();
        }
    }

    pub fn offline_told(&self) -> String {
        let kept = format!("{} kept, {}", plural(self.store.how_many().unwrap_or(0), "message"), crate::room::size(self.store.size().max(0) as u64));
        if self.offline.stop.is_some() {
            let since = if self.offline.back_to > 0 { let t = rune::LocalTime::at(self.offline.back_to * 1000); format!(", back to {} {}", crate::ui::month(t.month), t.year) } else { String::new() };
            return format!("{kept}. Reading {}: {} so far{since}", if self.offline.who.is_empty() { "your accounts" } else { &self.offline.who }, self.offline.came);
        }
        if self.offline.full { format!("{kept}. It reached the limit, so older mail stays on the server") } else { kept }
    }

    // Between accounts

    pub fn account_menu_to(&self, account: &str) -> PopupMenu {
        self.accounts.iter().filter(|a| a.email != account).fold(PopupMenu::new(), |m, a| m.item(PopupItem::new(format!("hand {}", a.email), a.email.clone())))
    }

    /// Moves conversations to another account. Each message is put there whole first, and only once that
    /// server has taken it does the one here go to its trash.
    pub fn hand_over(&mut self, threads: &[i64], to: &str) {
        let mail: Vec<_> = self.mail.iter().filter(|m| threads.contains(&m.thread) && m.account != to).cloned().collect();
        let mut by: std::collections::HashMap<String, Vec<(i64, String, bool)>> = std::collections::HashMap::new();
        for m in &mail {
            if let Ok(Some((account, key))) = self.store.place(m.id) {
                by.entry(account).or_default().push((m.id, key, m.seen));
            }
        }
        let login = |s: &Self, email: &str| s.accounts.iter().find(|a| a.email == email && a.can_tell()).and_then(|a| s.login_of(a));
        let from: Option<Vec<_>> = by.into_iter().map(|(a, m)| Some((login(self, &a)?, m))).collect();
        let (Some(from), Some(into), Some(handle)) = (from, login(self, to), self.handle.clone()) else { return self.say("Letters isn’t connected to both accounts right now") };
        if from.is_empty() {
            return;
        }
        self.say(&format!("Moving {} to {to}…", plural(mail.len(), "message")));
        std::thread::spawn(move || {
            let mut moved = Vec::new();
            let went = crate::sync::on_its_own(&into).and_then(|mut there| {
                for (who, mail) in from {
                    let mut here = crate::sync::on_its_own(&who)?;
                    hand(&mut here, &mut there, &mail, &mut moved)?;
                }
                Ok(())
            });
            handle.update(move |s: &mut Self, _| s.handed_over(&into.email, moved, went.err().map(|e| e.to_string())));
        });
    }

    pub fn handed_over(&mut self, to: &str, moved: Vec<i64>, trouble: Option<String>) {
        let n = moved.len();
        if n > 0 {
            self.put(moved, Change::Trash, "You");
            self.refresh();
        }
        if let Some(a) = self.accounts.iter().find(|a| a.email == to && a.can_tell()) {
            a.tell(crate::sync::Job::Check);
        }
        match trouble {
            Some(why) if n == 0 => self.say(&format!("Nothing was moved: {why}")),
            Some(why) => self.say(&format!("Moved {}, then stopped: {why}", plural(n, "message"))),
            None if n == 0 => self.say("Nothing was moved. The server no longer has it"),
            None => self.say(&format!("Moved {} to {to}. The one here is in the trash", plural(n, "message"))),
        }
    }
}

/// Puts each message in another account's inbox. `moved` gets those its server has taken.
pub fn hand<A: Read + Write, B: Read + Write>(here: &mut Imap<A>, there: &mut Imap<B>, mail: &[(i64, String, bool)], moved: &mut Vec<i64>) -> imap::Result<()> {
    for (id, key, seen) in mail {
        // One the server no longer has is left alone.
        let Some((raw, at)) = here.whole_at(key, *id)? else { continue };
        there.put_dated("INBOX", &raw, at, *seen)?;
        moved.push(*id);
    }
    Ok(())
}
