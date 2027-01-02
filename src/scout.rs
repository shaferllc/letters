//! Finding sites to follow: a search of the feeds there are, and suggestions from whoever answers questions here.
//! What's suggested is checked by opening each site, so nothing is offered that has no feed or has gone quiet.

use rune::{El, Tx, col, row, text};
use serde_json::{Value, json};

use crate::app::{App, now, plural};
use crate::pages::{button, group, soft};
use crate::rss::Listed;
use crate::theme::{Theme, font, leaded};
use crate::tls;

/// Where the search asks. It needs no account.
const SEARCH: &str = "https://cloud.feedly.com/v3/search/feeds?count=30&query=";
const MOST: usize = 24;
/// A feed with nothing new for this long isn't worth following.
const QUIET: i64 = 400 * 86_400;
/// Subjects to press, for someone who'd rather not type.
const SUBJECTS: [&str; 12] = ["Technology", "Design", "Programming", "Science", "Space", "Local news", "Cooking", "Photography", "Cars", "Genealogy", "Investing", "Comics"];

/// A site that could be followed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub url: String,
    pub name: String,
    pub site: String,
    pub about: String,
    /// How many follow it elsewhere, and how many stories it has a week, when that's known.
    pub readers: u64,
    pub weekly: f64,
    /// When its newest story came.
    pub last: i64,
}

#[derive(Default)]
pub struct Scout {
    pub hits: Vec<Hit>,
    /// What was asked, and of whom.
    pub asked: String,
    pub smart: bool,
    pub busy: bool,
    pub trouble: Option<String>,
}

/// Whether what's typed is an address, and not words to look for.
pub fn is_site(typed: &str) -> bool {
    let t = typed.trim();
    !t.contains(char::is_whitespace) && (t.contains("://") || t.trim_end_matches('.').contains('.'))
}

fn line(s: &str, most: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= most { s } else { s.chars().take(most - 1).collect::<String>().trim_end().to_string() + "…" }
}

/// What the search said, the ones still writing, the most read first.
fn read(said: &str, now: i64) -> Option<Vec<Hit>> {
    let v: Value = serde_json::from_str(said).ok()?;
    let mut out: Vec<Hit> = Vec::new();
    for r in v["results"].as_array()? {
        let Some(url) = r["feedId"].as_str().and_then(|u| u.strip_prefix("feed/")) else { continue };
        // Only a secure address is ever asked.
        let url = url.replacen("http://", "https://", 1);
        if !url.starts_with("https://") || tls::parts(&url).is_none() || out.iter().any(|h| h.url.trim_end_matches('/') == url.trim_end_matches('/')) {
            continue;
        }
        let hit = Hit {
            name: line(r["title"].as_str().unwrap_or_default(), 80), site: r["website"].as_str().unwrap_or_default().into(), about: line(r["description"].as_str().unwrap_or_default(), 160),
            readers: r["subscribers"].as_f64().unwrap_or_default() as u64, weekly: r["velocity"].as_f64().unwrap_or_default(), last: r["lastUpdated"].as_i64().unwrap_or_default() / 1000, url,
        };
        if hit.name.is_empty() || (hit.last > 0 && now - hit.last > QUIET) {
            continue;
        }
        out.push(hit);
    }
    out.truncate(MOST);
    Some(out)
}

fn search(words: &str) -> Result<Vec<Hit>, String> {
    let got = tls::get_if(&format!("{SEARCH}{}", crate::google::encode(words)), 4 << 20, "application/json", "", "").map_err(|e| crate::feeds::why(&e))?.ok_or("The search didn’t answer.")?;
    read(&String::from_utf8_lossy(&got.body), now()).ok_or_else(|| "The search didn’t answer. Try again in a moment.".into())
}

