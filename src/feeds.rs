//! Feeds: new stories from the sites someone follows, read here like mail. Each site is asked directly, about
//! once an hour, and only for what's new. No service sits in between, so there's no account and no one keeps a list.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use rune::{El, FileDialogOptions, GrowthSpec, PointerPress, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};
use rusqlite::{OptionalExtension, Result as Sql, params};

use crate::app::{App, Page, now, plural};
use crate::pages::{button, group, soft, words};
use crate::rss::{self, Listed};
use crate::store::Store;
use crate::theme::{Theme, font, icons, leaded};
use crate::tls;

/// How often a site is asked, in seconds.
const EVERY: i64 = 3300;
const DAY: i64 = 86_400;
/// Read stories go after this long, once the site no longer lists them.
const KEEP: i64 = 90 * DAY;
/// How many stories are listed at once.
const MOST: i64 = 500;
const BIG: usize = 12 << 20;
const ACCEPT: &str = "application/rss+xml,application/atom+xml,application/feed+json,application/xml;q=0.9,text/xml;q=0.9,text/html;q=0.8,*/*;q=0.5";
/// The width of the list, as the inbox has.
const LIST_W: f32 = 372.0;
const LIST: &str = "stories";

/// Places to begin, for someone who follows nothing yet.
pub const BEGIN: [(&str, &str); 6] = [
    ("Daring Fireball", "https://daringfireball.net/feeds/main"), ("Ars Technica", "https://feeds.arstechnica.com/arstechnica/index"),
    ("Hacker News", "https://news.ycombinator.com/rss"), ("Laravel News", "https://feed.laravel-news.com/"),
    ("Rust Blog", "https://blog.rust-lang.org/feed.xml"), ("Kottke", "https://feeds.kottke.org/main"),
];

/// Pages of stories are drawn like messages, under numbers no message has.
const PAGES: i64 = i64::MIN;

pub fn page_id(story: i64) -> i64 {
    PAGES + story
}

