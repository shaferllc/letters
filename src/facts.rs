//! Everything there is to know about one message, in words: who really sent it, when, how it got here, why it's sorted
//! where it is, what's in it, and how much they usually write. Headers say some of it, and are fetched if they're not here.

use rune::{Color, El, LocalTime, Tx, col, el, icon, row, text};

use crate::app::{App, now, plural};
use crate::heads::{checks, fields, first, hops};
use crate::pages::button;
use crate::provider::domain;
use crate::sorts::Sort;
use crate::store::Mail;
use crate::sync::Job;
use crate::tabs::Tab;
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::moment;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub part: &'static str,
    pub name: &'static str,
    pub said: String,
    pub tone: Tone,
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub id: i64,
    pub all: Vec<Fact>,
    /// Whether the headers are still on their way.
    pub waiting: bool,
}

/// Who really carries a company's mail, by the ending of the server's name.
const CARRIERS: [(&str, &str); 24] = [
    ("amazonses.com", "Amazon SES"), ("sendgrid.net", "SendGrid"), ("mailgun.net", "Mailgun"), ("mailgun.org", "Mailgun"), ("mcsv.net", "Mailchimp"), ("mcdlv.net", "Mailchimp"), ("rsgsv.net", "Mailchimp"), ("mandrillapp.com", "Mailchimp"),
    ("mtasv.net", "Postmark"), ("sparkpostmail.com", "SparkPost"), ("klaviyomail.com", "Klaviyo"), ("hubspotemail.net", "HubSpot"), ("exacttarget.com", "Salesforce"), ("salesforce.com", "Salesforce"), ("mktomail.com", "Marketo"), ("cmail19.com", "Campaign Monitor"), ("cmail20.com", "Campaign Monitor"),
    ("sailthru.com", "Sailthru"), ("zendesk.com", "Zendesk"), ("intercom.io", "Intercom"), ("google.com", "Google"), ("outlook.com", "Microsoft"), ("icloud.com", "Apple"), ("protonmail.ch", "Proton"),
];

fn ends(host: &str, with: &str) -> bool {
    host.strip_suffix(with).is_some_and(|r| r.is_empty() || r.ends_with('.'))
}

/// The service whose servers a message names as it set out.
fn carrier(names: &[String]) -> Option<&'static str> {
    names.iter().find_map(|n| {
        let hosts = n.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).map(str::to_lowercase);
        hosts.into_iter().find_map(|h| CARRIERS.iter().find(|(d, _)| ends(&h, d)).map(|(_, n)| *n))
    })
}

fn took(s: i64) -> String {
    match s {
        ..=1 => "at once".into(),
        2..60 => format!("in {s} seconds"),
        60..3600 => format!("in {}", plural((s / 60) as usize, "minute")),
        _ => format!("in {} and {}", plural((s / 3600) as usize, "hour"), plural((s % 3600 / 60) as usize, "minute")),
    }
}

/// How often something has come, in words.
fn often(n: usize, days: i64) -> String {
    let week = n as f64 * 7.0 / days.max(7) as f64;
    match week {
        w if w >= 7.0 => format!("about {} a day", (w / 7.0).round() as i64),
        w if w >= 1.5 => format!("about {} a week", w.round() as i64),
        w if w >= 0.8 => "about once a week".into(),
        w if w >= 0.2 => "a few a month".into(),
        _ => "now and then".into(),
    }
}

impl App {
    /// Shows everything about a message, or puts it away.
    pub fn show_facts(&mut self, id: i64) {
        if self.facts.take().is_some_and(|f| f.id == id) {
            return;
        }
        self.facts = Some(Facts { id, ..Facts::default() });
        self.work_out_facts();
        if self.facts.as_ref().is_some_and(|f| f.waiting) && let Ok(Some((account, key))) = self.store.place(id) {
            match self.accounts.iter().find(|a| a.email == account).filter(|a| a.can_tell()) {
                Some(a) => a.tell(Job::Head(id, key)),
                // Without a connection, what's known here is still worth showing.
                None => if let Some(f) = &mut self.facts { f.waiting = false },
            }
        }
    }

    /// Reads it all again, once the headers have come.
    pub fn work_out_facts(&mut self) {
        let Some(id) = self.facts.as_ref().map(|f| f.id) else { return };
        let Some(m) = self.store.get(id).ok().flatten() else { return };
        let raw = self.store.heads(id);
        let all = self.facts_of(&m, raw.as_deref());
        self.facts = Some(Facts { id, all, waiting: raw.is_none() });
    }