/// Opens a site that was suggested, and reads its feed if it has one that's still being written.
fn check(name: &str, site: &str, about: &str) -> Option<Hit> {
    let read = |url: &str| crate::feeds::ask(url, "", "").got.ok().flatten().filter(|(d, _)| !d.items.is_empty());
    let host = |u: &str| tls::parts(&if u.contains("://") { u.replacen("http://", "https://", 1) } else { format!("https://{u}") }).map(|(h, _)| h.trim_start_matches("www.").to_string());
    let (doc, got) = crate::feeds::find(site).ok().and_then(|f| read(&f.first()?.0)).or_else(|| {
        // The site doesn't say where its feed is, but the search may know.
        let own = host(site)?;
        read(&search(&own).ok()?.into_iter().find(|h| host(&h.site).as_ref() == Some(&own) || host(&h.url).as_ref() == Some(&own))?.url)
    })?;
    let mut times: Vec<i64> = doc.items.iter().filter_map(|i| i.at).filter(|t| *t > 0).collect();
    times.sort_unstable_by(|a, b| b.cmp(a));
    // The newest ones say how often. An old one kept at the end would throw it off.
    times.truncate(10);
    let (last, first) = (times.first().copied().unwrap_or_default(), times.last().copied().unwrap_or_default());
    if (last > 0 && now() - last > QUIET) {
        return None;
    }
    let weeks = ((last - first) as f64 / 604_800.0).max(1.0 / 7.0);
    Some(Hit { url: got.url, name: line(if doc.title.is_empty() { name } else { &doc.title }, 80), site: doc.site, about: line(about, 200), readers: 0, weekly: if last > first { (times.len() - 1) as f64 / weeks } else { 0.0 }, last })
}

/// What's asked for, with the sites someone follows already so they aren't suggested again.
fn words_for(subject: &str, follows: &[String]) -> String {
    let wants = if subject.is_empty() { "They didn’t name a subject. Go by what they follow, and suggest more they’d like.".to_string() } else { format!("They want to read about: {subject}") };
    let has = if follows.is_empty() { String::new() } else { format!("\n\nThey already follow these, so don’t suggest them:\n{}", follows.join("\n")) };
    format!("Suggest websites, blogs, podcasts or news sites with an RSS or Atom feed for someone to follow.\n{wants}\n\nSuggest up to 14. Prefer ones written by people who know the subject, still active, and with a mix of well-known and lesser-known. Leave out sites behind a hard paywall and content farms. For each give its name, its home page address, and one short plain sentence on what’s good about it. Only name sites you’re sure exist.{has}")
}

impl App {
    /// Looks for feeds by some words, or at a site when an address was typed.
    pub fn seek_feeds(&mut self, words: &str) {
        let words = line(words, 120);
        let Some(handle) = self.handle.clone().filter(|_| !self.scout.busy && !words.is_empty()) else { return };
        self.feeds.trouble = None;
        self.feeds.found.clear();
        self.scout = Scout { asked: words.clone(), busy: true, ..Scout::default() };
        std::thread::spawn(move || {
            let said = search(&words);
            handle.update(move |app, _| app.sought(said));
        });
    }

    pub fn sought(&mut self, said: Result<Vec<Hit>, String>) {
        self.scout.busy = false;
        match said {
            Ok(hits) if hits.is_empty() => self.scout.trouble = Some(format!("Nothing found for “{}”. Try other words, or fewer.", self.scout.asked)),
            Ok(hits) => self.scout.hits = hits,
            Err(why) => self.scout.trouble = Some(why),
        }
    }

