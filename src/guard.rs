//! Privacy: what was stopped from telling on you, and an address of your own for each company, so it
//! shows who passed yours on.

use std::collections::HashMap;

use rune::{Align, El, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::Kit;
use serde::{Deserialize, Serialize};

use crate::app::{App, Page, now, plural};
use crate::home::wide;
use crate::pages::{button, group, soft, words};
use crate::provider::domain;
use crate::store::{Change, Mail};
use crate::theme::{Theme, font, icons};
use crate::wary::owner;

/// How many messages to look through at once, so nothing waits on it.
const STEP: usize = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Trackers,
    Addresses,
    Breaches,
}

/// An address made for one company.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    pub address: String,
    pub account: String,
    pub company: String,
    pub at: i64,
    /// Whether mail to it goes to junk.
    pub off: bool,
}

/// An address and who has written to it, the first of them first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Used {
    pub made: Made,
    pub by: Vec<(String, usize)>,
}

impl Used {
    /// The ones it wasn't given to.
    pub fn leaks(&self) -> Vec<&(String, usize)> {
        let name: String = slug(&self.made.company);
        let theirs = |site: &str| name.chars().count() > 2 && slug(site.split('.').next().unwrap_or_default()).contains(&name) || name.contains(&slug(site.split('.').next().unwrap_or("?")));
        // Without a site that fits the name, whoever wrote first is taken for the one it was given to.
        let first = self.by.iter().find(|(s, _)| theirs(s)).or(self.by.first()).map(|(s, _)| s.clone());
        self.by.iter().filter(|(s, _)| Some(s) != first.as_ref() && !theirs(s)).collect()
    }
}

#[derive(Default)]
pub struct Guard {
    pub tab: Tab,
    pub trackers: Vec<(String, String, usize, usize)>,
    pub used: Vec<Used>,
    pub made: Vec<Made>,
    pub company: TextEdit,
    pub account: Option<String>,
    pub counting: bool,
}

fn slug(s: &str) -> String {
    s.to_lowercase().chars().filter(char::is_ascii_alphanumeric).take(16).collect()
}

fn chance() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0_u8; 3];
    ring::rand::SystemRandom::new().fill(&mut b).ok();
    b.iter().map(|b| char::from(b"abcdefghjkmnpqrstuvwxyz23456789"[*b as usize % 31])).collect()
}

/// An address that comes to the same mailbox, with a name in it.
pub fn address(account: &str, company: &str, end: &str) -> Option<String> {
    let (name, place) = account.split_once('@')?;
    let name = name.split('+').next()?;
    let company = slug(company);
    (!company.is_empty()).then(|| format!("{name}+{company}-{end}@{place}"))
}

/// The address with a name in it that a message came to, out of all it was sent to.
fn tagged(m: &crate::message::Extra, own: &[String]) -> Option<String> {
    m.to.iter().chain(&m.cc).map(|a| a.trim().to_lowercase()).find(|a| a.split_once('@').and_then(|(n, p)| Some((n.split_once('+')?.0, p))).is_some_and(|(n, p)| own.iter().any(|o| *o == format!("{n}@{p}"))))
}

impl App {
    pub fn read_made(&mut self) {
        self.guard.made = self.store.setting("company addresses").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    }

    fn keep_made(&self) {
        self.store.set_setting("company addresses", &serde_json::to_string(&self.guard.made).unwrap_or_default()).ok();
    }

