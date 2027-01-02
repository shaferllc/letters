//! The people around a message or a meeting: who's usually written to together, who made an introduction, when someone's
//! likely up, what to know before sitting down with them, and the senders nobody would miss. All of it is worked out here.

use std::collections::HashMap;

use rune::{El, LocalTime, TextEdit, Tx, col, icon, row, text};
use rusqlite::params;

use crate::agenda::{join, plus};
use crate::app::{App, now, plural};
use crate::cal::{Busy, midnight};
use crate::compose::people;
use crate::pages::{button, group, soft};
use crate::pen::{first_name, spelled};
use crate::quit::{Part, Sender, Way};
use crate::store::{Mail, Store};
use crate::theme::{Theme, font, icons};
use crate::today::{WEEK, date, weekday};

const DAY: i64 = 86_400;
/// How long before a meeting its note comes.
const BEFORE: i64 = 10 * 60;
/// How many messages nobody opened in a month make a sender worth dropping.
const ENOUGH: usize = 3;

/// What's been worked out about who a message is to, for as long as they're the same.
#[derive(Default)]
pub struct With {
    of: String,
    often: Vec<(String, String)>,
    likely: Option<i64>,
}

/// The senders worth dropping this week.
#[derive(Default)]
pub struct Drops {
    pub all: Vec<Sender>,
    /// The day they were looked for.
    day: i64,
}

impl Store {
    /// Who else was on messages these people were sent, the most often first, and on how many of them there were.
    pub fn often_with(&self, who: &[String]) -> (Vec<(String, usize)>, usize) {
        let list = serde_json::to_string(who).unwrap_or_default();
        const ALL: &str = "SELECT s.id FROM sent_with s JOIN mail ON mail.id = s.id WHERE s.who IN (SELECT value FROM json_each(?1)) AND mail.address IN (SELECT email FROM accounts) GROUP BY s.id HAVING count(DISTINCT s.who) = ?2 ORDER BY s.id DESC LIMIT 400";
        let n = who.len() as i64;
        let total = self.db.prepare_cached(&format!("SELECT count(*) FROM ({ALL})")).and_then(|mut q| q.query_row(params![list, n], |r| r.get::<_, i64>(0))).unwrap_or(0);
        let with = self.db.prepare_cached(&format!("SELECT who, count(*) FROM sent_with WHERE id IN ({ALL}) AND who NOT IN (SELECT value FROM json_each(?1)) GROUP BY who ORDER BY 2 DESC, who LIMIT 12"))
            .and_then(|mut q| q.query_map(params![list, n], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize)))?.collect()).unwrap_or_default();
        (with, total as usize)
    }
}

/// Whether a message introduces people to each other.
fn introduces(words: &str) -> bool {
    const SAYS: [&str; 14] = ["introduce you", "introducing you", "introduction", "intro to", "intro you", "e-meet", "meet each other", "connect you", "connecting you", "connect the two", "you two", "you both", "in touch with", "looping in"];
    let low = words.to_lowercase();
    SAYS.iter().any(|s| low.contains(s))
}

/// Names in a row: Dana, Lee and Ann.
fn named(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [start @ .., last] => format!("{} and {last}", start.join(", ")),
    }
}

#[cfg(test)]
/// The words a saved reply can have filled in, and what each is, for the settings and Help.
pub const FILLS: [(&str, &str); 11] = [
    ("name", "their first name"), ("full name", "their whole name"), ("company", "where they work"), ("subject", "the subject"), ("my name", "your name"), ("mailbox", "the address it goes from"),
    ("today", "today’s date"), ("tomorrow", "tomorrow’s date"), ("monday", "the next Monday, and so on for each day"), ("next week", "the Monday after this week"), ("times", "three times you’re free"),
];

