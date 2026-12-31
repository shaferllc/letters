//! Making room: the largest mail by sender, old mail to clean out, and messages that came twice.
//! Nothing moves without a list of what would, and a second yes.

use std::collections::{HashMap, HashSet};

use rune::{El, Tx, col, el, icon, row, text};

use crate::app::{App, Page, now, plural};
use crate::home::wide;
use crate::imap::{Kinds, Light, Want};
use crate::pages::{button, group, soft, title, words};
use crate::sorts::Sort;
use crate::store::{Change, Mail};
use crate::sync::Job;
use crate::theme::{Theme, font, icons};

const YEAR: i64 = 365 * 86_400;
/// Smaller than this, one message hardly matters.
const LARGE: u64 = 1_000_000;
const FIRST: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Large,
    Old,
    Twice,
    Trash,
}

#[derive(Clone, Debug)]
pub struct Room {
    pub tab: Tab,
    pub kinds: Kinds,
    /// How many years old, times two.
    pub halves: i64,
    /// The account to clean out. The first one, until another is picked.
    pub account: Option<String>,
    want: Option<Want>,
    pub found: Vec<Light>,
    waiting: HashSet<String>,
    pub picked: HashSet<i64>,
    /// What was left out of cleaning because of who sent it or what it is.
    pub spared: usize,
    folded_out: Option<String>,
    every: bool,
    pub sure: bool,
    /// How many are on their way to the trash, and how many got there.
    pub moving: usize,
    pub moved: usize,
    /// What went to the trash last, so it can come back.
    pub went: Vec<Light>,
    pub coming_back: bool,
    bringing: Option<i64>,
    pub twice: Vec<Vec<Mail>>,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            tab: Tab::Large, kinds: Kinds::Offers, halves: 2, account: None, want: None, found: Vec::new(), waiting: HashSet::new(), picked: HashSet::new(),
            spared: 0, folded_out: None, every: false, sure: false, moving: 0, moved: 0, went: Vec::new(), coming_back: false, bringing: None, twice: Vec::new(),
        }
    }
}

#[cfg(any(test, debug_assertions))]
impl Room {
    pub fn expect(&mut self, want: Want) {
        self.want = Some(want);
    }

    pub fn unfold(&mut self, address: &str) {
        self.folded_out = Some(address.into());
    }
}

/// How much room something takes, in words.
pub fn size(bytes: u64) -> String {
    let n = bytes as f64;
    match bytes {
        0..1_000_000 => format!("{} KB", (n / 1e3).ceil()),
        1_000_000..10_000_000 => format!("{:.1} MB", n / 1e6),
        10_000_000..1_000_000_000 => format!("{:.0} MB", n / 1e6),
        _ => format!("{:.1} GB", n / 1e9),
    }
}