    fn why_sorted(&self, m: &Mail) -> Option<String> {
        let sort = self.sort_of(m)?;
        let why = if self.sorted_one.contains_key(&m.id) { "you put this one there" } else if self.sorted.contains_key(&m.address) { "you put everything from them there" } else if matches!(sort, Sort::Letters) { "it’s a list you can leave" } else { "going by its subject and sender" };
        Some(format!("{}, because {why}", sort.name()).replace("because going", "going"))
    }

    fn facts_of(&self, m: &Mail, raw: Option<&str>) -> Vec<Fact> {
        let mut out: Vec<Fact> = Vec::new();
        let mut add = |part, name, said: String, tone| if !said.trim().is_empty() { out.push(Fact { part, name, said, tone }) };
        let heads = raw.map(fields).unwrap_or_default();
        let way = hops(&heads);
        let extra = self.store.extra(m.id);
        const WHO: &str = "Who";
        add(WHO, "From", if m.name == m.address || m.name.is_empty() { m.address.clone() } else { format!("{}, {}", m.name, m.address) }, Tone::Plain);
        if !extra.reply_to.is_empty() && !extra.reply_to.eq_ignore_ascii_case(&m.address) {
            // A company answering from another of its addresses is ordinary. Somewhere else altogether isn't always.
            let same = domain(&extra.reply_to).rsplit('.').take(2).eq(domain(&m.address).rsplit('.').take(2));
            add(WHO, "Answers go to", if same { extra.reply_to.clone() } else { format!("{}, which is somewhere else", extra.reply_to) }, if same { Tone::Plain } else { Tone::Bad });
        }
        let names: Vec<String> = first(&heads, "Return-Path").map(String::from).into_iter().chain(way.iter().take(2).flat_map(|h| [h.from.clone(), h.by.clone()])).collect();
        add(WHO, "Carried by", carrier(&names).map(String::from).unwrap_or_default(), Tone::Plain);
        add(WHO, "To", extra.to.join(", "), Tone::Plain);
        add(WHO, "Copied to", extra.cc.join(", "), Tone::Plain);
        add(WHO, "Your mailbox", m.account.clone(), Tone::Plain);

        const REAL: &str = "Is it really them?";
        let said = checks(&heads);
        let bad: Vec<&str> = said.iter().filter(|(_, s)| !matches!(s.as_str(), "pass" | "none" | "neutral")).map(|(n, _)| *n).collect();
        let good: Vec<&str> = said.iter().filter(|(_, s)| s == "pass").map(|(n, _)| *n).collect();
        let place = domain(&m.address);
        if !bad.is_empty() || !extra.failed.is_empty() {
            let which = if bad.is_empty() { extra.failed.iter().map(|f| f.to_uppercase()).collect::<Vec<_>>().join(" and ") } else { bad.join(" and ") };
            add(REAL, "Checks", format!("{which} failed, so it may not be from {place}"), Tone::Bad);
        } else if good.iter().any(|g| g.eq_ignore_ascii_case("dmarc")) || good.len() > 1 {
            add(REAL, "Checks", format!("{} passed, so it came from {place}. That doesn’t say whether to trust {place}", good.join(", ")), Tone::Good);
        } else if raw.is_some() {
            add(REAL, "Checks", format!("Your mail service didn’t say it checked that this came from {place}"), Tone::Plain);
        }
        if raw.is_some() {
            let coded = heads.iter().filter(|(n, _)| n.eq_ignore_ascii_case("Received")).any(|(_, v)| v.contains("TLS") || v.contains("ESMTPS"));
            add(REAL, "On the way", if coded { "Encrypted between servers".into() } else { "No server said it was encrypted".into() }, Tone::Plain);
        }
        add(REAL, "Let in", self.store.gate().unwrap_or_default().into_iter().find(|e| e.who == m.address || e.who == format!("@{place}")).map(|e| format!("{}. {}", if e.allowed { "Yes" } else { "Blocked" }, e.why)).unwrap_or_default(), Tone::Plain);

        const WHEN: &str = "When";
        add(WHEN, "Came", moment(m.received), Tone::Plain);
        add(WHEN, "Written", first(&heads, "Date").map(|d| mail_parser::DateTime::parse_rfc822(d).map_or_else(|| d.to_string(), |t| moment(t.to_timestamp()))).unwrap_or_default(), Tone::Plain);
        if let (Some(a), Some(b)) = (way.iter().find_map(|h| h.at), way.iter().rev().find_map(|h| h.at)) {
            add(WHEN, "Delivered", format!("{}, through {}", took(b - a), plural(way.len(), "server")), if b - a > 3600 { Tone::Bad } else { Tone::Plain });
        }

        const PUT: &str = "Where Letters put it";
        add(PUT, "Tab", match self.tab_of(m) { Tab::People => "People", Tab::Invites => "Invites", _ => "Other" }.into(), Tone::Plain);
        add(PUT, "Category", self.why_sorted(m).unwrap_or_default(), Tone::Plain);
        add(PUT, "Looks like junk", self.suspects.get(&m.id).cloned().unwrap_or_default(), Tone::Bad);
        add(PUT, "To stop it", extra.leave.as_ref().map(|l| if l.at_once { "Unsubscribe does it in one step" } else if l.web.is_empty() { "Unsubscribe sends them a message" } else { "Unsubscribe opens their page" }.to_string()).unwrap_or_default(), Tone::Plain);

        const IN: &str = "What’s in it";
        let (body, files) = self.store.body(m.id).ok().flatten().unwrap_or_default();
        let words = body.split_whitespace().count();
        add(IN, "Length", if words < 40 { plural(words, "word") } else { format!("{}, about {} to read", plural(words, "word"), match words / 230 { 0 => "a minute".into(), n => plural(n + 1, "minute") }) }, Tone::Plain);
        add(IN, "Files", files.join(", "), Tone::Plain);
        if let Some(h) = self.store.html(m.id) {
            let n = crate::web::beacons(&h);
            add(IN, "Trackers", if n == 0 { "None found".into() } else { format!("{}, to tell them you opened it. They’re never loaded", plural(n, "hidden picture")) }, if n == 0 { Tone::Good } else { Tone::Plain });
        }
        let most = 8;
        add(IN, "Links go to", if extra.sites.len() > most { format!("{} and {} more", extra.sites[..most].join(", "), extra.sites.len() - most) } else { extra.sites.join(", ") }, Tone::Plain);

        const PAST: &str = "How much they write";
        if let Some((n, since, opened)) = self.store.history(&m.address) {
            let days = (now() - since) / 86_400;
            if n < 2 {
                add(PAST, "Before this", "Nothing. It’s the first from this address here".into(), Tone::Plain);
            } else {
                let t = LocalTime::at(since * 1000);
                add(PAST, "Messages here", format!("{n} since {} {}, {}", crate::ui::month(t.month), t.year, often(n, days)), Tone::Plain);
                add(PAST, "You’ve opened", format!("{opened} of them, {}%", opened * 100 / n), Tone::Plain);
            }
            add(PAST, "You last wrote", match self.read_person(&m.address).last_yours { 0 => "Never, that’s kept here".into(), at => moment(at) }, Tone::Plain);
        }
        out
    }
}

