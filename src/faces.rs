//! The picture beside a sender: a photo from Contacts, a company's logo, or initials.
//!
//! A logo comes from the company's own website, once, when its mail first arrives, and is kept.
//! Opening a message fetches nothing, so no one can tell it was opened.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

use rune::Pixels;
use serde::Deserialize;

use crate::app::{App, folder, now};
use crate::provider::domain;
use crate::tls;

const SIZE: u32 = 96;
const BYTES: usize = (SIZE * SIZE * 4) as usize;
/// How long to go before looking again where there was nothing.
const AGAIN: i64 = 30 * 86_400;
/// How many to look for in one go.
const AT_ONCE: usize = 40;

/// Domains that many people share, whose logo would say nothing about who wrote.
const SHARED: [&str; 18] = [
    "gmail.com", "googlemail.com", "icloud.com", "me.com", "mac.com", "yahoo.com", "ymail.com", "outlook.com", "hotmail.com",
    "live.com", "msn.com", "aol.com", "proton.me", "protonmail.com", "pm.me", "gmx.com", "fastmail.com", "privaterelay.appleid.com",
];

/// Whether it gives people mail, and isn't a company that writes to them.
pub fn is_personal(domain: &str) -> bool {
    SHARED.contains(&domain)
}

/// The part of a mail domain that names whose it is, as in `hbomax.com` for `mail.hbomax.com`.
pub fn site(domain: &str) -> Option<String> {
    if SHARED.contains(&domain) {
        return None;
    }
    let parts: Vec<&str> = domain.split('.').collect();
    let n = parts.len();
    if n < 2 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    // Places such as co.uk are shared too.
    let two = n > 2 && parts[n - 1].len() == 2 && ["co", "com", "org", "net", "ac", "gov", "edu"].contains(&parts[n - 2]);
    Some(parts[n - if two { 3 } else { 2 }..].join("."))
}

/// The icons a page names, the best first.
fn icons_in(html: &str, base: &str) -> Vec<String> {
    let low = html.to_ascii_lowercase();
    let mut out: Vec<(u32, String)> = Vec::new();
    for (i, _) in low.match_indices("<link") {
        let end = low[i..].find('>').map_or(low.len(), |e| i + e);
        let value = |name: &str| -> Option<&str> {
            let tag = &low[i..end];
            let at = tag.match_indices(name).map(|(n, _)| n).find(|n| {
                tag[..*n].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'') && tag[n + name.len()..].trim_start().starts_with('=')
            })?;
            let from = i + at + name.len();
            let rest = html[from..end].trim_start().strip_prefix('=')?.trim_start();
            match rest.chars().next()? {
                q @ ('"' | '\'') => rest[1..].split(q).next(),
                _ => rest.split(|c: char| c.is_whitespace()).next(),
            }
        };
        let rel = value("rel").unwrap_or_default().to_ascii_lowercase();
        let touch = rel.contains("apple-touch-icon");
        if !touch && !rel.split_whitespace().any(|r| r == "icon") {
            continue;
        }
        let Some(link) = value("href").and_then(|h| tls::join(base, &h.replace("&amp;", "&"))) else { continue };
        if link.to_ascii_lowercase().split('?').next().is_some_and(|l| l.ends_with(".svg")) {
            continue;
        }
        let size = value("sizes").and_then(|s| s.split(['x', 'X']).next()?.trim().parse::<u32>().ok()).unwrap_or(0);
        // One made for a phone's home screen is meant to be seen on its own. Huge ones are no better.
        let worth = if touch { 1000 } else { 0 } + size.min(256);
        out.push((worth, link));
    }
    out.sort_by_key(|(w, _)| std::cmp::Reverse(*w));
    out.dedup_by(|a, b| a.1 == b.1);
    out.into_iter().map(|(_, l)| l).take(3).collect()
}