impl App {
    pub fn open_room(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Room, tx);
        let tab = self.room.tab;
        self.turn_room(tab);
    }

    pub fn turn_room(&mut self, tab: Tab) {
        if tab != self.room.tab && self.room.moving == 0 {
            self.forget_room();
        }
        self.room.tab = tab;
        self.room.sure = false;
        match tab {
            Tab::Large if self.room.want.is_none() => self.look_for_large(),
            Tab::Trash if self.room.want.is_none() => self.survey(Want::Trash, None),
            Tab::Twice => self.room.twice = self.store.copies().unwrap_or_default(),
            _ => {}
        }
    }

    /// Clears what was found, for another look.
    fn forget_room(&mut self) {
        let r = &mut self.room;
        r.want = None;
        r.found.clear();
        r.waiting.clear();
        r.picked.clear();
        (r.spared, r.folded_out, r.every, r.sure) = (0, None, false, false);
    }

    fn survey(&mut self, want: Want, account: Option<&str>) {
        self.forget_room();
        for a in self.accounts.iter().filter(|a| a.can_tell() && account.is_none_or(|x| x == a.email)) {
            a.tell(Job::Survey(want.clone()));
            self.room.waiting.insert(a.email.clone());
        }
        self.room.want = Some(want);
    }

    pub fn look_for_large(&mut self) {
        self.survey(Want::Large(LARGE), None);
    }

    /// The account old mail is cleaned out of.
    pub fn room_account(&self) -> String {
        self.room.account.clone().filter(|e| self.accounts.iter().any(|a| a.email == *e)).or_else(|| self.accounts.first().map(|a| a.email.clone())).unwrap_or_default()
    }

    pub fn look_for_old(&mut self) {
        let before = now() - self.room.halves * YEAR / 2;
        let account = self.room_account();
        self.survey(Want::Old(self.room.kinds, before), Some(&account));
    }

    /// Mail that cleaning out leaves alone, whatever kind the mail service took it for.
    fn is_kept_from_cleaning(&self, l: &Light) -> bool {
        l.address.is_empty()
            || self.is_mine(&l.account, &l.address)
            || self.watched.contains(&l.address)
            || self.store.is_trusted(&l.address)
            || matches!(crate::sorts::guess(&l.subject, "", &l.address, l.list), Sort::Orders | Sort::Deliveries | Sort::Bills | Sort::Travel)
    }

    pub fn surveyed(&mut self, email: &str, want: &Want, some: Vec<Light>, last: bool) {
        // An answer to a question that's been changed since.
        if self.room.want.as_ref() != Some(want) {
            return;
        }
        let mut have: HashSet<i64> = self.room.found.iter().map(|l| l.entry.id).collect();
        for l in some {
            // Asking twice in a row brings the same answer twice.
            if !have.insert(l.entry.id) {
                continue;
            }
            if let Want::Old(kinds, before) = want {
                // iCloud and Proton can't tell kinds of mail apart, so that's done here.
                let google = self.accounts.iter().any(|a| a.email == email && a.kind == crate::provider::Kind::Google);
                let guessed = crate::sorts::guess(&l.subject, "", &l.address, l.list);
                let right = google || (l.list && match kinds {
                    Kinds::Offers => guessed == Sort::Offers,
                    Kinds::Social => guessed == Sort::Social,
                    Kinds::Lists => guessed == Sort::Letters,
                });
                if !right || l.at >= *before {
                    continue;
                }
                if self.is_kept_from_cleaning(&l) {
                    self.room.spared += 1;
                    continue;
                }
                self.room.picked.insert(l.entry.id);
            }
            self.room.found.push(l);
        }
        if last {
            self.room.waiting.remove(email);
        }
    }

    pub fn is_surveying(&self) -> bool {
        !self.room.waiting.is_empty()
    }

    /// Picks everything here from a sender, or none of it.
    pub fn pick_from(&mut self, address: &str) {
        let ids: Vec<i64> = self.room.found.iter().filter(|l| l.address == address).map(|l| l.entry.id).collect();
        let on = ids.iter().all(|id| self.room.picked.contains(id));
        self.room.sure = false;
        for id in ids {
            if on { self.room.picked.remove(&id) } else { self.room.picked.insert(id) };
        }
    }

    pub fn bin_picked(&mut self) {
        // A second yes comes first, and never while more is still being found.
        if !std::mem::take(&mut self.room.sure) || self.room.tab == Tab::Trash || self.is_surveying() || self.room.moving > 0 {
            return;
        }
        let mut by: HashMap<String, Vec<Light>> = HashMap::new();
        for l in self.room.found.iter().filter(|l| self.room.picked.contains(&l.entry.id)) {
            by.entry(l.account.clone()).or_default().push(l.clone());
        }
        self.room.moved = 0;
        self.room.went.clear();
        for a in &self.accounts {
            if let Some(some) = by.remove(&a.email).filter(|_| a.can_tell()) {
                self.room.moving += some.len();
                a.tell(Job::Bin(some));
            }
        }
    }

    pub fn binned(&mut self, email: &str, ids: &[i64], last: bool) {
        let went: HashSet<i64> = ids.iter().copied().collect();
        let (gone, left): (Vec<Light>, Vec<Light>) = std::mem::take(&mut self.room.found).into_iter().partition(|l| went.contains(&l.entry.id));
        self.room.found = left;
        self.room.went.extend(gone);
        self.room.picked.retain(|id| !went.contains(id));
        self.room.moving = self.room.moving.saturating_sub(went.len());
        self.room.moved += went.len();
        let known = self.store.known(email).unwrap_or_default();
        let here: Vec<i64> = ids.iter().copied().filter(|id| known.contains_key(id)).collect();
        if !here.is_empty() {
            self.store.together(|s| here.iter().try_for_each(|id| s.set_inbox(*id, false).and_then(|()| s.set_gone(*id, true)))).ok();
            self.store.log(now(), "You", Change::Trash, &here).ok();
            self.refresh();
        }
        if last {
            // What didn't make it stays on the list, still picked.
            let left = self.room.found.iter().filter(|l| l.account == email && self.room.picked.contains(&l.entry.id)).count();
            self.room.moving = self.room.moving.saturating_sub(left);
            if self.room.moving == 0 {
                self.say(&format!("Moved {} to the trash{}", plural(self.room.moved, "message"), if left > 0 { format!(". {left} stayed where they were") } else { String::new() }));
            }
        }
    }

    /// Takes what's picked out of the trash: mail they sent goes to Sent, and the rest to the archive.
    pub fn refile_picked(&mut self) {
        if self.room.tab != Tab::Trash || self.is_surveying() || self.room.moving > 0 {
            return;
        }
        self.room.moved = 0;
        let mut n = 0;
        for a in self.accounts.iter().filter(|a| a.can_tell()) {
            let some = self.room.found.iter().filter(|l| l.account == a.email && self.room.picked.contains(&l.entry.id)).cloned();
            let (sent, rest): (Vec<Light>, Vec<Light>) = some.partition(|l| self.is_mine(&l.account, &l.address));
            if !sent.is_empty() || !rest.is_empty() {
                n += sent.len() + rest.len();
                a.tell(Job::Refile(sent, rest));
            }
        }
        self.room.moving = n;
    }

    pub fn refiled(&mut self, email: &str, ids: &[i64], last: bool) {
        let out: HashSet<i64> = ids.iter().copied().collect();
        self.room.found.retain(|l| !out.contains(&l.entry.id));
        self.room.picked.retain(|id| !out.contains(id));
        self.room.moving = self.room.moving.saturating_sub(out.len());
        self.room.moved += out.len();
        if !out.is_empty() {
            self.store.together(|s| out.iter().try_for_each(|id| s.set_gone(*id, false))).ok();
            self.refresh();
        }
        if last {
            let left = self.room.found.iter().filter(|l| l.account == email && self.room.picked.contains(&l.entry.id)).count();
            self.room.moving = self.room.moving.saturating_sub(left);
            if self.room.moving == 0 {
                self.say(&format!("Put back {}{}", plural(self.room.moved, "message"), if left > 0 { format!(". {left} are still in the trash") } else { String::new() }));
            }
        }
    }

    /// Brings back what the last press moved.
    pub fn bring_back(&mut self) {
        if self.room.moving > 0 || self.room.coming_back || self.room.went.is_empty() {
            return;
        }
        let mut by: HashMap<String, Vec<Light>> = HashMap::new();
        for l in &self.room.went {
            by.entry(l.account.clone()).or_default().push(l.clone());
        }
        for a in self.accounts.iter().filter(|a| a.can_tell()) {
            if let Some(some) = by.remove(&a.email) {
                a.tell(Job::Unbin(some));
                self.room.coming_back = true;
            }
        }
    }

    pub fn unbinned(&mut self, email: &str, ids: &[i64]) {
        let back: HashSet<i64> = ids.iter().copied().collect();
        let (theirs, others): (Vec<Light>, Vec<Light>) = std::mem::take(&mut self.room.went).into_iter().partition(|l| l.account == email);
        let asked = theirs.len();
        self.room.coming_back = !others.is_empty();
        self.room.went = others;
        // They have new numbers now, so they're looked up again before they can be moved again.
        self.store.together(|s| back.iter().try_for_each(|id| s.set_gone(*id, false))).ok();
        self.refresh();
        let short = asked.saturating_sub(back.len());
        self.say(&format!("Put back {}{}", plural(back.len(), "message"), if short > 0 { format!(". {short} weren’t in the trash anymore") } else { String::new() }));
    }

    pub fn read_light(&mut self, id: i64, tx: &mut Tx) {
        if let Ok(Some(m)) = self.store.get(id) {
            return self.show(m.thread, tx);
        }
        let Some(l) = self.room.found.iter().find(|l| l.entry.id == id) else { return };
        if let Some(a) = self.accounts.iter().find(|a| a.email == l.account) {
            a.tell(Job::Bring(l.clone()));
            self.room.bringing = Some(id);
            self.say("Getting the message…");
        }
    }

    pub fn brought(&mut self, email: &str, a: &crate::sync::Arrived, tx: &mut Tx) {
        if !self.store.known(email).unwrap_or_default().contains_key(&a.entry.id) {
            self.store.add(email, &a.entry, a.received, &a.parsed, false).ok();
        }
        let wanted = self.places.bringing.take() == Some(a.entry.id) && self.page == Page::Places;
        if wanted || self.room.bringing.take() == Some(a.entry.id) && self.page == Page::Room {
            self.notice = None;
            self.show(a.entry.thread, tx);
        }
    }

    /// Keeps the first of each set and moves the others to the trash.
    pub fn bin_copies(&mut self, only: Option<usize>) {
        let sets = self.room.twice.iter().enumerate().filter(|(i, _)| only.is_none_or(|o| o == *i));
        let ids: Vec<i64> = sets.flat_map(|(_, all)| all.iter().skip(1).map(|m| m.id)).collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        self.put(ids, Change::Trash, "You");
        self.refresh();
        self.room.twice = self.store.copies().unwrap_or_default();
        self.say_with(&format!("Moved {} to the trash", if n == 1 { "one copy".into() } else { format!("{n} copies") }), crate::app::Undo::Archive);
    }
}

