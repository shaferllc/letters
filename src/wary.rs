//! Looking before leaping: where a link really goes, and whether the place to send money has changed.
//! Both are worked out on this Mac.

use rune::{El, Tx, col, el, icon, row, text};

use crate::app::{App, Letter};
use crate::pages::{button, soft};
use crate::provider::domain;
use crate::theme::{Theme, font, icons, leaded};

/// Companies that count presses for whoever sent the mail. Newsletters all go through one, and it says nothing.
const COUNTERS: [&str; 30] = [
    "sendgrid.net", "list-manage.com", "mailchimp.com", "hubspotlinks.com", "hubspotemail.net", "hs-sites.com", "mandrillapp.com", "klaviyomail.com", "klclick.com", "constantcontact.com",
    "rs6.net", "sparkpostmail.com", "awstrack.me", "cmail19.com", "cmail20.com", "createsend.com", "convertkit-mail.com", "beehiiv.com", "substack.com", "outlook.com",
    "urldefense.com", "proofpoint.com", "checkpoint.com", "mimecast.com", "exct.net", "sailthru.com", "customeriomail.com", "iterable.com", "mlsend.com", "mailgun.org",
];
/// Links that say nothing about where they go.
const SHORT: [&str; 16] = ["bit.ly", "tinyurl.com", "t.co", "goo.gl", "ow.ly", "is.gd", "buff.ly", "rebrand.ly", "cutt.ly", "rb.gy", "shorturl.at", "t.ly", "lnkd.in", "tiny.cc", "s.id", "qrco.de"];
/// Names worth faking, besides the ones that write to you.
const FAKED: [&str; 18] = [
    "paypal.com", "apple.com", "icloud.com", "microsoft.com", "google.com", "amazon.com", "netflix.com", "chase.com", "wellsfargo.com", "bankofamerica.com", "citibank.com", "americanexpress.com", "coinbase.com", "docusign.com", "dropbox.com",
    "facebook.com", "linkedin.com", "venmo.com",
];
/// How people say that where to pay has moved.
const MOVED: [&str; 24] = [
    "changed our bank", "changed banks", "change of bank", "change in our bank", "new bank account", "new bank details", "new banking", "updated bank", "bank details have changed", "banking details have changed", "banking information has changed",
    "bank information has changed", "new account details", "new wire instructions", "updated wire instructions", "new wiring instructions", "updated wiring instructions", "updated payment details", "updated remittance", "new remittance", "new ach",
    "no longer use our old account", "previous account is closed", "payment details have changed",
];

/// The site someone owns, from a name under it: mail.shop.co.uk is shop.co.uk's.
pub fn owner(host: &str) -> String {
    let part: Vec<&str> = host.trim_end_matches('.').split('.').collect();
    let second = part.len() > 2 && part.last().is_some_and(|l| l.len() == 2) && matches!(part[part.len() - 2], "co" | "com" | "org" | "net" | "gov" | "ac" | "edu");
    part[part.len().saturating_sub(if second { 3 } else { 2 })..].join(".").to_lowercase()
}

/// The name of the server an address goes to, and what comes before an @ in it.
fn host(url: &str) -> Option<(String, Option<String>)> {
    let bare = url.split_once("://")?.1;
    let whole = bare.split(['/', '?', '#', '\\']).next()?;
    let (user, name) = whole.rsplit_once('@').map_or((None, whole), |(u, h)| (Some(u.to_string()), h));
    let name = name.split(':').next().unwrap_or_default().to_lowercase();
    (!name.is_empty()).then_some((name, user))
}

