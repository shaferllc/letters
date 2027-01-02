//! Links people have sent, on one page. Only from mail by people, each link once, by whoever sent it first.

use std::collections::{HashMap, HashSet};

use rune::{Align, El, TextEdit, Tx, col, icon, row, text, text_input};

use crate::app::{App, Page, plural};
use crate::pages::{button, group, soft};
use crate::store::Mail;
use crate::theme::{Theme, font, icons};

/// The same link from someone in this many messages is how they sign them.
const SIGNED: usize = 3;
const SHOWN: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub url: String,
    pub site: String,
    /// What it was called, or how its address goes on.
    pub name: String,
    pub id: i64,
    pub who: String,
    pub address: String,
    pub subject: String,
    pub at: i64,
}

#[derive(Default)]
pub struct Trove {
    /// Whether the page shows links and not files.
    pub on: bool,
    pub all: Vec<Sent>,
    pub find: TextEdit,
}

fn is_noise(url: &str) -> bool {
    let low = url.to_lowercase();
    let path = low.split(['?', '#']).next().unwrap_or_default();
    let host = path.split("://").nth(1).unwrap_or_default().split('/').next().unwrap_or_default();
    // These count presses for a company and lead who knows where. People paste the real one. Meetings have the calendar.
    if path.contains("/ls/click") || path.contains("/track/") || host.contains("sendgrid.net") || host.contains("mailchi") || ["meet.google.com", "calendar.google.com", "teams.microsoft.com"].contains(&host) || host.ends_with("zoom.us") || ["click.", "links.", "link.", "email.", "trk.", "track.", "t.", "e.", "go.", "url"].iter().any(|h| host.starts_with(h)) && host.matches('.').count() > 1 {
        return true;
    }
    ["unsubscribe", "optout", "opt-out", "/preferences", "email-settings", "list-manage"].iter().any(|w| low.contains(w)) || [".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp"].iter().any(|e| path.ends_with(e))
}

/// The links in one message, each with what it was called there.
pub fn inside(body: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in body.lines().map(str::trim) {
        // What was quoted was sent by someone else, or before.
        if line.starts_with('>') || line.starts_with("On ") && line.ends_with("wrote:") || line.starts_with("-----Original") {
            break;
        }
        let mut from = 0;
        for (_, url) in crate::links::shorten(line).1 {
            let Some(i) = line[from..].find(&url).map(|i| i + from) else { continue };
            let before = line[from..i].strip_suffix('(').map(str::trim).filter(|b| !b.is_empty());
            let name: Vec<&str> = before.unwrap_or_default().split_whitespace().collect();
            out.push((url.clone(), name[name.len().saturating_sub(9)..].join(" ")));
            from = i + url.len();
        }
    }
    out
}

/// Every link in some messages, which come newest first.
pub fn gather(all: &[(Mail, String)]) -> Vec<Sent> {
    let mut times: HashMap<(String, String), usize> = HashMap::new();
    let mut found: HashMap<String, Sent> = HashMap::new();
    for (m, body) in all {
        let mut here: HashSet<String> = HashSet::new();
        for (url, name) in inside(body).into_iter().filter(|(u, _)| !is_noise(u)) {
            if !here.insert(url.clone()) {
                continue;
            }
            *times.entry((m.address.clone(), url.clone())).or_default() += 1;
            let bare = url.split_once("://").map_or(url.as_str(), |u| u.1);
            let (site, path) = bare.split_once('/').unwrap_or((bare, ""));
            let site = site.trim_start_matches("www.").to_string();
            let name = if name.is_empty() { if path.is_empty() { site.clone() } else { crate::reach::unescaped(&path.split(['?', '#']).next().unwrap_or_default().trim_matches('/').replace(['-', '_', '+'], " ")).chars().take(90).collect() } } else { name };
            // An older one takes the place of a newer, so it's whoever sent it first.
            found.insert(url.clone(), Sent { site: site.clone(), name: if name.is_empty() { site } else { name }, url, id: m.id, who: if m.name.is_empty() { m.address.clone() } else { m.name.clone() }, address: m.address.clone(), subject: m.subject.clone(), at: m.received });
        }
    }
    let mut out: Vec<Sent> = found.into_values().filter(|s| times.get(&(s.address.clone(), s.url.clone())).is_none_or(|n| *n < SIGNED)).collect();
    out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.url.cmp(&b.url)));
    out
}

impl App {
    pub fn open_links(&mut self, tx: &mut Tx) {
        self.open_files_page(tx);
        self.show_links(true);
        tx.focus("links-find", false);
    }

    pub fn show_links(&mut self, on: bool) {
        self.trove.on = on;
        if on && self.page == Page::Files {
            let all: Vec<(Mail, String)> = self.store.with_links().unwrap_or_default().into_iter().filter(|(m, _)| self.shows(self.only.as_deref(), &m.account) && !self.is_me(&m.address) && self.tab_of(m) == crate::tabs::Tab::People).collect();
            self.trove.all = gather(&all);
        }
    }