    pub fn open_guard(&mut self, tab: Tab, tx: &mut Tx) {
        self.turn_to(Page::Guard, tx);
        self.stop_pointing();
        self.guard.tab = tab;
        self.read_guard();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    pub fn read_guard(&mut self) {
        match self.guard.tab {
            Tab::Trackers => {
                self.guard.trackers = self.store.trackers().unwrap_or_default();
                if !self.guard.counting {
                    self.count_more();
                }
            }
            Tab::Addresses => self.guard.used = self.addresses_used(),
            Tab::Breaches => self.read_breaches(),
        }
    }

    /// Counts the trackers in mail that hasn't been looked through, a little at a time.
    pub fn count_more(&mut self) {
        let left = self.store.count_trackers(STEP).unwrap_or(false);
        self.guard.counting = left && self.handle.is_some() && self.page == Page::Guard;
        if self.page == Page::Guard {
            self.guard.trackers = self.store.trackers().unwrap_or_default();
        }
        if self.guard.counting && let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(40));
                handle.update(|app: &mut Self, _| app.count_more());
            });
        }
    }

    fn own_addresses(&self) -> Vec<String> {
        self.in_sight().flat_map(|a| [a.email.clone(), a.login.clone()].into_iter().chain(self.aliases(&a.email))).map(|a| a.to_lowercase()).collect()
    }

    /// Every address with a name in it that's been made here or that mail has come to.
    fn addresses_used(&self) -> Vec<Used> {
        let own = self.own_addresses();
        let mut all: Vec<Used> = self.guard.made.iter().filter(|m| !self.is_shut(&m.account)).map(|m| Used { made: m.clone(), by: Vec::new() }).collect();
        let mut mail: Vec<(Mail, crate::message::Extra)> = own.iter().filter_map(|o| o.split_once('@')).flat_map(|(n, _)| self.store.sent_to_named(n).unwrap_or_default()).collect();
        // Oldest first, since the first to write is who it was given to.
        mail.sort_by_key(|(m, _)| (m.received, m.id));
        mail.dedup_by_key(|(m, _)| m.id);
        for (m, extra) in mail.iter().filter(|(m, _)| !self.is_me(&m.address)) {
            let Some(a) = tagged(extra, &own) else { continue };
            let i = all.iter().position(|u| u.made.address == a).unwrap_or_else(|| {
                let company = a.split_once('+').and_then(|(_, r)| r.split('@').next()).unwrap_or_default().to_string();
                all.push(Used { made: Made { address: a, account: m.account.clone(), company, at: m.received, off: false }, by: Vec::new() });
                all.len() - 1
            });
            let site = owner(domain(&m.address));
            match all[i].by.iter_mut().find(|(s, _)| *s == site) {
                Some((_, n)) => *n += 1,
                None => all[i].by.push((site, 1)),
            }
        }
        all.sort_by_key(|u| (u.leaks().is_empty(), std::cmp::Reverse(u.made.at)));
        all
    }

    pub fn make_address(&mut self, tx: &mut Tx) {
        let company = self.guard.company.text.trim().to_string();
        let account = self.guard.account.clone().filter(|a| self.in_sight().any(|x| x.email == *a)).or_else(|| self.in_sight().next().map(|a| a.email.clone()));
        let Some((account, made)) = account.and_then(|a| address(&a, &company, &chance()).map(|m| (a, m))) else { return self.say("Type who it’s for, such as REI") };
        self.guard.made.push(Made { address: made.clone(), account, company, at: now(), off: false });
        self.keep_made();
        self.guard.company = TextEdit::new("");
        self.read_guard();
        tx.copy(&made);
        self.say(&format!("Copied {made}"));
    }

    /// Turns an address off, so mail to it goes to junk, or back on.
    pub fn turn_address(&mut self, m: &Made) {
        let off = !m.off;
        match self.guard.made.iter_mut().find(|x| x.address == m.address) {
            Some(x) => x.off = off,
            None => self.guard.made.push(Made { off, ..m.clone() }),
        }
        self.keep_made();
        if off {
            let ids: Vec<i64> = self.mail.iter().map(|m| m.id).collect();
            self.junk_the_turned_off(&ids);
        }
        self.read_guard();
        self.say(&if off { format!("{} is off. Its mail goes to Junk", m.address) } else { format!("{} is on again", m.address) });
    }

    /// Junks what came to an address that's been turned off.
    pub fn junk_the_turned_off(&mut self, ids: &[i64]) {
        let off: Vec<&str> = self.guard.made.iter().filter(|m| m.off).map(|m| m.address.as_str()).collect();
        if off.is_empty() {
            return;
        }
        let hit: Vec<i64> = ids.iter().copied().filter(|id| {
            let e = self.store.extra(*id);
            e.to.iter().chain(&e.cc).any(|a| off.contains(&a.trim().to_lowercase().as_str()))
        }).collect();
        if !hit.is_empty() {
            self.put(hit, Change::Junk, "A turned-off address");
            self.refresh();
        }
    }

    pub fn drop_address(&mut self, address: &str) {
        self.guard.made.retain(|m| m.address != address);
        self.keep_made();
        self.read_guard();
    }
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let g = &app.guard;
    let tabs = crate::pages::tabs(vec![
        crate::pages::tab(t, "guard-trackers", "Trackers", g.tab == Tab::Trackers).on_press(|s: &mut App, tx: &mut Tx| s.open_guard(Tab::Trackers, tx)),
        crate::pages::tab(t, "guard-addresses", "Company Addresses", g.tab == Tab::Addresses).on_press(|s: &mut App, tx: &mut Tx| s.open_guard(Tab::Addresses, tx)),
        crate::pages::tab(t, "guard-breaches", "Breaches", g.tab == Tab::Breaches).on_press(|s: &mut App, tx: &mut Tx| s.open_guard(Tab::Breaches, tx)),
    ]);
    let mut body = col().w_full().gap(8.0).child(text("Privacy").font(font(13.0, 600.0)).color(t.soft));
    if g.tab == Tab::Breaches {
        return wide(t, kit, "page", crate::breach::view(app, t, hair, body, tabs), 760.0);
    }
    if g.tab == Tab::Trackers {
        let all: usize = g.trackers.iter().map(|x| x.2).sum();
        body = body.child(words(t, if all == 0 { "No trackers found".into() } else { format!("{} stopped", plural(all, "tracker")) }, 21.0, 700.0)).child(tabs);
        let most = g.trackers.first().map_or(1, |x| x.2).max(1) as f32;
        let lines: Vec<El> = g.trackers.iter().take(60).enumerate().map(|(i, (address, name, n, mail))| {
            let who = address.clone();
            row().key(format!("tracker-{i}")).role("button").label(format!("{name}: {} in {}", plural(*n, "tracker"), plural(*mail, "message"))).focusable(true).w_full().px(14.0).py(10.0).gap(12.0).items_center().hover(t.hover)
                .child(crate::ui::avatar(app, address, name, true, 30.0))
                .child(col().grow(1.0).min_w(0.0).gap(5.0)
                    .child(row().w_full().gap(8.0).child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0)).child(text(format!("{n} in {}", plural(*mail, "message"))).font(font(12.5, 500.0)).color(t.soft)))
                    .child(el().h(4.0).w((*n as f32 / most * 300.0).max(4.0)).radius(2.0).fill(t.accent)))
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_person(&who, tx))
        }).collect();
        if !lines.is_empty() {
            body = body.child(group(t, hair, lines));
        }
        body = body.child(soft(t, if g.counting { "Still looking through your mail…" } else { "A tracker is a picture too small to see. Loading it tells the sender when you opened a message, and roughly where. Letters takes them out whether or not you load pictures." }));
        return wide(t, kit, "page", body, 760.0);
    }
    let leaked = g.used.iter().filter(|u| !u.leaks().is_empty()).count();
    body = body.child(words(t, if leaked > 0 { format!("{} passed on", plural(leaked, "address")) } else { "An address for each company".into() }, 21.0, 700.0)).child(tabs);
    let account = g.account.clone().filter(|a| app.in_sight().any(|x| x.email == *a)).or_else(|| app.in_sight().next().map(|a| a.email.clone())).unwrap_or_default();
    body = body.child(row().w_full().gap(8.0).items_center()
        .child(row().grow(1.0).h(36.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&g.company, font(14.0, 400.0)).key("company").label("Who it’s for").placeholder("Who it’s for, such as REI", t.faint)
            .on_edit(|s: &mut App| &mut s.guard.company).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, tx: &mut Tx| s.make_address(tx))))
        .child(button(t, "company-make", "Make and Copy", true).on_press(|s: &mut App, tx: &mut Tx| s.make_address(tx))));
    if app.in_sight().count() > 1 {
        body = body.child(row().w_full().gap(6.0).flex_wrap().children(app.in_sight().enumerate().map(|(i, a)| {
            let e = a.email.clone();
            button(t, &format!("company-from-{i}"), &a.email, a.email == account).h(26.0).on_press(move |s: &mut App| s.guard.account = Some(e.clone()))
        })));
    }
    let lines: Vec<El> = g.used.iter().enumerate().map(|(i, u)| {
        let leaks = u.leaks();
        let (copy, turn, drop) = (u.made.address.clone(), u.made.clone(), u.made.address.clone());
        let by = match u.by.as_slice() { [] => "Nothing has come to it yet".to_string(), some => format!("Written to by {}", some.iter().take(4).map(|(s, _)| s.as_str()).collect::<Vec<_>>().join(", ")) };
        let bad = (!leaks.is_empty()).then(|| format!("Passed on to {}", leaks.iter().take(3).map(|(s, n)| format!("{s} ({})", plural(*n, "message"))).collect::<Vec<_>>().join(", ")));
        row().key(format!("company-{i}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
            .child(icon(if bad.is_some() { &icons::SHIELD } else { &icons::TAG }, 18.0).color(if bad.is_some() { t.danger } else { t.soft }))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(if u.made.off { format!("{}, off", u.made.company) } else { u.made.company.clone() }).font(font(13.5, 600.0)).color(if u.made.off { t.soft } else { t.text }).truncate().w_full())
                .child(text(u.made.address.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())
                .child(text(bad.clone().unwrap_or(by)).font(font(12.5, if bad.is_some() { 600.0 } else { 400.0 })).color(if bad.is_some() { t.danger } else { t.soft }).wrap().w_full()))
            .child(button(t, &format!("company-copy-{i}"), "Copy", false).on_press(move |s: &mut App, tx: &mut Tx| { tx.copy(&copy); s.say("Copied"); }))
            .child(button(t, &format!("company-turn-{i}"), if u.made.off { "Turn On" } else { "Turn Off" }, bad.is_some() && !u.made.off).on_press(move |s: &mut App| s.turn_address(&turn)))
            .children(u.by.is_empty().then(|| button(t, &format!("company-drop-{i}"), "Remove", false).on_press(move |s: &mut App| s.drop_address(&drop))))
    }).collect();
    if !lines.is_empty() {
        body = body.child(group(t, hair, lines));
    }
    body = body.child(soft(t, "Mail to these comes to your own inbox. Give each company its own, and if someone else writes to it, you know who passed it on. Turn Off sends its mail to Junk. Gmail, iCloud, Proton and Fastmail deliver addresses with a plus in them. A few websites won’t take the plus."));
    wide(t, kit, "page", body, 760.0)
}

