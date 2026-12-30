//! Keeping the inbox small: rules, snoozing and unsubscribing.

use rune::{LocalTime, TextEdit, Tx};

use crate::app::{App, Page, Shelf, Undo, now, plural};
use crate::rules::Rule;
use crate::store::Change;
use crate::tls;

/// The form for making or changing a rule.
#[derive(Default)]
pub struct RuleForm {
    pub n: i64,
    pub account: String,
    pub address: TextEdit,
    pub says: TextEdit,
    pub unless: TextEdit,
    pub days: i64,
    pub stay: bool,
    pub hook: TextEdit,
    pub trouble: Option<String>,
}

/// Snoozed until there's an answer. New mail in a conversation always brings it back.
pub const ANSWER: i64 = 9_999_999_999;

/// What a web address is told. `text` is what Slack shows, and `content` what Discord does.
pub fn told_hook(m: &crate::store::Mail) -> serde_json::Value {
    let line = format!("{}: {}", m.name, m.subject);
    serde_json::json!({"text": line, "content": line, "id": m.id.to_string(), "account": m.account, "name": m.name, "address": m.address, "subject": m.subject, "received": m.received})
}

/// Until when, in words.
pub fn until(t: i64) -> String {
    if t == ANSWER { "they write again".into() } else { crate::ui::moment(t) }
}

/// Times to put a conversation off until, with their names.
pub fn later(now: i64) -> Vec<(String, i64)> {
    let t = LocalTime::at(now * 1000);
    let midnight = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second);
    let morning = |days: i64| midnight + days * 86_400 + 8 * 3600;
    // Days since 1970 began on a Thursday.
    let weekday = (now + i64::from(t.offset)).div_euclid(86_400).rem_euclid(7);
    let monday = (4 - weekday).rem_euclid(7);
    let mut out = Vec::new();
    if t.hour < 20 {
        out.push(("Later Today".into(), now + 3 * 3600));
    }
    out.push(("Tomorrow".into(), morning(1)));
    // On a Monday the next one is a week away, and on a Sunday it's tomorrow.
    if monday > 1 {
        out.push(("Monday".into(), morning(monday)));
    }
    out.push(("In a Week".into(), morning(7)));
    out.push(("In a Month".into(), morning(30)));
    out
}

/// The next time someone is likely to be at their mail, from when they've written before. None without enough to go by.
pub fn likely(wrote: &[i64], now: i64) -> Option<i64> {
    if wrote.len() < 6 {
        return None;
    }
    let (mut hours, mut days) = ([0_usize; 24], [0_usize; 7]);
    let day_of = |at: i64, offset: i64| (at + offset).div_euclid(86_400).rem_euclid(7) as usize;
    for at in wrote {
        let t = LocalTime::at(at * 1000);
        hours[t.hour as usize] += 1;
        days[day_of(*at, i64::from(t.offset))] += 1;
    }
    // Two hours together say more than one.
    let best = (6..22).max_by_key(|h| (hours[*h] + hours[(*h + 1) % 24], hours[*h], std::cmp::Reverse(*h)))?;
    if (hours[best] + hours[(best + 1) % 24]) * 4 < wrote.len() {
        return None;
    }
    let t = LocalTime::at(now * 1000);
    let midnight = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second);
    (0..8).map(|d| midnight + d * 86_400 + best as i64 * 3600)
        .filter(|at| *at > now + 600)
        .find(|at| days[day_of(*at, i64::from(t.offset))] * 14 >= wrote.len())
}

/// The mornings of the next two weeks.
pub fn days_ahead(now: i64) -> Vec<(String, i64)> {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let t = LocalTime::at(now * 1000);
    let eight = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second) + 8 * 3600;
    (1..=14)
        .map(|n| {
            let at = eight + n * 86_400;
            let d = LocalTime::at(at * 1000);
            let day = (at + i64::from(d.offset)).div_euclid(86_400).rem_euclid(7);
            (format!("{}, {} {}", DAYS[day as usize], crate::ui::month(d.month), d.day), at)
        })
        .collect()
}

