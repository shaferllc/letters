//! Showing a message the way it was designed.
//!
//! A small helper beside the app draws the page with the Mac's own web engine and hands back
//! pictures of it, so nothing in a message runs inside Letters. Scripts are off, and unless
//! someone asks for pictures, nothing in it can reach the internet.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rune::Pixels;
use serde::Deserialize;

use crate::app::App;

/// How wide pages are drawn, in points. Mail is designed for about this.
pub const WIDE: f32 = 680.0;
const SCALE: u32 = 2;

pub enum Web {
    Drawing,
    Drawn(Page),
    Failed,
}

pub struct Page {
    /// Whether it was asked for dark.
    pub dark: bool,
    /// The page from top to bottom in pieces, each with its height.
    pub tiles: Vec<(Pixels, f32)>,
    pub links: Vec<Link>,
    /// Its words in reading order, so they can be selected.
    pub words: Vec<Word>,
    /// Whether it was too long to draw to the end.
    pub cut: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Link {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub url: String,
}

/// A word on a page: where it is, what it says, which paragraph it's in, and whether it runs on
/// from the word before with no space.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Word(pub f32, pub f32, pub f32, pub f32, pub String, pub u32, pub bool);

/// What's selected on a page, from the word pressed to the one the pointer has reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub id: i64,
    pub from: usize,
    pub to: usize,
}

/// The word nearest a point, preferring one on the same line.
pub fn nearest(words: &[Word], x: f32, y: f32) -> Option<usize> {
    let gap = |at: f32, from: f32, long: f32| (from - at).max(at - from - long).max(0.0);
    let far = |w: &Word| gap(y, w.1, w.3) * 6.0 + gap(x, w.0, w.2);
    (0..words.len()).min_by(|a, b| far(&words[*a]).total_cmp(&far(&words[*b])))
}

/// Words as text, with their paragraphs apart.
pub fn text_of(words: &[Word]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 && words[i - 1].5 != w.5 {
            out.push('\n');
        } else if i > 0 && !w.6 {
            out.push(' ');
        }
        out += &w.4;
    }
    out
}

/// The boxes to colour for a selection, one for each stretch of a line.
pub fn boxes(words: &[Word]) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    for w in words {
        match out.last_mut() {
            Some(b) if (b[1] - w.1).abs() < w.3 * 0.5 && w.0 >= b[0] && w.0 - (b[0] + b[2]) < 14.0 => {
                let (top, foot) = (b[1].min(w.1), (b[1] + b[3]).max(w.1 + w.3));
                *b = [b[0], top, w.0 + w.2 - b[0], foot - top];
            }
            _ => out.push([w.0, w.1, w.2, w.3]),
        }
    }
    out
}

#[derive(Deserialize)]
struct Said {
    cut: bool,
    tiles: Vec<Tile>,
    links: Vec<Link>,
    #[serde(default)]
    words: Vec<Word>,
}

#[derive(Deserialize)]
struct Tile {
    file: String,
    width: u32,
    height: u32,
}

pub fn helper() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.canonicalize().ok()?.with_file_name("LettersWeb");
    path.exists().then_some(path)
}

pub fn can_draw() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| helper().is_some())
}

/// Whether a message was laid out as a page, as receipts and notices are. What people write has a table or two at most.
pub fn is_made(html: &str) -> bool {
    let low = html.to_ascii_lowercase();
    low.matches("<table").count() >= 3 || low.matches("<img").count() >= 4
}

/// Takes out whole elements that a message has no use for and the ones that load things.
fn without(html: &str, name: &str, whole: bool) -> String {
    let low = html.to_ascii_lowercase();
    let (open, close) = (format!("<{name}"), format!("</{name}"));
    let (mut out, mut at) = (String::with_capacity(html.len()), 0);
    while let Some(i) = low[at..].find(&open).map(|i| i + at) {
        let next = low.as_bytes().get(i + open.len());
        if next.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'-') {
            out.push_str(&html[at..i + open.len()]);
            at = i + open.len();
            continue;
        }
        out.push_str(&html[at..i]);
        let from = if whole { low[i..].find(&close).map_or(low.len(), |c| i + c) } else { i };
        at = low[from..].find('>').map_or(low.len(), |c| from + c + 1);
    }
    out.push_str(&html[at..]);
    out
}

