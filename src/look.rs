//! What someone means by what they typed in the search box. "PDF from the roofer last spring" and
//! `file:pdf from:roofer after:2026-03-01` are both read here, on this Mac, with no AI.

use rune::LocalTime;

use crate::cal::midnight;

const DAY: i64 = 86_400;
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
/// Words that say nothing about the message, left out when the rest was understood.
const FILLER: [&str; 34] = [
    "the", "a", "an", "that", "my", "our", "about", "with", "of", "for", "in", "on", "at", "from", "sent", "me", "i", "got", "email", "emails", "mail", "message", "messages", "show", "find", "any", "all", "some", "and",
    "were", "was", "which", "someone", "is",
];
/// Where a name after "from" ends.
const STOPS: [&str; 24] = ["about", "with", "over", "above", "under", "below", "more", "less", "at", "that", "in", "on", "last", "this", "since", "before", "after", "during", "past", "to", "for", "and", "saying", "regarding"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Any,
    Pdf,
    Picture,
    Document,
    Sheet,
}

impl File {
    pub const EACH: [(Self, &'static str, &'static str); 5] =
        [(Self::Any, "any", "Any File"), (Self::Pdf, "pdf", "PDF"), (Self::Picture, "picture", "Picture"), (Self::Document, "document", "Document"), (Self::Sheet, "spreadsheet", "Spreadsheet")];

    fn of(word: &str) -> Option<Self> {
        Some(match word.strip_suffix('s').unwrap_or(word) {
            "any" | "attachment" | "file" => Self::Any,
            "pdf" => Self::Pdf,
            "picture" | "photo" | "image" | "pic" => Self::Picture,
            "document" | "doc" | "docx" => Self::Document,
            "spreadsheet" | "sheet" | "xlsx" | "csv" => Self::Sheet,
            _ => return None,
        })
    }

    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Any => &[],
            Self::Pdf => &["pdf"],
            Self::Picture => &["png", "jpg", "jpeg", "heic", "gif", "tif", "tiff", "webp"],
            Self::Document => &["doc", "docx", "pages", "rtf", "txt", "odt"],
            Self::Sheet => &["xls", "xlsx", "csv", "numbers", "ods"],
        }
    }

    pub fn name(self) -> &'static str {
        Self::EACH.iter().find(|e| e.0 == self).map_or("", |e| e.2)
    }
}

/// A part that was understood, with the words it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said<T> {
    pub is: T,
    pub said: String,
    /// Whether it was put in plain words, so it may have been meant some other way.
    pub plain: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// What has to be in the message. One with a space in it is a phrase.
    pub words: Vec<String>,
    pub from: Option<Said<String>>,
    pub to: Option<Said<String>>,
    /// From a moment up to another.
    pub when: Option<Said<(i64, i64)>>,
    pub file: Option<Said<File>>,
    /// The least and the most, in cents.
    pub money: Option<Said<(i64, i64)>>,
    pub unread: Option<Said<()>>,
}

