//! The week, looked back on: how much came, who it was from, what's never opened, and whether the
//! lists someone left have stopped. And mail that arrives at set hours instead of as it comes.

use std::collections::HashMap;

use rune::{El, PopupItem, PopupMenu, Tx, col, el, icon, row, text};

use crate::app::{App, Page, now, plural};
use crate::home::wide;
use crate::pages::{button, group, soft, title, words};
use crate::store::{Change, Mail};
use crate::theme::{Theme, font, icons};

const DAY: i64 = 86_400;
const GRACE: i64 = 10 * DAY;

/// Someone whose mail came, and how much of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub address: String,
    pub name: String,
    pub n: usize,
    /// The newest of it.
    pub id: i64,
}

/// A list that was left, and how much it has sent since it should have stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub address: String,
    pub at: i64,
    pub since: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Week {
    /// How much came on each of the last seven days, today last.
    pub days: [usize; 7],
    pub people: usize,
    pub answered: usize,
    pub moved: usize,
    pub by_itself: usize,
    pub wrote: Vec<Sender>,
    pub never: Vec<Sender>,
    pub left: Vec<Left>,
}

/// The start of the day a time is in, here.
fn midnight(at: i64) -> i64 {
    let t = rune::LocalTime::at(at * 1000);
    at - i64::from(t.hour * 3600 + t.minute * 60 + t.second)
}

/// The last time an hour came around.
pub fn last(hour: i64, now: i64) -> i64 {
    let today = midnight(now) + hour * 3600;
    if today <= now { today } else { midnight(midnight(now) - DAY / 2) + hour * 3600 }
}

fn senders<'a>(all: impl Iterator<Item = &'a Mail>) -> Vec<Sender> {
    let mut by: HashMap<&str, Sender> = HashMap::new();
    for m in all {
        // The newest comes first, so its name and message are the ones kept.
        by.entry(&m.address).or_insert_with(|| Sender { address: m.address.clone(), name: m.name.clone(), n: 0, id: m.id }).n += 1;
    }
    let mut out: Vec<Sender> = by.into_values().collect();
    out.sort_by(|a, b| b.n.cmp(&a.n).then_with(|| a.address.cmp(&b.address)));
    out
}

impl App {
    pub fn open_week(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Week, tx);
        self.activity = self.store.logged().unwrap_or_default();
        self.look_back(now());
    }

    pub fn look_back(&mut self, now: i64) {
        let all = self.store.since(now - 30 * DAY).unwrap_or_default();
        let start = midnight(now) - 6 * DAY;
        let mut w = Week::default();
        let own = self.all_own();
        let came = |m: &&Mail| !own.has(&m.account, &m.address);
        for m in all.iter().filter(|m| m.received >= start) {
            if !came(&m) {
                w.answered += 1;
                continue;
            }
            w.days[usize::try_from((m.received - start) / DAY).unwrap_or(0).min(6)] += 1;
            w.people += usize::from(!m.bulk);
        }
        for l in self.activity.iter().filter(|l| l.at >= start && !l.undone && matches!(l.change, Change::Archive | Change::Trash | Change::Junk)) {
            *(if l.who == "You" { &mut w.moved } else { &mut w.by_itself }) += l.ids.len();
        }
        w.wrote = senders(all.iter().filter(|m| m.received >= start && !m.bulk).filter(came));
        w.wrote.truncate(5);
        // Three or more in a month with none opened. People, and anyone always wanted, aren't in it.
        let opened: std::collections::HashSet<&str> = all.iter().filter(|m| m.seen).map(|m| m.address.as_str()).collect();
        w.never = senders(all.iter().filter(|m| m.bulk && !opened.contains(m.address.as_str()) && !self.watched.contains(&m.address) && !self.is_blocked(&m.address)).filter(came));
        w.never.retain(|s| s.n >= 3);
        w.never.truncate(8);
        // Lists are given ten days to stop, about what the law in the US allows them.
        w.left = self.store.left().unwrap_or_default().into_iter().map(|(address, at)| {
            let since = all.iter().filter(|m| m.address == address && m.received > at + GRACE).count();
            Left { address, at, since }
        }).collect();
        self.week = w;
    }

    // Mail at set hours

    /// Whether a message is waiting for the hour its category arrives at.
    pub fn is_coming(&self, m: &Mail, now: i64) -> bool {
        if self.prefs.arrives.is_empty() || !m.bulk {
            return false;
        }
        let Some(hour) = self.sort_of(m).and_then(|s| self.prefs.arrives.get(s.word())) else { return false };
        m.received > last(*hour, now) && !self.watched.contains(&m.address)
    }

    /// How much is waiting for its hour, and the next one that comes.
    pub fn coming(&self, now: i64) -> Option<(usize, i64)> {
        if self.prefs.arrives.is_empty() {
            return None;
        }
        let waiting: Vec<i64> = self.mail.iter().filter(|m| self.is_coming(m, now)).filter_map(|m| self.sort_of(m).and_then(|s| self.prefs.arrives.get(s.word())).copied()).collect();
        let next = waiting.iter().map(|h| last(*h, now) + DAY).min()?;
        Some((waiting.len(), next))
    }

    /// Whether an hour mail arrives at came around between two times.
    pub fn is_delivered(&self, was: i64, now: i64) -> bool {
        self.prefs.arrives.values().any(|h| last(*h, now) > was)
    }

    /// A category's hour, picked from a list.
    pub fn pick_hour(word: String, name: &str, anchor: &str, now: Option<i64>, tx: &mut Tx) {
        let menu = [(-1, "As it comes"), (7, "7 AM"), (12, "Noon"), (17, "5 PM"), (20, "8 PM")].iter()
            .fold(PopupMenu::new().item(PopupItem::new("name", format!("{name} arrive")).enabled(false)).separator(), |m, (h, l)| m.item(PopupItem::new(format!("={h}"), *l).checked(now.unwrap_or(-1) == *h)));
        tx.popup_menu(menu, anchor, move |s: &mut App, picked, tx| {
            if let Some(h) = picked.and_then(|p| p.strip_prefix('=')).and_then(|h| h.parse::<i64>().ok()) {
                s.prefer(|p| {
                    if h < 0 { p.arrives.remove(&word); } else { p.arrives.insert(word.clone(), h); }
                }, tx);
                s.refresh();
            }
        });
    }
}