pub fn is_story(id: i64) -> bool {
    id < PAGES + (1 << 48)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feed {
    pub id: i64,
    pub url: String,
    pub name: String,
    pub site: String,
    pub folder: String,
    pub etag: String,
    pub changed: String,
    pub checked: i64,
    pub trouble: String,
    pub new: usize,
}

impl Feed {
    /// What its picture is kept under, as an address so it's found the way a sender's is.
    fn face(&self) -> String {
        let at = if self.site.is_empty() { &self.url } else { &self.site };
        format!("feed@{}", tls::parts(at).map(|(h, _)| h).unwrap_or_default())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Story {
    pub id: i64,
    pub feed: i64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub about: String,
    pub at: i64,
    pub read: bool,
    pub saved: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    New,
    All,
    Saved,
}

/// A line in the list.
enum Line {
    Day(String),
    Story(usize),
}

#[derive(Default)]
pub struct Feeds {
    pub all: Vec<Feed>,
    pub stories: Vec<Story>,
    lines: Vec<Line>,
    pub tab: Tab,
    /// Only one site's, or one folder's.
    pub only: Option<i64>,
    pub folder: Option<String>,
    pub open: Option<i64>,
    /// The open story's page.
    pub html: String,
    /// Whether the sites are shown, to add and drop them.
    pub sites: bool,
    pub typed: TextEdit,
    /// A word to skip, as it's typed.
    pub mute: TextEdit,
    pub finding: bool,
    pub trouble: Option<String>,
    /// Several feeds at one site, to choose from.
    pub found: Vec<(String, String)>,
    /// How many sites are still being asked.
    pub asking: usize,
    pub new: usize,
    /// The story whose whole page is being fetched.
    pub getting: Option<i64>,
}

/// What came of asking a site.
pub struct Answer {
    pub url: String,
    pub got: Result<Option<(rss::Doc, tls::Got)>, String>,
}

/// Why a site couldn't be read, in words for a person.
pub fn why(e: &std::io::Error) -> String {
    let s = e.to_string();
    if s.contains("lookup") { "There’s no site at that address, or you’re offline.".into() } else if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut { "It took too long to answer.".into() } else { s }
}

pub fn ask(url: &str, etag: &str, changed: &str) -> Answer {
    let got = tls::get_if(url, BIG, ACCEPT, etag, changed).map_err(|e| why(&e)).and_then(|g| match g {
        None => Ok(None),
        Some(g) => rss::read(&rss::decoded(&g.body), &g.url).map(|d| Some((d, tls::Got { body: Vec::new(), ..g }))).ok_or_else(|| "What’s there isn’t a feed.".to_string()),
    });
    Answer { url: url.into(), got }
}

/// Finds the feeds at an address someone typed: the address itself, the ones its page names, or the usual places.
pub fn find(typed: &str) -> Result<Vec<(String, String)>, String> {
    let typed = typed.trim().trim_start_matches("feed:").trim_start_matches("//");
    let url = match typed.split_once("://") {
        Some((_, rest)) => format!("https://{rest}"),
        None => format!("https://{typed}"),
    };
    if !url[8..].contains('.') || url.contains(char::is_whitespace) || tls::parts(&url).is_none() {
        return Err("Type a site’s address, like example.com".into());
    }
    let got = tls::get_if(&url, BIG, ACCEPT, "", "").map_err(|e| why(&e))?.ok_or("Couldn’t open that.")?;
    let page = rss::decoded(&got.body);
    if let Some(d) = rss::read(&page, &got.url) {
        return Ok(vec![(got.url, d.title)]);
    }
    let named = rss::named_in(&page, &got.url);
    // Some name only the feed of their comments, with the stories at one of the usual places.
    if named.iter().any(|(u, n)| !u.contains("comment") && !n.to_lowercase().contains("comment")) {
        return Ok(named);
    }
    for guess in ["/feed", "/rss", "/feed.xml", "/atom.xml", "/rss.xml", "/index.xml"] {
        if let Some(u) = tls::join(&got.url, guess) && let Ok(Some(g)) = tls::get_if(&u, BIG, ACCEPT, "", "") && let Some(d) = rss::read(&rss::decoded(&g.body), &g.url) {
            return Ok(vec![(g.url, d.title)]);
        }
    }
    if !named.is_empty() {
        return Ok(named);
    }
    Err("That site doesn’t say where its feed is. If it has one, paste the feed’s own address".into())
}

impl Store {
    pub fn feeds(&self) -> Sql<Vec<Feed>> {
        self.db.prepare("SELECT id, url, name, site, folder, etag, changed, checked, trouble, (SELECT count(*) FROM story WHERE feed = feed.id AND NOT read) FROM feed ORDER BY name COLLATE NOCASE")?.query_map([], |r| {
            Ok(Feed { id: r.get(0)?, url: r.get(1)?, name: r.get(2)?, site: r.get(3)?, folder: r.get(4)?, etag: r.get(5)?, changed: r.get(6)?, checked: r.get(7)?, trouble: r.get(8)?, new: r.get::<_, i64>(9)? as usize })
        })?.collect()
    }

    /// Follows a feed. One that's followed already stays as it is.
    pub fn follow_feed(&self, l: &Listed) -> Sql<bool> {
        Ok(self.db.execute("INSERT OR IGNORE INTO feed (url, name, site, folder, etag, changed, checked, trouble) VALUES (?, ?, '', ?, '', '', 0, '')", params![l.url, l.title, l.folder])? > 0)
    }

    pub fn drop_feed(&self, id: i64) -> Sql<()> {
        self.db.execute("DELETE FROM story WHERE feed = ?", [id])?;
        self.db.execute("DELETE FROM feed WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn stories(&self, tab: Tab, only: Option<i64>, folder: Option<&str>) -> Sql<Vec<Story>> {
        let which = match tab { Tab::New => "NOT read", Tab::All => "1", Tab::Saved => "saved" };
        self.db.prepare(&format!("SELECT id, feed, title, author, url, about, at, read, saved FROM story WHERE {which} AND (?1 IS NULL OR feed = ?1) AND (?2 IS NULL OR feed IN (SELECT id FROM feed WHERE folder = ?2)) ORDER BY at DESC, id DESC LIMIT ?3"))?.query_map(params![only, folder, MOST], |r| {
            Ok(Story { id: r.get(0)?, feed: r.get(1)?, title: r.get(2)?, author: r.get(3)?, url: r.get(4)?, about: r.get(5)?, at: r.get(6)?, read: r.get(7)?, saved: r.get(8)? })
        })?.collect()
    }

    pub fn story_page(&self, id: i64) -> String {
        self.db.query_row("SELECT html FROM story WHERE id = ?", [id], |r| r.get(0)).optional().ok().flatten().unwrap_or_default()
    }

    pub fn set_story(&self, id: i64, what: &str, on: bool) -> Sql<()> {
        let column = if what == "saved" { "saved" } else { "read" };
        self.db.execute(&format!("UPDATE story SET {column} = ? WHERE id = ?"), params![on, id])?;
        Ok(())
    }

    fn set_story_page(&self, id: i64, html: &str) -> Sql<()> {
        self.db.execute("UPDATE story SET html = ?, whole = 1 WHERE id = ?", params![html, id])?;
        Ok(())
    }

    /// Takes in what a feed has now. Returns how many stories are new.
    pub fn take_feed(&self, url: &str, doc: &rss::Doc, got: &tls::Got, now: i64) -> Sql<usize> {
        let Some((id, name)) = self.db.query_row("SELECT id, name FROM feed WHERE url = ?", [url], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).optional()? else { return Ok(0) };
        let first = self.db.query_row("SELECT 1 FROM story WHERE feed = ? LIMIT 1", [id], |_| Ok(())).optional()?.is_none();
        self.db.execute("UPDATE feed SET name = ?, site = ?, etag = ?, changed = ?, checked = ?, trouble = '' WHERE id = ?", params![if name.is_empty() { &doc.title } else { &name }, doc.site, got.etag, got.changed, now, id])?;
        let mut new = 0;
        for i in doc.items.iter().take(500) {
            // One without a date came when it was first seen, and none is from the future.
            let at = i.at.unwrap_or(now).min(now);
            // Following a site doesn't mean its whole past has to be read.
            let old = now - at > 14 * DAY && (first || now - at > KEEP);
            let about = crate::message::snippet(&crate::message::from_html(&i.html));
            let html: String = if i.html.len() > 600_000 { i.html.chars().take(500_000).collect() } else { i.html.clone() };
            let added = self.db.prepare_cached("INSERT OR IGNORE INTO story (feed, key, title, author, url, about, html, at, read, saved, whole) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0)")?.execute(params![id, i.key, i.title, i.author, i.url, about, html, at, old])?;
            if added > 0 {
                new += usize::from(!old);
            } else {
                // It may have been put right since. It isn't new again for that.
                self.db.prepare_cached("UPDATE story SET title = ?, about = ?, html = CASE WHEN whole THEN html ELSE ? END, url = ? WHERE feed = ? AND key = ?")?.execute(params![i.title, about, html, i.url, id, i.key])?;
            }
        }
        let still: std::collections::HashSet<&str> = doc.items.iter().map(|i| i.key.as_str()).collect();
        let old: Vec<(i64, String)> = self.db.prepare_cached("SELECT id, key FROM story WHERE feed = ? AND read AND NOT saved AND at < ?")?.query_map(params![id, now - KEEP], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Sql<_>>()?;
        for (s, _) in old.iter().filter(|(_, k)| !still.contains(k.as_str())) {
            self.db.prepare_cached("DELETE FROM story WHERE id = ?")?.execute([s])?;
        }
        Ok(new)
    }

    fn feed_asked(&self, url: &str, now: i64, trouble: &str) -> Sql<()> {
        self.db.execute("UPDATE feed SET checked = ?, trouble = ? WHERE url = ?", params![now, trouble, url])?;
        Ok(())
    }

    fn read_stories(&self, ids: &[i64]) -> Sql<()> {
        ids.iter().try_for_each(|i| self.set_story(*i, "read", true))
    }
}

/// A story's page, set for reading.
pub fn set(html: &str, size: i64, face: &str) -> String {
    let face = match face {
        "" | "serif" => "ui-serif,'New York',Georgia,serif",
        "charter" => "Charter,Georgia,serif",
        "mono" => "ui-monospace,Menlo,monospace",
        _ => "-apple-system,sans-serif",
    };
    let mut html = html.to_string();
    // A film can't play here, so it's a link to where it can.
    while let Some(i) = html.find("<iframe") {
        let end = html[i..].find("</iframe>").map(|e| i + e + 9).or_else(|| html[i..].find('>').map(|e| i + e + 1)).unwrap_or(html.len());
        let said = html[i..end].to_string();
        let film = said.split("/embed/").nth(1).filter(|_| said.contains("youtube")).map(|r| r.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect::<String>());
        html.replace_range(i..end, &film.map_or(String::new(), |f| format!("<p><a href=\"https://www.youtube.com/watch?v={f}\">Watch the video</a></p>")));
    }
    format!("<style>body{{font:{size}px/1.62 {face}}}h1,h2,h3,h4{{font-family:-apple-system,sans-serif;line-height:1.3;margin:1.5em 0 .5em}}h1{{font-size:1.3em}}h2{{font-size:1.2em}}h3,h4{{font-size:1.05em}}\
             a{{color:#2459c9}}img{{height:auto;border-radius:8px}}figure{{margin:1.4em 0}}figcaption{{font:13px/1.5 -apple-system,sans-serif;color:#666;margin-top:6px}}\
             pre{{font:13px/1.55 ui-monospace,Menlo,monospace;background:#f3f4f6;padding:12px 14px;border-radius:8px;white-space:pre-wrap}}code{{font-family:ui-monospace,Menlo,monospace;font-size:.88em}}\
             blockquote{{margin:1.2em 0;padding-left:16px;border-left:3px solid #d5d9e0;color:#444}}table{{border-collapse:collapse}}td,th{{padding:4px 8px}}hr{{border:0;border-top:1px solid #ddd}}</style>{html}")
}

impl App {
    pub fn read_feeds(&mut self) {
        self.feeds.all = self.store.feeds().unwrap_or_default();
        self.feeds.new = self.feeds.all.iter().map(|f| f.new).sum();
    }

    pub fn open_feeds(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Feeds, tx);
        self.stop_pointing();
        self.read_feeds();
        self.list_stories();
        self.feeds.sites = self.feeds.all.is_empty();
        let now = now();
        if self.feeds.all.iter().any(|f| now - f.checked > 600) {
            self.check_feeds(600);
        }
        self.draw_story();
    }

    /// The words whose stories are skipped.
    pub fn feed_mutes(&self) -> Vec<String> {
        self.prefs.feed_mutes.split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect()
    }

    /// Marks new stories with a muted word as read, so they're neither listed nor counted.
    fn mute_stories(&mut self) {
        let mutes = self.feed_mutes();
        if mutes.is_empty() {
            return;
        }
        let gone: Vec<i64> = self.store.stories(Tab::New, None, None).unwrap_or_default().iter().filter(|s| is_muted(&mutes, s)).map(|s| s.id).collect();
        if !gone.is_empty() {
            self.store.together(|st| st.read_stories(&gone)).ok();
        }
    }

    pub fn mute_word(&mut self, word: &str, tx: &mut Tx) {
        let word = word.trim().trim_matches(',').to_lowercase();
        if word.chars().count() < 2 {
            return self.say("Type a word of two letters or more");
        }
        let mut all = self.feed_mutes();
        if !all.contains(&word) {
            all.push(word.clone());
        }
        self.prefer(|p| p.feed_mutes = all.join(", "), tx);
        self.mute_stories();
        self.read_feeds();
        self.list_stories();
        self.feeds.mute = TextEdit::new("");
        self.say(&format!("Stories with “{word}” are skipped. The plus in Feeds has the list"));
    }

    fn unmute_word(&mut self, word: &str, tx: &mut Tx) {
        let all: Vec<String> = self.feed_mutes().into_iter().filter(|w| w != word).collect();
        self.prefer(|p| p.feed_mutes = all.join(", "), tx);
        self.list_stories();
    }

    /// Lists what the tab and the site chosen have. A story stays while it's being read.
    pub fn list_stories(&mut self) {
        let mutes = self.feed_mutes();
        let f = &mut self.feeds;
        if f.only.is_some_and(|o| f.all.iter().all(|x| x.id != o)) {
            f.only = None;
        }
        let was = f.open.and_then(|o| f.stories.iter().find(|s| s.id == o).cloned());
        f.stories = self.store.stories(f.tab, f.only, f.folder.as_deref()).unwrap_or_default();
        // One that was saved is wanted, whatever it says.
        f.stories.retain(|s| s.saved || !is_muted(&mutes, s));
        if let Some(w) = was.filter(|w| f.stories.iter().all(|s| s.id != w.id)) {
            let at = f.stories.iter().position(|s| (s.at, s.id) < (w.at, w.id)).unwrap_or(f.stories.len());
            f.stories.insert(at, w);
        }
        f.lines.clear();
        let mut day = String::new();
        let today = crate::ui::when(now() - 1);
        for (i, s) in f.stories.iter().enumerate() {
            let d = day_of(s.at, &today);
            if d != day {
                f.lines.push(Line::Day(d.clone()));
                day = d;
            }
            f.lines.push(Line::Story(i));
        }
    }

    pub fn is_open_story(&self) -> Option<&Story> {
        self.feeds.open.and_then(|o| self.feeds.stories.iter().find(|s| s.id == o))
    }

    pub fn show_story(&mut self, id: i64, tx: &mut Tx) {
        let Some(s) = self.feeds.stories.iter_mut().find(|s| s.id == id) else { return };
        if !s.read {
            s.read = true;
            self.feeds.new = self.feeds.new.saturating_sub(1);
            if let Some(f) = self.feeds.all.iter_mut().find(|f| f.id == s.feed) {
                f.new = f.new.saturating_sub(1);
            }
            self.store.set_story(id, "read", true).ok();
        }
        self.feeds.open = Some(id);
        self.feeds.sites = false;
        self.feeds.html = self.store.story_page(id);
        self.over = None;
        self.mark = None;
        // Only a few pages are kept, since each is a picture.
        let near: Vec<i64> = self.near().into_iter().map(page_id).collect();
        self.webs.retain(|w, _| !is_story(*w) || near.contains(w));
        tx.scroll_to_instant("story", 0.0, 0.0);
        tx.scroll_into_view_in(LIST, format!("story-{id}"));
        self.draw_story();
    }

    /// The open story and those on either side of it.
    fn near(&self) -> Vec<i64> {
        let Some(i) = self.feeds.stories.iter().position(|s| Some(s.id) == self.feeds.open) else { return Vec::new() };
        self.feeds.stories[i.saturating_sub(1)..(i + 2).min(self.feeds.stories.len())].iter().map(|s| s.id).collect()
    }

    /// Draws the open story, and the one after it so it's there at once.
    pub fn draw_story(&mut self) {
        let Some(i) = self.feeds.stories.iter().position(|s| Some(s.id) == self.feeds.open) else { return };
        let ids: Vec<i64> = self.feeds.stories[i..].iter().take(2).map(|s| s.id).collect();
        let pictures = self.prefs.feed_pictures;
        for id in ids {
            let html = if Some(id) == self.feeds.open { self.feeds.html.clone() } else { self.store.story_page(id) };
            if !html.trim().is_empty() {
                self.draw_one(page_id(id), set(&html, self.prefs.size as i64 + 3, &self.prefs.face), pictures);
            }
        }
    }

    pub fn step_story(&mut self, by: isize, tx: &mut Tx) {
        let all: Vec<i64> = self.feeds.stories.iter().map(|s| s.id).collect();
        let at = self.feeds.open.and_then(|o| all.iter().position(|s| *s == o));
        let to = at.map_or(0, |i| i.saturating_add_signed(by).min(all.len().saturating_sub(1)));
        if let Some(id) = all.get(to) {
            self.show_story(*id, tx);
        }
    }

    fn turn_story(&mut self, id: i64, what: &str) {
        let Some(s) = self.feeds.stories.iter_mut().find(|s| s.id == id) else { return };
        let on = if what == "saved" { &mut s.saved } else { &mut s.read };
        *on = !*on;
        let on = *on;
        self.store.set_story(id, what, on).ok();
        self.read_feeds();
        if what == "saved" {
            self.say(if on { "Saved" } else { "No longer saved" });
        }
    }

    pub fn story_key(&mut self, e: &rune::KeyEvent, tx: &mut Tx) -> bool {
        use rune::Key;
        let open = self.feeds.open;
        match &e.key {
            Key::Down => self.step_story(1, tx),
            Key::Up => self.step_story(-1, tx),
            Key::Command(c) if *c == 'c' && self.mark.is_some() => self.copy_mark(tx),
            Key::Escape if self.mark.is_some() => self.mark = None,
            Key::Escape if self.feeds.sites && !self.feeds.all.is_empty() => self.feeds.sites = false,
            Key::Enter => self.open_story_there(tx),
            Key::Text(k) => match (k.as_str(), open) {
                ("j", _) => self.step_story(1, tx),
                ("k", _) => self.step_story(-1, tx),
                ("s", Some(id)) => self.turn_story(id, "saved"),
                ("u", Some(id)) => self.turn_story(id, "read"),
                ("o", Some(_)) => self.open_story_there(tx),
                ("v", Some(_)) => self.get_whole(),
                ("A", _) => self.all_stories_read(),
                ("r", _) => self.check_feeds(0),
                ("/", _) => tx.focus("search", false),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    fn open_story_there(&self, tx: &mut Tx) {
        if let Some(s) = self.is_open_story().filter(|s| s.url.starts_with("https://") || s.url.starts_with("http://")) {
            tx.open_url(&s.url).ok();
        }
    }

    pub fn all_stories_read(&mut self) {
        let ids: Vec<i64> = self.feeds.stories.iter().filter(|s| !s.read).map(|s| s.id).collect();
        if ids.is_empty() {
            return;
        }
        self.store.together(|s| s.read_stories(&ids)).ok();
        self.feeds.open = None;
        self.read_feeds();
        self.list_stories();
        self.say(&format!("Marked {} read", plural_y(ids.len())));
    }

    /// Fetches the story's own page and keeps the main part of it, for sites whose feeds only have the start.
    pub fn get_whole(&mut self) {
        let (Some(s), Some(handle)) = (self.is_open_story().cloned(), self.handle.clone()) else { return };
        if self.feeds.getting.is_some() || s.url.is_empty() {
            return;
        }
        self.feeds.getting = Some(s.id);
        std::thread::spawn(move || {
            let page = tls::join(&s.url, &s.url).and_then(|u| tls::get(&u, BIG).ok()).and_then(|(at, _, b)| rss::story_in(&rss::decoded(&b), &at));
            handle.update(move |app, _| app.took_whole(s.id, page));
        });
    }

    pub fn took_whole(&mut self, id: i64, page: Option<String>) {
        self.feeds.getting = None;
        let Some(page) = page else { return self.say("Couldn’t find the story on its page. Open it on the web instead") };
        self.store.set_story_page(id, &page).ok();
        self.webs.remove(&page_id(id));
        if self.feeds.open == Some(id) {
            self.feeds.html = page;
            self.draw_story();
        }
    }

    pub fn feeds_if_due(&mut self) {
        self.check_feeds(EVERY);
    }

    /// Asks the sites that haven't been for this long, a few at a time.
    pub fn check_feeds(&mut self, older: i64) {
        let Some(handle) = self.handle.clone().filter(|_| self.feeds.asking == 0 && !cfg!(test)) else { return };
        if self.feeds.all.is_empty() {
            self.read_feeds();
        }
        let now = now();
        let due: Vec<(String, String, String)> = self.feeds.all.iter().filter(|f| now - f.checked >= older).map(|f| {
            // Without any stories, "nothing new" would leave it empty.
            let any = self.store.stories(Tab::All, Some(f.id), None).is_ok_and(|s| !s.is_empty());
            if any { (f.url.clone(), f.etag.clone(), f.changed.clone()) } else { (f.url.clone(), String::new(), String::new()) }
        }).collect();
        self.feeds.asking = due.len();
        let due = Arc::new(Mutex::new(due));
        for _ in 0..4 {
            let (due, handle) = (due.clone(), handle.clone());
            std::thread::spawn(move || {
                loop {
                    let Some((url, etag, changed)) = due.lock().unwrap_or_else(std::sync::PoisonError::into_inner).pop() else { break };
                    let a = ask(&url, &etag, &changed);
                    handle.update(move |app, _| app.took_feed(a));
                }
            });
        }
    }

    pub fn took_feed(&mut self, a: Answer) {
        self.feeds.asking = self.feeds.asking.saturating_sub(1);
        let now = now();
        let new = match a.got {
            Ok(Some((doc, got))) => self.store.together(|s| s.take_feed(&a.url, &doc, &got, now)).unwrap_or(0),
            Ok(None) => {
                self.store.feed_asked(&a.url, now, "").ok();
                0
            }
            Err(why) => {
                self.store.feed_asked(&a.url, now, &why).ok();
                0
            }
        };
        if new > 0 {
            self.mute_stories();
        }
        if new > 0 || self.feeds.asking == 0 {
            self.read_feeds();
            if self.page == Page::Feeds {
                self.list_stories();
            }
            self.look_for_logos();
        }
    }

    /// Follows the site that was typed, or looks for feeds about the words that were.
    pub fn find_or_seek(&mut self) {
        let typed = self.feeds.typed.text.to_string();
        if crate::scout::is_site(&typed) {
            self.scout = crate::scout::Scout::default();
            self.find_feed();
        } else {
            self.seek_feeds(&typed);
        }
    }

    /// Finds the feed at what was typed, and follows it if there's only one.
    pub fn find_feed(&mut self) {
        let typed = self.feeds.typed.text.trim().to_string();
        let Some(handle) = self.handle.clone().filter(|_| !self.feeds.finding && !typed.is_empty()) else { return };
        self.feeds.finding = true;
        self.feeds.trouble = None;
        self.feeds.found.clear();
        std::thread::spawn(move || {
            let found = find(&typed);
            handle.update(move |app, _| app.found_feeds(found));
        });
    }

    pub fn found_feeds(&mut self, found: Result<Vec<(String, String)>, String>) {
        self.feeds.finding = false;
        match found {
            // Its name comes with its stories. What a page calls it is often only "RSS".
            Ok(all) if all.len() == 1 => self.follow_feeds(&[Listed { url: all[0].0.clone(), ..Listed::default() }]),
            Ok(all) => self.feeds.found = all.into_iter().take(12).collect(),
            Err(why) => self.feeds.trouble = Some(why),
        }
    }

    pub fn follow_feeds(&mut self, all: &[Listed]) {
        let n = all.iter().filter(|l| self.store.follow_feed(l).unwrap_or(false)).count();
        self.feeds.found.clear();
        self.feeds.typed = TextEdit::new("");
        self.read_feeds();
        self.say(&match (n, all) {
            (0, _) => "You follow that already".to_string(),
            (1, [l]) if !l.title.is_empty() => format!("Following {}", l.title),
            (1, [l]) => format!("Following {}", tls::parts(&l.url).map(|(h, _)| h).unwrap_or_default()),
            (n, _) => format!("Following {}", plural(n, "more site")),
        });
        self.check_feeds(EVERY);
    }

    /// Takes in the list another reader wrote.
    pub fn bring_feeds(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Choose the list of feeds another reader exported".into(), ..FileDialogOptions::default() };
        tx.open_file(options, |s: &mut Self, picked, _| {
            let Ok(Some(file)) = picked else { return };
            let all = std::fs::read(&file).map(|b| rss::opml(&rss::decoded(&b))).unwrap_or_default();
            if all.is_empty() { s.say("There are no feeds in that file") } else { s.follow_feeds(&all) }
        });
    }

    fn send_feeds(&mut self) {
        let all: Vec<Listed> = self.feeds.all.iter().map(|f| Listed { url: f.url.clone(), title: f.name.clone(), folder: f.folder.clone() }).collect();
        let to = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads"));
        match to.and_then(|d| crate::files::put(&d, "Feeds.opml", rss::to_opml(&all).as_bytes()).ok()) {
            Some(_) => self.say("Saved Feeds.opml in Downloads"),
            None => self.say("It couldn’t be saved in Downloads"),
        }
    }

    pub fn stop_following(&mut self, id: i64) {
        let Some(f) = self.feeds.all.iter().find(|f| f.id == id).cloned() else { return };
        self.store.drop_feed(id).ok();
        if self.is_open_story().is_some_and(|s| s.feed == id) {
            self.feeds.open = None;
        }
        self.feeds.stories.retain(|s| s.feed != id);
        self.read_feeds();
        self.list_stories();
        self.say(&format!("No longer following {}", f.name));
    }

    /// The sites whose pictures are worth looking for.
    pub fn feed_sites(&self) -> Vec<String> {
        self.feeds.all.iter().map(|f| f.face().trim_start_matches("feed@").to_string()).filter(|h| !h.is_empty()).collect()
    }
}

fn plural_y(n: usize) -> String {
    if n == 1 { "1 story".into() } else { format!("{n} stories") }
}

/// The day a story is listed under.
fn day_of(at: i64, _: &str) -> String {
    let (then, today) = (rune::LocalTime::at(at * 1000), rune::LocalTime::at(now() * 1000));
    let days = |t: &rune::LocalTime| crate::imap::days(i64::from(t.year), i64::from(t.month), i64::from(t.day));
    match days(&today) - days(&then) {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        n @ 2..=6 => ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][(days(&today) - n + 4).rem_euclid(7) as usize].into(),
        n if n < 31 => "Earlier this month".into(),
        _ => "Older".into(),
    }
}

/// The menu to show only one site or folder.
fn which(s: &App, tx: &mut Tx) {
    let mut menu = PopupMenu::new().item(PopupItem::new("all", "All Sites")).separator();
    let with = |n: usize| if n > 0 { format!("  ({n})") } else { String::new() };
    let mut folders: Vec<&str> = s.feeds.all.iter().map(|f| f.folder.as_str()).filter(|f| !f.is_empty()).collect();
    folders.sort_unstable();
    folders.dedup();
    for f in &folders {
        let n = s.feeds.all.iter().filter(|x| x.folder == **f).map(|x| x.new).sum();
        menu = menu.item(PopupItem::new(format!("folder {f}"), format!("{f}{}", with(n))));
    }
    if !folders.is_empty() {
        menu = menu.separator();
    }
    for f in s.feeds.all.iter().take(80) {
        menu = menu.item(PopupItem::new(format!("site {}", f.id), format!("{}{}", f.name, with(f.new))));
    }
    menu = menu.separator().item(PopupItem::new("sites", "Add or Remove Sites…"));
    tx.popup_menu(menu, "feeds-which", |s: &mut App, picked, tx| {
        let Some(p) = picked else { return };
        if p == "sites" {
            s.feeds.sites = true;
            return;
        }
        s.feeds.only = p.strip_prefix("site ").and_then(|n| n.parse().ok());
        s.feeds.folder = p.strip_prefix("folder ").map(Into::into);
        s.feeds.open = None;
        s.feeds.sites = false;
        s.list_stories();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    });
}

/// Whether a story has a muted word in its title or its first lines, as a word of its own.
fn is_muted(mutes: &[String], s: &Story) -> bool {
    if mutes.is_empty() {
        return false;
    }
    let said = format!("{} {}", s.title, s.about).to_lowercase();
    mutes.iter().any(|w| said.match_indices(w.as_str()).any(|(i, _)| !said[..i].chars().next_back().is_some_and(char::is_alphanumeric) && !said[i + w.len()..].chars().next().is_some_and(char::is_alphanumeric)))
}

/// Words in a title someone might want no more of.
fn notable(title: &str) -> Vec<String> {
    const PLAIN: [&str; 44] = ["about", "after", "again", "also", "been", "before", "being", "could", "does", "down", "every", "from", "have", "here", "into", "just", "like", "make", "more", "most", "much", "only", "other", "over", "should", "some", "than", "that", "their", "them", "then", "there", "these", "they", "this", "what", "when", "where", "which", "will", "with", "would", "your", "were"];
    let mut out: Vec<String> = Vec::new();
    for w in title.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3 || w.len() > 1 && w.chars().all(|c| c.is_ascii_uppercase())) {
        if !PLAIN.contains(&w.to_lowercase().as_str()) && !w.chars().all(|c| c.is_ascii_digit()) && !out.iter().any(|x| x.eq_ignore_ascii_case(w)) {
            out.push(w.into());
        }
    }
    out.truncate(8);
    out
}

fn story_menu(id: i64, at: PointerPress, s: &App, tx: &mut Tx) {
    let Some(x) = s.feeds.stories.iter().find(|x| x.id == id) else { return };
    let (feed, url, said) = (x.feed, x.url.clone(), format!("{} {}", x.title, x.url));
    let chats = s.chats();
    let chat = chats.iter().enumerate().fold(PopupMenu::new(), |m, (i, c)| m.item(PopupItem::new(format!("chat {i}"), c.name())));
    let words = notable(&x.title);
    let mute = words.iter().fold(PopupMenu::new(), |m, w| m.item(PopupItem::new(format!("mute {w}"), format!("“{w}”")))).separator().item(PopupItem::new("mutes", "Muted Words…"));
    let menu = PopupMenu::new()
        .item(PopupItem::new("saved", if x.saved { "Don’t Keep It Saved" } else { "Save" }))
        .item(PopupItem::new("read", if x.read { "Mark as Unread" } else { "Mark as Read" }))
        .item(PopupItem::new("older", "Mark This and Older as Read"))
        .separator()
        .item(PopupItem::new("open", "Open on the Web"))
        .item(PopupItem::new("copy", "Copy the Link"))
        .item(PopupItem::new("mail", "Mail the Link…"))
        .submenu("Send in a Chat", chat)
        .separator()
        .submenu("Skip Stories With", mute)
        .item(PopupItem::new("only", "Show Only This Site"))
        .item(PopupItem::new("drop", "Stop Following This Site"));
    tx.popup_menu(menu, at, move |s: &mut App, picked, tx| match picked {
        Some("older") => {
            let Some(i) = s.feeds.stories.iter().position(|x| x.id == id) else { return };
            let ids: Vec<i64> = s.feeds.stories[i..].iter().filter(|x| !x.read).map(|x| x.id).collect();
            s.store.together(|st| st.read_stories(&ids)).ok();
            s.read_feeds();
            s.list_stories();
        }
        Some("open") => { tx.open_url(&url).ok(); }
        Some("copy") => {
            tx.copy(&url);
            s.say("Copied the link");
        }
        Some("mail") => s.mail_story(id, tx),
        Some("only") => {
            s.feeds.only = Some(feed);
            s.feeds.folder = None;
            s.list_stories();
        }
        Some("drop") => s.stop_following(feed),
        Some("mutes") => { s.feeds.sites = true; tx.focus("feed-mute", false); }
        Some(p) if p.starts_with("mute ") => s.mute_word(&p[5..], tx),
        // Whoever it's for is picked in the app.
        Some(p) if p.starts_with("chat ") => if let Some(c) = p[5..].parse::<usize>().ok().and_then(|i| chats.get(i)) { s.chat_with(*c, &[], &said, tx) },
        Some(what) => s.turn_story(id, what),
        None => {}
    });
}

impl App {
    /// Begins a message with a story's link in it.
    pub fn mail_story(&mut self, id: i64, tx: &mut Tx) {
        let Some(s) = self.feeds.stories.iter().find(|s| s.id == id).cloned() else { return };
        self.write_new(tx);
        if let Some(w) = &mut self.writing {
            w.subject = TextEdit::new(s.title.clone());
            let rest = w.body.text.clone();
            w.body = TextEdit::new(format!("{}\n{}\n{rest}", s.title, s.url));
        }
    }
}

fn list(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let f = &app.feeds;
    let name = f.only.and_then(|o| f.all.iter().find(|x| x.id == o)).map(|x| x.name.clone()).or_else(|| f.folder.clone()).unwrap_or_else(|| "All Sites".into());
    let tab = |key: &str, what: &str, tab: Tab| crate::pages::tab(t, key, what, f.tab == tab).on_press(move |s: &mut App, tx: &mut Tx| {
        s.feeds.tab = tab;
        s.feeds.open = None;
        s.list_stories();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    });
    let top = col().w_full().px(18.0).pt(14.0).pb(10.0).gap(10.0).window_drag()
        .child(row().w_full().gap(8.0).items_center()
            .child(row().key("feeds-which").role("button").label(format!("Showing {name}")).focusable(true).grow(1.0).min_w(0.0).gap(5.0).items_center().radius(7.0).hover(t.hover).px(6.0).ml(-6.0).py(3.0)
                .child(text(name).font(font(16.0, 700.0)).color(t.text).truncate())
                .child(icon(&icons::CHEVRON, 13.0).color(t.soft).rotate(std::f32::consts::FRAC_PI_2))
                .on_press(|s: &mut App, tx: &mut Tx| which(s, tx)))
            .child(crate::ui::icon_button(t, "feeds-read", "Mark These as Read", &icons::TICK).on_press(|s: &mut App| s.all_stories_read()))
            .child(crate::ui::icon_button(t, "feeds-check", if f.asking > 0 { "Looking for new stories…" } else { "Look for New Stories" }, &icons::REFRESH).opacity(if f.asking > 0 { 0.4 } else { 1.0 }).on_press(|s: &mut App| s.check_feeds(0)))
            .child(crate::ui::icon_button(t, "feeds-add", "Add or Remove Sites", &icons::ADD).on_press(|s: &mut App, tx: &mut Tx| {
                s.feeds.sites = !s.feeds.sites;
                tx.focus("feed-find", false);
            })))
        .child(crate::pages::track(t, "tablist", vec![tab("feeds-new", "New", Tab::New).children((f.new > 0).then(|| crate::pages::badge(t, f.new, f.tab == Tab::New).ml(5.0))), tab("feeds-all", "All", Tab::All), tab("feeds-saved", "Saved", Tab::Saved)].into_iter().map(|e| e.grow(1.0)).collect()).w_full());
    let th = *t;
    let body = if f.stories.is_empty() {
        let why = match f.tab {
            Tab::New if f.asking > 0 => "Looking…",
            Tab::New => "You’ve read everything",
            Tab::All => "No stories yet",
            Tab::Saved => "Press S on a story to keep it here",
        };
        col().w_full().grow(1.0).items_center().pt(70.0).gap(12.0).child(crate::lively::picture(app, t, &icons::FEED)).child(text(why).key("empty").font(font(14.0, 400.0)).color(t.soft))
    } else {
        col().key(LIST).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("stories-in").w_full().px(8.0).pb(10.0).growth(GrowthSpec::default()).virtual_rows(
                f.lines.len(),
                84.0,
                |s: &App, i| match &s.feeds.lines[i] {
                    Line::Day(d) => Cow::Owned(format!("day-{d}")),
                    Line::Story(n) => Cow::Owned(format!("story-{}", s.feeds.stories[*n].id)),
                },
                move |s: &App, i| match &s.feeds.lines[i] {
                    Line::Day(d) => text(d.clone()).font(font(12.0, 600.0)).color(th.soft).px(10.0).pt(12.0).pb(4.0),
                    Line::Story(n) => line(s, &th, &s.feeds.stories[*n]),
                },
            ))
            .scroll_bar(kit)
    };
    col().w(LIST_W).h_full().fill(t.list).child(top).child(el().w_full().h(hair).fill(t.edge)).child(body)
}

fn feed_of(app: &App, s: &Story) -> Feed {
    app.feeds.all.iter().find(|f| f.id == s.feed).cloned().unwrap_or_default()
}

fn line(app: &App, t: &Theme, s: &Story) -> El {
    let (id, f, on) = (s.id, feed_of(app, s), app.feeds.open == Some(s.id));
    let ink = if s.read { t.soft } else { t.text };
    row().key(format!("story-{id}")).role("button").label(format!("{}, {}{}", s.title, f.name, if s.read { "" } else { ", new" })).focusable(true).w_full().px(10.0).py(10.0).gap(11.0).radius(9.0)
        .fill(if on { t.accent.alpha(if t.dark { 0.22 } else { 0.12 }) } else { rune::Color::TRANSPARENT }).hover(t.hover)
        .child(crate::ui::avatar(app, &f.face(), &f.name, true, 26.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(row().w_full().gap(8.0).items_center()
                .child(text(f.name).font(font(12.0, 500.0)).color(t.soft).truncate().grow(1.0).min_w(0.0))
                .children(s.saved.then(|| icon(&icons::PIN, 12.0).color(t.accent)))
                .child(text(crate::ui::when(s.at)).font(font(12.0, 400.0)).color(t.soft)))
            .child(text(s.title.clone()).font(leaded(14.0, if s.read { 500.0 } else { 650.0 }, 19.0)).color(ink).wrap().max_lines(2).w_full())
            .children((!s.about.is_empty() && !s.read).then(|| text(s.about.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())))
        .on_press(move |a: &mut App, tx: &mut Tx| a.show_story(id, tx))
        .on_secondary_press(move |a: &mut App, at: PointerPress, tx: &mut Tx| story_menu(id, at, a, tx))
}

fn story(app: &App, t: &Theme, kit: &Kit, s: &Story) -> El {
    let (f, id) = (feed_of(app, s), s.id);
    let when = rune::LocalTime::at(s.at * 1000);
    let by = [(!s.author.is_empty() && s.author != f.name).then(|| s.author.clone()), Some(format!("{} {}, {}", crate::ui::month(when.month), when.day, crate::ui::clock(&when)))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let whole = app.feeds.getting == Some(id);
    let html = &app.feeds.html;
    let plain = crate::message::from_html(html);
    let page = match app.webs.get(&page_id(id)) {
        Some(crate::web::Web::Drawn(p)) => crate::ui::drawn(app, t, page_id(id), p),
        Some(crate::web::Web::Drawing) => soft(t, "").h(200.0),
        _ if plain.trim().is_empty() => soft(t, "This feed gives only the title. The rest is on the site.").mt(14.0),
        _ => crate::reading::clean(app, t, &plain),
    };
    // Some feeds give only the first few lines.
    let short = plain.split_whitespace().count() < 160;
    let body = col().w_full().gap(8.0)
        .child(row().w_full().gap(9.0).items_center().pt(8.0)
            .child(crate::ui::avatar(app, &f.face(), &f.name, true, 22.0))
            .child(text(f.name).font(font(13.0, 600.0)).color(t.soft).truncate().grow(1.0).min_w(0.0)))
        .child(text(s.title.clone()).role("heading").font(leaded(25.0, 700.0, 32.0)).color(t.text).wrap().selectable(true).w_full())
        .child(text(by).font(font(13.0, 400.0)).color(t.soft))
        .child(row().w_full().gap(8.0).flex_wrap().mt(4.0)
            .child(button(t, "story-open", "Open on the Web", false).on_press(|s: &mut App, tx: &mut Tx| s.open_story_there(tx)))
            .child(button(t, "story-save", if s.saved { "Saved" } else { "Save" }, s.saved).on_press(move |s: &mut App| s.turn_story(id, "saved")))
            .children((!s.url.is_empty()).then(|| button(t, "story-whole", if whole { "Getting It…" } else { "Get the Whole Story" }, short && !whole).on_press(|s: &mut App| s.get_whole())))
            .child(button(t, "story-mail", "Mail It", false).on_press(move |s: &mut App, tx: &mut Tx| s.mail_story(id, tx))))
        .child(page);
    col().key("main").grow(1.0).min_w(0.0).h_full().fill(t.bg)
        .child(el().w_full().h(crate::ui::BAR_H * 0.5).window_drag())
        .child(col().key("story").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(row().w_full().justify_center().child(body.grow(1.0).max_w(crate::web::WIDE + 64.0).px(32.0).pb(80.0)))
            .scroll_bar(kit))
}

/// The sites someone follows, with a box to add one.
fn sites(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let f = &app.feeds;
    let mut body = col().w_full().gap(10.0)
        .child(words(t, if f.all.is_empty() { "Follow the sites you like".to_string() } else { format!("Following {}", plural(f.all.len(), "site")) }, 21.0, 700.0))
        .child(soft(t, "New stories come here, in order, with nothing between you and the site. Type a site’s address, or what you’d like to read about. Blogs, news, podcasts and YouTube channels all have feeds."))
        .child(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).h(36.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&f.typed, font(14.0, 400.0)).key("feed-find").label("A site to follow, or a subject to look for").placeholder("example.com, or a subject like astronomy", t.faint)
                .on_edit(|s: &mut App| &mut s.feeds.typed).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.find_or_seek())))
            .child(button(t, "feed-follow", if f.finding || (app.scout.busy && !app.scout.smart) { "Looking…" } else if crate::scout::is_site(&f.typed.text) { "Follow" } else { "Search" }, true).on_press(|s: &mut App| s.find_or_seek()))
            .children(app.can_ask().then(|| button(t, "feed-ask", &if app.scout.busy && app.scout.smart { "Asking…".to_string() } else { app.named("Ask Claude") }, false).help(format!("Suggests sites on what you typed, or like the ones you follow. {}", app.counts_toward())).on_press(|s: &mut App| {
                let words = s.feeds.typed.text.to_string();
                if words.trim().is_empty() && s.feeds.all.is_empty() {
                    return s.say("Type what you’d like to read about first");
                }
                s.ask_for_feeds(&words);
            }))));
    if let Some(why) = &f.trouble {
        body = body.child(text(why.clone()).role("alert").font(font(13.0, 500.0)).color(t.danger).wrap().w_full());
    }
    if !f.found.is_empty() {
        body = body.child(soft(t, "That site has more than one. Which would you like?")).child(group(t, hair, f.found.iter().enumerate().map(|(i, (url, name))| {
            let l = Listed { url: url.clone(), title: name.clone(), folder: String::new() };
            row().key(format!("found-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(if name.is_empty() { url.clone() } else { name.clone() }).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(url.clone()).font(font(12.0, 400.0)).color(t.soft).truncate().w_full()))
                .child(button(t, &format!("found-add-{i}"), "Follow", false).on_press(move |s: &mut App| s.follow_feeds(std::slice::from_ref(&l))))
        }).collect()));
    }
    body = body.child(crate::scout::finds(app, t, hair));
    let more = BEGIN.iter().filter(|(_, u)| f.all.iter().all(|x| x.url != *u));
    if f.all.len() < 3 {
        body = body.child(text("Somewhere to begin").font(font(13.0, 600.0)).color(t.soft).mt(10.0)).child(row().w_full().gap(8.0).flex_wrap().children(more.map(|(name, url)| {
            button(t, &format!("begin-{name}"), name, false).on_press(move |s: &mut App| s.follow_feeds(&[Listed { url: (*url).into(), title: (*name).into(), folder: String::new() }]))
        })));
    }
    if !f.all.is_empty() {
        body = body.child(group(t, hair, f.all.iter().map(|x| {
            let id = x.id;
            let (about, bad) = if x.trouble.is_empty() { (tls::parts(if x.site.is_empty() { &x.url } else { &x.site }).map(|(h, _)| h).unwrap_or_default(), false) } else { (format!("Couldn’t be read: {}", x.trouble), true) };
            row().key(format!("feed-{id}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(crate::ui::avatar(app, &x.face(), &x.name, true, 28.0))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(if x.name.is_empty() { x.url.clone() } else { x.name.clone() }).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(if x.folder.is_empty() { about } else { format!("{} · {about}", x.folder) }).font(font(12.5, 400.0)).color(if bad { t.danger } else { t.soft }).truncate().w_full()))
                .child(button(t, &format!("feed-drop-{id}"), "Stop Following", false).on_press(move |s: &mut App| s.stop_following(id)))
        }).collect()));
    }
    if !f.all.is_empty() {
        let mutes = app.feed_mutes();
        body = body.child(text("Skip stories with these words").font(font(13.0, 600.0)).color(t.soft).mt(14.0))
            .child(row().w_full().gap(8.0).items_center()
                .child(row().w(230.0).h(32.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&f.mute, font(13.5, 400.0)).key("feed-mute").label("A word or a few to skip").placeholder("A word or a few", t.faint)
                    .on_edit(|s: &mut App| &mut s.feeds.mute).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, tx: &mut Tx| { let w = s.feeds.mute.text.to_string(); s.mute_word(&w, tx) })))
                .child(button(t, "feed-mute-add", "Skip", false).on_press(|s: &mut App, tx: &mut Tx| { let w = s.feeds.mute.text.to_string(); s.mute_word(&w, tx) })))
            .child(row().w_full().gap(7.0).flex_wrap().children(mutes.into_iter().map(|w| {
                let gone = w.clone();
                row().key(format!("muted-{w}")).role("button").label(format!("Stop skipping {w}")).help("Stop skipping it").focusable(true).h(26.0).px(10.0).gap(6.0).items_center().radius(13.0).fill(t.field).hover(t.hover)
                    .child(text(w).font(font(12.5, 600.0)).color(t.text)).child(icon(&icons::CLOSE, 10.0).color(t.soft))
                    .on_press(move |s: &mut App, tx: &mut Tx| s.unmute_word(&gone, tx))
            })));
    }
    let on = app.prefs.feed_pictures;
    body = body.child(row().w_full().gap(8.0).flex_wrap().mt(8.0)
        .child(button(t, "feeds-bring", "Bring In a List…", false).help("The OPML file that NetNewsWire, Reeder, Feedly and others export").on_press(|s: &mut App, tx: &mut Tx| s.bring_feeds(tx)))
        .children((!f.all.is_empty()).then(|| button(t, "feeds-send", "Save the List", false).on_press(|s: &mut App| s.send_feeds())))
        .child(button(t, "feeds-pictures", if on { "Pictures: On" } else { "Pictures: Off" }, false).help("Whether pictures in stories load by themselves").on_press(move |s: &mut App, tx: &mut Tx| {
            s.prefer(|p| p.feed_pictures = !on, tx);
            s.webs.retain(|id, _| !is_story(*id));
        })))
        .child(soft(t, "To bring your sites from NetNewsWire, choose File, Export Subscriptions there, and then Bring In a List here."));
    crate::home::wide(t, kit, "page", body, 700.0)
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let f = &app.feeds;
    let right = match app.is_open_story() {
        _ if f.sites => sites(app, t, kit, hair),
        Some(s) => story(app, t, kit, s),
        None => col().key("main").grow(1.0).min_w(0.0).h_full().fill(t.bg).items_center().justify_center().gap(12.0)
            .child(crate::lively::picture(app, t, &icons::FEED))
            .child(text(if f.new > 0 { format!("{} to read", plural_y(f.new)) } else { "Nothing new".into() }).font(font(15.0, 600.0)).color(t.text))
            .child(text("J and K go through them. S saves one, O opens it on the web").font(font(13.0, 400.0)).color(t.soft)),
    };
    if f.all.is_empty() {
        return right;
    }
    if app.is_tucked() {
        return col().w_full().h_full().fill(t.bg)
            .child(row().w_full().h(crate::ui::BAR_H).px(14.0).items_center().window_drag().child(crate::ui::back(t)))
            .child(row().w_full().grow(1.0).min_h(0.0).child(right));
    }
    row().w_full().h_full().child(list(app, t, kit, hair)).child(el().w(hair).h_full().fill(t.edge)).child(right)
}
