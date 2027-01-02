//! What a message is about, at a glance: a price that moved, a bill, a code, a package, an event or a file, as
//! something to press on its row in the list.

use rune::{Color, El, Icon, Tx, el, icon, row, text};

use crate::app::{App, Row, now};
use crate::shelf::is_worth;
use crate::sorts::Sort;
use crate::store::Mail;
use crate::tabs::Tab;
use crate::theme::{Theme, font, icons};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bit {
    /// A price that went up or down, and by how much.
    Move(bool, String),
    /// Something that's back up, or down.
    State(bool),
    /// So much off.
    Off(String),
    /// What something came to.
    Sum(String),
    /// A bill: what it comes to, and when it's due.
    Bill(i64, String, Option<i64>),
    Code(i64, String),
    /// A package: how it's going, how far it is, and its page with the carrier.
    Box { going: String, state: &'static str, url: Option<String> },
    /// An event, and whether it was called off.
    When(i64, bool),
    File(i64, String),
    More(usize),
}

impl Bit {
    /// Whether there's room for words after it.
    pub fn is_short(&self) -> bool {
        matches!(self, Self::Move(..) | Self::State(_) | Self::Off(_) | Self::Sum(_))
    }
}

/// A number with a percent sign after it, and where it starts.
fn percent(s: &str) -> Option<(usize, String)> {
    let end = s.find('%')?;
    let digits = s[..end].bytes().rev().take_while(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')).count();
    let n = s[end - digits..end].trim_matches(['.', ',']);
    (!n.is_empty() && n.len() <= 7).then(|| (end - digits, format!("{n}%")))
}

/// Whether a subject says a price moved, which way and by how much.
pub fn moved(subject: &str) -> Option<(bool, String)> {
    let s = subject.to_lowercase();
    let says = |all: &[&str]| all.iter().any(|w| s.contains(w));
    if !says(&["price", "stock", "share", "coin", "crypto", "market", "portfolio", "trading", "index"]) || says(&["% off", "sale", "save ", "discount"]) {
        return None;
    }
    let (at, pct) = percent(&s)?;
    let down = says(&["↘", "↓", "▼", "📉"]) || [" down", " fell", " falls", " dropped", " drops", " lost", " sank", " slid"].iter().any(|w| s[..at].contains(w)) || s[..at].trim_end().ends_with(['-', '−']);
    let up = says(&["↗", "↑", "▲", "📈"]) || [" up", " rose", " rises", " gained", " gains", " jumped", " climbed", " soared"].iter().any(|w| s[..at].contains(w)) || s[..at].trim_end().ends_with('+');
    // Said both ways, it's anyone's guess.
    (down != up).then_some((up, pct))
}

/// How much an offer takes off.
pub fn off(said: &str) -> Option<String> {
    let s = said.to_lowercase();
    let at = s.find("% off")?;
    percent(&s[..=at]).map(|(_, p)| format!("{p} off"))
}

/// What a message that isn't from a person says by itself. It doesn't change, so it's read once.
fn read(m: &Mail, sort: Option<Sort>) -> Option<Bit> {
    if let Some((up, pct)) = moved(&m.subject) {
        return Some(Bit::Move(up, pct));
    }
    match sort {
        Some(Sort::Systems | Sort::Updates) => crate::closes::state(&m.subject).map(|(up, _)| Bit::State(up)),
        Some(Sort::Offers | Sort::Letters) => off(&format!("{} {}", m.subject, m.snippet)).map(Bit::Off),
        Some(Sort::Orders | Sort::Bills) => crate::money::amount(&format!("{}\n{}", m.subject, m.snippet)).map(Bit::Sum),
        _ => None,
    }
}

impl App {
    /// What to show on each row, given the newest message in each.
    pub fn glance(&self, rows: &mut [Row], newest: &[&Mail]) {
        if !self.prefs.glance {
            return;
        }
        // A scam's sums and files aren't for pressing.
        let junky = self.is_junky();
        let now = now();
        self.know_files(newest);
        let (files, mut read_) = (self.attached.borrow(), self.glanced.borrow_mut());
        let bills: std::collections::HashMap<i64, &crate::money::Bill> = self.bills.iter().map(|b| (b.id, b)).collect();
        let boxes: std::collections::HashMap<i64, &crate::money::Delivery> = self.boxes.iter().map(|b| (b.id, b)).collect();
        for (r, m) in rows.iter_mut().zip(newest) {
            let mut out: Vec<Bit> = Vec::new();
            if let Some(i) = self.invites.get(&m.id).filter(|_| !junky) {
                out.extend(i.begins.map(|at| Bit::When(at, i.cancelled)));
            } else if let Some(b) = boxes.get(&m.id).filter(|_| !junky) {
                out.push(Bit::Box { going: b.going(now), state: b.state, url: b.tracking.as_ref().map(|t| t.1.clone()) });
            } else if let Some((b, sum)) = bills.get(&m.id).filter(|_| !junky).and_then(|b| Some((b, b.amount.clone()?))) {
                out.push(Bit::Bill(m.id, sum, b.due));
            } else if r.tab != Tab::People {
                let key = (r.sort, m.subject.len(), m.snippet.len());
                let said = match read_.get(&m.id) {
                    Some((k, b)) if *k == key => b.clone(),
                    _ => {
                        let b = read(m, r.sort);
                        read_.insert(m.id, (key, b.clone()));
                        b
                    }
                };
                // Codes don't last, so they're only offered while they might work.
                let code = (!junky && r.sort == Some(Sort::SignIns) && m.received > now - crate::codes::LASTS && !self.used_codes.contains(&m.id)).then(|| crate::codes::find(&m.subject, &m.snippet)).flatten();
                out.extend(code.map(|c| Bit::Code(m.id, c)).or(said).filter(|b| !junky || matches!(b, Bit::Move(..))));
            }
            if !junky && let Some(names) = files.get(&m.id) {
                let good: Vec<&String> = names.iter().filter(|n| is_worth(n, m.bulk)).collect();
                let room = if out.is_empty() { 2 } else { 1 };
                out.extend(good.iter().take(room).map(|n| Bit::File(m.id, (*n).clone())));
                if good.len() > room {
                    out.push(Bit::More(good.len() - room));
                }
            }
            r.bits = out;
        }
    }

    /// Finds which files came with messages that haven't been asked about before.
    fn know_files(&self, of: &[&Mail]) {
        let mut known = self.attached.borrow_mut();
        let new: Vec<i64> = of.iter().map(|m| m.id).filter(|id| !known.contains_key(id)).collect();
        if new.is_empty() {
            return;
        }
        let with = self.store.files_of(&new).unwrap_or_default();
        known.extend(new.into_iter().map(|id| (id, Vec::new())));
        known.extend(with);
    }
}

/// How much taller a row is for what's on it. What a machine sent shows it in place of how it begins.
pub fn taller(app: &App, r: &Row) -> f32 {
    if r.tab == Tab::People && !r.bits.is_empty() && !app.prefs.compact { 28.0 } else { 0.0 }
}

fn pill(c: Color, glyph: Option<&'static Icon>, said: String, strong: f32) -> El {
    row().h(23.0).min_w(0.0).px(8.0).gap(5.0).items_center().radius(7.5).fill(c.alpha(strong))
        .children(glyph.map(|g| icon(g, 14.0).color(c)))
        .child(text(said).font(font(12.0, 650.0)).color(c).truncate().min_w(0.0))
}

/// A bit as something to look at, and to press if there's something to do with it.
fn chip(t: &Theme, r: &Row, i: usize, b: &Bit) -> El {
    let (from, thread) = (r.address.clone(), r.thread);
    let tint = if t.dark { 0.2 } else { 0.11 };
    let c = |light: u32, dark: u32| t.readable(Color::srgb(if t.dark { dark } else { light }));
    let (green, blue, violet, amber, plain) = (c(0x1A7A56, 0x5FD3A0), c(0x2459C9, 0x8DB4FF), c(0x7C3FB5, 0xC7A2FF), c(0x98560F, 0xF0B35E), t.soft);
    let key = format!("bit-{}-{i}", r.key);
    let press = |e: El, name: String, tip: &str| e.key(key.clone()).role("button").label(name).help(tip.to_string()).focusable(true).hover_brightness(if t.dark { 1.18 } else { 0.94 }).press_scale(0.94);
    match b {
        Bit::Move(up, pct) => {
            let e = pill(if *up { green } else { t.readable(t.danger) }, Some(if *up { &icons::RISE } else { &icons::FALL }), pct.clone(), tint);
            let said = format!("{} {pct}", if *up { "Up" } else { "Down" });
            if r.mess.is_some() {
                return e.label(said);
            }
            press(e, format!("{said}. Show every alert from {}", r.name), "Shows every alert from them").on_press(move |s: &mut App, tx: &mut Tx| if !s.picked_instead(thread, tx) { s.filter(Some(from.clone()), tx) })
        }
        Bit::State(up) => pill(if *up { green } else { t.readable(t.danger) }, Some(if *up { &icons::TICK } else { &icons::BUG }), if *up { "Working again" } else { "Down" }.into(), tint),
        Bit::Off(s) => pill(c(0xB02A78, 0xFF9CCB), Some(&icons::TAG), s.clone(), tint),
        Bit::Sum(s) => pill(green, None, s.clone(), tint),
        Bit::Bill(id, sum, due) => {
            let id = *id;
            let days = due.map(|d| d.div_euclid(86_400) - crate::purse::today());
            let when = match days { None => String::new(), Some(n) if n < 0 => " · late".into(), Some(0) => " · due today".into(), Some(1) => " · due tomorrow".into(), Some(n) => format!(" · due in {n} days") };
            let c = if days.is_some_and(|n| n < 2) { t.readable(t.danger) } else { green };
            row().gap(5.0).min_w(0.0).child(pill(c, Some(&icons::MONEY), format!("{sum}{when}"), tint))
                .child(press(pill(t.text, None, "Paid".into(), 0.08), format!("Mark {} paid", r.name), "Takes it off what’s due").on_press(move |s: &mut App, tx: &mut Tx| {
                    if s.picked_instead(thread, tx) {
                        return;
                    }
                    s.done_with("Bill", id);
                    s.find_money();
                    s.list();
                    s.done("Marked as paid");
                }))
        }
        Bit::Code(id, code) => {
            let (id, code) = (*id, code.clone());
            let shown = crate::codes::spaced(&code);
            press(pill(blue, Some(&icons::KEY), format!("{shown}  Copy"), tint + 0.05), format!("Copy {shown}"), "Copies the code").on_press(move |s: &mut App, tx: &mut Tx| if !s.picked_instead(thread, tx) { s.copy_code(id, &code, tx) })
        }
        Bit::Box { going, state, url } => {
            let way = el().w(54.0).child(crate::hero::way(t, state));
            let e = row().h(23.0).min_w(0.0).px(8.0).gap(8.0).items_center().radius(7.5).fill(amber.alpha(tint)).child(way).child(text(going.clone()).font(font(12.0, 650.0)).color(amber).truncate().min_w(0.0));
            match url.clone() {
                Some(url) => press(e, format!("Track: {going}"), "Opens the carrier’s page").on_press(move |s: &mut App, tx: &mut Tx| if !s.picked_instead(thread, tx) { tx.open_url(&url).ok(); }),
                None => e,
            }
        }
        Bit::When(at, off) => {
            let at = *at;
            let said = crate::agenda::said(at, at, false);
            let said = said.split(" – ").next().unwrap_or(&said).to_string();
            if *off {
                return pill(t.readable(t.danger), Some(&icons::CALENDAR), "Called off".into(), tint);
            }
            press(pill(violet, Some(&icons::CALENDAR), said.clone(), tint), format!("Show {said} in your calendar"), "Shows that day in your calendar").on_press(move |s: &mut App, tx: &mut Tx| {
                if s.picked_instead(thread, tx) {
                    return;
                }
                s.open_agenda(tx);
                s.turn_agenda(crate::agenda::View::Day, at);
            })
        }
        Bit::File(id, name) => {
            let (id, want, runs) = (*id, name.clone(), crate::files::runs(name));
            let e = row().h(23.0).min_w(0.0).max_w(170.0).pl(5.0).pr(8.0).gap(6.0).items_center().radius(7.5).fill(t.field)
                .child(crate::hero::page_of(name, 13.0, 16.0)).child(text(name.clone()).font(font(12.0, 550.0)).color(t.text).truncate().min_w(0.0));
            press(e, format!("{} {name}", if runs { "Save" } else { "Open" }), if runs { "Saves it to Downloads" } else { "Opens it" })
                .on_press(move |s: &mut App, tx: &mut Tx| if !s.picked_instead(thread, tx) { s.fetch_files(id, if runs { crate::files::Want::Save(want.clone()) } else { crate::files::Want::Open(want.clone()) }) })
        }
        Bit::More(n) => pill(plain, None, format!("+{n}"), 0.1),
    }
}

/// Everything there is to show on a row.
pub fn bits(t: &Theme, r: &Row) -> Vec<El> {
    r.bits.iter().enumerate().map(|(i, b)| chip(t, r, i, b)).collect()
}

/// The one that says most, small enough for the end of a line when rows are short.
pub fn brief(t: &Theme, r: &Row) -> Option<El> {
    let b = r.bits.iter().find(|b| !matches!(b, Bit::File(..) | Bit::More(_) | Bit::Box { .. }))?;
    let b = match b {
        Bit::Bill(_, sum, _) => Bit::Sum(sum.clone()),
        b => b.clone(),
    };
    Some(chip(t, r, 0, &b).h(18.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_that_moved_says_which_way() {
        let of = |s: &str| moved(s).map(|(up, p)| format!("{}{p}", if up { '+' } else { '-' }));
        assert_eq!(of("Price Alert: Pepe (PEPE) is Down ↘5.33%").as_deref(), Some("-5.33%"));
        assert_eq!(of("Price alert: Bitcoin is up 4%").as_deref(), Some("+4%"));
        assert_eq!(of("Your stocks rose 1.25% today").as_deref(), Some("+1.25%"));
        assert_eq!(of("ACME share price: -3.1%").as_deref(), Some("-3.1%"));
        for no in ["Prices down 50% off everything", "Stock up and save 20%", "Price drop on shoes", "Battery is down to 10%", "%", "stock %", "Market up and down 5%"] {
            assert_eq!(of(no), None, "{no}");
        }
    }

    #[test]
    fn an_offer_says_how_much_is_off() {
        assert_eq!(off("Last chance: 70% OFF lifetime storage").as_deref(), Some("70% off"));
        assert_eq!(off("½ price, or 12.5% off").as_deref(), Some("12.5% off"));
        assert!(off("% off").is_none() && off("Half off").is_none());
    }
}