/// Midnight on a day, by this Mac's clock.
pub fn on(year: i32, month: u32, day: u32) -> i64 {
    // Days since 1970, by Howard Hinnant's reckoning.
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * ((i64::from(month) + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    let at = days * DAY;
    at - i64::from(LocalTime::at((at + DAY / 2) * 1000).offset)
}

/// The first of a month, where 13 is January of the next year.
fn first(year: i32, month: i32) -> i64 {
    on(year + (month - 1).div_euclid(12), (month - 1).rem_euclid(12) as u32 + 1, 1)
}

fn date(word: &str) -> Option<(i64, i64)> {
    let part: Vec<&str> = word.split(['-', '/']).collect();
    let n: Vec<u32> = part.iter().map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let (y, m, d) = match n.as_slice() {
        [y, m, d] if *y > 1900 => (*y, *m, Some(*d)),
        [y, m] if *y > 1900 => (*y, *m, None),
        [m, d, y] if *y > 1900 => (*y, *m, Some(*d)),
        [m, d, y] if *y < 100 && word.contains('/') => (2000 + *y, *m, Some(*d)),
        _ => return None,
    };
    if !(1..=12).contains(&m) || d.is_some_and(|d| !(1..=31).contains(&d)) || y > 2200 {
        return None;
    }
    Some(match d {
        Some(d) => { let at = on(y as i32, m, d); (at, midnight(at + DAY + DAY / 2)) }
        None => (first(y as i32, m as i32), first(y as i32, m as i32 + 1)),
    })
}

fn month(word: &str) -> Option<i32> {
    let short = word.trim_end_matches('.');
    MONTHS.iter().position(|m| *m == short || short.len() == 3 && m.starts_with(short) || short == "sept" && *m == "september").map(|i| i as i32 + 1)
}

fn year(word: &str) -> Option<i32> {
    word.parse().ok().filter(|y| word.len() == 4 && (1990..2100).contains(y))
}

/// The first month of a season.
fn season(word: &str) -> Option<i32> {
    Some(match word { "spring" => 3, "summer" => 6, "fall" | "autumn" => 9, "winter" => 12, _ => return None })
}

/// A time at the start of some words: how many of them, and from when to when. `sure` is whether a word
/// before it says it's a time, as in "in May".
fn time(w: &[&str], now: i64, sure: bool) -> Option<(usize, i64, i64)> {
    let t = LocalTime::at(now * 1000);
    let (y, today) = (t.year, midnight(now));
    let ago = |days: i64| midnight(today + DAY / 2 - days * DAY);
    let at = |i: usize| w.get(i).copied().unwrap_or_default();
    // Whole years back until it has begun, and for "last" until it's over.
    let past = |from: i32, long: i32, over: bool| {
        let mut y = y;
        while first(y, from) > now || over && first(y, from + long) > now {
            y -= 1;
        }
        (first(y, from), first(y, from + long))
    };
    let day = (today.div_euclid(DAY) + 4).rem_euclid(7);
    match at(0) {
        "today" => return Some((1, today, i64::MAX)),
        "yesterday" => return Some((1, ago(1), today)),
        "the" if sure => return time(&w[1..], now, true).map(|(n, a, b)| (n + 1, a, b)),
        p @ ("this" | "last" | "past") => {
            let last = p != "this";
            if let Ok(n) = at(1).parse::<i64>() && (1..=999).contains(&n) && last {
                let each = match at(2).trim_end_matches('s') { "day" => 1, "week" => 7, "month" => 30, "year" => 365, _ => return None };
                return Some((3, ago(n * each), i64::MAX));
            }
            let (from, to) = match at(1) {
                "week" if last => (ago(day + 7), ago(day)),
                "week" => (ago(day), i64::MAX),
                "month" if last => (first(y, t.month as i32 - 1), first(y, t.month as i32)),
                "month" => (first(y, t.month as i32), i64::MAX),
                "year" if last => (first(y - 1, 1), first(y, 1)),
                "year" => (first(y, 1), i64::MAX),
                other => match (month(other), season(other)) {
                    (Some(m), _) => past(m, 1, last),
                    (_, Some(m)) => past(m, 3, last),
                    _ => return None,
                },
            };
            return Some((2, from, to));
        }
        n if at(2) == "ago" => {
            let n: i64 = n.parse().ok().filter(|n| (1..=999).contains(n))?;
            let (from, to) = match at(1).trim_end_matches('s') {
                "day" => (ago(n), ago(n - 1)),
                "week" => (ago(n * 7 + 3), ago(n * 7 - 4)),
                "month" => (ago(n * 30 + 15), ago(n * 30 - 15)),
                "year" => (first(y - n as i32, 1), first(y - n as i32 + 1, 1)),
                _ => return None,
            };
            return Some((3, from, to));
        }
        _ => {}
    }
    if let Some((from, to)) = date(at(0)) {
        return Some((1, from, to));
    }
    let named = month(at(0)).map(|m| (m, 1)).or_else(|| season(at(0)).map(|m| (m, 3)));
    if let Some((m, long)) = named {
        if let Some(y) = year(at(1)) {
            return Some((2, first(y, m), first(y, m + long)));
        }
        return sure.then(|| past(m, long, false)).map(|(a, b)| (1, a, b));
    }
    year(at(0)).filter(|_| sure).map(|y| (1, first(y, 1), first(y + 1, 1)))
}

/// A time with the word that leads into it.
fn led(w: &[&str], now: i64) -> Option<(usize, i64, i64)> {
    let with = |n: usize| time(&w[n..], now, true).map(|(k, a, b)| (k + n, a, b));
    match *w.first()? {
        "since" => with(1).map(|(n, a, _)| (n, a, i64::MAX)),
        "after" => with(1).map(|(n, _, b)| (n, b, i64::MAX)),
        "before" | "until" => with(1).map(|(n, a, _)| (n, 0, a)),
        "in" | "from" | "during" | "around" | "on" => with(1),
        _ => time(w, now, false),
    }
}

fn cents(word: &str) -> Option<i64> {
    let n: f64 = word.trim_start_matches('$').replace(',', "").parse().ok()?;
    (0.0..1e9).contains(&n).then_some((n * 100.0).round() as i64)
}

fn money(w: &[&str]) -> Option<(usize, i64, i64)> {
    let at = |i: usize| w.get(i).copied().unwrap_or_default();
    let (n, over) = match (at(0), at(1)) {
        ("over" | "above", _) => (1, true),
        ("under" | "below", _) => (1, false),
        ("more", "than") | ("at", "least") => (2, true),
        ("less", "than") | ("at", "most") => (2, false),
        _ => return None,
    };
    let coined = matches!(at(n + 1), "dollars" | "bucks" | "dollar");
    let much = cents(at(n)).filter(|_| at(n).starts_with('$') || coined)?;
    Some((n + 1 + usize::from(coined), if over { much } else { 0 }, if over { i64::MAX } else { much }))
}

/// Every amount in dollars in some text, in cents.
pub fn amounts(text: &str) -> impl Iterator<Item = i64> {
    text.match_indices('$').filter_map(|(i, _)| {
        let rest = text[i + 1..].trim_start_matches(' ');
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != ',' && c != '.').unwrap_or(rest.len());
        cents(rest[..end].trim_end_matches(['.', ',']))
    })
}

/// Splits on spaces, but for what's in quotes. Whether each was quoted whole comes with it.
fn pieces(s: &str) -> Vec<(String, bool)> {
    let (mut out, mut word, mut quoted, mut whole) = (Vec::new(), String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' | '“' | '”' => {
                whole |= word.is_empty() && !quoted;
                quoted = !quoted;
            }
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push((std::mem::take(&mut word), whole));
                }
                whole = false;
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push((word, whole));
    }
    out
}