/// The web address of a picture, from its tag.
fn source(tag: &str) -> Option<&str> {
    let at = tag.split_once("src").map(|(_, r)| r.trim_start())?.strip_prefix('=')?.trim_start();
    let s = match at.chars().next()? {
        q @ ('"' | '\'') => at[1..].split(q).next()?,
        _ => at.split(|c: char| c.is_whitespace() || c == '>').next()?,
    };
    s.trim().starts_with("http").then_some(s.trim())
}

/// How many trackers a page has.
pub fn beacons(html: &str) -> usize {
    sorted_out(html).1
}

/// Drops pictures too small to see, which are there to tell the sender they were looked at.
fn without_beacons(html: &str) -> String {
    sorted_out(html).0
}

/// The page without its trackers, and how many there were.
fn sorted_out(html: &str) -> (String, usize) {
    let mut found: std::collections::HashSet<String> = std::collections::HashSet::new();
    let low = html.to_ascii_lowercase();
    let (mut out, mut at) = (String::with_capacity(html.len()), 0);
    while let Some(i) = low[at..].find("<img").map(|i| i + at) {
        let end = low[i..].find('>').map_or(low.len(), |c| i + c + 1);
        let tag: String = low[i..end].chars().filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'')).collect();
        let tiny = ["width=1", "width=0", "height=1", "height=0", "width:1px", "width:0", "height:1px", "height:0", "display:none"];
        let beacon = tiny.iter().any(|t| {
            tag.match_indices(t).any(|(n, _)| !tag[n + t.len()..].starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '%'))
        });
        out.push_str(&html[at..i]);
        // One that came with the message tells nobody anything.
        let small = |side: &str| ["=1", "=0", ":1px", ":0"].iter().any(|v| tag.match_indices(&format!("{side}{v}")).any(|(n, m)| !tag[n + m.len()..].starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '%')));
        // Pages are held apart with tiny pictures too, one of them used over and over, and lines are drawn with thin ones.
        let dot = tag.contains("display:none") || small("width") && small("height");
        if beacon && dot && let Some(src) = source(&low[i..end]).filter(|s| !["spacer", "blank.", "clear.gif", "transparent", "shim"].iter().any(|w| s.contains(w))) {
            found.insert(src.into());
        }
        if !beacon {
            out.push_str(&html[i..end]);
        }
        at = end;
    }
    out.push_str(&html[at..]);
    (out, found.len())
}

/// White comes out as the window's own dark grey instead of black.
const DARKENED: &str = "html,body{background:#191919 !important}#letters-dark{background:#fff;filter:invert(.9) hue-rotate(180deg)}\
    #letters-dark img,#letters-dark [background],#letters-dark [style*=\"url(\"]{filter:invert(1) hue-rotate(180deg)}\
    #letters-dark [background] img,#letters-dark [style*=\"url(\"] img{filter:none}";

/// A message's HTML made safe to draw.
pub fn safe(html: &str, pictures: bool) -> String {
    page_in(html, pictures, false)
}

/// Whether the window is dark, as it was last drawn.
pub static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How light a colour written in a page is, from 0 to 1.
fn light(color: &str) -> Option<f32> {
    let c = color.trim().trim_start_matches(['"', '\'']).trim();
    if c.starts_with("white") {
        return Some(1.0);
    }
    if c.starts_with("black") {
        return Some(0.0);
    }
    let hex: Vec<f32> = c.strip_prefix('#')?.chars().map_while(|c| c.to_digit(16)).map(|d| d as f32).collect();
    let [r, g, b] = match hex.len() {
        3 => [hex[0] * 17.0, hex[1] * 17.0, hex[2] * 17.0],
        6 | 8 => [hex[0] * 16.0 + hex[1], hex[2] * 16.0 + hex[3], hex[4] * 16.0 + hex[5]],
        _ => return None,
    };
    Some((0.299 * r + 0.587 * g + 0.114 * b) / 255.0)
}

/// Whether a page was designed dark, by the first background it gives.
fn is_dark(html: &str) -> bool {
    let low = html.to_ascii_lowercase();
    let first = ["bgcolor=", "background-color:", "background:"].iter().flat_map(|w| low.match_indices(w).map(|(i, _)| i + w.len())).filter_map(|i| Some((i, light(low.get(i..)?)?))).min_by_key(|(i, _)| *i);
    first.is_some_and(|(_, l)| l < 0.35)
}