impl App {
    /// Fills in what's in braces in a saved reply. What it can't know is left as it is, to be seen. Says whether free times were asked for.
    pub fn filled(&self, words: &str, now: i64) -> (String, bool) {
        let today = midnight(now);
        let to = match &self.quick {
            Some((id, _)) => self.store.get(*id).ok().flatten().map(|m| (m.name, m.address)),
            None => self.writing.as_ref().and_then(|w| people(&w.to.text).ok()?.into_iter().next()),
        };
        let (name, address) = to.unwrap_or_default();
        let card = self.book.of(&address);
        let whole = if name.is_empty() || name.contains('@') { card.map(|c| c.name()).or_else(|| self.contacts.iter().find(|(_, a)| *a == address).map(|(n, _)| n.clone())).unwrap_or_default() } else { name };
        let company = card.map(|c| c.company.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| if address.is_empty() { String::new() } else { self.card_of(&address, &whole).company });
        let from = self.writing.as_ref().map(|w| w.draft.sender().to_string()).unwrap_or_default();
        // The next of a day of the week, counted the way WEEK is, from Thursday. Today's own name means a week from now.
        let coming = |d: usize| date(plus(today, match (d as i64 - weekday(today) as i64).rem_euclid(7) { 0 => 7, n => n }));
        let mut out = String::new();
        let mut rest = words;
        let mut times = false;
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            let Some(end) = rest.find('}').filter(|e| *e < 20) else {
                out.push('{');
                rest = &rest[1..];
                continue;
            };
            let word = rest[1..end].trim().to_lowercase();
            let day = WEEK.iter().position(|d| d.to_lowercase() == word);
            let put = match word.as_str() {
                "name" => first_name(&whole),
                "full name" if !whole.is_empty() => whole.clone(),
                "company" if !company.is_empty() => company.clone(),
                "subject" => self.writing.as_ref().map(|w| w.subject.text.trim().to_string()).unwrap_or_default(),
                "my name" => self.my_name(&self.writing.as_ref().map(|w| w.draft.from.clone()).unwrap_or_default()),
                "mailbox" if !from.is_empty() => from.clone(),
                "today" => date(today),
                "tomorrow" => date(plus(today, 1)),
                "next week" => coming(4),
                // Only a message has somewhere to put times.
                "times" if self.writing.is_some() && self.quick.is_none() => { times = true; "{times}".into() }
                _ => match day {
                    Some(d) => coming(d),
                    None => rest[..=end].to_string(),
                },
            };
            out.push_str(&put);
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        (out, times)
    }

    /// Works out who else usually gets what these people do, and when one of them is likely up. Once for each set of people.
    pub fn look_with(&mut self) -> bool {
        let Some(w) = &self.writing else { return false };
        let line = w.to.text.to_string();
        if self.with.of == line {
            return false;
        }
        let to: Vec<String> = people(&line).unwrap_or_default().into_iter().map(|(_, a)| a).collect();
        let mut with = With { of: line, ..With::default() };
        if !to.is_empty() && to.len() < 8 {
            let (all, total) = self.store.often_with(&to);
            // Twice by chance happens. Two of five times or more is a habit.
            with.often = all.into_iter().filter(|(a, n)| *n >= 2 && n * 5 >= total * 2 && !self.accounts.iter().any(|x| self.is_mine(&x.email, a))).take(3).map(|(a, _)| (self.called(&a), a)).collect();
            if let [one] = to.as_slice() {
                with.likely = crate::tidy::likely(&self.store.wrote_at(one).unwrap_or_default(), now());
            }
        }
        self.with = with;
        true
    }

    /// Those usually written to with the people in To, who aren't on it yet.
    pub fn often(&self) -> Vec<(String, String)> {
        let Some(w) = self.writing.as_ref().filter(|w| w.to.text.as_str() == self.with.of && !w.draft.apart) else { return Vec::new() };
        let on: Vec<String> = [&w.cc, &w.bcc].into_iter().flat_map(|e| people(&e.text).unwrap_or_default()).map(|(_, a)| a).collect();
        self.with.often.iter().filter(|(_, a)| !on.contains(a)).cloned().collect()
    }

