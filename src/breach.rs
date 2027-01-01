//! Breaches at the companies that write to you. The list of every known breach is public, so it's fetched
//! whole and compared here: neither your addresses nor who writes to you leaves this Mac.

use std::collections::{HashMap, HashSet};

use rune::{El, Tx, col, icon, row, text};
use serde::{Deserialize, Serialize};

use crate::app::{App, Page, now, plural};
use crate::pages::{button, group, soft};
use crate::theme::{Theme, font, icons};
use crate::wary::owner;

const FROM: &str = "https://haveibeenpwned.com/api/v3/breaches";
pub const SITE: &str = "https://haveibeenpwned.com/";
const WEEK: i64 = 7 * 86_400;

/// One breach, as the list has it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Breach {
    pub name: String,
    pub title: String,
    pub domain: String,
    /// Days, as 2026-12-30, so they sort as they're written.
    pub breach_date: String,
    pub added_date: String,
    pub data_classes: Vec<String>,
    #[serde(skip_serializing)]
    pub is_fabricated: bool,
    #[serde(skip_serializing)]
    pub is_spam_list: bool,
    #[serde(skip_serializing)]
    pub is_retired: bool,
}

#[derive(Default)]
pub struct Breaches {
    /// The newest first, with how many messages there are from each company.
    pub found: Vec<(Breach, usize)>,
    pub checked: Option<i64>,
    pub busy: bool,
    pub trouble: Option<String>,
}

/// Reads the list, without what isn't one company's breach.
pub fn read(json: &[u8]) -> Result<Vec<Breach>, String> {
    let all: Vec<Breach> = serde_json::from_slice(json).map_err(|_| "Have I Been Pwned sent something Letters can’t read.".to_string())?;
    Ok(all.into_iter().filter(|b| !b.domain.is_empty() && !b.is_fabricated && !b.is_spam_list && !b.is_retired).collect())
}

/// The breaches at companies that have written, the newest first.
pub fn at_ones_own(all: Vec<Breach>, wrote: &HashMap<String, usize>) -> Vec<(Breach, usize)> {
    let mut out: Vec<_> = all.into_iter().filter_map(|b| wrote.get(&owner(&b.domain)).map(|n| (b, *n))).collect();
    out.sort_by(|a, b| b.0.breach_date.cmp(&a.0.breach_date).then_with(|| a.0.title.cmp(&b.0.title)));
    out
}

/// 2026-12-30 as Dec 30, 2026.
fn day(s: &str) -> String {
    let p: Vec<i64> = s.split(['-', 'T']).take(3).filter_map(|n| n.parse().ok()).collect();
    let [y, m, d] = p[..] else { return s.into() };
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    usize::try_from(m - 1).ok().and_then(|i| MONTHS.get(i)).map_or_else(|| s.into(), |m| format!("{m} {d}, {y}"))
}

impl App {
    pub fn read_breaches(&mut self) {
        self.breaches.checked = self.store.setting("breaches at").and_then(|s| s.parse().ok()).filter(|t| *t > 0);
        let kept: Vec<Breach> = self.store.setting("breaches").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let done = self.breaches_done();
        self.breaches.found = at_ones_own(kept, &self.companies()).into_iter().filter(|(b, _)| !done.contains(&b.name)).collect();
    }

    fn breaches_done(&self) -> HashSet<String> {
        self.store.setting("breaches done").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Who has written, by the site their address is at. Not people's own mail services, unless one is yours.
    fn companies(&self) -> HashMap<String, usize> {
        let mut out = HashMap::new();
        for (address, n) in self.store.senders().unwrap_or_default() {
            let d = crate::provider::domain(&address).to_lowercase();
            if !crate::faces::is_personal(&d) {
                *out.entry(owner(&d)).or_default() += n;
            }
        }
        for a in self.in_sight() {
            out.entry(owner(crate::provider::domain(&a.email))).or_insert(0);
        }
        out
    }

    /// Fetches the list and compares it.
    pub fn check_breaches(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| !self.breaches.busy) else { return };
        self.breaches.busy = true;
        self.breaches.trouble = None;
        std::thread::spawn(move || {
            let got = crate::tls::get(FROM, 24 << 20).map_err(|e| format!("Couldn’t reach Have I Been Pwned: {e}")).and_then(|(_, _, b)| read(&b));
            handle.update(move |s, _| s.took_breaches(got));
        });
    }

    pub fn took_breaches(&mut self, got: Result<Vec<Breach>, String>) {
        self.breaches.busy = false;
        match got {
            Ok(all) => {
                let first = self.breaches.checked.is_none();
                let had: HashSet<String> = self.breaches.found.iter().map(|(b, _)| b.name.clone()).collect();
                self.store.set_setting("breaches", &serde_json::to_string(&all).unwrap_or_default()).ok();
                self.store.set_setting("breaches at", &now().to_string()).ok();
                self.read_breaches();
                let new: Vec<&Breach> = self.breaches.found.iter().map(|(b, _)| b).filter(|b| !had.contains(&b.name)).collect();
                // The first look is on the screen already. After that a new one is worth saying.
                if let ([b, ..], false) = (new.as_slice(), first) {
                    let what = if new.len() == 1 { format!("{} had a breach", b.title) } else { format!("{} and {} had breaches", b.title, plural(new.len() - 1, "other")) };
                    self.say(&what);
                    if self.tells() && !cfg!(test) {
                        rune_notify::post(&rune_notify::Notification::new("breach".to_string(), what).body("Change your password there. More under Privacy, Breaches"));
                    }
                }
            }
            Err(why) => self.breaches.trouble = Some(why),
        }
    }