/// The page, turned dark if asked: its colours are swapped for dark ones, and its pictures are swapped
/// twice, which leaves them as they were.
fn page_in(html: &str, pictures: bool, dark: bool) -> String {
    let dark = dark && !is_dark(html);
    let mut html = html.to_string();
    for name in ["script", "iframe", "object", "svg", "noscript", "audio", "video"] {
        html = without(&html, name, true);
    }
    for name in ["link", "base", "meta", "embed", "form", "input", "button"] {
        html = without(&html, name, false);
    }
    html = without_beacons(&html);
    let from = if pictures { "data: https: http:" } else { "data:" };
    let fonts = if pictures { "https:" } else { "'none'" };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
         img-src {from}; style-src 'unsafe-inline'; font-src {fonts}\"><meta name=\"referrer\" content=\"no-referrer\">\
         <style>html,body{{margin:0;background:#fff;color:#111;font:14px -apple-system,sans-serif;overflow-wrap:break-word}}\
         img{{max-width:100%}}img:not([src^=\"data:\"]){{{}}}{}</style></head><body>{}{html}{}</body></html>",
        if pictures { "" } else { "visibility:hidden" },
        if dark { DARKENED } else { "" },
        if dark { "<div id=\"letters-dark\">" } else { "" },
        if dark { "</div>" } else { "" },
    )
}

/// A page for a message that's only text.
pub fn plain_page(subject: &str, body: &str) -> String {
    let plain = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    safe(&format!("<h2 style=\"font-size:18px\">{}</h2><div style=\"white-space:pre-wrap\">{}</div>", plain(subject), plain(body)), false)
}