/// Has the helper turn an image into plain pixels, so nothing a stranger made is decoded here.
fn plain(image: &[u8], dir: &Path) -> Option<Vec<u8>> {
    let (from, to) = (dir.join("in"), dir.join("out"));
    std::fs::write(&from, image).ok()?;
    std::fs::remove_file(&to).ok();
    let done = Command::new(crate::web::helper()?)
        .arg("icon")
        .args([&from, &to])
        .arg(SIZE.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    let bytes = std::fs::read(&to).ok()?;
    (done.success() && bytes.len() == BYTES).then_some(bytes)
}

fn logo(site: &str, dir: &Path) -> Option<Vec<u8>> {
    let mut tries = Vec::new();
    let mut home = format!("https://{site}/");
    for start in [home.clone(), format!("https://www.{site}/")] {
        if let Ok((at, kind, page)) = tls::get(&start, 600 << 10)
            && kind.contains("html")
        {
            tries = icons_in(&String::from_utf8_lossy(&page), &at);
            home = at;
            break;
        }
    }
    tries.extend(["/apple-touch-icon.png", "/favicon.ico"].iter().filter_map(|p| tls::join(&home, p)));
    tries.iter().find_map(|t| {
        let (_, kind, image) = tls::get(t, 2 << 20).ok()?;
        if kind.contains("html") || kind.contains("svg") { None } else { plain(&image, dir) }
    })
}

#[derive(Deserialize)]
struct Photo {
    emails: Vec<String>,
    file: String,
}

fn photos(dir: &Path) -> Option<Vec<(String, Vec<u8>)>> {
    let out = Command::new(crate::web::helper()?)
        .arg("faces")
        .arg(dir)
        .arg(SIZE.to_string())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let said: Vec<Photo> = serde_json::from_slice(&out.stdout).ok()?;
    let read = |f: &str| std::fs::read(dir.join(Path::new(f).file_name()?)).ok().filter(|b| b.len() == BYTES);
    Some(said.into_iter().filter_map(|p| Some((read(&p.file)?, p.emails))).flat_map(|(b, e)| e.into_iter().map(move |e| (e, b.clone()))).collect())
}

/// Two letters for someone, from their name.
pub fn initials(name: &str, address: &str) -> String {
    let first = |w: &str| w.chars().find(|c| c.is_alphanumeric());
    let words: Vec<char> = if name.contains('@') || name.trim().is_empty() {
        // A machine's address says more in its domain.
        site(domain(address)).as_deref().and_then(first).or_else(|| first(address)).into_iter().collect()
    } else {
        name.split_whitespace().filter_map(first).collect()
    };
    match words.as_slice() {
        [] => "?".into(),
        [a] => a.to_uppercase().collect(),
        [a, .., b] => a.to_uppercase().chain(b.to_uppercase()).collect(),
    }
}

/// Which of a few colours someone gets, the same one each time.
pub fn hue(address: &str) -> usize {
    (crate::provider::id("face", address) as usize) % 8
}

impl App {
    pub fn read_faces(&mut self) {
        let all = self.store.faces().unwrap_or_default();
        self.looked_for = all.iter().map(|(who, at, rgba)| (who.clone(), if rgba.is_some() { i64::MAX } else { *at })).collect();
        self.faces = all.into_iter().filter_map(|(who, _, b)| Some((who, b.filter(|b| b.len() == BYTES)?))).map(|(who, b)| (who, Pixels::from_rgba(SIZE, SIZE, b))).collect::<HashMap<_, _>>();
    }

    pub fn has_logos(&self) -> bool {
        self.store.setting("logos").as_deref() != Some("off")
    }

    pub fn has_photos(&self) -> bool {
        self.store.setting("photos").as_deref() == Some("on")
    }

    /// The picture for a sender. A person's own domain says nothing about them, so they get a logo
    /// only when the mail is from a company's machine.
    pub fn face(&self, address: &str, bulk: bool) -> Option<&Pixels> {
        let logo = || bulk.then(|| site(domain(address))).flatten().filter(|_| self.has_logos()).and_then(|s| self.faces.get(&s));
        self.faces.get(address).or_else(logo)
    }

    /// Looks for the logos of companies whose mail is here, one after another.
    pub fn look_for_logos(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| !self.looking && self.has_logos() && crate::web::can_draw()) else { return };
        let now = now();
        let mut want: Vec<String> = Vec::new();
        for m in self.mail.iter().filter(|m| m.bulk && !self.suspects.contains_key(&m.id)) {
            let Some(s) = site(domain(&m.address)) else { continue };
            let due = self.looked_for.get(&s).is_none_or(|at| at.saturating_add(AGAIN) < now);
            if due && !want.contains(&s) {
                want.push(s);
            }
        }
        for s in self.feed_sites().iter().filter_map(|h| site(h)) {
            if self.looked_for.get(&s).is_none_or(|at| at.saturating_add(AGAIN) < now) && !want.contains(&s) {
                want.insert(0, s);
            }
        }
        want.truncate(AT_ONCE);
        let Some(dir) = folder().map(|d| d.join("logos")).filter(|_| !want.is_empty()) else { return };
        self.looking = true;
        std::thread::spawn(move || {
            std::fs::create_dir_all(&dir).ok();
            for s in want {
                let found = logo(&s, &dir);
                handle.update(move |app, _| {
                    app.store.set_face(&s, found.as_deref()).ok();
                    app.looked_for.insert(s.clone(), if found.is_some() { i64::MAX } else { crate::app::now() });
                    if let Some(b) = found {
                        app.faces.insert(s, Pixels::from_rgba(SIZE, SIZE, b));
                    }
                });
            }
            std::fs::remove_dir_all(&dir).ok();
            handle.update(|app, _| app.looking = false);
        });
    }

    /// Asks macOS for the photos in Contacts, or drops them.
    pub fn use_photos(&mut self, on: bool) {
        self.store.set_setting("photos", if on { "on" } else { "off" }).ok();
        self.store.drop_photos().ok();
        self.read_faces();
        let Some(handle) = self.handle.clone().filter(|_| on) else { return };
        let Some(dir) = folder().map(|d| d.join("photos")) else { return };
        std::thread::spawn(move || {
            std::fs::create_dir_all(&dir).ok();
            let found = photos(&dir);
            std::fs::remove_dir_all(&dir).ok();
            handle.update(move |app, _| match found {
                Some(all) => {
                    app.store.together(|s| all.iter().try_for_each(|(who, b)| s.set_face(who, Some(b)))).ok();
                    app.read_faces();
                    app.say(&format!("Using {} from Contacts", crate::app::plural(all.len(), "photo")));
                }
                None => {
                    app.store.set_setting("photos", "off").ok();
                    app.say("macOS didn’t let Letters see Contacts. You can allow it in System Settings, under Privacy & Security");
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sender_is_known_by_their_site_and_initials() {
        assert_eq!(site("mail.hbomax.com").as_deref(), Some("hbomax.com"));
        assert_eq!(site("news.shop.co.uk").as_deref(), Some("shop.co.uk"));
        assert_eq!((site("gmail.com"), site("localhost")), (None, None));
        assert_eq!(initials("Dana Q. Whitlock", "d@a.test"), "DW");
        assert_eq!(initials("no-reply@mail.vantage.test", "no-reply@mail.vantage.test"), "V");
        assert_eq!((initials("GitHub", "x@github.com"), initials("", "")), ("G".into(), "?".into()));
    }

    #[test]
    fn the_best_icon_on_a_page_comes_first() {
        let html = r#"<LINK REL="icon" href=/small.png sizes="32x32"><link rel='shortcut icon' href='//cdn.test/f.ico'>
            <link href="touch.png?a=1&amp;b=2" rel="apple-touch-icon" sizes=180x180><link rel="icon" href="/v.svg"><link rel=stylesheet href=/a.css><link rel="mask-icon" href="/m.png">"#;
        assert_eq!(icons_in(html, "https://a.test/x/"), ["https://a.test/x/touch.png?a=1&b=2", "https://a.test/small.png", "https://cdn.test/f.ico"]);
        assert!(icons_in("<link rel=icon href=\"é", "https://a.test/").len() <= 1);
    }
}