fn chip(t: &Theme, key: String, name: &str, on: bool, go: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    el().key(key).role("radio").label(name.to_string()).checked(on).focusable(true).h(28.0).px(12.0).center().radius(14.0)
        .fill(if on { crate::pages::tint(t) } else { t.field.alpha(if t.dark { 0.08 } else { 0.06 }) }).press(t.press)
        .child(text(name.to_string()).font(font(12.5, 600.0)).color(if on { t.accent } else { t.text })).on_press(go)
}

fn tick(t: &Theme, key: String, label: String, on: bool, go: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    el().key(key).role("checkbox").label(label).checked(on).focusable(true).size(30.0, 30.0).center().press(t.press).radius(8.0)
        .child(el().size(18.0, 18.0).radius(5.0).center().fill(if on { t.accent } else { t.field }).children(on.then(|| icon(&icons::TICK, 13.0).color(t.on_accent))))
        .on_press(go)
}

pub fn page(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let r = &app.room;
    let tabs = [(Tab::Large, "Large mail"), (Tab::Old, "Old mail"), (Tab::Twice, "Duplicates"), (Tab::Trash, "In the trash")];
    let mut body = col().w_full().gap(10.0)
        .child(text("Make room").font(font(13.0, 600.0)).color(t.soft));
    let line = match r.tab {
        Tab::Large => {
            let whole: u64 = r.found.iter().map(|l| l.size).sum();
            if r.found.is_empty() { if app.is_surveying() { "Looking for large mail…".into() } else { "No mail over 1 MB".to_string() } } else { format!("{} over 1 MB, {} in all", plural(r.found.len(), "message"), size(whole)) }
        }
        Tab::Old => "Clean out old mail".into(),
        Tab::Trash => "Get mail back from the trash".into(),
        Tab::Twice => match r.twice.len() {
            0 => "Nothing came twice".into(),
            1 => "One message came more than once".into(),
            n => format!("{n} messages came more than once"),
        },
    };
    body = body.child(words(t, line, 21.0, 700.0))
        .child(row().gap(6.0).flex_wrap().mb(6.0).children(tabs.into_iter().enumerate().map(|(i, (tab, name))| chip(t, format!("room-tab-{i}"), name, r.tab == tab, move |s: &mut App, _: &mut Tx| s.turn_room(tab)))));
    body = match r.tab {
        Tab::Twice => twice(app, t, hair, body),
        Tab::Large => found(app, t, hair, body),
        Tab::Trash => found(app, t, hair, body.child(soft(t, "What you put back goes to Sent if you sent it, and to your archive if you didn’t. Your mail service empties the trash itself, after about a month."))),
        Tab::Old => {
            let set = |name: &str, all: Vec<El>| row().w_full().gap(6.0).flex_wrap().items_center().child(text(name.to_string()).font(font(13.0, 500.0)).color(t.soft).w(66.0)).children(all);
            let mine = app.room_account();
            if app.accounts.len() > 1 {
                body = body.child(set("From", app.in_sight().enumerate().map(|(i, a)| {
                    let who = a.email.clone();
                    chip(t, format!("room-from-{i}"), &a.email, a.email == mine, move |s: &mut App, _: &mut Tx| {
                        s.forget_room();
                        s.room.account = Some(who.clone());
                    })
                }).collect()));
            }
            let kinds = [(Kinds::Offers, "Offers"), (Kinds::Social, "Social updates"), (Kinds::Lists, "Mailing lists")];
            body = body.child(set("What", kinds.into_iter().enumerate().map(|(i, (k, name))| chip(t, format!("room-kind-{i}"), name, r.kinds == k, move |s: &mut App, _: &mut Tx| {
                s.forget_room();
                s.room.kinds = k;
            })).collect()));
            body = body.child(set("Older than", [(1, "6 months"), (2, "1 year"), (4, "2 years"), (10, "5 years")].into_iter().map(|(n, name)| chip(t, format!("room-age-{n}"), name, r.halves == n, move |s: &mut App, _: &mut Tx| {
                s.forget_room();
                s.room.halves = n;
            })).collect()));
            body = body.child(row().gap(10.0).items_center().mt(6.0).child(button(t, "room-look", if app.is_surveying() { "Looking…" } else { "See What’s There" }, r.want.is_none()).on_press(|s: &mut App| {
                if !s.is_surveying() {
                    s.look_for_old();
                }
            })).child(soft(t, "Only looks. You choose what goes.")));
            if r.want.is_some() { found(app, t, hair, body) } else { body }
        }
    };
    wide(t, kit, "page", body, 760.0)
}