/// The site some words name, if they're an address themselves.
fn named(words: &str) -> Option<String> {
    let w = words.trim().trim_end_matches(['/', '.', ',']);
    if w.contains(char::is_whitespace) || w.contains('@') {
        return None;
    }
    let bare = w.split_once("://").map_or(w, |(_, r)| r);
    let site = bare.split(['/', '?', '#', ':']).next()?.to_lowercase();
    let (name, ending) = site.rsplit_once('.')?;
    // A file or a sentence with a full stop in it isn't a site.
    let real = !name.is_empty() && (2..=12).contains(&ending.len()) && ending.chars().all(|c| c.is_ascii_alphabetic()) && !["pdf", "png", "jpg", "docx", "xlsx", "zip", "txt", "csv", "html"].contains(&ending);
    (real && site.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-')).then_some(site)
}

/// What's odd about a link. `known` are the sites that write to someone often.
pub fn odd(url: &str, shown: &str, known: &[String]) -> Vec<String> {
    let mut why = Vec::new();
    let Some((host, user)) = host(url) else { return why };
    let own = owner(&host);
    if COUNTERS.contains(&own.as_str()) {
        return why;
    }
    if let Some(u) = user {
        why.push(format!("It begins with “{}”, which is only there to look like the site. What counts is after the @.", u.chars().take(40).collect::<String>()));
    }
    if let Some(said) = named(shown).filter(|s| owner(s) != own) {
        why.push(format!("The message says {said}, and the link goes to {own}."));
    }
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        why.push("It goes to a bare number and not a site with a name, which real companies don’t use.".into());
    }
    if host.split('.').any(|p| p.starts_with("xn--")) || !host.is_ascii() {
        why.push("Its name has letters from another alphabet, which can look just like ordinary ones.".into());
    }
    if SHORT.contains(&own.as_str()) {
        why.push("It’s a shortened link, so nothing here says where it ends up.".into());
    }
    if !known.contains(&own) && !FAKED.contains(&own.as_str()) {
        let like = known.iter().map(String::as_str).chain(FAKED).find(|k| k.rsplit_once('.').map(|k| k.0) != own.rsplit_once('.').map(|o| o.0) && crate::alike::passes_for(&own, k));
        // The name of a site someone knows, put in front of another one.
        let worn = known.iter().map(String::as_str).chain(FAKED).find(|k| host != **k && host.starts_with(&format!("{k}.")));
        if let Some(k) = like {
            why.push(format!("{own} is easily taken for {k}."));
        } else if let Some(k) = worn {
            why.push(format!("It starts with {k}, but the site is really {own}."));
        }
    }
    why
}

