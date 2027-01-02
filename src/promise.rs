//! What someone said they'd do by a day, noticed as it's sent, and brought up again when it's time.

use rune::{LocalTime, Tx};
use serde::{Deserialize, Serialize};

use crate::app::{App, Undo, now};
use crate::compose::Draft;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Promise {
    #[serde(skip)]
    pub n: i64,
    /// Their own sentence.
    pub said: String,
    pub to: String,
    pub subject: String,
    /// The Message-ID it answered, to find the conversation by.
    pub answers: String,
    #[serde(skip)]
    pub due: i64,
}

const DAYS: [&str; 7] = ["thursday", "friday", "saturday", "sunday", "monday", "tuesday", "wednesday"];
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// When a sentence says something will be done, at eight that morning.
fn day(low: &str, now: i64) -> Option<i64> {
    let t = LocalTime::at(now * 1000);
    let midnight = now - i64::from(t.hour * 3600 + t.minute * 60 + t.second);
    let eight = |days: i64| midnight + days * 86_400 + 8 * 3600;
    let has = |w: &str| low.contains(w);
    if ["today", "tonight", "this afternoon", "this evening", "end of day", "eod"].iter().any(|w| low.split(|c: char| !c.is_alphanumeric() && c != ' ').any(|p| format!(" {p} ").contains(&format!(" {w} ")))) {
        // Later today, while there's some of it left.
        return Some(if t.hour < 15 { midnight + 16 * 3600 } else { now + 2 * 3600 });
    }
    if has("tomorrow") {
        return Some(eight(1));
    }
    let weekday = (now + i64::from(t.offset)).div_euclid(86_400).rem_euclid(7);
    let ahead = |to: i64| match (to - weekday).rem_euclid(7) { 0 => 7, n => n };
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if let Some(i) = DAYS.iter().position(|d| words.iter().any(|w| w == d || (w.len() >= 3 && *w != "sat" && *w != "sun" && *w != "wed" && &d[..3] == *w))) {
        return Some(eight(ahead(i as i64)));
    }
    if has("next week") {
        return Some(eight(ahead(4)));
    }
    if has("end of the week") || has("end of week") || has("this week") {
        return Some(eight(match (1 - weekday).rem_euclid(7) { 0 if t.hour < 12 => 0, 0 => 7, n => n }));
    }
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).and_then(|n| n.trim_end_matches(|c: char| c.is_alphabetic()).parse::<i64>().ok());
        if let (Some(m), Some(d)) = (MONTHS.iter().position(|m| w.starts_with(m) && (w.len() == 3 || w.len() > 4)), next.filter(|d| (1..=31).contains(d))) {
            let year = i64::from(t.year);
            let at = |y: i64| crate::imap::days(y, m as i64 + 1, d) * 86_400 + 8 * 3600 - i64::from(t.offset);
            return Some(if at(year) < now { at(year + 1) } else { at(year) });
        }
        if *w == "in" && words.get(i + 2).is_some_and(|d| d.starts_with("day")) {
            let n = match words[i + 1] { "a" | "one" => 1, "two" => 2, "three" => 3, "four" => 4, "five" => 5, n => n.parse().ok().filter(|n| (1..60).contains(n))? };
            return Some(eight(n));
        }
    }
    None
}

/// The first thing a message promises by a day, and when to bring it up.
pub fn find(body: &str, now: i64) -> Option<(String, i64)> {
    const WILL: [&str; 12] = ["i'll ", "i will ", "we'll ", "we will ", "i'm going to ", "i am going to ", "i can have ", "i can get ", "i can send ", "let me get back", "you'll have ", "i plan to "];
    // These say where someone will be, not what they'll do.
    const ONLY: [&str; 10] = ["i'll be ", "i will be ", "we'll be ", "we will be ", "i'll see you", "i will see you", "i'll wait", "i'll let you", "if you", "i'll have to pass"];
    crate::claude::own_words(body).split(['.', '!', '?', '\n']).find_map(|s| {
        let s = s.trim();
        let low = s.to_lowercase().replace('’', "'");
        if !WILL.iter().any(|w| low.contains(w)) || ONLY.iter().any(|w| low.contains(w)) || s.chars().count() > 240 {
            return None;
        }
        day(&low, now).map(|at| (s.to_string(), at))
    })
}