/// How many trackers each sender's mail had, from one line for each message.
pub fn per_sender(all: Vec<(String, String, usize)>) -> Vec<(String, String, usize, usize)> {
    let mut by: HashMap<String, (String, usize, usize)> = HashMap::new();
    for (address, name, n) in all {
        let e = by.entry(address).or_insert((name, 0, 0));
        e.1 += n;
        e.2 += 1;
    }
    let mut out: Vec<_> = by.into_iter().map(|(a, (name, n, mail))| (if name.is_empty() { (a.clone(), a) } else { (a, name) }, n, mail)).map(|((a, name), n, mail)| (a, name, n, mail)).collect();
    out.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_shows_who_passed_it_on() {
        assert_eq!(address("tom+x@example.test", "R.E.I. Co-op", "abc").unwrap(), "tom+reicoop-abc@example.test");
        assert_eq!(address("tom@example.test", "!!", "abc"), None);
        let used = |company: &str, by: &[&str]| Used { made: Made { company: company.into(), ..Made::default() }, by: by.iter().map(|b| ((*b).into(), 1)).collect() };
        assert!(used("REI", &["rei.com"]).leaks().is_empty());
        assert_eq!(used("REI", &["spam.biz", "rei.com"]).leaks()[0].0, "spam.biz", "by its name, whoever wrote first");
        assert_eq!(used("the boat show", &["tickets.test", "loans.test"]).leaks()[0].0, "loans.test");
        assert!(used("REI", &[]).leaks().is_empty());
    }
}