    fn add_to(&mut self, name: &str, address: &str, tx: &mut Tx) {
        if let Some(w) = &mut self.writing {
            let had = w.to.text.trim().trim_end_matches(',').to_string();
            w.to = TextEdit::new(format!("{had}, {}", spelled(if name.contains('@') { "" } else { name }, address)));
            tx.animated();
        }
    }

    /// Who introduced whom, when the message being written answers an introduction.
    pub fn introduced(&self) -> Option<((String, String), Vec<(String, String)>)> {
        let w = self.writing.as_ref().filter(|w| !w.draft.answers.is_empty() && !w.draft.forwards && w.bcc.text.trim().is_empty())?;
        let l = self.letters.iter().find(|l| l.extra.message_id == w.draft.answers)?;
        let own = |a: &str| self.is_mine(&l.mail.account, a);
        if l.mail.bulk || own(&l.mail.address) || !introduces(&l.body) {
            return None;
        }
        let mut others: Vec<(String, String)> = Vec::new();
        for a in l.extra.to.iter().chain(&l.extra.cc).map(|a| a.to_lowercase()).filter(|a| !own(a) && *a != l.mail.address) {
            if !others.iter().any(|(_, x)| *x == a) {
                others.push((self.called(&a), a));
            }
        }
        (!others.is_empty() && others.len() <= 4).then(|| ((l.mail.name.clone(), l.mail.address.clone()), others))
    }

    /// Writes to whoever was introduced, with a word of thanks, and moves the one who did it to Bcc so they hear this and no more.
    pub fn thank_for_intro(&mut self, tx: &mut Tx) {
        let Some((who, others)) = self.introduced() else { return };
        let Some(w) = &mut self.writing else { return };
        let known = |n: &String| if n.contains('@') { None } else { Some(first_name(n)) };
        let hi: Vec<String> = others.iter().filter_map(|(n, _)| known(n)).collect();
        let hi = if hi.len() == others.len() { format!("Hi {},", named(&hi)) } else { "Hi,".into() };
        let thanks = known(&who.0).map_or_else(|| "Thanks for the introduction. Moving you to Bcc.".to_string(), |n| format!("Thanks for the introduction, {n}. Moving you to Bcc."));
        w.to = TextEdit::new(others.iter().map(|(n, a)| spelled(if n.contains('@') { "" } else { n }, a)).collect::<Vec<_>>().join(", "));
        w.cc = TextEdit::new("");
        w.bcc = TextEdit::new(spelled(if who.0.contains('@') { "" } else { &who.0 }, &who.1));
        w.bcc_shown = true;
        let rest = w.body.text.trim_start().to_string();
        let start = format!("{thanks}\n\n{hi}\n\n");
        w.body = TextEdit::new(format!("{start}{rest}"));
        w.body.set_selection(start.len(), start.len());
        tx.focus("body", false);
        tx.animated();
    }

    /// When to send instead of now, late at night, to one person whose hours are known.
    fn better_time(&self, hour: u32) -> Option<(String, i64)> {
        let at = self.with.likely.filter(|_| !(7..21).contains(&hour))?;
        let w = self.writing.as_ref().filter(|w| w.to.text.as_str() == self.with.of)?;
        let (name, address) = Self::only_to(&w.to.text)?;
        let name = if name.is_empty() { self.called(&address) } else { name };
        Some((if name.contains('@') { name } else { first_name(&name) }, at))
    }

    /// What's worth knowing before a meeting: who's on it, and the last thing each of them wrote.
    pub fn before(&self, b: &Busy) -> Option<(String, Vec<(String, Mail)>)> {
        let others: Vec<(String, String)> = b.people.iter().filter(|p| !p.me && p.said != "no").map(|p| (if p.name.is_empty() || p.name.contains('@') { self.called(&p.address.to_lowercase()) } else { p.name.clone() }, p.address.to_lowercase())).collect();
        if others.is_empty() {
            return None;
        }
        let mut names: Vec<String> = others.iter().take(3).map(|(n, _)| if others.len() > 1 && !n.contains('@') { first_name(n) } else { n.clone() }).collect();
        if others.len() > 3 {
            names.push(format!("{} more", others.len() - 3));
        }
        let mut last: Vec<(String, Mail)> = others.iter().take(8).filter_map(|(n, a)| {
            let m = self.store.mail_with(a, 1).ok()?.into_iter().next()?;
            // A year ago is no help now.
            (now() - m.received < 365 * DAY).then(|| (n.clone(), m))
        }).collect();
        last.sort_by_key(|(_, m)| std::cmp::Reverse(m.received));
        let mut seen = std::collections::HashSet::new();
        last.retain(|(_, m)| seen.insert(m.thread));
        last.truncate(3);
        Some((format!("With {}", named(&names)), last))
    }