pub fn quoted(s: &str) -> String {
    let s = s.replace('"', " ");
    if s.contains(char::is_whitespace) { format!("\"{}\"", s.trim()) } else { s }
}

/// The words as they are, with nothing read into them.
pub fn plainly(text: &str) -> Look {
    Look { words: pieces(text).into_iter().map(|(w, _)| w).collect(), ..Look::default() }
}

pub fn read(text: &str, now: i64) -> Look {
    let all = pieces(text);
    let low: Vec<String> = all.iter().map(|(w, q)| if *q { "\"".into() } else { w.to_lowercase().trim_end_matches([',', '?', '!']).to_string() }).collect();
    let low: Vec<&str> = low.iter().map(String::as_str).collect();
    let mut look = Look::default();
    let mut kept: Vec<(String, bool)> = Vec::new();
    let said = |i: usize, n: usize| all[i..i + n].iter().map(|(w, _)| w.as_str()).collect::<Vec<_>>().join(" ");
    let mut understood = false;
    let mut i = 0;
    while i < all.len() {
        let (word, whole) = &all[i];
        if *whole {
            kept.push((word.clone(), true));
            i += 1;
            continue;
        }
        if let Some((name, of)) = word.split_once(':').filter(|(_, of)| !of.is_empty()) {
            let (l, n) = (of.to_lowercase(), name.to_lowercase());
            let raw = format!("{n}:{}", quoted(of));
            let then = |span: (i64, i64)| Said { is: span, said: raw.clone(), plain: false };
            // A second one about time narrows the first, as in after: and before:.
            let narrowed = |look: &Look, (a, b): (i64, i64)| match &look.when {
                Some(w) => Said { is: (w.is.0.max(a), w.is.1.min(b)), said: format!("{} {raw}", w.said), plain: false },
                None => then((a, b)),
            };
            let back = || l.trim_end_matches(char::is_alphabetic).parse::<i64>().ok().zip(Some(match l.chars().last() { Some('w') => 7, Some('m') => 30, Some('y') => 365, _ => 1 })).map(|(n, d)| midnight(now - n.min(9999) * d * DAY));
            let got = match n.as_str() {
                "from" => { look.from = Some(Said { is: of.into(), said: raw, plain: false }); true }
                "to" => { look.to = Some(Said { is: of.into(), said: raw, plain: false }); true }
                "after" | "since" => date(&l).map(|d| look.when = Some(narrowed(&look, (d.0, i64::MAX)))).is_some(),
                "before" => date(&l).map(|d| look.when = Some(narrowed(&look, (0, d.0)))).is_some(),
                "newer" | "newer_than" => back().map(|d| look.when = Some(narrowed(&look, (d, i64::MAX)))).is_some(),
                "older" | "older_than" => back().map(|d| look.when = Some(narrowed(&look, (0, d)))).is_some(),
                "file" | "has" | "filename" => File::of(&l).map(|f| look.file = Some(Said { is: f, said: raw, plain: false })).is_some(),
                "over" => cents(&l).map(|c| look.money = Some(then((c, i64::MAX)))).is_some(),
                "under" => cents(&l).map(|c| look.money = Some(then((0, c)))).is_some(),
                "is" if l == "unread" => { look.unread = Some(Said { is: (), said: raw, plain: false }); true }
                _ => false,
            };
            if got {
                understood = true;
                i += 1;
                continue;
            }
        }
        let rest = &low[i..];
        let next = rest.get(1).copied().unwrap_or_default();
        if look.when.is_none() && let Some((n, a, b)) = led(rest, now) {
            look.when = Some(Said { is: (a, b), said: said(i, n), plain: true });
            (understood, i) = (true, i + n);
            continue;
        }
        if look.money.is_none() && let Some((n, a, b)) = money(rest) {
            look.money = Some(Said { is: (a, b), said: said(i, n), plain: true });
            (understood, i) = (true, i + n);
            continue;
        }
        if look.file.is_none() {
            let opening = kept.iter().all(|(w, q)| !q && FILLER.contains(&w.to_lowercase().as_str()));
            let got = match rest[0] {
                "pdf" | "pdfs" | "spreadsheet" | "spreadsheets" => File::of(rest[0]).map(|f| (1, f)),
                "with" => {
                    let skip = 1 + usize::from(matches!(next, "a" | "an" | "any"));
                    rest.get(skip).and_then(|w| File::of(w)).map(|f| (skip + 1, f))
                }
                w if opening && matches!(next, "from" | "of" | "about" | "with" | "sent" | "last" | "since") => File::of(w).filter(|_| w != "any").map(|f| (1, f)),
                _ => None,
            };
            if let Some((n, f)) = got {
                look.file = Some(Said { is: f, said: said(i, n), plain: true });
                (understood, i) = (true, i + n);
                continue;
            }
        }
        let to = rest[0] == "sent" && next == "to";
        if rest[0] == "from" && look.from.is_none() || to && look.to.is_none() {
            let mut at = 1 + usize::from(to);
            while rest.get(at).is_some_and(|w| matches!(*w, "the" | "my" | "a" | "an" | "our")) {
                at += 1;
            }
            let start = at;
            while at < rest.len() && at < start + 3 && !STOPS.contains(&rest[at]) && !rest[at].contains(':') && (at == start || rest[at] != "\"") && led(&rest[at..], now).is_none() {
                at += 1;
            }
            if at > start {
                let who = Some(Said { is: said(i + start, at - start), said: said(i, at), plain: true });
                if to { look.to = who } else { look.from = who }
                (understood, i) = (true, i + at);
                continue;
            }
        }
        if rest[0] == "unread" && look.unread.is_none() {
            look.unread = Some(Said { is: (), said: word.clone(), plain: true });
            (understood, i) = (true, i + 1);
            continue;
        }
        kept.push((word.clone(), false));
        i += 1;
    }
    look.words = kept.into_iter().filter(|(w, q)| *q || !understood || !FILLER.contains(&w.to_lowercase().as_str())).map(|(w, _)| w).collect();
    look
}

