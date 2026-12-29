//! A junk filter that only this Mac uses. What it's sure of goes to the junk folder, if someone wants
//! that. What it only suspects goes in a place of its own, with the reasons, until they say.

use crate::app::App;
use crate::message::Parsed;
pub use crate::provider::domain;
use crate::store::{Change, Store};

/// How much it takes to be suspected.
const ENOUGH: f64 = 5.0;
/// How many of each kind someone has to have marked before their words count.
const LESSONS: i64 = 5;

const BRANDS: [&str; 26] = [
    "paypal", "apple", "amazon", "microsoft", "netflix", "google", "costco", "walmart", "fedex", "usps", "coinbase", "venmo",
    "docusign", "mcafee", "norton", "geek squad", "chase", "wells fargo", "bank of america", "citibank", "american express",
    "capital one", "irs", "social security", "t-mobile", "verizon",
];

const PHRASES: [&str; 26] = [
    "verify your account", "account has been suspended", "account will be closed", "unusual activity", "confirm your identity",
    "you have won", "claim your prize", "claim your reward", "wire transfer", "gift card", "bitcoin wallet", "your crypto",
    "act now or", "final warning", "payment declined", "update your payment", "auto-renew", "call us immediately",
    "to cancel this order", "remote access", "miracle", "lose weight fast", "hot singles", "investment opportunity",
    "increase your traffic", "first page of google",
];

/// What strangers write to get someone to click.
const LURES: [&str; 14] = [
    "in your area she", "she's looking for", "she is looking for", "women near you", "girls near you", "singles near", "nearby prefers meeting",
    "wants to meet you", "meet tonight", "hookup", "hook up tonight", "naughty", "private photos", "looking for a real conversation",
];

const FREE: [&str; 10] =
    ["gmail.com", "outlook.com", "hotmail.com", "yahoo.com", "aol.com", "gmx.com", "mail.com", "proton.me", "icloud.com", "mail.ru"];

/// Endings that are cheap to register and seldom used by anyone else.
const ODD: [&str; 12] = [".top", ".icu", ".click", ".xyz", ".buzz", ".rest", ".cam", ".sbs", ".cfd", ".monster", ".quest", ".bond"];

/// Whether anyone can have an address there.
pub fn is_free(address: &str) -> bool {
    FREE.contains(&domain(address).to_lowercase().as_str())
}

/// The words of a message that are worth learning from.
pub fn words(subject: &str, body: &str, address: &str) -> Vec<String> {
    let text: String = format!("{subject} {body}").to_lowercase().chars().take(4000).collect();
    let mut out: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| (4..=20).contains(&w.chars().count()) && !w.chars().all(char::is_numeric))
        .map(Into::into)
        .collect();
    out.push(format!("from:{}", domain(address)));
    out.sort_unstable();
    out.dedup();
    out
}

/// How likely spam is, going by what has been marked, or nothing while that's too little.
fn learned(store: &Store, m: &Parsed) -> Option<f64> {
    let (spam, ham) = store.seen("all mail");
    if spam < LESSONS || ham < LESSONS {
        return None;
    }
    let mut odds: Vec<f64> = (words(&m.subject, &m.body, &m.address).iter())
        .map(|w| store.seen(w))
        .filter(|(s, h)| s + h >= 2)
        .map(|(s, h)| {
            let (s, h) = ((s as f64 + 0.5) / (spam as f64 + 1.0), (h as f64 + 0.5) / (ham as f64 + 1.0));
            (s / h).ln()
        })
        .collect();
    // The few most telling words decide it, so long messages aren't judged more harshly.
    odds.sort_by(|a, b| b.abs().total_cmp(&a.abs()));
    let sum: f64 = odds.iter().take(15).sum();
    Some(1.0 / (1.0 + (-sum).exp()))
}

/// Why a message looks like spam, or nothing if it doesn't.
#[cfg(test)]
pub fn judge(store: &Store, id: i64, m: &Parsed) -> Option<String> {
    weigh(store, id, m).map(|(_, why)| why)
}