    /// Meetings with other people that are about to begin and haven't been told of.
    pub fn meetings_due(&mut self, now: i64) -> Vec<(String, String, String, i64)> {
        if !self.uses_calendar() || !self.is_told("meetings") {
            return Vec::new();
        }
        let due: Vec<Busy> = self.agenda.coming.iter().filter(|b| !b.whole && (1..=BEFORE).contains(&(b.starts - now))).cloned().collect();
        if due.is_empty() {
            return Vec::new();
        }
        let mut told: Vec<String> = self.store.setting("meetings told").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let mut out = Vec::new();
        for b in due {
            let key = format!("{} {}", b.id, b.starts);
            if told.contains(&key) {
                continue;
            }
            let Some((who, last)) = self.before(&b) else { continue };
            told.push(key.clone());
            let wrote = last.first().map(|(_, m)| format!(". Last: “{}”, {}", m.subject, crate::ui::when(m.received))).unwrap_or_default();
            out.push((format!("meeting {key}"), format!("{} at {}", b.title, crate::ui::clock(&LocalTime::at(b.starts * 1000))), format!("{who}{wrote}"), last.first().map_or(0, |(_, m)| m.thread)));
        }
        if !out.is_empty() {
            let keep = told.len().saturating_sub(60);
            self.store.set_setting("meetings told", &serde_json::to_string(&told[keep..]).unwrap_or_default()).ok();
        }
        out
    }

    pub fn tell_meetings(&mut self, now: i64) {
        for (key, title, body, thread) in self.meetings_due(now) {
            crate::app::post_notice(&key, &title, &body, thread);
        }
    }

    /// Which week it is, counted from a Monday.
    fn week_now(now: i64) -> i64 {
        let here = now + i64::from(LocalTime::at(now * 1000).offset);
        (here.div_euclid(DAY) + 3).div_euclid(7)
    }

    /// Finds senders who wrote this month and were never opened. Once a day, and not again in a week they've been put away.
    pub fn look_for_drops(&mut self, now: i64) {
        let day = now.div_euclid(DAY);
        if self.drops.day == day {
            return;
        }
        self.drops = Drops { day, all: Vec::new() };
        if self.store.setting("drops seen").and_then(|s| s.parse().ok()) == Some(Self::week_now(now)) {
            return;
        }
        let kept: Vec<String> = self.store.setting("drops kept").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let left: HashMap<String, i64> = self.store.left().unwrap_or_default().into_iter().collect();
        let junk: std::collections::HashSet<i64> = self.junk.iter().map(|m| m.id).collect();
        let mut all = self.store.bulk_since(now - 30 * DAY).unwrap_or_default();
        all.retain(|(id, n, opened)| *n >= ENOUGH && *opened == 0 && !junk.contains(id));
        all.sort_by_key(|(_, n, _)| std::cmp::Reverse(*n));
        let mut out = Vec::new();
        for (id, n, _) in all.into_iter().take(60) {
            let Some(m) = self.store.get(id).ok().flatten() else { continue };
            if out.len() == 5 {
                break;
            }
            // Receipts, codes and bills matter unread too.
            use crate::sorts::Sort;
            if matches!(self.sort_of(&m), Some(Sort::Bills | Sort::Orders | Sort::Deliveries | Sort::SignIns | Sort::Systems | Sort::Travel)) || kept.contains(&m.address) || left.contains_key(&m.address) || self.is_blocked(&m.address) || self.is_important(&m.address) || self.watched.contains(&m.address) {
                continue;
            }
            if let Some(way) = self.way_out(&m).filter(|w| *w != Way::Block) {
                out.push(Sender { address: m.address, name: m.name, account: m.account, id, n, way, part: Part::Never });
            }
        }
        self.drops.all = out;
    }