/// The button beside the time.
pub fn open(app: &App, t: &Theme, id: i64) -> El {
    let on = app.facts.as_ref().is_some_and(|f| f.id == id);
    row().key(format!("facts-{id:x}")).role("button").expanded(on).label(if on { "Hide the details" } else { "Details about this message" }).help("Who really sent it, how it got here and why it’s here (⇧I)").focusable(true)
        .h(24.0).px(8.0).gap(4.0).items_center().radius(7.0).fill(t.field).hover(t.hover).press_scale(0.96)
        .child(text("Details").font(font(12.0, 600.0)).color(t.text))
        .child(icon(&icons::DOWN, 10.0).color(t.soft).rotate(if on { std::f32::consts::PI } else { 0.0 }))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            tx.animated();
            s.show_facts(id);
        })
}

pub fn card(t: &Theme, f: &Facts, hair: f32) -> El {
    let id = f.id;
    let mut body = col().key("facts").w_full().mt(14.0).px(18.0).py(14.0).gap(7.0).radius(12.0).fill(t.field);
    let mut part = "";
    for x in &f.all {
        if x.part != part {
            if !part.is_empty() {
                body = body.child(el().w_full().h(hair).fill(t.edge).my(5.0));
            }
            part = x.part;
            body = body.child(text(part).role("heading").font(font(13.0, 700.0)).color(t.text));
        }
        let (ink, mark): (Color, Option<&'static rune::Icon>) = match x.tone {
            Tone::Plain => (t.text, None),
            Tone::Good => (t.readable(Color::srgb(if t.dark { 0x6bcb8b } else { 0x15803d })), Some(&icons::TICK)),
            Tone::Bad => (t.readable(t.danger), Some(&icons::SHIELD)),
        };
        body = body.child(row().w_full().gap(12.0).items_start()
            .child(text(x.name).font(leaded(12.5, 500.0, 19.0)).color(t.soft).w(112.0))
            .children(mark.map(|g| icon(g, 13.0).color(ink).mt(3.0)))
            .child(text(x.said.clone()).font(leaded(13.0, if x.tone == Tone::Plain { 450.0 } else { 600.0 }, 19.0)).color(ink).wrap_anywhere().selectable(true).grow(1.0).flex_basis(0.0).min_w(0.0)));
    }
    if f.waiting {
        body = body.child(text("Getting the rest from your mail service…").font(font(12.5, 450.0)).color(t.soft));
    }
    let copy = f.all.iter().map(|x| format!("{}: {}", x.name, x.said)).collect::<Vec<_>>().join("\n");
    body.child(row().w_full().mt(6.0).gap(8.0).flex_wrap()
        .child(button(t, "facts-headers", "Headers", false).help("Every header, as it came").on_press(move |s: &mut App| s.show_heads(id)))
        .child(button(t, "facts-source", "View Source", false).on_press(|s: &mut App, tx: &mut Tx| s.command("source", tx)))
        .child(button(t, "facts-person", "Everything With Them", false).on_press(|s: &mut App, tx: &mut Tx| s.command("person", tx)))
        .child(button(t, "facts-copy", "Copy", false).on_press(move |s: &mut App, tx: &mut Tx| {
            tx.copy(&copy);
            s.say("Copied the details");
        }))
        .child(button(t, "facts-close", "Close", false).on_press(|s: &mut App| s.facts = None)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_carried_it_goes_by_whole_names() {
        let of = |s: &str| carrier(&[s.to_string()]);
        assert_eq!(of("<0100019@amazonses.com>"), Some("Amazon SES"));
        assert_eq!(of("o1.ptr.sendgrid.net (o1.ptr.sendgrid.net [149.72.0.1])"), Some("SendGrid"));
        assert_eq!(of("notgoogle.com"), None);
        assert_eq!((took(0).as_str(), took(75).as_str(), took(7500).as_str()), ("at once", "in 1 minute", "in 2 hours and 5 minutes"));
        assert_eq!((often(30, 30).as_str(), often(4, 30).as_str()), ("about 1 a day", "about once a week"));
    }

    #[test]
    fn it_says_when_a_check_failed_and_where_answers_go() {
        let mut s = crate::demo::two();
        let m = s.mail.iter().find(|m| s.sort_of(m).is_some()).unwrap().clone();
        let raw = format!("Authentication-Results: mx.test; dkim=pass header.d=x.test; spf=pass; dmarc=pass\nReceived: from a1.amazonses.com by mx.test with ESMTPS; Fri, 1 Jan 2027 10:00:05 -0700\nReceived: from app.test by a1.amazonses.com; Fri, 1 Jan 2027 10:00:00 -0700\nReturn-Path: <bounce@amazonses.com>\nFrom: {}", m.address);
        let said = |all: &[Fact], n: &str| all.iter().find(|f| f.name == n).map(|f| (f.said.clone(), f.tone));
        let all = s.facts_of(&m, Some(&raw));
        assert_eq!(said(&all, "Checks").unwrap().1, Tone::Good);
        assert_eq!(said(&all, "Carried by").unwrap().0, "Amazon SES");
        assert!(said(&all, "Delivered").unwrap().0.starts_with("in 5 seconds, through 2 servers"));
        assert!(said(&all, "Category").is_some() && said(&all, "Messages here").or(said(&all, "Before this")).is_some());
        let all = s.facts_of(&m, Some(&raw.replace("dmarc=pass", "dmarc=fail")));
        assert!(said(&all, "Checks").is_some_and(|(w, t)| t == Tone::Bad && w.to_lowercase().contains("dmarc")));
        // With no headers it still says what it can, and the button opens and shuts it.
        s.show_facts(m.id);
        assert!(s.facts.as_ref().is_some_and(|f| f.all.len() > 5));
        s.show_facts(m.id);
        assert!(s.facts.is_none());
    }
}