impl App {
    /// Archives what an account's rules say to. Rules that wait are looked at each time, and the
    /// others only as mail comes in, so mail someone puts back stays.
    pub fn apply_rules(&mut self, account: &str, came: &[i64], now: i64) -> usize {
        let rules: Vec<&Rule> = self.rules.iter().filter(|r| r.account == account).collect();
        if rules.is_empty() {
            return 0;
        }
        let spared = self.store.spared().unwrap_or_default();
        let inbox = self.store.whole_inbox().unwrap_or_default();
        self.tell_hooks(&rules, &inbox, came);
        let mut out = Vec::new();
        for m in inbox.iter().filter(|m| m.account == account && !self.pins.contains(&m.thread) && !spared.contains(&m.id) && !self.suspects.contains_key(&m.id)) {
            let new = came.contains(&m.id);
            let mut text: Option<String> = None;
            let hit = rules.iter().filter(|r| !r.stay).any(|r| {
                let turn = if r.days == 0 { new } else { r.due(m.received, now) && !self.is_asleep(m.thread, now) };
                if !turn {
                    return false;
                }
                let words = !(r.says.is_empty() && r.unless.is_empty());
                if words && text.is_none() {
                    text = self.store.body(m.id).ok().flatten().map(|(b, _)| b);
                    // Without its text there's no telling what it says.
                    if text.is_none() {
                        return false;
                    }
                }
                r.means(account, &m.address, &m.subject, text.as_deref().unwrap_or_default())
            });
            if hit {
                out.push(m.id);
            }
        }
        let n = out.len();
        if n > 0 {
            self.change(&out, Change::Archive);
            self.store.log(now, "A rule", Change::Archive, &out).ok();
        }
        n
    }

    /// Tells the web addresses on rules about new mail: who it's from and its subject, never what it says.
    fn tell_hooks(&self, rules: &[&Rule], inbox: &[crate::store::Mail], came: &[i64]) {
        for r in rules.iter().filter(|r| !r.hook.is_empty()) {
            for m in inbox.iter().filter(|m| m.account == r.account && came.contains(&m.id) && !self.suspects.contains_key(&m.id)).take(20) {
                let body = if r.says.is_empty() && r.unless.is_empty() { Some(String::new()) } else { self.store.body(m.id).ok().flatten().map(|(b, _)| b) };
                if !body.is_some_and(|b| r.means(&m.account, &m.address, &m.subject, &b)) {
                    continue;
                }
                let (url, host, account, what) = (r.hook.clone(), r.host().to_string(), m.account.clone(), told_hook(m).to_string());
                if cfg!(test) {
                    continue;
                }
                std::thread::spawn(move || {
                    let step = crate::wire::begin(&account, &format!("Telling {host} about new mail"), "POST");
                    let done = tls::tell(&url, &what).map_err(|e| e.to_string());
                    step.end(done.is_ok(), done.as_ref().err().map_or("OK", String::as_str));
                });
            }
        }
    }

    pub fn is_ruled(&self, account: &str, address: &str) -> bool {
        self.rules.iter().any(|r| r.is_plain() && r.account == account && r.address == address)
    }

    /// Archives a sender's mail as it comes in to these accounts, along with what's here.
    pub fn always_archive(&mut self, accounts: &[String], address: &str, on: bool, tx: &mut Tx) {
        for a in accounts {
            if on && !self.is_ruled(a, address) {
                self.store.set_rule(&Rule::from(a, address)).ok();
            }
            for r in self.rules.iter().filter(|r| !on && r.is_plain() && r.account == *a && r.address == address) {
                self.store.drop_rule(r.n).ok();
            }
        }
        self.rules = self.store.rules().unwrap_or_default();
        if !on {
            return self.say(&format!("New mail from {address} will stay in the inbox"));
        }
        let threads: Vec<i64> = (self.mail.iter())
            .filter(|m| m.address == address && accounts.contains(&m.account))
            .map(|m| m.thread)
            .collect();
        self.archive(&threads, tx);
        self.say(&format!("Mail from {address} will skip the inbox"));
    }

