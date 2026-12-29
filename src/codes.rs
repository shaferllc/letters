//! Sign-in codes: finding one in a message, showing it, and copying it.

use rune::Tx;

use crate::app::{App, now};
use crate::store::Change;

/// How long a code stays on show. Few last longer.
pub const LASTS: i64 = 600;

const SAYS: [&str; 26] = [
    "verification code", "security code", "login code", "log-in code", "sign-in code", "sign in code", "signin code", "authentication code",
    "confirmation code", "access code", "one-time", "one time", "passcode", "pass code", "two-factor", "two factor", "2-step", "2fa", "otp",
    "your code", "code is", "code:", "enter this code", "enter the code", "use this code", "use code",
];
/// A code that takes money off, not one that lets someone in.
const NOT: [&str; 9] = ["% off", "promo", "coupon", "discount", "checkout", "gift card", "tracking", "zip code", "referral"];

/// The code in some text that starts at a word, and how much of the text it takes up.
fn code_at(s: &str) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut end = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            out.push(c);
            end = i + 1;
        } else if matches!(c, ' ' | '-' | '\u{a0}') && matches!(out.len(), 1 | 3 | 4) && next.is_some_and(|n| n.is_ascii_digit()) {
            // Codes are often split in two, or marked with whose they are, as in G-123456.
        } else if c.is_alphanumeric() || (matches!(c, '/' | ':' | '.' | ',' | '@' | '%') && next.is_some_and(|n| n.is_alphanumeric())) {
            return None;
        } else {
            break;
        }
    }
    let google = out.strip_prefix('G').filter(|r| r.len() == 6 && r.bytes().all(|b| b.is_ascii_digit())).map(str::to_string);
    let out = google.unwrap_or(out);
    let digits = out.bytes().filter(u8::is_ascii_digit).count();
    let good = if digits == out.len() { (4..=8).contains(&digits) } else { (5..=8).contains(&out.len()) && digits >= 2 };
    (good && end > 0).then_some((out, end))
}

fn codes_in(s: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    let starts = s.char_indices().filter(|(i, c)| {
        (c.is_ascii_uppercase() || c.is_ascii_digit())
            && !s[..*i].chars().next_back().is_some_and(|b| b.is_alphanumeric() || matches!(b, '$' | '#' | '/' | '.' | '=' | '-' | '_' | '&' | '+' | '@' | ':'))
    });
    let mut past = 0;
    starts.filter_map(move |(i, _)| {
        if i < past {
            return None;
        }
        let (code, long) = code_at(&s[i..])?;
        past = i + long;
        Some((i, code))
    })
}

fn is_year(code: &str) -> bool {
    code.len() == 4 && code.parse::<u32>().is_ok_and(|n| (1990..2100).contains(&n))
}

/// Whether the number at a place is a ZIP code after its state, as in Mesa, AZ 85205.
fn is_zip(s: &str, at: usize, code: &str) -> bool {
    let state = s[..at].trim_end().rsplit(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or_default();
    code.len() == 5 && s[..at].ends_with([' ', '\u{a0}']) && state.len() == 2 && state.bytes().all(|b| b.is_ascii_uppercase())
}

/// Whether some lowercase text has one of the words that announce a code. Short ones have to stand alone.
fn says_code(low: &str) -> bool {
    SAYS.iter().any(|w| if w.len() > 3 { low.contains(w) } else { low.split(|c: char| !c.is_ascii_alphanumeric()).any(|x| x == *w) })
}

/// The code a message gives for signing in, if it gives one.
pub fn find(subject: &str, body: &str) -> Option<String> {
    let start: String = body.chars().take(3000).collect();
    let text = format!("{subject}\n{start}");
    let low = text.to_ascii_lowercase();
    if !says_code(&low) || NOT.iter().any(|w| low.contains(w)) {
        return None;
    }
    // A number in the subject counts when the subject is about a code, or is little else.
    let title = subject.to_ascii_lowercase();
    if (title.contains("code") || says_code(&title) || subject.trim().len() <= 24)
        && let Some((_, c)) = codes_in(subject).find(|(i, c)| !is_year(c) && !is_zip(subject, *i, c) && c.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(c);
    }
    // One alone on its line is almost always it.
    let alone = start.lines().map(str::trim).find_map(|l| {
        let l = l.trim_matches(['*', '_', ' ']);
        code_at(l).filter(|(c, long)| *long == l.len() && !is_year(c)).map(|(c, _)| c)
    });
    alone.or_else(|| {
        // Else the first one close after the words that announce it.
        SAYS.iter().filter_map(|w| low.find(w).map(|i| i + w.len())).filter_map(|from| {
            let near: String = text[from..].chars().take(90).collect();
            let found = codes_in(&near).find(|(i, c)| !is_year(c) && !is_zip(&near, *i, c));
            found
        }).min_by_key(|(i, _)| *i).map(|(_, c)| c)
    })
}

/// A code as it's easiest to read: 482 913.
pub fn spaced(code: &str) -> String {
    match code.len() {
        6 | 8 => format!("{} {}", &code[..code.len() / 2], &code[code.len() / 2..]),
        _ => code.into(),
    }
}

/// A code that came a moment ago.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fresh {
    pub id: i64,
    pub who: String,
    pub code: String,
    pub at: i64,
}

