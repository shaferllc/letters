//! Alerts that fixed themselves: when something is back up, that and the mail about it being down
//! have nothing left to say.

use crate::app::{App, plural};
use crate::store::{Change, Mail};

pub const WHO: &str = "Fixed by itself";
/// How far back to look for what an alert answers.
const BACK: i64 = 14 * 86_400;

/// What sits in a subject around the name of the thing, and what's left in its place.
const UP: [(&str, &str); 20] = [
    (" is back up", ""), (" are back up", ""), (" is up again", ""), (" is back online", ""), (" is online again", ""), (" has recovered", ""), (" have recovered", ""),
    (" is resolved", ""), (" has been resolved", ""), (" is responding again", ""), (" is reachable again", ""), (" is back to normal", ""),
    (" are reaching ", " "), (" is reaching ", " "), ("recovered:", ""), ("resolved:", ""), ("[resolved]", ""), ("[recovered]", ""), ("[up]", ""), ("up:", ""),
];
const DOWN: [(&str, &str); 15] = [
    (" is down", ""), (" are down", ""), (" went down", ""), (" has gone down", ""), (" is offline", ""), (" is unreachable", ""), (" is not responding", ""),
    (" are not responding", ""), (" isn't responding", ""), (" are not reaching ", " "), (" is not reaching ", " "), ("[down]", ""), ("[triggered]", ""), ("[firing]", ""), ("down:", ""),
];

/// Whether a subject says something is back, or down, and what.
pub fn state(subject: &str) -> Option<(bool, String)> {
    let s = subject.to_lowercase().replace('’', "'");
    let find = |all: &[(&str, &str)]| {
        all.iter().find_map(|(w, put)| {
            // `up:` has to begin what's said, or it would be found in `backup:` and `follow up:`.
            let i = s.match_indices(w).map(|(i, _)| i).find(|i| *i == 0 || !w.starts_with(char::is_alphabetic) || !s[..*i].trim_end().ends_with(char::is_alphanumeric))?;
            Some(format!("{}{put}{}", &s[..i], &s[i + w.len()..]))
        })
    };
    // The longer way of putting it is tried first: "is not reaching" also holds "reaching".
    let (up, rest) = find(&DOWN).map(|r| (false, r)).or_else(|| find(&UP).map(|r| (true, r)))?;
    let words: Vec<&str> = rest.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "triage" | "again" | "re" | "fwd" | "now")).collect();
    (!words.is_empty()).then(|| (up, words.join(" ")))
}

impl App {
    /// Archives alerts about what has since come back. One that broke again stays.
    pub fn close_fixed(&mut self, now: i64) -> usize {
        if !self.prefs.closes {
            return 0;
        }
        let spared = self.store.spared().unwrap_or_default();
        let ups: Vec<(Mail, String)> = (self.mail.iter())
            .filter(|m| m.received > now - BACK && !spared.contains(&m.id) && self.open != Some(m.thread) && !self.suspects.contains_key(&m.id))
            .filter_map(|m| state(&m.subject).filter(|(up, _)| *up).map(|(_, what)| (m.clone(), what)))
            .collect();
        if ups.is_empty() {
            return 0;
        }
        let downs: Vec<(Mail, String)> = (self.store.lately(1500).unwrap_or_default().into_iter())
            .filter(|m| m.received > now - BACK)
            .filter_map(|m| state(&m.subject).filter(|(up, _)| !*up).map(|(_, what)| (m, what)))
            .collect();
        let mut over: Vec<i64> = Vec::new();
        for (up, what) in &ups {
            let of: Vec<i64> = downs.iter().filter(|(d, w)| d.address == up.address && w == what && d.received <= up.received).map(|(d, _)| d.id).collect();
            // With nothing it answers, it may be news.
            if !of.is_empty() {
                over.push(up.id);
                over.extend(of);
            }
        }
        over.sort_unstable();
        over.dedup();
        let ids: Vec<i64> = self.mail.iter().filter(|m| over.contains(&m.id) && !spared.contains(&m.id) && self.open != Some(m.thread)).map(|m| m.id).collect();
        if ids.is_empty() {
            return 0;
        }
        let on = self.store.listed().unwrap_or_default();
        for l in &self.lists {
            let done: Vec<i64> = over.iter().copied().filter(|id| on.contains(&(l.n, *id))).collect();
            self.store.tick(l.n, &done, now).ok();
        }
        self.change(&ids, Change::Archive);
        self.store.log(now, WHO, Change::Archive, &ids).ok();
        self.refresh();
        self.feed_lists();
        self.say(&format!("Put away {} that fixed themselves", plural(ids.len(), "alert")));
        ids.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ends_of_an_alert_name_the_same_thing() {
        for (down, up) in [
            ("Bilge queue is down", "Bilge queue is back up"),
            ("[dply status] DOWN: Builds & deploys (queue)", "[dply status] Recovered: Builds & deploys (queue)"),
            ("Triage: Stripe webhooks are not reaching dply", "Stripe webhooks are reaching dply again"),
            ("🔴 api.a.test is unreachable", "✅ api.a.test is reachable again"),
        ] {
            let (d, u) = (state(down).unwrap(), state(up).unwrap());
            assert!(!d.0 && u.0, "{down} / {up}");
            assert_eq!(d.1, u.1);
        }
        for s in ["10 days left before prices go back up!", "Backup: finished", "A way to dial down tinnitus", "Follow up: lunch", "Is down"] {
            assert_eq!(state(s).filter(|(up, _)| *up), None, "{s}");
        }
    }
}