    fn drop_these(&mut self, who: Vec<Sender>, tx: &mut Tx) {
        self.drops.all.retain(|d| !who.iter().any(|w| w.address == d.address));
        self.stop(who, tx);
    }

    fn keep_dropped(&mut self, address: &str) {
        let mut kept: Vec<String> = self.store.setting("drops kept").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        kept.push(address.into());
        self.store.set_setting("drops kept", &serde_json::to_string(&kept).unwrap_or_default()).ok();
        self.drops.all.retain(|d| d.address != address);
    }

    fn drops_later(&mut self) {
        self.store.set_setting("drops seen", &Self::week_now(now()).to_string()).ok();
        self.drops.all.clear();
        self.say("They’ll be back next week, if you still haven’t opened them");
    }
}

/// Under To: who's usually on it too, the way to thank someone for an introduction, and a better hour.
pub fn hints(app: &App, t: &Theme) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(((name, _), others)) = app.introduced() {
        let first = if name.contains('@') { name } else { first_name(&name) };
        let to = named(&others.iter().map(|(n, _)| if n.contains('@') { n.clone() } else { first_name(n) }).collect::<Vec<_>>());
        out.push(row().key("intro").w_full().pl(66.0).py(7.0).gap(10.0).items_center()
            .child(text(format!("{first} introduced you")).font(font(12.5, 450.0)).color(t.soft).truncate().min_w(0.0))
            .child(button(t, "intro-go", &format!("Thank {first}, Write to {to}"), false).h(26.0).help(format!("Moves {first} to Bcc, so they see this one and none after it")).on_press(|s: &mut App, tx: &mut Tx| s.thank_for_intro(tx))));
    }
    let often = app.often();
    if !often.is_empty() {
        out.push(row().key("often").w_full().pl(66.0).py(6.0).gap(7.0).items_center().flex_wrap()
            .child(text("Often with").font(font(12.5, 450.0)).color(t.soft))
            .children(often.into_iter().map(|(n, a)| {
                let shown = if n.contains('@') { n.clone() } else { first_name(&n) };
                row().key(format!("often-{a}")).role("button").label(format!("Add {n}")).help(a.clone()).focusable(true).h(24.0).px(9.0).gap(4.0).items_center().radius(12.0).fill(t.field).hover(t.hover)
                    .child(icon(&icons::ADD, 11.0).color(t.accent)).child(text(shown).font(font(12.5, 600.0)).color(t.text))
                    .on_press(move |s: &mut App, tx: &mut Tx| s.add_to(&n, &a, tx))
            })));
    }
    let hour = LocalTime::at(now() * 1000).hour;
    if let Some((name, at)) = app.better_time(hour) {
        out.push(row().key("better").w_full().pl(66.0).py(6.0).gap(10.0).items_center()
            .child(icon(&icons::CLOCK, 14.0).color(t.soft))
            .child(text(format!("{name} is likely to be up {}", crate::ui::moment(at))).font(font(12.5, 450.0)).color(t.soft).truncate().min_w(0.0))
            .child(button(t, "better-go", "Send Then", false).h(26.0).help("It waits in Drafts until then").on_press(move |s: &mut App, tx: &mut Tx| s.send_at(Some(at), tx))));
    }
    out
}