    /// Opens the rule form, for a new rule or one to change.
    pub fn edit_rule(&mut self, rule: Rule, tx: &mut Tx) {
        let account = if rule.account.is_empty() {
            self.only.clone().or_else(|| self.accounts.first().map(|a| a.email.clone())).unwrap_or_default()
        } else {
            rule.account
        };
        self.rule = RuleForm {
            n: rule.n,
            account,
            address: TextEdit::new(rule.address),
            says: TextEdit::new(rule.says),
            unless: TextEdit::new(rule.unless),
            days: rule.days,
            stay: rule.stay,
            hook: TextEdit::new(rule.hook),
            trouble: None,
        };
        self.page = Page::Rule;
        if self.settings_open {
            tx.focus_window("main");
        }
        tx.focus(if self.rule.address.text.is_empty() { "rule-address" } else { "rule-says" }, false);
    }

    fn formed(&self) -> Rule {
        let f = &self.rule;
        Rule {
            n: f.n,
            account: f.account.clone(),
            address: f.address.text.trim().to_lowercase(),
            says: f.says.text.trim().into(),
            unless: f.unless.text.trim().into(),
            days: f.days,
            stay: f.stay,
            hook: f.hook.text.trim().into(),
        }
    }

    /// The inbox messages the rule on the form would archive now.
    pub fn rule_takes(&self) -> Vec<i64> {
        let (rule, now) = (self.formed(), now());
        if rule.stay {
            return Vec::new();
        }
        (self.mail.iter())
            .filter(|m| rule.due(m.received, now) && !self.is_asleep(m.thread, now))
            .filter(|m| {
                let plain = rule.says.is_empty() && rule.unless.is_empty();
                let body = if plain { None } else { self.store.body(m.id).ok().flatten().map(|(b, _)| b) };
                (plain || body.is_some()) && rule.means(&m.account, &m.address, &m.subject, body.as_deref().unwrap_or_default())
            })
            .map(|m| m.id)
            .collect()
    }

    pub fn save_rule(&mut self, tx: &mut Tx) {
        let rule = self.formed();
        if !rule.is_whole() {
            self.rule.trouble = Some("Say who the mail is from, or some words of three letters or more to look for.".into());
            return;
        }
        if !rule.hook.is_empty() && tls::parts(&rule.hook).is_none() {
            self.rule.trouble = Some("The web address has to begin with https://".into());
            return;
        }
        if rule.stay && rule.hook.is_empty() {
            self.rule.trouble = Some("A rule that leaves mail in the inbox needs a web address to tell, or it does nothing.".into());
            return;
        }
        let takes = self.rule_takes();
        if let Err(e) = self.store.set_rule(&rule) {
            self.rule.trouble = Some(format!("Letters couldn’t save that: {e}"));
            return;
        }
        self.rules = self.store.rules().unwrap_or_default();
        self.page = Page::Read;
        tx.blur();
        if takes.is_empty() {
            return self.say("Rule saved");
        }
        let n = takes.len();
        self.put(takes, Change::Archive, "A new rule");
        self.refresh();
        self.say_with(&format!("Rule saved. Archived {}", plural(n, "message")), Undo::Archive);
    }

    pub fn drop_rule(&mut self, n: i64) {
        self.store.drop_rule(n).ok();
        self.rules = self.store.rules().unwrap_or_default();
        self.say("Rule removed");
    }

    // Snoozing

    pub fn is_asleep(&self, thread: i64, now: i64) -> bool {
        self.asleep.get(&thread).is_some_and(|t| *t > now)
    }

