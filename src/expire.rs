//! Offers that end. A sale's email is put away once its last day has passed.

use rune::LocalTime;

use crate::app::App;
use crate::store::Change;

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// The last day an offer is good for, as days since 1970 by this Mac's clock, if it says.
pub fn last_day(text: &str, received: i64) -> Option<i64> {
    let t = LocalTime::at(received * 1000);
    let came = (received + i64::from(t.offset)).div_euclid(86_400);
    let low: String = text.chars().take(6000).collect::<String>().to_lowercase().replace('’', "'");
    let has = |all: &[&str]| all.iter().any(|w| low.contains(w));
    if has(&["ends tonight", "ends today", "ending tonight", "today only", "expires today", "expires tonight", "ends at midnight", "final hours", "last day to save", "last day for", "one day only", "24 hours only"]) {
        return Some(came);
    }
    if has(&["ends tomorrow", "expires tomorrow", "ends in 24 hours"]) {
        return Some(came + 1);
    }
    // The latest day named after words that end something, since a second date is often a longer offer.
    let mut last: Option<i64> = None;
    for word in ["ends ", "ends on ", "expires ", "expires on ", "valid through ", "valid until ", "valid thru ", "good through ", "good thru ", "offer ends ", "sale ends ", "now through ", "through ", "until "] {
        for (at, _) in low.match_indices(word) {
            let rest: Vec<&str> = low[at + word.len()..].split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ')' | '|' | ';' | '*' | '!')).filter(|w| !w.is_empty()).take(4).collect();
            // A day of the week may come first: "ends Sunday, Jan 3".
            let from = usize::from(rest.first().is_some_and(|w| w.ends_with("day") || ["sun", "mon", "tue", "tues", "wed", "thu", "thur", "thurs", "fri", "sat"].contains(w)));
            let day = (|| {
                let w = rest.get(from)?;
                let (m, d) = match w.split_once('/') {
                    Some((m, d)) => (m.parse::<i64>().ok()?, d.split('/').next()?.parse::<i64>().ok()?),
                    None => {
                        let m = MONTHS.iter().position(|m| w.starts_with(m) && w.len() <= 9)? as i64 + 1;
                        (m, rest.get(from + 1)?.trim_end_matches(|c: char| c.is_alphabetic()).parse::<i64>().ok()?)
                    }
                };
                if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
                    return None;
                }
                let of = |y: i64| crate::imap::days(y, m, d);
                let year = i64::from(t.year);
                // January, in mail from December, is next year's.
                let day = if of(year) < came - 60 { of(year + 1) } else { of(year) };
                (day >= came - 1 && day <= came + 120).then_some(day)
            })();
            last = last.max(day);
        }
    }
    last
}

impl App {
    /// Archives offers whose last day has passed. Returns how many.
    pub fn clear_expired(&mut self, now: i64) -> usize {
        if !self.prefs.expires {
            return 0;
        }
        let today = (now + i64::from(LocalTime::at(now * 1000).offset)).div_euclid(86_400);
        let spared = self.kept_put();
        let ids: Vec<i64> = (self.mail.iter())
            .filter(|m| m.bulk && !spared.contains(&m.id) && self.open != Some(m.thread) && !self.asleep.contains_key(&m.thread) && !self.watched.contains(&m.address) && !self.lasting.contains(&m.address))
            // Only what's selling something. A bill or a form with a date on it isn't an offer.
            .filter(|m| self.sort_of(m).is_some_and(|s| matches!(s, crate::sorts::Sort::Offers)))
            .filter(|m| {
                let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
                last_day(&format!("{}\n{body}", m.subject), m.received).is_some_and(|d| d < today)
            })
            .map(|m| m.id)
            .collect();
        if !ids.is_empty() {
            self.change(&ids, Change::Archive);
            self.store.log(now, "Offer ended", Change::Archive, &ids).ok();
        }
        ids.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_day_of_an_offer_is_read() {
        // Monday, December 28, 2026, at noon in most of America.
        let came = crate::imap::days(2026, 12, 28) * 86_400 + 18 * 3600;
        let day = |s: &str| last_day(s, came);
        let d = |y, m, n| Some(crate::imap::days(y, m, n));
        assert_eq!(day("Final hours: 40% off"), last_day("Sale ends tonight!", came));
        assert_eq!(day("Sale ends 12/31. Exclusions apply"), d(2026, 12, 31));
        assert_eq!(day("Offer valid through January 3, 2027"), d(2027, 1, 3));
        assert_eq!(day("Now through Sunday, Jan 3rd"), d(2027, 1, 3));
        assert_eq!(day("Ends 12/30 online, valid until Jan 2 in stores"), d(2027, 1, 2), "the later one");
        for no in ["Your bill is due 12/31", "We walked through 5/5 steps", "Open until late", "Warranty ends 5/1/2031x", "Sale ends soon"] {
            assert!(day(no).is_none_or(|d| d > crate::imap::days(2027, 1, 1)), "{no}: {:?}", day(no));
        }
    }
}