/// On Today, the meeting that's about to be: who's on it and what they last wrote.
pub fn next_up(app: &App, t: &Theme, hair: f32) -> Option<El> {
    let b = app.meeting_now()?;
    let (who, last) = app.before(&b)?;
    let soon = b.starts - now();
    let when = if soon <= 0 { "On now".to_string() } else { format!("In {}", plural((soon / 60).max(1) as usize, "minute")) };
    let mut lines = vec![row().w_full().px(14.0).py(12.0).gap(12.0).items_center()
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(text(b.title.clone()).font(font(15.0, 700.0)).color(t.text).truncate().w_full())
            .child(text(format!("{when} · {who}")).font(font(12.5, 450.0)).color(t.soft).truncate().w_full()))
        .children(join(&b.words).map(|_| button(t, "meet-join", "Join", true).help("Join the Next Meeting (⇧J)").on_press(|s: &mut App, tx: &mut Tx| s.join_next(tx))))];
    lines.extend(last.into_iter().enumerate().map(|(i, (n, m))| {
        let id = m.id;
        row().key(format!("meet-{i}")).role("button").label(format!("{n}: {}", m.subject)).focusable(true).w_full().px(14.0).py(9.0).gap(12.0).items_center().hover(t.hover).press(t.press)
            .child(crate::ui::avatar(app, &m.address, &m.name, true, 26.0))
            .child(text(m.subject.clone()).font(font(13.0, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(text(crate::ui::when(m.received)).font(font(12.5, 400.0)).color(t.soft))
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx))
    }));
    Some(col().w_full().gap(8.0).child(crate::hero::part(t, &icons::PEOPLE, 0x2A62D6, "Before your meeting")).child(crate::hero::tinted(t, 0x2A62D6, group(t, hair, lines))))
}

/// On Today, once a week: who could go.
pub fn worth_dropping(app: &App, t: &Theme, hair: f32) -> Option<El> {
    let all = &app.drops.all;
    if all.is_empty() {
        return None;
    }
    let n: usize = all.iter().map(|s| s.n).sum();
    let lines = all.iter().enumerate().map(|(i, s)| {
        let (one, kept) = (s.clone(), s.address.clone());
        let about = text(format!("{} this month, none opened", plural(s.n, "message"))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full();
        crate::pages::line(app, t, format!("drop-{i}"), &s.address, &s.name, "", about)
            .child(row().h_full().gap(6.0).items_center()
                .child(button(t, &format!("drop-go-{i}"), "Unsubscribe", false).label(format!("Unsubscribe from {}", s.name)).on_press(move |s: &mut App, tx: &mut Tx| s.drop_these(vec![one.clone()], tx)))
                .child(button(t, &format!("drop-keep-{i}"), "Keep", false).label(format!("Keep {}", s.name)).help("It won’t be suggested again").on_press(move |s: &mut App| s.keep_dropped(&kept))))
    }).collect();
    let who = all.clone();
    Some(col().w_full().gap(8.0).child(crate::hero::part(t, &icons::BIN, 0x98560F, "Worth dropping"))
        .child(soft(t, format!("{} sent you {} in the last month, and you opened none.", plural(all.len(), "sender"), plural(n, "message"))))
        .child(group(t, hair, lines))
        .child(row().gap(8.0)
            .children((all.len() > 1).then(|| button(t, "drop-all", &format!("Unsubscribe From All {}", all.len()), false).on_press(move |s: &mut App, tx: &mut Tx| s.drop_these(who.clone(), tx))))
            .child(button(t, "drop-more", "See Everyone", false).on_press(|s: &mut App, tx: &mut Tx| { let tick = s.drops.all.iter().map(|d| d.address.clone()).collect(); s.open_quit(tick, tx); }))
            .child(button(t, "drop-later", "Not This Week", false).on_press(|s: &mut App| s.drops_later()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn introductions_are_told_from_other_mail() {
        assert!(introduces("Hi both, I’d like to introduce you to Dana.") && introduces("Connecting you two as promised"));
        assert!(!introduces("Can you send the numbers before lunch?"));
        assert_eq!(named(&["Dana".into(), "Lee".into(), "Ann".into()]), "Dana, Lee and Ann");
        // Monday the 4th of January 2027 begins a week, and Sunday ends it.
        let at = 1_799_064_000;
        assert_eq!(App::week_now(at), App::week_now(at + 6 * DAY));
        assert_ne!(App::week_now(at), App::week_now(at - DAY));
    }
}