    /// Puts a conversation out of sight until a time. It stays in the inbox everywhere else.
    pub fn snooze(&mut self, thread: i64, until: Option<i64>, tx: &mut Tx) {
        let next = (self.open == Some(thread) && self.shelf == Shelf::Inbox).then(|| self.after(&[thread])).flatten();
        if until.is_some() {
            self.nod_off(thread);
        }
        self.store.set_asleep(thread, until).ok();
        self.asleep = self.store.asleep().unwrap_or_default();
        if self.open == Some(thread) {
            self.close_reader();
        }
        if self.asleep.is_empty() {
            self.shelf = Shelf::Inbox;
        }
        self.refresh();
        match until {
            Some(t) => self.say(&format!("Snoozed until {}", crate::tidy::until(t))),
            None => self.say("Back in the inbox"),
        }
        if let Some(next) = next {
            self.show(next, tx);
        }
    }

    // Unsubscribing

    /// Whether a conversation in the inbox is from a list that says how to stop it.
    pub fn can_leave(&self, thread: i64) -> bool {
        let newest = self.mail.iter().find(|m| m.thread == thread);
        newest.is_some_and(|m| m.bulk && self.store.extra(m.id).leave.is_some())
    }

    /// Stops a mailing list, going by the open message.
    pub fn unsubscribe(&mut self, tx: &mut Tx) {
        let Some(id) = self.letters.last().map(|l| l.mail.id) else { return };
        if !self.leaving {
            self.leave_list(id, tx);
        }
    }

    /// Stops the mailing list a message is from.
    pub fn leave_list(&mut self, id: i64, tx: &mut Tx) {
        let Some(way) = self.store.extra(id).leave else { return };
        let Ok(Some(m)) = self.store.get(id) else { return };
        let (account, address) = (m.account, m.address);
        // Kept, to see later whether it stopped.
        self.store.set_left(&address, now()).ok();
        if way.at_once && !way.web.is_empty() {
            self.leaving = true;
            if let Some(handle) = self.handle.clone() {
                std::thread::spawn(move || {
                    let step = crate::wire::begin(&account, &format!("Unsubscribing from {address}"), "POST List-Unsubscribe=One-Click");
                    let done = tls::unsubscribe(&way.web).map_err(|e| e.to_string());
                    step.end(done.is_ok(), done.as_ref().err().map_or("OK", String::as_str));
                    handle.update(move |app, tx| app.unsubscribed(&account, &address, &way.web, done, tx));
                });
            }
        } else if !way.web.is_empty() {
            tx.open_url(&way.web).ok();
            self.say("Finish unsubscribing on the page that opened");
        } else {
            self.unsubscribe_by_mail(&account, &way.mail);
        }
    }

    pub fn unsubscribed(&mut self, account: &str, address: &str, web: &str, done: Result<(), String>, tx: &mut Tx) {
        self.leaving = false;
        if done.is_err() {
            tx.open_url(web).ok();
            return self.say("That didn’t work, so its page is open for you to finish");
        }
        let threads: Vec<i64> = (self.mail.iter())
            .filter(|m| m.address == address && m.account == account && m.bulk)
            .map(|m| m.thread)
            .collect();
        if threads.is_empty() {
            return self.say(&format!("Unsubscribed from {address}"));
        }
        self.archive(&threads, tx);
        self.say_with(&format!("Unsubscribed from {address}, and archived what was here"), Undo::Archive);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn someone_who_writes_in_the_morning_is_written_to_in_the_morning() {
        let now = 1_798_570_000;
        let t = LocalTime::at(now * 1000);
        let midnight = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second);
        // Every day for two weeks, a little after nine.
        let wrote: Vec<i64> = (1..15).map(|d| midnight - d * 86_400 + 9 * 3600 + d * 60).collect();
        let at = likely(&wrote, now).unwrap();
        assert!(LocalTime::at(at * 1000).hour == 9 && at > now && at < now + 2 * 86_400);
        assert_eq!(likely(&wrote[..4], now), None, "four messages say too little");
        let any: Vec<i64> = (0..48).map(|h| midnight - h * 3600).collect();
        assert_eq!(likely(&any, now), None, "any hour is no hour");
    }
}