/// The same, with how much there is against it.
pub fn weigh(store: &Store, id: i64, m: &Parsed) -> Option<(f64, String)> {
    let from = domain(&m.address);
    let forged = m.extra.failed.iter().any(|f| f == "dmarc");
    // Someone known is trusted, as long as it's really them.
    if !forged && (store.is_trusted(&m.address) || store.sent_before(&m.address, id) >= 3) {
        return None;
    }
    if m.extra.event.is_some() && !forged {
        return None;
    }
    let mut why: Vec<(f64, String)> = Vec::new();
    if crate::junk::blocked(store).contains(&m.address) || store.gate_says(&m.address) == Some(false) {
        why.push((9.0, "you’ve called this sender’s mail junk".into()));
    }
    if m.extra.flagged {
        why.push((5.0, "the mail service marked it".into()));
    }
    if forged {
        why.push((3.0, format!("it may not really be from {from}")));
    } else if m.extra.failed.len() >= 2 {
        why.push((2.0, "its sender couldn’t be confirmed".into()));
    }
    let name = m.name.to_lowercase();
    let relayed = from == "privaterelay.appleid.com";
    if let Some((_, d)) = name.split_once('@').filter(|(_, d)| d.contains('.') && !relayed && !from.ends_with(d.trim())) {
        why.push((3.0, format!("its name says {} but it’s from {from}", d.trim())));
    }
    let whole = |text: &str, w: &str| text.split(|c: char| !c.is_alphanumeric() && c != ' ' && c != '-').any(|p| format!(" {p} ").contains(&format!(" {w} ")));
    if BRANDS.iter().any(|b| !relayed && whole(&name, b) && !from.contains(&b.replace([' ', '-'], ""))) {
        why.push((if FREE.contains(&from) { 5.0 } else { 3.0 }, format!("it calls itself {} but it’s from {from}", m.name)));
    }
    let reply = domain(&m.extra.reply_to);
    if !reply.is_empty() && reply != from && FREE.contains(&reply) && !FREE.contains(&from) {
        why.push((2.0, format!("answers go to a {reply} address")));
    }
    if ODD.iter().any(|e| from.ends_with(e)) {
        why.push((2.0, format!("{from} is an unusual address")));
    } else if m.extra.sites.iter().any(|s| ODD.iter().any(|e| s.ends_with(e))) {
        why.push((1.5, "it links to unusual sites".into()));
    }
    let text = format!("{} {}", m.subject, m.body).to_lowercase().replace('’', "'");
    let said: Vec<&&str> = PHRASES.iter().filter(|p| text.contains(**p)).collect();
    if !said.is_empty() {
        why.push(((said.len() as f64 * 1.5).min(4.0), format!("it says “{}”", said[0])));
    }
    if LURES.iter().any(|p| text.contains(p)) {
        why.push((if FREE.contains(&from) { 6.0 } else { 3.5 }, "it reads like a dating lure from a stranger".into()));
    }
    let learned = learned(store, m);
    match learned {
        Some(p) if p > 0.97 => why.push((4.0, "it’s like mail you’ve called spam".into())),
        Some(p) if p > 0.9 => why.push((2.0, "it’s a bit like mail you’ve called spam".into())),
        _ => {}
    }
    let mut sum: f64 = why.iter().map(|(n, _)| n).sum();
    if learned.is_some_and(|p| p < 0.1) {
        sum -= 3.0;
    }
    if sum < crate::prefs::Prefs::read(store).enough(ENOUGH) {
        return None;
    }
    why.sort_by(|a, b| b.0.total_cmp(&a.0));
    let said: Vec<String> = why.into_iter().take(3).map(|(_, w)| w).collect();
    let said = said.join(", and ");
    let mut c = said.chars();
    Some((sum, c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()))
}

impl App {
    /// Says conversations are spam: learns from them, and moves them to the server's spam folder.
    pub fn report_spam(&mut self, threads: &[i64], tx: &mut rune::Tx) {
        let missed: Vec<_> = self.mail.iter().filter(|m| threads.contains(&m.thread) && !self.suspects.contains_key(&m.id)).cloned().collect();
        for m in &missed {
            self.missed("junk not caught", m, "inbox", "junk");
        }
        self.teach(threads, true);
        self.go(threads, Change::Junk, tx);
    }

    /// Says conversations aren't spam, and that their senders are to be trusted.
    pub fn not_spam(&mut self, threads: &[i64]) {
        if self.junk.iter().any(|m| threads.contains(&m.thread)) {
            return self.rescue(threads);
        }
        self.teach(threads, false);
        self.unpick();
        self.close_reader();
        if self.suspects.is_empty() {
            self.shelf = crate::app::Shelf::Inbox;
        }
        self.refresh();
        self.say("Back in the inbox. Its sender won’t be suspected again");
    }