impl App {
    /// The newest code that came in the last few minutes and hasn't been used.
    pub fn look_for_code(&mut self) {
        let now = now();
        let new = self.mail.iter().take_while(|m| m.received > now - LASTS).filter(|m| !self.suspects.contains_key(&m.id));
        self.code = new.filter(|m| !self.used_codes.contains(&m.id)).find_map(|m| {
            let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            Some(Fresh { id: m.id, who: m.name.clone(), code: find(&m.subject, &body)?, at: m.received })
        });
    }

    /// Archives emails whose codes ran out long ago, if that's wanted.
    pub fn clear_codes(&mut self, now: i64) -> usize {
        if self.prefs.codes != "day" {
            return 0;
        }
        let spared = self.kept_put();
        let old = self.mail.iter().filter(|m| m.bulk && m.received < now - 86_400 && !spared.contains(&m.id) && self.open != Some(m.thread));
        let ids: Vec<i64> = old.filter(|m| find(&m.subject, &m.snippet).is_some()).map(|m| m.id).collect();
        if !ids.is_empty() {
            self.change(&ids, Change::Archive);
            self.store.log(now, "Old codes", Change::Archive, &ids).ok();
            self.refresh();
        }
        ids.len()
    }

    pub fn copy_code(&mut self, id: i64, code: &str, tx: &mut Tx) {
        tx.copy(code);
        self.used_codes.insert(id);
        if self.code.as_ref().is_some_and(|c| c.id == id) {
            self.code = None;
        }
        let used = self.mail.iter().any(|m| m.id == id) && self.prefs.codes != "never";
        if used {
            self.change(&[id], Change::Archive);
            self.store.log(now(), "Used codes", Change::Archive, &[id]).ok();
            self.refresh();
        }
        self.say(&format!("Copied {}{}", spaced(code), if used { ", and archived its email" } else { "" }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_found_and_other_numbers_are_not() {
        let f = |s: &str, b: &str| find(s, b);
        assert_eq!(f("Proton Verification Code", "Proton Verification Code\n\nYour Proton verification code is:\n\n482913\n\nEnter this code in 2026").as_deref(), Some("482913"));
        assert_eq!(f("Your code is 482 913", "").as_deref(), Some("482913"));
        assert_eq!(f("G-482913 is your Google verification code", "").as_deref(), Some("482913"));
        assert_eq!(f("Sign in to Acme", "Hi Tom, your one-time passcode is 7741. It lasts 10 minutes. © 2026 Acme, Austin TX 78701").as_deref(), Some("7741"));
        assert_eq!(f("Sign in", "Enter this code to sign in: K7QX-29MP").as_deref(), Some("K7QX29MP"));
        assert_eq!(f("Login code", "**550123**").as_deref(), Some("550123"));
        for (s, b) in [
            ("Your order #482913", "Shipped on 12/28/2026"),
            ("Use code SAVE2026", "Get 20% off with code SAVE20 at checkout"),
            ("New sign-in detected", "At 10:45 on December 28, 2026 from 104.28.33.12"),
            ("Your code of conduct", "Read it: the code: https://a.test/482913"),
            ("Two-factor is now on", "You turned it on in 2026."),
            ("$535K house just listed in The Groves, Mesa, AZ 85205", "The first of its kind to go one time only"),
            ("New listing", "A small footprint in a big lot, 85205"),
            ("New listing", "Your code of conduct is at our office in Mesa, AZ 85205"),
        ] {
            assert_eq!(f(s, b), None, "{s}");
        }
        assert_eq!((spaced("482913"), spaced("7741")), ("482 913".into(), "7741".into()));
    }
}