impl Look {
    /// The same request, written out again.
    pub fn text(&self) -> String {
        let mut out: Vec<String> = self.words.iter().map(|w| quoted(w)).collect();
        out.extend(self.unread.iter().map(|s| s.said.clone()));
        out.extend(self.file.iter().map(|s| s.said.clone()));
        out.extend(self.from.iter().chain(&self.to).map(|s| s.said.clone()));
        out.extend(self.money.iter().chain(&self.when).map(|s| s.said.clone()));
        out.join(" ")
    }

    /// Whether some of it was plain words that could have meant something else.
    pub fn is_guess(&self) -> bool {
        self.from.iter().chain(&self.to).any(|s| s.plain) || self.when.iter().chain(&self.money).any(|s| s.plain) || self.file.as_ref().is_some_and(|s| s.plain) || self.unread.as_ref().is_some_and(|s| s.plain)
    }

    #[cfg(test)]
    pub fn is_narrowed(&self) -> bool {
        self.from.is_some() || self.to.is_some() || self.when.is_some() || self.file.is_some() || self.money.is_some() || self.unread.is_some()
    }

    /// "The roofer" may be who it's from without being their name, so it's looked for in what they wrote.
    pub fn loosened(&self) -> Option<Self> {
        let who = self.from.as_ref().filter(|f| f.plain)?;
        let mut l = Self { from: None, ..self.clone() };
        l.words.extend(who.is.split_whitespace().map(|w| {
            let short = ["ers", "er", "ing", "ists", "ist", "s"].iter().find_map(|e| w.strip_suffix(e)).unwrap_or(w);
            if short.chars().count() >= 4 { short.to_string() } else { w.to_string() }
        }));
        Some(l)
    }