impl App {
    /// Says a message went, and offers to bring up what it promised.
    pub fn sent_with_promise(&mut self, d: &Draft) {
        self.sent_holds(d);
        let found = (self.prefs.promises && d.calendar.is_empty()).then(|| find(&d.body, now())).flatten();
        let Some((said, due)) = found else { return self.say("Sent") };
        let short: String = if said.chars().count() > 60 { said.chars().take(58).collect::<String>() + "…" } else { said.clone() };
        self.offered = Some(Promise { n: 0, said, to: d.to.clone(), subject: d.subject.clone(), answers: d.answers.clone(), due });
        self.say_with(&format!("Sent. You wrote “{short}”"), Undo::Promise);
    }

    pub fn keep_promise(&mut self) {
        if let Some(p) = self.offered.take() {
            self.store.set_promise(&p).ok();
            self.read_promises();
            self.say(&format!("You’ll be reminded {}", crate::ui::moment(p.due)));
        }
    }

    pub fn read_promises(&mut self) {
        self.promises = self.store.promises().unwrap_or_default();
    }

    pub fn done_promise(&mut self, n: i64) {
        if let Some(p) = self.promises.iter().find(|p| p.n == n).cloned() {
            self.did("Finished a promise", move |s, _| {
                s.store.set_promise(&p).ok();
                s.read_promises();
            });
        }
        self.store.drop_promise(n).ok();
        self.read_promises();
        self.done("Done");
    }

    pub fn open_promise(&mut self, n: i64, tx: &mut Tx) {
        let Some(p) = self.promises.iter().find(|p| p.n == n).cloned() else { return };
        match self.store.by_message(&p.answers) {
            Some(id) => self.open_task(id, tx),
            None => self.say("That conversation isn’t kept on this Mac"),
        }
    }

    /// Notifies about promises whose time has come, once each.
    pub fn tell_promises(&mut self, now: i64) {
        let mut told: Vec<i64> = self.store.setting("promises told").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let had = told.len();
        for p in self.promises.iter().filter(|p| p.due <= now) {
            if !told.contains(&p.n) {
                told.push(p.n);
                let thread = self.store.by_message(&p.answers).and_then(|id| self.store.get(id).ok().flatten()).map_or(0, |m| m.thread);
                crate::app::post_notice(&format!("promise {}", p.n), &format!("You told {}", p.to), &p.said, thread);
            }
        }
        if told.len() > had {
            told.retain(|n| self.promises.iter().any(|p| p.n == *n));
            self.store.set_setting("promises told", &serde_json::to_string(&told).unwrap_or_default()).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promises_with_a_day_are_noticed_and_plans_are_not() {
        let t = LocalTime::at(1_798_506_000_000);
        // Noon on a Monday, wherever this runs.
        let now = 1_798_506_000 - i64::from(t.hour * 3600 + t.minute * 60 + t.second) + 12 * 3600;
        let ahead = |s: &str| find(s, now).map(|(_, at)| (at - now).div_euclid(3600));
        assert_eq!(ahead("Thanks! I’ll send it Friday. Talk soon"), Some(92));
        assert_eq!(ahead("I'll get you the numbers tomorrow"), Some(20));
        assert_eq!(ahead("We'll have it done in two days."), Some(44));
        assert_eq!(ahead("I will finish today"), Some(4));
        assert_eq!(ahead("I'll send the rest next week"), Some(164));
        assert_eq!(find("Ok. I'll send it Friday", now).unwrap().0, "I'll send it Friday");
        for s in ["I'll be out Friday", "See you Friday", "I'll send it", "Can you send it Friday?", "Great\n\n> I'll send it Friday", "I'll take the satin one"] {
            assert_eq!(find(s, now), None, "{s}");
        }
        assert!(ahead("I'll invoice you January 5th").is_some_and(|h| h > 150));
    }
}