    /// Asks for sites on a subject, or like the ones followed when none is named, and checks each.
    pub fn ask_for_feeds(&mut self, subject: &str) {
        let subject = line(subject, 200);
        if self.scout.busy || (subject.is_empty() && self.feeds.all.is_empty()) {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        let follows: Vec<String> = self.feeds.all.iter().take(60).map(|f| format!("{} ({})", f.name, tls::parts(if f.site.is_empty() { &f.url } else { &f.site }).map(|(h, _)| h).unwrap_or_default())).collect();
        self.feeds.trouble = None;
        self.feeds.found.clear();
        self.scout = Scout { asked: subject.clone(), smart: true, busy: true, ..Scout::default() };
        let shape = json!({"type": "object", "additionalProperties": false, "required": ["sites"], "properties": {"sites": {"type": "array", "maxItems": 14, "items":
            {"type": "object", "additionalProperties": false, "required": ["name", "site", "why"], "properties": {"name": {"type": "string"}, "site": {"type": "string"}, "why": {"type": "string"}}}}}});
        let about = if subject.is_empty() { "more like what you follow".to_string() } else { subject.clone() };
        self.have_ai("Looked for sites to follow", &about, words_for(&subject, &follows), shape, move |s, said| {
            let sites: Vec<(String, String, String)> = match said {
                Ok(v) => v["sites"].as_array().into_iter().flatten().filter_map(|x| Some((x["name"].as_str()?.to_string(), x["site"].as_str()?.to_string(), x["why"].as_str().unwrap_or_default().to_string()))).filter(|(_, site, _)| is_site(site)).take(14).collect(),
                Err(why) => return s.sought(Err(why)),
            };
            std::thread::spawn(move || {
                // All at once, since each may take a while to answer.
                let all: Vec<_> = sites.into_iter().map(|(n, site, why)| std::thread::spawn(move || check(&n, &site, &why))).collect();
                let mut hits: Vec<Hit> = Vec::new();
                for h in all.into_iter().filter_map(|t| t.join().ok().flatten()) {
                    if hits.iter().all(|x| x.url != h.url) {
                        hits.push(h);
                    }
                }
                handle.update(move |s, _| s.sought(Ok(hits)));
            });
        });
    }
}

/// How often something has stories, in words.
fn often(h: &Hit) -> String {
    match h.weekly {
        w if w <= 0.0 => String::new(),
        w if w >= 10.0 => format!("about {} a day", ((w / 7.0).round() as i64).max(1)),
        w if w >= 1.5 => format!("about {} a week", w.round() as i64),
        w if w >= 0.8 => "about once a week".into(),
        w if w >= 0.2 => "a few a month".into(),
        _ => "now and then".into(),
    }
}

/// The subjects to press, and what was found.
pub fn finds(app: &App, t: &Theme, hair: f32) -> El {
    let s = &app.scout;
    let mut body = col().w_full().gap(10.0);
    if s.hits.is_empty() && !s.busy {
        body = body.child(text("Or pick a subject").font(font(13.0, 600.0)).color(t.soft).mt(4.0)).child(row().w_full().gap(8.0).flex_wrap().children(SUBJECTS.iter().map(|w| button(t, &format!("subject-{w}"), w, false).on_press(move |s: &mut App| {
            s.feeds.typed = rune::TextEdit::new(*w);
            s.seek_feeds(w);
        }))));
    }
    if s.busy {
        body = body.child(soft(t, if s.smart { "Thinking of sites, then opening each to see that it has a feed. That takes up to a minute." } else { "Looking…" }));
    }
    if let Some(why) = &s.trouble {
        body = body.child(text(why.clone()).role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full());
    }
    if s.hits.is_empty() {
        return body;
    }
    let title = match (s.asked.is_empty(), s.smart) { (true, _) => "More like what you follow".to_string(), (_, true) => format!("Suggested for “{}”", s.asked), _ => format!("{} for “{}”", plural(s.hits.len(), "site"), s.asked) };
    body.child(row().w_full().items_center().mt(4.0).child(text(title).role("heading").font(font(14.0, 700.0)).color(t.text).grow(1.0))
            .child(button(t, "finds-clear", "Clear", false).h(26.0).on_press(|s: &mut App| s.scout = Scout::default())))
        .child(group(t, hair, s.hits.iter().enumerate().map(|(i, h)| {
            let has = app.feeds.all.iter().any(|f| f.url.trim_end_matches('/') == h.url.trim_end_matches('/'));
            let host = tls::parts(if h.site.is_empty() { &h.url } else { &h.site }).map(|(h, _)| h).unwrap_or_default();
            let readers = match h.readers { 0 => String::new(), n if n < 1000 => plural(n as usize, "reader"), n if n < 1_000_000 => format!("{}k readers", n / 1000), n => format!("{:.1}M readers", n as f64 / 1e6) };
            let facts = [host.trim_start_matches("www.").to_string(), readers, often(h)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let (l, page) = (Listed { url: h.url.clone(), title: h.name.clone(), folder: String::new() }, crate::book::web_page(&h.site));
            row().key(format!("find-{i}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
                .child(crate::ui::avatar(app, &format!("feed@{host}"), &h.name, true, 32.0))
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(h.name.clone()).font(font(13.5, 650.0)).color(t.text).truncate().w_full())
                    .children((!h.about.is_empty()).then(|| text(h.about.clone()).font(leaded(12.5, 400.0, 18.0)).color(t.text).wrap().w_full()))
                    .child(text(facts).font(font(12.0, 400.0)).color(t.soft).truncate().w_full()))
                .children(page.map(|p| button(t, &format!("find-see-{i}"), "See It", false).label(format!("Open {} on the web", h.name)).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&p).ok(); })))
                .child(if has { text("Following").font(font(12.5, 600.0)).color(t.soft) } else { button(t, &format!("find-follow-{i}"), "Follow", true).label(format!("Follow {}", h.name)).on_press(move |s: &mut App| {
                    let typed = s.feeds.typed.clone();
                    s.follow_feeds(std::slice::from_ref(&l));
                    // What was looked for stays, to follow another.
                    s.feeds.typed = typed;
                }) })
        }).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_feeds_worth_following_are_offered() {
        let now = 1_798_000_000;
        let said = json!({"results": [
            {"feedId": "feed/http://good.test/feed/", "title": "Good  one", "website": "https://good.test", "subscribers": 3453, "description": "About things", "velocity": 2.1, "lastUpdated": (now - 86_400) * 1000},
            {"feedId": "feed/https://good.test/feed", "title": "The same one", "lastUpdated": now * 1000},
            {"feedId": "feed/http://old.test/rss", "title": "Gone quiet", "lastUpdated": (now - QUIET - 1) * 1000},
            {"feedId": "feed/ftp://odd.test/", "title": "Odd"}, {"title": "No address"}, {"feedId": "feed/https://blank.test/"}]}).to_string();
        let all = read(&said, now).unwrap();
        assert_eq!(all.iter().map(|h| (h.url.as_str(), h.name.as_str())).collect::<Vec<_>>(), [("https://good.test/feed/", "Good one")]);
        assert_eq!((often(&all[0]).as_str(), all[0].readers), ("about 2 a week", 3453));
        assert!(read("<html>busy</html>", now).is_none());
    }

    #[test]
    fn words_are_looked_for_and_addresses_opened() {
        assert!(is_site("example.com") && is_site("https://x.test/feed") && is_site(" kottke.org "));
        assert!(!is_site("space") && !is_site("St. Louis news") && !is_site("cooking.") && !is_site(""));
    }

    #[test]
    fn nothing_but_the_subject_and_the_sites_is_sent() {
        let w = words_for("tide pools", &["Kottke (kottke.org)".into()]);
        assert!(w.contains("tide pools") && w.contains("kottke.org") && !w.contains('@'));
        assert!(words_for("", &["A (a.test)".into()]).contains("didn’t name a subject"));
    }

    /// Asks the real thing, so it's run by hand.
    #[test]
    #[ignore]
    fn the_search_answers() {
        let all = search("astronomy").unwrap();
        for h in all.iter().take(6) {
            println!("{} | {} | {} | {}", h.name, h.url, h.readers, often(h));
        }
        assert!(all.len() > 5);
        for site in ["kottke.org", "https://www.quantamagazine.org", "https://arstechnica.com/", "xkcd.com", "nothing-is-here.invalid"] {
            println!("{site}: {:?}", check(site, site, "why").map(|h| (h.name.clone(), h.url.clone(), often(&h))));
        }
    }
}