fn found(app: &App, t: &Theme, hair: f32, mut body: El) -> El {
    let r = &app.room;
    let large = r.tab == Tab::Large;
    let mut by: HashMap<&str, (Vec<&Light>, u64)> = HashMap::new();
    for l in &r.found {
        let e = by.entry(&l.address).or_default();
        e.0.push(l);
        e.1 += l.size;
    }
    let mut senders: Vec<(&str, (Vec<&Light>, u64))> = by.into_iter().collect();
    senders.sort_by(|a, b| if large { b.1.1.cmp(&a.1.1) } else { b.1.0.len().cmp(&a.1.0.len()) }.then(a.0.cmp(b.0)));
    if !large {
        let whole: u64 = r.found.iter().map(|l| l.size).sum();
        let said = match (r.found.len(), app.is_surveying()) {
            (0, true) => "Looking…".into(),
            (0, false) => if r.tab == Tab::Trash { "The trash is empty".into() } else { "Nothing that old".into() },
            (n, _) => format!("{} from {}, {}", plural(n, "message"), plural(senders.len(), "sender"), size(whole)),
        };
        body = body.child(title(t, if r.tab == Tab::Trash { &icons::TRASH } else { &icons::HOURGLASS }, &said));
        if r.spared > 0 {
            body = body.child(soft(t, &format!("Left out {}: from people you write to, or about orders, deliveries, bills or travel.", plural(r.spared, "message"))));
        }
    }
    if app.is_surveying() && !r.found.is_empty() {
        body = body.child(soft(t, &format!("Still looking through {}", plural(r.waiting.len(), "account"))));
    }
    if !senders.is_empty() {
        // What would go stays in view above the list.
        let (n, room) = r.found.iter().filter(|l| r.picked.contains(&l.entry.id)).fold((0, 0), |(n, s), l| (n + 1, s + l.size));
        let bar = row().w_full().min_h(54.0).px(16.0).py(10.0).gap(10.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }));
        body = body.child(if r.moving > 0 {
            bar.child(text(format!("{}: {} done, {} to go", if r.tab == Tab::Trash { "Putting back" } else { "Moving to the trash" }, r.moved, r.moving)).font(font(13.5, 600.0)).color(t.text).grow(1.0))
        } else if r.sure {
            bar.child(text(format!("Move {} to the trash? They stay there about a month, then they’re gone.", plural(n, "message"))).font(font(13.5, 600.0)).color(t.text).wrap().grow(1.0).flex_basis(0.0))
                .child(button(t, "room-no", "Keep Them", false).on_press(|s: &mut App| s.room.sure = false))
                .child(button(t, "room-yes", "Move to Trash", true).on_press(|s: &mut App| s.bin_picked()))
        } else {
            bar.child(text(if n == 0 { "Nothing picked".into() } else { format!("{} picked, {}", plural(n, "message"), size(room)) }).font(font(13.5, 600.0)).color(t.text).grow(1.0))
                .children((n > 0).then(|| button(t, "room-none", "Pick None", false).on_press(|s: &mut App| s.room.picked.clear())))
                .children((n > 0 && !app.is_surveying()).then(|| if r.tab == Tab::Trash {
                    button(t, "room-out", "Put Back", true).on_press(|s: &mut App| s.refile_picked())
                } else {
                    button(t, "room-bin", "Move to Trash…", true).on_press(|s: &mut App| s.room.sure = true)
                }))
        });
    }
    if r.moving == 0 && !r.went.is_empty() {
        body = body.child(row().w_full().gap(12.0).items_center()
            .child(soft(t, &format!("{} went to the trash.", plural(r.went.len(), "message"))))
            .child(button(t, "room-back", if r.coming_back { "Putting Back…" } else { "Put Them Back" }, false).on_press(|s: &mut App| s.bring_back())));
    }
    let more = senders.len().saturating_sub(FIRST);
    let mut lines = Vec::new();
    for (i, (address, (mails, room))) in senders.into_iter().take(if r.every { usize::MAX } else { FIRST }).enumerate() {
        let picked = mails.iter().filter(|l| r.picked.contains(&l.entry.id)).count();
        let (who, out) = (address.to_string(), address.to_string());
        let name = if app.is_mine(&mails[0].account, address) { "Sent by you".to_string() } else { mails[0].name.clone() };
        let some = if picked > 0 && picked < mails.len() { format!(", {picked} picked") } else { String::new() };
        let open = r.folded_out.as_deref() == Some(address);
        lines.push(row().key(format!("room-{i}")).w_full().px(10.0).py(8.0).gap(8.0).items_center()
            .child(tick(t, format!("room-pick-{i}"), format!("Everything from {name}"), picked == mails.len(), move |s: &mut App, _: &mut Tx| s.pick_from(&who)))
            .child(crate::ui::avatar(app, address, &name, true, 30.0))
            .child(col().key(format!("room-open-{i}")).role("button").label(format!("Show what {name} sent")).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                .child(text(name).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("{}{some} · {address}", plural(mails.len(), "message"))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())
                .on_press(move |s: &mut App| s.room.folded_out = if s.room.folded_out.as_deref() == Some(&out) { None } else { Some(out.clone()) }))
            .child(text(size(room)).font(font(13.0, 600.0)).color(t.soft)));
        if open {
            let mut mails = mails;
            mails.sort_by_key(|l| if large { std::cmp::Reverse(l.size as i64) } else if r.tab == Tab::Trash { std::cmp::Reverse(i64::from(l.entry.uid)) } else { std::cmp::Reverse(l.at) });
            for l in mails.iter().take(50) {
                let id = l.entry.id;
                lines.push(row().key(format!("room-m{id:x}")).w_full().pl(48.0).pr(10.0).py(4.0).gap(6.0).items_center()
                    .child(tick(t, format!("room-one-{id:x}"), l.subject.clone(), r.picked.contains(&id), move |s: &mut App, _: &mut Tx| {
                        s.room.sure = false;
                        if !s.room.picked.remove(&id) {
                            s.room.picked.insert(id);
                        }
                    }))
                    .child(text(if l.subject.is_empty() { "No subject".into() } else { l.subject.clone() }).align_y(rune::Align::Center).h(24.0).key(format!("room-read-{id:x}")).role("button").focusable(true).font(font(13.0, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0)
                        .on_press(move |s: &mut App, tx: &mut Tx| s.read_light(id, tx)))
                    .child(text(crate::ui::when(l.at)).font(font(12.5, 400.0)).color(t.soft))
                    .child(text(size(l.size)).font(font(12.5, 600.0)).color(t.soft)));
            }
            if mails.len() > 50 {
                lines.push(row().w_full().pl(84.0).py(6.0).child(soft(t, &format!("and {} more", mails.len() - 50))));
            }
        }
    }
    if !lines.is_empty() {
        body = body.child(group(t, hair, lines));
    }
    if more > 0 && !r.every {
        body = body.child(button(t, "room-every", &format!("Show {} More", plural(more, "Sender")), false).on_press(|s: &mut App| s.room.every = true));
    }
    body
}