    /// The words to point out in what was found.
    pub fn marks(&self) -> String {
        self.words.join(" ")
    }

    fn day(at: i64, between: char) -> String {
        let d = LocalTime::at(at * 1000);
        if between == '/' { format!("{}/{}/{}", d.year, d.month, d.day) } else { format!("{}-{}-{}", d.day, &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][d.month as usize - 1], d.year) }
    }

    /// How Gmail wants it asked. Amounts are left for here.
    pub fn for_gmail(&self) -> String {
        let mut out: Vec<String> = self.words.iter().map(|w| quoted(w)).collect();
        // Someone's trade isn't their name, so that much is asked as a word.
        out.extend(self.from.iter().map(|f| if f.plain { quoted(&f.is) } else { format!("from:{}", quoted(&f.is)) }));
        out.extend(self.to.iter().map(|f| format!("to:{}", quoted(&f.is))));
        if let Some((a, b)) = self.when.as_ref().map(|w| w.is) {
            if a > 0 { out.push(format!("after:{}", Self::day(a, '/'))) }
            if b < i64::MAX { out.push(format!("before:{}", Self::day(b, '/'))) }
        }
        match self.file.as_ref().map(|f| f.is) {
            Some(File::Any) => out.push("has:attachment".into()),
            Some(f) => out.push(format!("{{{}}}", f.endings().iter().map(|e| format!("filename:{e}")).collect::<Vec<_>>().join(" "))),
            None => {}
        }
        if self.unread.is_some() { out.push("is:unread".into()) }
        out.join(" ")
    }

    /// How other servers want it: plain parts, and the texts that go between them. They can't look for files.
    pub fn for_imap(&self) -> Vec<(String, Option<String>)> {
        let mut out: Vec<(String, Option<String>)> = Vec::new();
        let words = self.words.iter().cloned().chain(self.from.iter().filter(|f| f.plain).map(|f| f.is.clone()));
        for w in words {
            for what in ["OR OR FROM ", "SUBJECT ", "BODY "] {
                out.push((what.into(), Some(w.clone())));
            }
        }
        out.extend(self.from.iter().filter(|f| !f.plain).map(|f| ("FROM ".into(), Some(f.is.clone()))));
        out.extend(self.to.iter().map(|f| ("TO ".into(), Some(f.is.clone()))));
        if let Some((a, b)) = self.when.as_ref().map(|w| w.is) {
            if a > 0 { out.push((format!("SINCE {}", Self::day(a, '-')), None)) }
            if b < i64::MAX { out.push((format!("BEFORE {}", Self::day(b, '-')), None)) }
        }
        if self.unread.is_some() { out.push(("UNSEEN".into(), None)) }
        if out.is_empty() { out.push(("ALL".into(), None)) }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> i64 {
        on(2026, 12, 30) + 9 * 3600
    }

    #[test]
    fn a_plain_request_is_understood() {
        let l = read("PDF from the roofer last spring", now());
        assert_eq!(l.file.as_ref().unwrap().is, File::Pdf);
        assert_eq!(l.from.as_ref().unwrap().is, "roofer");
        assert_eq!(l.when.as_ref().unwrap().is, (on(2026, 3, 1), on(2026, 6, 1)));
        assert!(l.words.is_empty() && l.is_guess());
        assert_eq!(l.loosened().unwrap().words, ["roof"]);
        let l = read("photos of the driveway from Priya Raman in October", now());
        assert_eq!((l.file.unwrap().is, l.from.unwrap().is.as_str(), l.when.unwrap().is), (File::Picture, "Priya Raman", (on(2026, 10, 1), on(2026, 11, 1))));
        assert_eq!(l.words, ["driveway"]);
        let l = read("invoices over $1,200 since May 2025", now());
        assert_eq!((l.words, l.money.unwrap().is, l.when.unwrap().is), (vec!["invoices".to_string()], (120_000, i64::MAX), (on(2025, 5, 1), i64::MAX)));
        let l = read("unread mail from last week", now());
        assert!(l.unread.is_some() && l.from.is_none() && l.words.is_empty());
        // December 30, 2026 is a Wednesday.
        assert_eq!(l.when.unwrap().is, (on(2026, 12, 20), on(2026, 12, 27)));
    }

    #[test]
    fn ordinary_words_stay_words() {
        for s in ["listing pages for january", "march madness", "may I ask", "photo contest", "how to cook", "boat 2024", "re: the plan", "https://a.test/x"] {
            let l = read(s, now());
            assert!(!l.is_narrowed(), "{s}: {l:?}");
            assert_eq!(l.words, s.split_whitespace().collect::<Vec<_>>());
        }
        assert_eq!(read("\"from last week\" boat", now()).words, ["from last week", "boat"]);
    }

    #[test]
    fn what_was_understood_can_be_written_again() {
        for s in ["driveway file:pdf from:\"Priya Raman\" over:100 after:2026-01-01 before:2026-02-01", "\"two words\" is:unread newer:7d", "invoice from stripe last month"] {
            let l = read(s, now());
            assert_eq!(read(&l.text(), now()), l, "{}", l.text());
        }
        let l = read("driveway from:pat@a.test after:2026-01-01 before:2026-02-01 file:pdf", now());
        assert_eq!(l.for_gmail(), "driveway from:pat@a.test after:2026/1/1 before:2026/2/1 {filename:pdf}");
        assert_eq!(l.for_imap().last().unwrap().0, "BEFORE 1-Feb-2026");
        // What goes to Gmail as it is still does.
        assert_eq!(read("in:sent newer_than:1y", now()).words, ["in:sent"]);
    }

    #[test]
    fn times_are_the_ones_meant() {
        let at = |s: &str| read(s, now()).when.map(|w| w.is);
        assert_eq!(at("last winter"), Some((on(2025, 12, 1), on(2026, 3, 1))), "this one isn’t over");
        assert_eq!(at("last year"), Some((on(2025, 1, 1), on(2026, 1, 1))));
        assert_eq!(at("before 2025"), Some((0, on(2025, 1, 1))));
        assert_eq!(at("yesterday"), Some((on(2026, 12, 29), on(2026, 12, 30))));
        assert_eq!(at("after 3/15/2026"), Some((on(2026, 3, 16), i64::MAX)));
        assert_eq!(at("3 days ago"), Some((on(2026, 12, 27), on(2026, 12, 28))));
        assert_eq!(at("summer 2024"), Some((on(2024, 6, 1), on(2024, 9, 1))));
        assert_eq!(amounts("Due $1,274.40. Or $ 5, not $x").collect::<Vec<_>>(), [127_440, 500]);
    }
}