/// An hour as people say it.
pub fn hour(h: i64) -> &'static str {
    match h {
        7 => "7 AM",
        12 => "Noon",
        17 => "5 PM",
        20 => "8 PM",
        _ => "As it comes",
    }
}

pub fn page(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let w = &app.week;
    let came: usize = w.days.iter().sum();
    let most = w.days.iter().copied().max().unwrap_or(0).max(1);
    let start = midnight(now()) - 6 * DAY;
    let mut body = col().w_full().gap(10.0)
        .child(text("Your week").font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, format!("{} came, {} from people", plural(came, "message"), w.people), 21.0, 700.0));
    // One bar a day, today in full colour.
    body = body.child(row().w_full().h(150.0).px(16.0).pt(14.0).pb(10.0).gap(10.0).radius(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).items_end().children(w.days.iter().enumerate().map(|(i, n)| {
        let d = rune::LocalTime::at((start + i as i64 * DAY + DAY / 2) * 1000);
        col().grow(1.0).flex_basis(0.0).h_full().justify_end().items_center().gap(5.0)
            .child(text(n.to_string()).font(font(12.0, 600.0)).color(t.text))
            .child(el().w_frac(0.62).h((*n as f32 / most as f32 * 78.0).max(3.0)).radius(4.0).fill(t.accent.alpha(if i == 6 { 1.0 } else { 0.45 })))
            .child(text(format!("{} {}", crate::ui::month(d.month), d.day)).font(font(11.5, 500.0)).color(t.soft))
    })));
    body = body.child(soft(t, &format!("You sent {} and moved {}. Rules and tidying moved {}.", plural(w.answered, "message"), w.moved, w.by_itself)));
    let line = |i: usize, kind: &str, s: &Sender, about: String| {
        let who = s.address.clone();
        row().key(format!("{kind}-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
            .child(crate::ui::avatar(app, &s.address, &s.name, kind != "wrote", 30.0))
            .child(col().key(format!("{kind}-open-{i}")).role("button").label(format!("Everything with {}", s.name)).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                .child(text(s.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(about).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())
                .on_press(move |a: &mut App, tx: &mut Tx| a.open_person(&who, tx)))
    };
    if !w.wrote.is_empty() {
        body = body.child(title(t, &icons::PEOPLE, "Wrote to you most")).child(group(t, hair, w.wrote.iter().enumerate().map(|(i, s)| line(i, "wrote", s, plural(s.n, "message"))).collect()));
    }
    if !w.never.is_empty() {
        body = body.child(title(t, &icons::HOURGLASS, "You haven’t opened these in a month")).child(group(t, hair, w.never.iter().enumerate().map(|(i, s)| {
            let (id, who) = (s.id, s.address.clone());
            let can = app.store.extra(s.id).leave.is_some();
            line(i, "never", s, format!("{} · {}", plural(s.n, "message"), s.address))
                .children(can.then(|| button(t, &format!("never-leave-{i}"), "Unsubscribe", false).on_press(move |a: &mut App, tx: &mut Tx| {
                    a.leave_list(id, tx);
                    a.look_back(now());
                })))
                .child(button(t, &format!("never-block-{i}"), "Block", false).on_press(move |a: &mut App, tx: &mut Tx| {
                    a.block_now(&[who.clone()], false, tx);
                    a.look_back(now());
                }))
        }).collect()));
    }
    if !w.left.is_empty() {
        let mut left: Vec<&Left> = w.left.iter().collect();
        left.sort_by_key(|l| std::cmp::Reverse((l.since, l.at)));
        body = body.child(title(t, &icons::OUT, "Lists you left")).child(group(t, hair, left.into_iter().enumerate().map(|(i, l)| {
            let who = l.address.clone();
            let settled = now() - l.at > GRACE;
            let about = if l.since > 0 { format!("Still sending: {} since", plural(l.since, "message")) } else if settled { "Stopped".into() } else { "Given ten days to stop".into() };
            row().key(format!("left-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(icon(if l.since > 0 { &icons::BUG } else { &icons::TICK }, 17.0).color(if l.since > 0 { t.danger } else { t.good }))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(l.address.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(format!("{about} · left {}", crate::ui::when(l.at))).font(font(12.5, 400.0)).color(t.soft)))
                .children((l.since > 0 && !app.is_blocked(&l.address)).then(|| button(t, &format!("left-block-{i}"), "Block", false).on_press(move |a: &mut App, tx: &mut Tx| a.block_now(&[who.clone()], true, tx))))
        }).collect()));
    }
    body = body.child(soft(t, "Counted on this Mac, from the mail it has kept.").mt(8.0));
    wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_hour_that_hasnt_come_today_last_came_yesterday() {
        let noon = midnight(1_800_000_000) + 12 * 3600;
        assert_eq!(last(7, noon), noon - 5 * 3600);
        assert_eq!(last(12, noon), noon);
        assert_eq!(noon - last(17, noon), 19 * 3600);
    }
}