/// A page made into a PDF.
pub fn pdf(html: &str) -> Option<Vec<u8>> {
    let dir = std::env::temp_dir().join(format!("letters-pdf-{}-{:?}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()));
    std::fs::create_dir_all(&dir).ok()?;
    let (page, out) = (dir.join("page.html"), dir.join("page.pdf"));
    std::fs::write(&page, html).ok()?;
    let done = Command::new(helper()?).arg("pdf").args([&page, &out]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let bytes = std::fs::read(&out).ok().filter(|b| b.starts_with(b"%PDF"));
    std::fs::remove_dir_all(&dir).ok();
    done.ok().filter(std::process::ExitStatus::success).and(bytes)
}

fn draw(html: &str, dir: &Path) -> Option<Page> {
    let helper = helper()?;
    std::fs::create_dir_all(dir).ok()?;
    let file = dir.join("page.html");
    std::fs::write(&file, html).ok()?;
    let out = Command::new(helper)
        .args([file.as_os_str(), dir.as_os_str()])
        .args([format!("{WIDE}"), SCALE.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let said: Said = serde_json::from_slice(&out.stdout).ok()?;
    let mut tiles = Vec::new();
    for t in said.tiles {
        // The helper names files it made in that folder, and nothing else is read.
        let bytes = std::fs::read(dir.join(Path::new(&t.file).file_name()?)).ok()?;
        if bytes.len() != t.width as usize * t.height as usize * 4 {
            return None;
        }
        tiles.push((Pixels::from_rgba(t.width, t.height, bytes), t.height as f32 / SCALE as f32));
    }
    let links = said.links.into_iter().filter(|l| ["https://", "http://", "mailto:"].iter().any(|s| l.url.starts_with(s))).collect();
    Some(Page { tiles, links, words: said.words, cut: said.cut, dark: false })
}

impl App {
    fn page_of(&self, id: i64) -> Option<&Page> {
        match self.webs.get(&id) {
            Some(Web::Drawn(p)) => Some(p),
            _ => None,
        }
    }

    /// Follows a press on a page: a click opens a link, and a drag selects words.
    pub fn mark_page(&mut self, id: i64, d: &rune::Drag, top: f32, tx: &mut rune::Tx) {
        // The page may be shown narrower than it was drawn.
        let k = WIDE / d.w.max(1.0);
        let far = d.dx.abs().max(d.dy.abs()) > 4.0;
        let at = |x: f32, y: f32| self.page_of(id).and_then(|p| nearest(&p.words, x * k, y * k + top));
        match d.phase {
            rune::Phase::Down => {
                // Two clicks take a word, and three its paragraph.
                self.mark = at(d.x, d.y).filter(|_| d.clicks > 1).map(|i| {
                    let words = self.page_of(id).map(|p| p.words.as_slice()).unwrap_or_default();
                    let same = |j: &usize| words[*j].5 == words[i].5;
                    if d.clicks > 2 {
                        Mark { id, from: (0..=i).rev().take_while(same).last().unwrap_or(i), to: (i..words.len()).take_while(same).last().unwrap_or(i) }
                    } else {
                        Mark { id, from: i, to: i }
                    }
                });
            }
            rune::Phase::Move if far => {
                if let (Some(from), Some(to)) = (at(d.start_x, d.start_y), at(d.x, d.y)) {
                    self.mark = Some(Mark { id, from, to });
                }
            }
            rune::Phase::Up if !far && d.clicks == 1 && !d.cancelled() => {
                if let Some((_, url)) = self.over.clone().filter(|(o, _)| *o == id) {
                    let shown = self.said_there(&url);
                    self.follow(&url, &shown, tx);
                }
            }
            _ => {}
        }
    }

    /// The words of the link that's pointed at.
    pub fn said_there(&self, url: &str) -> String {
        let Some(p) = self.over.as_ref().and_then(|(id, _)| self.page_of(*id)) else { return String::new() };
        let Some(l) = p.links.iter().find(|l| l.url == url) else { return String::new() };
        let words: Vec<Word> = p.words.iter().filter(|w| w.0 + w.2 / 2.0 >= l.x && w.0 + w.2 / 2.0 <= l.x + l.w && w.1 + w.3 / 2.0 >= l.y && w.1 + w.3 / 2.0 <= l.y + l.h).cloned().collect();
        text_of(&words)
    }

    pub fn marked(&self) -> Option<&[Word]> {
        let m = self.mark.as_ref()?;
        self.page_of(m.id)?.words.get(m.from.min(m.to)..=m.from.max(m.to))
    }

    pub fn copy_mark(&mut self, tx: &mut rune::Tx) {
        if let Some(text) = self.marked().map(text_of) {
            tx.copy(&text);
            self.say("Copied");
        }
    }

    /// Whether a message is shown as designed. Mail from people reads better as text, unless
    /// someone asks for the page.
    pub fn as_designed(&self, id: i64, bulk: bool) -> bool {
        can_draw() && self.designed.get(&id).copied().unwrap_or((bulk || self.prefs.designed || self.made.contains(&id)) && !self.in_junk(id))
    }

    /// Draws the pages of the open conversation that should be shown and haven't been.
    /// Whether a message's page should be dark now.
    pub fn wants_dark(&self, id: i64) -> bool {
        self.prefs.dark_mail && !self.own_colors.contains(&id) && DARK.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Shows a page in the colours it came in, or dark again.
    pub fn turn_colors(&mut self, id: i64) {
        if !self.own_colors.remove(&id) {
            self.own_colors.insert(id);
        }
        self.webs.remove(&id);
        self.draw_pages();
    }

    pub fn draw_pages(&mut self) {
        if !can_draw() {
            return;
        }
        let wanted: Vec<i64> = (self.letters.iter().enumerate())
            .filter(|(i, _)| !self.is_put_away(&self.letters, *i))
            .map(|(_, l)| l)
            .filter(|l| l.has_html && self.as_designed(l.mail.id, l.mail.bulk) && !self.webs.contains_key(&l.mail.id))
            .map(|l| l.mail.id)
            .collect();
        // The newest ones first, and only so many.
        for id in wanted.into_iter().rev().take(6) {
            let (Some(html), Some(handle), Some(dir)) = (self.store.html(id), self.handle.clone(), crate::app::folder()) else { continue };
            let pictures = self.with_pictures.contains(&id);
            let dark = self.wants_dark(id);
            self.webs.insert(id, Web::Drawing);
            std::thread::spawn(move || {
                let dir = dir.join("pages").join(format!("{id}-{pictures}"));
                let page = draw(&page_in(&html, pictures, dark), &dir).map(|p| Page { dark, ..p });
                std::fs::remove_dir_all(&dir).ok();
                handle.update(move |app, _| {
                    // The person may have asked for pictures, or moved on, since.
                    if app.webs.contains_key(&id) && app.with_pictures.contains(&id) == pictures {
                        app.webs.insert(id, page.map_or(Web::Failed, Web::Drawn));
                    }
                });
            });
        }
    }

    pub fn show_pictures(&mut self, id: i64) {
        self.with_pictures.insert(id);
        self.designed.insert(id, true);
        self.webs.remove(&id);
        self.draw_pages();
    }

    pub fn show_designed(&mut self, id: i64, on: bool) {
        self.designed.insert(id, on);
        self.draw_pages();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_selected_as_they_read() {
        let w = |x: f32, y: f32, t: &str, p: u32, runs_on: bool| Word(x, y, 40.0, 16.0, t.into(), p, runs_on);
        let words = [w(0.0, 0.0, "Hi", 1, false), w(45.0, 0.0, "Tom", 1, false), w(85.0, 0.0, ",", 1, true), w(0.0, 40.0, "Bye", 2, false), w(400.0, 40.0, "Side", 3, false)];
        assert_eq!(text_of(&words), "Hi Tom,\nBye\nSide");
        assert_eq!((nearest(&words, 60.0, 8.0), nearest(&words, 300.0, 5.0), nearest(&words, 10.0, 90.0)), (Some(1), Some(2), Some(3)));
        assert_eq!(boxes(&words), [[0.0, 0.0, 125.0, 16.0], [0.0, 40.0, 40.0, 16.0], [400.0, 40.0, 40.0, 16.0]]);
        assert!(nearest(&[], 0.0, 0.0).is_none());
    }

    #[test]
    fn a_page_keeps_its_looks_and_loses_what_reaches_out() {
        let html = "<HTML><head><meta http-equiv=refresh content='0;url=https://x.test'><link rel=dns-prefetch href=//t.test><style>.a{color:red}</style></head>\
            <body><script>alert(1)</script><p class=a>Hi</p><IFRAME src=https://x.test>in</IFRAME><img src=https://a.test/logo.png width=100>\
            <img src='https://a.test/open.gif' width=\"1\" height=\"1\"><img style='display: none' src=https://b.test/o.gif><scripted>ok</scripted></body>";
        let out = safe(html, false);
        for gone in ["alert", "refresh", "dns-prefetch", "x.test", "open.gif", "o.gif"] {
            assert!(!out.contains(gone), "{gone}: {out}");
        }
        assert!(out.contains(".a{color:red}") && out.contains("<p class=a>Hi</p>") && out.contains("logo.png") && out.contains("<scripted>ok"));
        assert!(out.contains("img-src data:;") && safe(html, true).contains("img-src data: https: http:;"));
        assert_eq!(without("a<script>b", "script", true), "a", "one never closed takes the rest with it");
    }

    #[test]
    fn a_page_turns_dark_unless_it_was_already() {
        let light = "<table bgcolor=\"#ffffff\"><tr><td style=\"background:#112233\">Hi<img src=\"data:x\"></td></tr></table>";
        assert!(page_in(light, false, true).contains("letters-dark"));
        assert!(!page_in(light, false, false).contains("letters-dark"));
        assert!(!page_in("<body style='background-color: #0b0f14'><p>Hi</p>", false, true).contains("letters-dark"));
        assert!(page_in("<p>é", false, true).contains("letters-dark"));
    }
}

/// A darkened page, to look at in a browser.
#[test]
#[ignore]
fn write_a_dark_page() {
    let pic = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI1NjAiIGhlaWdodD0iMTIwIj48cmVjdCB3aWR0aD0iMTg3IiBoZWlnaHQ9IjEyMCIgZmlsbD0iI2UyM2IyZSIvPjxyZWN0IHg9IjE4NyIgd2lkdGg9IjE4NyIgaGVpZ2h0PSIxMjAiIGZpbGw9IiNmZmYiLz48cmVjdCB4PSIzNzQiIHdpZHRoPSIxODYiIGhlaWdodD0iMTIwIiBmaWxsPSIjMWY5ZDU1Ii8+PC9zdmc+";
    let html = format!("<table width=600 bgcolor=\"#ffffff\" align=center cellpadding=20><tr><td><h1 style=\"color:#111\">Your order shipped</h1><img src=\"{pic}\"><p style=\"color:#555\">It leaves Tempe on Friday.</p><a style=\"background:#0b63ce;color:#fff;padding:10px 16px;display:inline-block\">Track it</a> <a style=\"color:#0b63ce\">Order details</a></td></tr></table>");
    std::fs::write("/tmp/s/dark.html", page_in(&html, false, true)).unwrap();
    std::fs::write("/tmp/s/light.html", page_in(&html, false, false)).unwrap();
}