fn twice(app: &App, t: &Theme, hair: f32, mut body: El) -> El {
    let r = &app.room;
    body = body.child(soft(t, "The same message, to two of your addresses or sent twice. One of each stays, and the others go to the trash. Looks at the mail kept on this Mac."));
    if r.twice.len() > 1 {
        body = body.child(row().child(button(t, "copies-all", "Keep One of Each", true).on_press(|s: &mut App| s.bin_copies(None))));
    }
    if r.twice.is_empty() {
        return body;
    }
    body.child(group(t, hair, r.twice.iter().take(60).enumerate().map(|(i, all)| {
        let (m, id) = (&all[0], all[0].thread);
        let others: Vec<String> = all.iter().skip(1).map(|m| if m.account == all[0].account { crate::ui::when(m.received) } else { m.account.clone() }).collect();
        row().key(format!("twice-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
            .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 30.0))
            .child(col().key(format!("twice-open-{i}")).role("button").label(m.subject.clone()).focusable(true).grow(1.0).min_w(0.0).gap(1.0)
                .child(text(format!("{} · {}", m.name, m.subject)).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("Keeps the one in {}. Moves: {}", m.account, others.join(", "))).font(font(12.5, 400.0)).color(t.soft).truncate().w_full())
                .on_press(move |s: &mut App, tx: &mut Tx| s.show(id, tx)))
            .child(button(t, &format!("copies-{i}"), "Keep One", false).on_press(move |s: &mut App| s.bin_copies(Some(i))))
    }).collect()))
}