    pub fn found_links(&self) -> Vec<&Sent> {
        let words: Vec<String> = self.trove.find.text.to_lowercase().split_whitespace().map(Into::into).collect();
        self.trove.all.iter().filter(|s| {
            let all = format!("{} {} {} {} {}", s.url, s.name, s.who, s.address, s.subject).to_lowercase();
            words.iter().all(|w| all.contains(w))
        }).collect()
    }
}

/// Files or links, on top of the page.
pub fn switch(app: &App, t: &Theme) -> El {
    let one = |id: &'static str, name: &'static str, links: bool| {
        let on = app.trove.on == links;
        crate::pages::tab(t, id, name, on).on_press(move |s: &mut App| s.show_links(links))
    };
    let said = if app.trove.on { plural(app.found_links().len(), "link") } else { plural(app.found_files().len(), "file") };
    col().w_full().gap(8.0).child(crate::hero::top(app, crate::hero::Scene::Files, "Files and Links", said)).child(crate::pages::tabs(t, vec![one("show-files", "Files", false), one("show-links", "Links", true)]).mb(0.0))
}

pub fn body(app: &App, t: &Theme, hair: f32) -> El {
    let found = app.found_links();
    let find = row().w_full().h(40.0).px(13.0).gap(9.0).items_center().radius(10.0).fill(t.field)
        .child(icon(&icons::SEARCH, 17.0).color(t.soft))
        .child(text_input(&app.trove.find, font(14.5, 400.0)).key("links-find").label("Find a link")
            .placeholder("Site, name, sender or subject", t.faint).on_edit(|s: &mut App| &mut s.trove.find).single_line().color(t.text)
            .caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().grow(1.0).h_full());
    let out = col().w_full().gap(12.0).child(find).child(soft(t, plural(found.len(), "link")));
    if found.is_empty() {
        return out.child(col().w_full().items_center().pt(50.0).gap(12.0).child(crate::lively::picture(app, t, &icons::ASK)).child(text(if app.trove.all.is_empty() { "No one has sent you a link in the mail kept here" } else { "Nothing matches" }).key("no-links").font(font(14.0, 400.0)).color(t.soft)));
    }
    let lines = found.iter().take(SHOWN).enumerate().map(|(i, s)| {
        let (url, id) = (s.url.clone(), s.id);
        row().key(format!("sent-{i}")).role("button").label(format!("{} at {}, from {}", s.name, s.site, s.who)).help(s.url.clone()).focusable(true).w_full().px(14.0).py(10.0).gap(14.0).items_center().hover(t.hover).press(t.press)
            .child(crate::ui::avatar(app, &s.address, &s.who, false, 32.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(row().w_full().gap(8.0).items_center().child(text(s.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().min_w(0.0)).child(text(s.site.clone()).font(font(12.5, 500.0)).color(t.accent).truncate().min_w(0.0)))
                .child(text(format!("{} · {}", s.who, s.subject)).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .child(text(crate::ui::when(s.at)).font(font(12.5, 400.0)).color(t.soft))
            .child(button(t, &format!("sent-copy-{i}"), "Copy", false).on_press({ let u = url.clone(); move |s: &mut App, tx: &mut Tx| { tx.copy(&u); s.say("Copied the link"); } }))
            .child(button(t, &format!("sent-mail-{i}"), "Message", false).on_press(move |s: &mut App, tx: &mut Tx| s.open_task(id, tx)))
            .on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&url).ok(); })
    }).collect();
    out.child(group(t, hair, lines)).child(soft(t, "Links from people, each one once. What companies send is left out, and so is what someone signs every message with."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(id: i64, address: &str) -> Mail {
        Mail { id, thread: id, name: "Pat".into(), address: address.into(), to: String::new(), subject: "S".into(), snippet: String::new(), received: 100 - id, seen: true, bulk: false, account: "a".into(), link: String::new() }
    }

    #[test]
    fn links_are_listed_once_and_signatures_are_not() {
        let sign = "\nPat\nhttps://pat.test";
        let all = [
            (mail(1, "pat@a.test"), format!("Look at the new fence plan (https://www.plans.test/fence-idea?x=1).{sign}")),
            (mail(2, "pat@a.test"), format!("See https://b.test/a_nice-page{sign}\nOn Monday Sam wrote:\n> https://old.test/x")),
            (mail(3, "pat@a.test"), format!("https://b.test/a_nice-page and https://b.test/logo.png{sign}")),
        ];
        let s = gather(&all);
        assert_eq!(s.iter().map(|s| (s.site.as_str(), s.name.as_str(), s.id)).collect::<Vec<_>>(), [("plans.test", "Look at the new fence plan", 1), ("b.test", "a nice page", 3)]);
    }
}