#[derive(Clone, Debug, Default)]
pub struct Wary {
    pub url: String,
    pub why: Vec<String>,
    /// For a shortened link: whether it's being asked about, and where it leads.
    pub asking: bool,
    pub leads: String,
}

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// The accounts some text says to pay into.
pub fn accounts(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let low = text.to_lowercase();
    for label in ["account number", "account no", "account #", "acct", "a/c", "routing", "sort code", "aba", "iban"] {
        for (i, _) in low.match_indices(label) {
            // Lowercase can be longer than what it came from, so it's read from there.
            let after: String = low[i + label.len()..].chars().take(60).collect();
            let from = after.trim_start_matches(|c: char| !c.is_ascii_digit() && !(label == "iban" && c.is_ascii_lowercase() && c != 'i' && c != 's'));
            let run: String = from.chars().take_while(|c| c.is_ascii_digit() || matches!(c, ' ' | '-') || label == "iban" && c.is_ascii_alphanumeric()).collect();
            let gap = after.chars().count() - from.chars().count();
            let n = digits(&run);
            // "Ending in 4417" names an account without giving it.
            if gap <= 24 && (6..=30).contains(&n.len()) && !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

pub fn says_moved(text: &str) -> bool {
    let low = text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    MOVED.iter().any(|m| low.contains(m))
}

impl App {
    pub fn known_sites(&self) -> Vec<String> {
        let mut out: Vec<String> = self.store.regulars().unwrap_or_default().iter().map(|(_, a)| owner(domain(a))).filter(|d| !d.is_empty()).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn sites_ok(&self) -> Vec<String> {
        self.store.setting("sites ok").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Opens a link from a message, or first says what's odd about it.
    pub fn follow(&mut self, url: &str, shown: &str, tx: &mut Tx) {
        let ok = !self.prefs.wary || host(url).is_some_and(|(h, _)| self.sites_ok().contains(&owner(&h)));
        let why = if ok { Vec::new() } else { odd(url, shown, &self.known_sites()) };
        if why.is_empty() {
            tx.open_url(url).ok();
        } else {
            self.wary = Some(Wary { url: url.into(), why, ..Wary::default() });
        }
    }

    pub fn follow_anyway(&mut self, always: bool, tx: &mut Tx) {
        let Some(w) = self.wary.take() else { return };
        if always && let Some((h, _)) = host(&w.url) {
            let mut ok = self.sites_ok();
            ok.push(owner(&h));
            self.store.set_setting("sites ok", &serde_json::to_string(&ok).unwrap_or_default()).ok();
        }
        tx.open_url(&w.url).ok();
    }

    /// Asks a link shortener where it leads. Only the shortener hears about it, and not the place itself.
    pub fn unshorten(&mut self) {
        let (Some(w), Some(handle)) = (self.wary.as_mut(), self.handle.clone()) else { return };
        if w.asking {
            return;
        }
        w.asking = true;
        let url = w.url.clone();
        std::thread::spawn(move || {
            let mut at = url.replacen("http://", "https://", 1);
            for _ in 0..4 {
                if !host(&at).is_some_and(|(h, _)| SHORT.contains(&owner(&h).as_str())) {
                    break;
                }
                match crate::tls::leads(&at) {
                    Some(next) => at = next,
                    None => break,
                }
            }
            handle.update(move |app: &mut Self, _| app.unshortened(&url, at));
        });
    }

    pub fn unshortened(&mut self, url: &str, leads: String) {
        let known = self.known_sites();
        let Some(w) = self.wary.as_mut().filter(|w| w.url == url) else { return };
        w.asking = false;
        if host(&leads).is_some_and(|(h, _)| SHORT.contains(&owner(&h).as_str())) {
            w.leads = "It wouldn’t say.".into();
            return;
        }
        let more = odd(&leads, "", &known);
        w.leads = format!("It leads to {}.", host(&leads).map_or(leads.clone(), |(h, _)| h));
        w.why.extend(more);
        w.url = leads;
    }

    /// What to know before paying what a message asks for, if where to pay isn't where it was.
    pub fn paying(&self, l: &Letter) -> Option<String> {
        let m = &l.mail;
        if m.bulk || self.is_mine(&m.account, &m.address) || self.is_me(&m.address) || self.paid_ok().contains(&m.id) {
            return None;
        }
        let own = crate::claude::own_words(&l.body);
        let who = if m.name.is_empty() { &m.address } else { &m.name };
        if says_moved(&own) {
            return Some(format!("{who} says to send money somewhere new."));
        }
        let now = accounts(&own);
        if now.is_empty() {
            return None;
        }
        let place = domain(&m.address);
        let before = self.store.paid_into(&m.address, if crate::spam::is_free(&m.address) { "" } else { place }, m.received).unwrap_or_default();
        let (at, old) = before.iter().map(|(at, b)| (*at, accounts(&crate::claude::own_words(b)))).find(|(_, a)| !a.is_empty())?;
        (!now.iter().any(|n| old.contains(n))).then(|| format!("The account here isn’t the one {who} gave you {}.", crate::ui::when(at)))
    }

    fn paid_ok(&self) -> Vec<i64> {
        self.store.setting("payments checked").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn checked_payment(&mut self, id: i64) {
        let mut all = self.paid_ok();
        all.push(id);
        self.store.set_setting("payments checked", &serde_json::to_string(&all).unwrap_or_default()).ok();
        self.pay_care.remove(&id);
    }
}

/// What's odd about a link that was pressed, over everything else.
pub fn view(app: &App, t: &Theme) -> Option<El> {
    let w = app.wary.as_ref()?;
    let short = host(&w.url).is_some_and(|(h, _)| SHORT.contains(&owner(&h).as_str()));
    let site = host(&w.url).map(|(h, _)| h).unwrap_or_default();
    let card = col().key("wary").role("alertdialog").label("Check this link").w(460.0).px(22.0).py(20.0).gap(12.0).radius(16.0).fill(t.bg).border(1.0, t.edge).shadow(12.0, 40.0, t.shadow)
        .child(row().gap(10.0).items_center().child(icon(&icons::SHIELD, 20.0).color(t.danger)).child(text("Check this link first").font(font(16.5, 700.0)).color(t.text)))
        .children(w.why.iter().map(|y| text(y.clone()).font(leaded(14.0, 450.0, 20.0)).color(t.text).wrap().w_full()))
        .children((!w.leads.is_empty()).then(|| text(w.leads.clone()).key("leads").font(leaded(14.0, 650.0, 20.0)).color(t.text).wrap().w_full()))
        .child(el().w_full().px(12.0).py(9.0).radius(8.0).fill(t.field).child(text(w.url.chars().take(300).collect::<String>()).font(leaded(12.5, 400.0, 18.0).mono()).color(t.soft).wrap_anywhere().max_lines(4).w_full()))
        .children(short.then(|| soft(t, "Letters can ask the shortener where it leads. The place it leads to doesn’t hear about it.")))
        .child(row().w_full().gap(8.0).flex_wrap().pt(4.0)
            .child(button(t, "wary-back", "Don’t Open", true).on_press(|s: &mut App| s.wary = None))
            .children(short.then(|| button(t, "wary-ask", if w.asking { "Asking…" } else { "Where Does It Go?" }, false).on_press(|s: &mut App| s.unshorten())))
            .child(button(t, "wary-open", "Open Anyway", false).on_press(|s: &mut App, tx: &mut Tx| s.follow_anyway(false, tx)))
            .children((!short).then(|| button(t, "wary-always", "Always Open", false).help(format!("Doesn’t ask again about {}", owner(&site))).on_press(|s: &mut App, tx: &mut Tx| s.follow_anyway(true, tx)))));
    Some(el().key("wary-behind").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().fill(rune::Color::srgba(0x0000_0059)).on_press(|s: &mut App| s.wary = None).child(card.on_press(|_: &mut App| {})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_links_are_told_from_ordinary_ones() {
        let known = ["northfork.com".to_string(), "shop.co.uk".into()];
        let why = |u: &str, s: &str| odd(u, s, &known);
        for (u, s) in [
            ("https://www.northfork.com/a", "northfork.com"), ("https://news.shop.co.uk/x", "www.shop.co.uk"), ("https://u1.ct.sendgrid.net/ls/click", "northfork.com"), ("https://a.test/plan.pdf", "plan.pdf"), ("https://a.test", "Read more"),
            ("https://amazon.de/x", "Amazon"), ("https://github.com/a", "https://github.com/a"),
        ] {
            assert!(why(u, s).is_empty(), "{u} {s}: {:?}", why(u, s));
        }
        for (u, s) in [
            ("https://evil.test/login", "northfork.com/login"), ("https://paypal.com@evil.test/x", "Pay"), ("https://93.184.216.34/x", "Pay"), ("https://xn--pypal-4ve.com", "Pay"), ("https://bit.ly/3x", "Pay"), ("https://paypa1.com/x", "Pay"),
            ("https://paypal.com.evil.test/x", "Pay"), ("https://n0rthfork.com", "Pay"),
        ] {
            assert_eq!(why(u, s).len(), 1, "{u} {s}: {:?}", why(u, s));
        }
    }

    #[test]
    fn accounts_to_pay_into_are_read() {
        assert_eq!(accounts("Account number: 0012 3456 789\nRouting: 122100024"), ["00123456789", "122100024"]);
        assert_eq!(accounts("IBAN: DE89 3704 0044 0532 0130 00"), ["89370400440532013000"]);
        assert!(accounts("Your account ending in 4417. Call 602-555-0142 about your account").is_empty());
        assert!(says_moved("Please note we have\nchanged our bank. Use the new one.") && !says_moved("Is the bank open today?"));
    }
}