    /// Looks again each week, once someone has asked for it.
    pub fn breaches_if_due(&mut self, now: i64) {
        if self.breaches.checked.is_some_and(|t| now - t > WEEK) {
            self.check_breaches();
        }
    }

    pub fn stop_breaches(&mut self) {
        self.store.set_setting("breaches at", "0").ok();
        self.store.set_setting("breaches", "").ok();
        self.breaches = Breaches::default();
        self.say("Letters won’t look for breaches");
    }

    fn done_with_breach(&mut self, name: &str) {
        let mut done = self.breaches_done();
        done.insert(name.into());
        self.store.set_setting("breaches done", &serde_json::to_string(&done).unwrap_or_default()).ok();
        self.breaches.found.retain(|(b, _)| b.name != name);
    }

    pub fn is_at_breaches(&self) -> bool {
        self.page == Page::Guard && self.guard.tab == crate::guard::Tab::Breaches
    }
}

pub fn view(app: &App, t: &Theme, hair: f32, body: El, tabs: El) -> El {
    let b = &app.breaches;
    let head = match (b.checked, b.found.len()) {
        (None, _) => "Has a company you use been breached?".to_string(),
        (_, 0) => "Nothing left to look at".into(),
        (_, 1) => "1 breach to look at".into(),
        (_, n) => format!("{n} breaches to look at"),
    };
    let mut out = body.child(crate::hero::top(app, crate::hero::Scene::Privacy, "Privacy", head)).child(tabs)
        .child(soft(t, "Letters gets the public list of known breaches and compares it, on this Mac, with who writes to you. It sends nothing about you. A company on it may not have lost your details, but it’s a good reason to change your password there."));
    out = out.child(row().w_full().gap(8.0).flex_wrap().items_center()
        .child(button(t, "breach-check", if b.busy { "Checking…" } else { "Check Now" }, b.checked.is_none()).on_press(|s: &mut App| s.check_breaches()))
        .children(b.checked.is_some().then(|| button(t, "breach-stop", "Stop Checking", false).on_press(|s: &mut App| s.stop_breaches())))
        .child(button(t, "breach-site", "Look Up an Address There", false).help("Opens haveibeenpwned.com, which says whether an address itself was in one").on_press(|_: &mut App, tx: &mut Tx| { tx.open_url(SITE).ok(); })));
    if let Some(why) = &b.trouble {
        out = out.child(text(why.clone()).role("alert").font(font(13.0, 500.0)).color(t.danger).wrap().w_full());
    }
    let lines: Vec<El> = b.found.iter().take(80).enumerate().map(|(i, (x, n))| {
        let (done, more) = (x.name.clone(), format!("{SITE}Breach/{}", x.name));
        let lost = x.data_classes.iter().take(5).map(|s| if s.starts_with("IP ") { s.clone() } else { s.to_lowercase() }).collect::<Vec<_>>().join(", ");
        let has = x.data_classes.iter().any(|c| c.to_lowercase().contains("password"));
        row().key(format!("breach-{i}")).w_full().px(14.0).py(11.0).gap(12.0).items_center()
            .child(icon(&icons::SHIELD, 18.0).color(if has { t.danger } else { t.soft }))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(format!("{}, {}", x.title, day(&x.breach_date))).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("Lost: {lost}")).font(font(12.5, 400.0)).color(t.soft).wrap().w_full())
                .child(text(if *n == 0 { "Where one of your addresses is".into() } else { format!("{} from them here", plural(*n, "message")) }).font(font(12.5, 400.0)).color(t.soft)))
            .child(button(t, &format!("breach-more-{i}"), "Read More", false).on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&more).ok(); }))
            .child(button(t, &format!("breach-done-{i}"), "Done", false).on_press(move |s: &mut App| s.done_with_breach(&done)))
    }).collect();
    if !lines.is_empty() {
        out = out.child(group(t, hair, lines));
    }
    let when = b.checked.map(|at| format!("Checked {}. ", crate::ui::when(at))).unwrap_or_default();
    out.child(soft(t, &format!("{when}The list is from Have I Been Pwned, haveibeenpwned.com, and Letters looks again each week once you’ve checked.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_breaches_at_ones_own_companies_are_shown() {
        let json = r#"[{"Name":"Old","Title":"Boot Shop","Domain":"bootshop.test","BreachDate":"2019-02-03","AddedDate":"2019-03-01T00:00:00Z","DataClasses":["Passwords"],"IsFabricated":false},
            {"Name":"New","Title":"Desert Power","Domain":"www.desertpower.test","BreachDate":"2026-11-30","DataClasses":["Email addresses"],"Extra":1},
            {"Name":"Fake","Domain":"bootshop.test","IsFabricated":true},{"Name":"List","Domain":"","IsSpamList":true},{"Name":"Else","Domain":"else.test"}]"#;
        let all = read(json.as_bytes()).unwrap();
        assert_eq!(all.len(), 3);
        let mine = HashMap::from([("bootshop.test".to_string(), 4), ("desertpower.test".to_string(), 2)]);
        assert_eq!(at_ones_own(all, &mine).iter().map(|(b, n)| (b.name.as_str(), *n)).collect::<Vec<_>>(), [("New", 2), ("Old", 4)]);
        assert!(read(b"<html>").is_err());
        assert_eq!(day("2019-02-03"), "Feb 3, 2019");
    }

    /// Fetches the real list. Says how many, and nothing about anyone.
    #[test]
    #[ignore = "uses the network"]
    fn the_real_list_is_read() {
        let (_, _, b) = crate::tls::get(FROM, 24 << 20).unwrap();
        let all = read(&b).unwrap();
        println!("{} bytes, {} breaches, newest {:?}", b.len(), all.len(), all.iter().map(|b| &b.breach_date).max());
        assert!(all.len() > 300);
    }
}