    fn teach(&mut self, threads: &[i64], spam: bool) {
        let ids: Vec<i64> = self.mail.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.id).collect();
        self.learn(&ids, spam, 1);
    }

    /// Learns from messages, or forgets what they taught when `by` is -1.
    pub fn learn(&mut self, ids: &[i64], spam: bool, by: i64) {
        for m in self.store.some(ids).unwrap_or_default() {
            let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
            let mut words = words(&m.subject, &body, &m.address);
            words.push("all mail".into());
            self.store.learn(&words, spam, by).ok();
            if by > 0 {
                self.store.trust(&m.address, !spam).ok();
                crate::junk::set_blocked(&self.store, &m.address, spam);
                self.store.set_verdict(m.id, None).ok();
            }
        }
        if by < 0 && spam {
            for m in self.store.some(ids).unwrap_or_default() {
                crate::junk::set_blocked(&self.store, &m.address, false);
            }
        }
        self.blocked = crate::junk::blocked(&self.store);
        self.suspects = self.store.verdicts().unwrap_or_default();
    }

    /// Stops sending a sender's mail straight to junk.
    pub fn unblock(&mut self, address: &str) {
        crate::junk::set_blocked(&self.store, address, false);
        self.blocked = crate::junk::blocked(&self.store);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(from: &str, subject: &str, body: &str, more: &str) -> Parsed {
        crate::message::read(format!("{more}From: {from}\r\nSubject: {subject}\r\n\r\n{body}\r\n").as_bytes()).unwrap()
    }

    #[test]
    fn fakes_are_suspected_with_reasons_and_real_mail_is_not() {
        let s = Store::memory();
        let fake = mail("PayPal Support <billing.8841@gmail.com>", "Final warning", "Verify your account: https://pay.top/x", "");
        let why = judge(&s, 1, &fake).unwrap();
        assert!(why.starts_with("It calls itself PayPal Support but it’s from gmail.com"), "{why}");
        let forged = mail("Chase <alerts@chase.com>", "Unusual activity", "Confirm your identity", "Authentication-Results: mx.a.test; spf=fail; dkim=none; dmarc=fail\r\n");
        assert!(judge(&s, 1, &forged).unwrap().contains("may not really be from chase.com"));
        for (from, subject, body) in [
            ("PayPal <service@paypal.com>", "Cloudflare: $559", "You paid"),
            ("Dana <dana@gmail.com>", "Dinner", "Can you bring a gift card for Sam?"),
            ("USPS Informed Delivery <u@email.informeddelivery.usps.com>", "Your Daily Digest", "Today"),
            ("Applebee's <hi@news.applebees.test>", "Two for one", "Tonight"),
            ("Legal <legal_at_mail_shop_com_x@privaterelay.appleid.com>", "Terms", "Changed"),
        ] {
            assert_eq!(judge(&s, 1, &mail(from, subject, body, "")), None, "{from}");
        }
        // A sender can add this header, but only below the receiving service's own.
        let lied = mail("Dana <d@a.test>", "Hi", "x", "Authentication-Results: mx; dmarc=pass\r\nAuthentication-Results: me; dmarc=fail\r\n");
        assert!(lied.extra.failed.is_empty());
    }

    #[test]
    fn marking_mail_teaches_it() {
        let s = Store::memory();
        let count = |m: &Parsed, spam: bool| {
            let mut w = words(&m.subject, &m.body, &m.address);
            w.push("all mail".into());
            s.learn(&w, spam, 1).unwrap();
        };
        for i in 0..6 {
            count(&mail(&format!("a{i}@pushy.test"), "Rank higher", "Backlinks guaranteed ranking agency proposal outreach", ""), true);
            count(&mail(&format!("b{i}@friend.test"), "Boat trip", "Saturday lunch marina family weather", ""), false);
        }
        let more = mail("z@pushy.test", "Backlinks proposal", "Guaranteed ranking agency outreach. Reply to z", "Reply-To: z@gmail.com\r\n");
        assert!(judge(&s, 1, &more).unwrap().contains("like mail you’ve called spam"));
        s.trust("z@pushy.test", true).unwrap();
        assert_eq!(judge(&s, 1, &more), None);
        assert_eq!(judge(&s, 1, &mail("c@friend.test", "Lunch", "Saturday marina family", "")), None);
    }
}
