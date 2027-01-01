//! Stopping mail nobody asked for, in one place: everyone who sends lists or junk, and for each the way
//! that's safe. A list that can be trusted to stop is unsubscribed from. A fake is blocked, because
//! unsubscribing tells whoever sent it that someone is there.

use std::collections::{HashMap, HashSet};

use rune::{El, TextEdit, Tx, col, el, icon, row, text, text_input};

use crate::app::{App, Page, Undo, now, plural};
use crate::home::wide;
use crate::message::Leave;
use crate::mess::Mess;
use crate::pages::{button, group, soft, title, words};
use crate::store::{Change, Mail};
use crate::theme::{Theme, font, icons};
use crate::{tls, ui};

const DAY: i64 = 86_400;
/// How far back to look for who sends lists.
const BACK: i64 = 60 * DAY;
/// Lists are given ten days to stop, about what the law in the US allows them.
const GRACE: i64 = 10 * DAY;
/// How many of a part are shown before someone asks for the rest.
const SHOWN: usize = 12;
/// How many senders are gone through.
const MOST: usize = 300;

/// How a sender is stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// One request, and it's done.
    Once,
    /// With an email to the list.
    Mail,
    /// On a page of theirs, which opens.
    Site,
    /// It can't be trusted to stop, or gives no way to, so it's kept out instead.
    Block,
}

/// Which part of the page a sender is in, in the order they come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// Left, and still writing.
    Still,
    Junk,
    Never,
    Read,
}

impl Part {
    const EACH: [Self; 4] = [Self::Still, Self::Junk, Self::Never, Self::Read];

    fn name(self) -> &'static str {
        match self {
            Self::Still => "Still writing after you left",
            Self::Junk => "In Junk",
            Self::Never => "You never open these",
            Self::Read => "You open some of these",
        }
    }

    fn word(self) -> &'static str {
        match self { Self::Still => "still", Self::Junk => "junk", Self::Never => "never", Self::Read => "read" }
    }

    fn icon(self) -> &'static rune::Icon {
        match self { Self::Still => &icons::BUG, Self::Junk => &icons::BLOCK, Self::Never => &icons::HOURGLASS, Self::Read => &icons::LETTER }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub address: String,
    pub name: String,
    pub account: String,
    /// The newest message, which says how to stop them.
    pub id: i64,
    pub n: usize,
    pub way: Way,
    pub part: Part,
}

#[derive(Default)]
pub struct Quit {
    pub all: Vec<Sender>,
    pub ticked: HashSet<String>,
    pub find: TextEdit,
    /// The parts shown whole.
    whole: HashSet<Part>,
    /// How many requests are still out.
    pub busy: usize,
    /// Those whose own page has to finish it.
    pub sites: HashSet<String>,
    /// Whether the last ones left had mail in the inbox, which Undo brings back.
    moved: bool,
}

/// The link in a page that stops its mail, for lists that say it nowhere else. Only over https.
pub fn link_in(html: &str) -> Option<String> {
    const SAYS: [&str; 5] = ["unsubscribe", "opt out", "opt-out", "optout", "stop receiving"];
    let low = html.to_ascii_lowercase();
    let mut found = None;
    let mut from = 0;
    while let Some(i) = low[from..].find("<a").map(|i| i + from) {
        from = i + 2;
        if !low[from..].starts_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }
        let Some(shut) = low[from..].find('>').map(|e| e + from) else { break };
        let tag = &html[from..shut];
        let end = low[shut..].find("</a").map_or(low.len(), |e| e + shut);
        from = shut;
        let Some(at) = low[i + 2..shut].find("href") else { continue };
        let rest = tag[at + 4..].trim_start().trim_start_matches('=').trim_start();
        let url = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or_default(),
            _ => rest.split_ascii_whitespace().next().unwrap_or_default(),
        };
        let url = url.trim().replace("&amp;", "&").replace("&#38;", "&");
        if !url.to_ascii_lowercase().starts_with("https://") || url.chars().any(char::is_whitespace) {
            continue;
        }
        // What's between the tags, without the tags inside it.
        let mut inside = String::new();
        let mut tagged = false;
        for c in low[shut + 1..end.max(shut + 1)].chars() {
            match c {
                '<' => tagged = true,
                '>' => tagged = false,
                c if !tagged => inside.push(c),
                _ => {}
            }
        }
        let inside = inside.split_whitespace().collect::<Vec<_>>().join(" ");
        // The last one is the footer's, which is the real one.
        if SAYS.iter().any(|w| inside.contains(w)) || ["unsubscribe", "optout", "opt-out"].iter().any(|w| url.to_ascii_lowercase().contains(w)) {
            found = Some(url);
        }
    }
    found
}

impl App {
    /// What a message says about stopping the rest, in its heading or else in a link at its end.
    pub fn leave_of(&self, id: i64, bulk: bool) -> Option<Leave> {
        if let Some(l) = self.leaves.borrow().get(&id) {
            return l.clone();
        }
        let said = self.store.extra(id).leave.or_else(|| {
            let page = bulk.then(|| self.store.html(id)).flatten()?;
            Some(Leave { web: link_in(&page)?, ..Leave::default() })
        });
        self.leaves.borrow_mut().insert(id, said.clone());
        said
    }

    /// The way to stop whoever sent a message, or nothing for a person, or someone with no way to ask.
    pub fn way_out(&self, m: &Mail) -> Option<Way> {
        if self.is_mine(&m.account, &m.address) {
            return None;
        }
        let junk = self.in_junk(m.id) || self.suspects.contains_key(&m.id);
        let said = self.leave_of(m.id, m.bulk);
        if junk {
            // Only one that's who it says it is, and takes a request with nothing to open, is asked.
            let real = self.store.extra(m.id).failed.is_empty() && !matches!(self.mess_of(m), Mess::Scams | Mess::Dating);
            let once = said.is_some_and(|l| l.at_once && !l.web.is_empty());
            return Some(if real && once { Way::Once } else { Way::Block });
        }
        let l = said.filter(|_| m.bulk)?;
        Some(if l.at_once && !l.web.is_empty() { Way::Once } else if !l.web.is_empty() { Way::Site } else { Way::Mail })
    }

    /// The newest message in a conversation from someone else, wherever it's listed.
    fn newest_in(&self, thread: i64) -> Option<&Mail> {
        self.pool().iter().chain(&self.mail).chain(&self.junk).filter(|m| m.thread == thread && !self.is_mine(&m.account, &m.address)).max_by_key(|m| m.received)
    }

    /// Whether a conversation is from someone who can be stopped.
    pub fn can_leave(&self, thread: i64) -> bool {
        self.newest_in(thread).is_some_and(|m| self.way_out(m).is_some())
    }

    /// What the button over a message says, which is Block when that's all that's safe.
    pub fn leave_name(&self, thread: i64) -> Option<&'static str> {
        let m = self.newest_in(thread)?;
        Some(match self.way_out(m)? {
            Way::Block if self.is_blocked(&m.address) => return None,
            Way::Block => "Block",
            _ => "Unsubscribe",
        })
    }

    /// Stops who the open message is from.
    pub fn unsubscribe(&mut self, tx: &mut Tx) {
        if !self.leaving && let Some(t) = self.open {
            self.leave_threads(&[t], tx);
        }
    }

    /// Stops whoever sent some conversations.
    pub fn leave_threads(&mut self, threads: &[i64], tx: &mut Tx) {
        let mut seen = HashSet::new();
        let who: Vec<Sender> = threads.iter().filter_map(|t| {
            let m = self.newest_in(*t)?;
            let way = self.way_out(m)?;
            seen.insert(m.address.clone()).then(|| Sender { address: m.address.clone(), name: m.name.clone(), account: m.account.clone(), id: m.id, n: 1, way, part: if self.in_junk(m.id) { Part::Junk } else { Part::Read } })
        }).collect();
        if who.is_empty() {
            return self.say("This sender doesn’t offer a way to unsubscribe. Block them instead");
        }
        self.unpick();
        self.stop(who, tx);
    }

    /// Stops a list by one of its messages.
    pub fn leave_list(&mut self, id: i64, tx: &mut Tx) {
        let Ok(Some(m)) = self.store.get(id) else { return };
        if let Some(way) = self.way_out(&m) {
            self.stop(vec![Sender { address: m.address, name: m.name, account: m.account, id, n: 1, way, part: Part::Read }], tx);
        }
    }

    /// Stops senders, each the way that's safe for it.
    pub fn stop(&mut self, who: Vec<Sender>, tx: &mut Tx) {
        let alone = who.len() == 1;
        // How each is left is read first, since what says so is about to go.
        let who: Vec<(Sender, Option<Leave>)> = who.into_iter().map(|s| { let l = self.leave_of(s.id, true); (s, l) }).collect();
        // What they sent goes to the trash at once. One that still needs its page keeps its mail until that's opened.
        let gone: Vec<(String, String)> = who.iter().filter(|(s, _)| alone || s.way != Way::Site).map(|(s, _)| (s.account.clone(), s.address.clone())).collect();
        self.quit.moved = self.bin_lists(&gone, tx);
        // What's in junk stays out whether it stops or not.
        let block: Vec<String> = who.iter().filter(|(s, _)| s.way == Way::Block || s.part == Part::Junk).map(|(s, _)| s.address.clone()).collect();
        if !block.is_empty() {
            self.block_now(&block, false, tx);
        }
        let blocked = who.iter().filter(|(s, _)| s.way == Way::Block).count();
        let (mut asked, mut once, mut sites) = (Vec::new(), Vec::new(), 0);
        for (s, l) in who.into_iter().filter(|(s, _)| s.way != Way::Block) {
            let Some(l) = l else { continue };
            match s.way {
                Way::Once => once.push((s.account.clone(), s.address.clone(), l.web)),
                Way::Mail => {
                    self.unsubscribe_by_mail(&s.account, &l.mail);
                    asked.push((s.account.clone(), s.address.clone()));
                }
                // One page can be opened. A row of them at once is a mess, so each waits for a press.
                _ if alone => {
                    tx.open_url(&l.web).ok();
                    self.quit.sites.remove(&s.address);
                    asked.push((s.account.clone(), s.address.clone()));
                    self.say_with("Finish unsubscribing on the page that opened. What they sent is in the trash", self.undo_bin());
                }
                _ => {
                    self.quit.sites.insert(s.address.clone());
                    sites += 1;
                }
            }
        }
        for (_, a) in &asked {
            // Kept, to see later whether it stopped.
            self.store.set_left(a, now()).ok();
        }
        self.quit.ticked.clear();
        if once.is_empty() {
            if !alone {
                self.tell_stopped(asked.len(), blocked, sites);
            }
            self.read_quit();
            return;
        }
        for (_, a, _) in &once {
            self.store.set_left(a, now()).ok();
        }
        self.leaving = true;
        self.quit.busy = once.len();
        self.read_quit();
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let mut said = Vec::new();
            for (account, address, web) in once {
                let step = crate::wire::begin(&account, &format!("Unsubscribing from {address}"), "POST List-Unsubscribe=One-Click");
                let done = tls::unsubscribe(&web).map_err(|e| e.to_string());
                step.end(done.is_ok(), done.as_ref().err().map_or("OK", String::as_str));
                handle.update(|s: &mut App, _| s.quit.busy = s.quit.busy.saturating_sub(1));
                said.push((account, address, web, done));
            }
            handle.update(move |s, tx| {
                if let (true, Some((_, address, web, done))) = (alone, said.first().cloned()) {
                    s.unsubscribed(&address, &web, done, tx);
                } else {
                    s.all_stopped(said, asked, blocked, sites);
                }
                s.read_quit();
            });
        });
    }

    /// Once every request has been answered.
    pub fn all_stopped(&mut self, said: Vec<(String, String, String, Result<(), String>)>, mut done: Vec<(String, String)>, blocked: usize, mut sites: usize) {
        (self.leaving, self.quit.busy) = (false, 0);
        for (account, address, _, how) in said {
            if how.is_ok() {
                done.push((account, address));
            } else if !self.is_blocked(&address) {
                // Its page may still do it.
                self.store.drop_left(&address).ok();
                self.quit.sites.insert(address);
                sites += 1;
            }
        }
        self.tell_stopped(done.len(), blocked, sites);
    }

    /// Moves what some lists sent to the trash, from the inbox and from Junk. Says whether any was in the inbox,
    /// which Undo can bring back.
    fn bin_lists(&mut self, of: &[(String, String)], tx: &mut Tx) -> bool {
        let junk: Vec<i64> = self.junk.iter().filter(|m| of.iter().any(|(_, a)| *a == m.address)).map(|m| m.thread).collect();
        if !junk.is_empty() {
            self.trash_junk(&junk, tx);
        }
        let mine: Vec<&Mail> = self.mail.iter().filter(|m| m.bulk && of.iter().any(|(acc, a)| *a == m.address && *acc == m.account)).collect();
        let (ids, threads): (Vec<i64>, Vec<i64>) = mine.iter().map(|m| (m.id, m.thread)).unzip();
        if ids.is_empty() {
            return false;
        }
        let next = self.open.filter(|t| threads.contains(t)).and_then(|_| self.after(&threads));
        self.put(ids, Change::Trash, "You");
        self.refresh();
        if let Some(next) = next.filter(|_| self.page == Page::Read && self.prefs.after == "next") {
            self.show(next, tx);
        }
        true
    }

    fn undo_bin(&self) -> Undo {
        if self.quit.moved { Undo::Archive } else { Undo::Nothing }
    }

    fn tell_stopped(&mut self, left: usize, blocked: usize, sites: usize) {
        let mut told = Vec::new();
        if left > 0 {
            told.push(format!("Unsubscribed from {} and deleted what they sent", plural(left, "sender")));
        }
        if blocked > 0 {
            told.push(format!("{} {}", if told.is_empty() { "Blocked" } else { "blocked" }, plural(blocked, "sender")));
        }
        let mut out = told.join(", ");
        if sites > 0 {
            if !out.is_empty() {
                out += ". ";
            }
            out += &if sites == 1 { "One finishes on its own page".to_string() } else { format!("{sites} finish on their own pages") };
        }
        self.say_with(&out, self.undo_bin());
    }

    /// Once the one that was asked has answered.
    pub fn unsubscribed(&mut self, address: &str, web: &str, done: Result<(), String>, tx: &mut Tx) {
        (self.leaving, self.quit.busy) = (false, 0);
        if done.is_err() {
            if self.is_blocked(address) {
                return self.say(&format!("{address} didn’t take that, so it’s blocked and deleted"));
            }
            tx.open_url(web).ok();
            return self.say_with("That didn’t work, so its page is open for you to finish", self.undo_bin());
        }
        self.say_with(&format!("Unsubscribed from {address}, and deleted what was here"), self.undo_bin());
    }

    // The page

    pub fn open_quit(&mut self, tick: HashSet<String>, tx: &mut Tx) {
        self.turn_to(Page::Quit, tx);
        self.stop_pointing();
        self.quit.find.clear();
        self.quit.whole.clear();
        self.read_quit();
        self.quit.ticked = tick.into_iter().filter(|a| self.quit.all.iter().any(|s| s.address == *a)).collect();
        // What was asked for isn't left behind a button.
        let parts: Vec<Part> = self.quit.all.iter().filter(|s| self.quit.ticked.contains(&s.address)).map(|s| s.part).collect();
        self.quit.whole.extend(parts);
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Opens it with the senders of some conversations ticked.
    pub fn quit_threads(&mut self, threads: &[i64], tx: &mut Tx) {
        let who = threads.iter().filter_map(|t| self.newest_in(*t)).map(|m| m.address.clone()).collect();
        self.open_quit(who, tx);
    }

    /// Works out who sends lists, and how each is stopped.
    pub fn read_quit(&mut self) {
        if self.page != Page::Quit {
            return;
        }
        let now = now();
        let own = self.all_own();
        let left: HashMap<String, i64> = self.store.left().unwrap_or_default().into_iter().collect();
        let mut all = self.store.bulk_since(now - BACK).unwrap_or_default();
        // Whoever sends the most matters most, and no one goes through more than this at once.
        all.sort_by_key(|(_, n, _)| std::cmp::Reverse(*n));
        all.truncate(MOST);
        let junk: HashSet<i64> = self.junk.iter().map(|m| m.id).collect();
        let mut out: Vec<Sender> = all.into_iter().filter_map(|(id, n, opened)| {
            let m = &self.store.get(id).ok().flatten()?;
            let (here, opened) = (junk.contains(&id), opened > 0);
            let late = left.get(&m.address).map_or(0, |at| self.store.count_since(&m.address, at + GRACE));
            // Someone who's blocked already, or was just left, needs nothing more.
            if own.has(&m.account, &m.address) || self.is_blocked(&m.address) || (left.contains_key(&m.address) && late == 0 && !self.quit.sites.contains(&m.address)) {
                return None;
            }
            let way = self.way_out(m)?;
            let part = if late > 0 { Part::Still } else if here { Part::Junk } else if opened { Part::Read } else { Part::Never };
            // One that kept writing was asked once. It isn't asked again.
            Some(Sender { address: m.address.clone(), name: m.name.clone(), account: m.account.clone(), id: m.id, n, way: if late > 0 { Way::Block } else { way }, part })
        }).collect();
        out.sort_by(|a, b| a.part.cmp(&b.part).then(b.n.cmp(&a.n)).then_with(|| a.address.cmp(&b.address)));
        self.quit.ticked.retain(|a| out.iter().any(|s| s.address == *a));
        self.quit.all = out;
    }

    fn quit_shown(&self) -> Vec<&Sender> {
        let typed = self.quit.find.text.trim().to_lowercase();
        self.quit.all.iter().filter(|s| typed.is_empty() || s.name.to_lowercase().contains(&typed) || s.address.contains(&typed)).collect()
    }

    fn tick_part(&mut self, p: Part) {
        let all: Vec<String> = self.quit_shown().into_iter().filter(|s| s.part == p).map(|s| s.address.clone()).collect();
        if all.iter().all(|a| self.quit.ticked.contains(a)) {
            all.iter().for_each(|a| { self.quit.ticked.remove(a); });
        } else {
            self.quit.ticked.extend(all);
        }
    }

    pub fn stop_ticked(&mut self, tx: &mut Tx) {
        let who: Vec<Sender> = self.quit.all.iter().filter(|s| self.quit.ticked.contains(&s.address)).cloned().collect();
        if !who.is_empty() && self.quit.busy == 0 {
            self.stop(who, tx);
        }
    }
}

/// What pressing the big button will do.
fn plan(who: &[&Sender]) -> (String, String) {
    let n = |f: &dyn Fn(Way) -> bool| who.iter().filter(|s| f(s.way)).count();
    let (leave, block, sites, mail) = (n(&|w| w != Way::Block), n(&|w| w == Way::Block), n(&|w| w == Way::Site), n(&|w| w == Way::Mail));
    let name = match (leave, block) {
        (l, 0) => format!("Unsubscribe From {l}"),
        (0, b) => format!("Block {b}"),
        (l, b) => format!("Unsubscribe From {l}, Block {b}"),
    };
    let mut told = Vec::new();
    if mail > 0 {
        told.push(if mail == 1 { "One takes an email, which Letters sends for you.".to_string() } else { format!("{mail} take an email, which Letters sends for you.") });
    }
    if sites > 0 && who.len() > 1 {
        told.push(if sites == 1 { "One finishes on its own page, with a button here.".to_string() } else { format!("{sites} finish on their own pages, with a button for each here.") });
    }
    (name, told.join(" "))
}

pub fn page(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let q = &app.quit;
    let shown = app.quit_shown();
    let ticked: Vec<&Sender> = q.all.iter().filter(|s| q.ticked.contains(&s.address)).collect();
    let (name, told) = plan(&ticked);
    let mut body = col().w_full().gap(10.0)
        .child(text("Unsubscribe").font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, if q.all.is_empty() { "No one’s sending you lists.".into() } else { format!("{} you could stop", plural(q.all.len(), "sender")) }, 21.0, 700.0))
        .child(soft(t, "From the last two months. Tick who you’re done with. Letters asks real lists to stop, and blocks the ones that can’t be trusted to, since a scammer who hears back knows someone’s there. What they sent goes to the trash."));
    if !q.all.is_empty() {
        body = body.child(row().w_full().gap(8.0).items_center().mt(6.0)
            .child(row().grow(1.0).min_w(0.0).h(34.0).px(12.0).gap(8.0).items_center().radius(8.0).fill(t.field).child(icon(&icons::SEARCH, 15.0).color(t.soft)).child(text_input(&q.find, font(14.0, 400.0)).key("quit-find").label("Find a sender").placeholder("Find a sender", t.faint)
                .on_edit(|s: &mut App| &mut s.quit.find).single_line().align_y(rune::Align::Center).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full()))
            .children((q.busy > 0).then(|| text(format!("Asking, {} to go…", q.busy)).font(font(13.0, 500.0)).color(t.soft)))
            .children((q.busy == 0 && !ticked.is_empty()).then(|| button(t, "quit-go", &name, true).h(34.0).on_press(|s: &mut App, tx: &mut Tx| s.stop_ticked(tx)))));
        if !told.is_empty() {
            body = body.child(soft(t, told));
        }
    }
    for p in Part::EACH {
        let here: Vec<&&Sender> = shown.iter().filter(|s| s.part == p).collect();
        if here.is_empty() {
            continue;
        }
        let every = here.iter().all(|s| q.ticked.contains(&s.address));
        let whole = q.whole.contains(&p) || here.len() <= SHOWN + 2;
        let most = if whole { here.len() } else { SHOWN };
        body = body.child(row().w_full().items_end().child(title(t, p.icon(), p.name()).grow(1.0))
            .children((here.len() > 1).then(|| button(t, &format!("quit-all-{}", p.word()), &if every { "Untick All".to_string() } else { format!("Tick All {}", here.len()) }, false).h(26.0).on_press(move |s: &mut App| s.tick_part(p)))));
        body = body.child(group(t, hair, here.iter().take(most).map(|s| line(app, t, s)).collect()));
        if !whole {
            let n = here.len() - SHOWN;
            body = body.child(row().child(button(t, &format!("quit-more-{}", p.word()), &format!("Show {n} More"), false).h(28.0).on_press(move |s: &mut App| { s.quit.whole.insert(p); })));
        }
    }
    if !q.all.is_empty() && shown.is_empty() {
        body = body.child(soft(t, "No sender has that in its name."));
    }
    body = body.child(soft(t, "Lists get ten days to stop. One that’s still writing after that comes back to the top here, to block.").mt(8.0));
    wide(t, kit, "page", body, 760.0)
}

fn line(app: &App, t: &Theme, s: &Sender) -> El {
    let on = app.quit.ticked.contains(&s.address);
    let site = s.way == Way::Site && app.quit.sites.contains(&s.address);
    let how = match s.way {
        Way::Once => "",
        Way::Mail => " · by email",
        Way::Site => " · on their page",
        Way::Block if s.part == Part::Still => "",
        Way::Block => " · block only",
    };
    let (a, who, one) = (s.address.clone(), s.address.clone(), s.clone());
    row().w_full().pr(12.0).items_center()
        .child(row().key(format!("quit-{}", s.address)).role("checkbox").checked(on).label(format!("{}, {}", s.name, plural(s.n, "message"))).focusable(true).grow(1.0).min_w(0.0).pl(14.0).py(9.0).gap(12.0).items_center().hover(t.hover)
            .child(el().size(18.0, 18.0).radius(5.0).center().border(1.5, if on { t.accent } else { t.faint }).fill(if on { t.accent } else { t.accent.alpha(0.0) }).children(on.then(|| icon(&icons::TICK, 12.0).color(t.on_accent))))
            .child(ui::avatar(app, &s.address, &s.name, true, 30.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(s.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(format!("{} · {}{how}", plural(s.n, "message"), s.address)).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .on_press(move |s: &mut App| if !s.quit.ticked.remove(&a) { s.quit.ticked.insert(a.clone()); }))
        .child(button(t, &format!("quit-see-{who}"), "See Mail", false).h(28.0).ml(8.0).on_press({ let who = who.clone(); move |s: &mut App, tx: &mut Tx| s.open_person(&who, tx) }))
        .child(button(t, &format!("quit-one-{who}"), if s.way == Way::Block { "Block" } else if site { "Open Page" } else { "Unsubscribe" }, site).h(28.0).ml(6.0).on_press(move |s: &mut App, tx: &mut Tx| if s.quit.busy == 0 { s.stop(vec![one.clone()], tx) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_that_stops_mail_is_found_in_its_footer() {
        let page = r#"<a href="https://shop.test/unsubscribe-myths?x=1">A story</a><abbr>no</abbr><p>Bye</p><A class=x HREF='https://shop.test/u?a=1&amp;b=2'><b>Un</b>subscribe</A> <a href="https://shop.test/help">Help</a>"#;
        assert_eq!(link_in(page).as_deref(), Some("https://shop.test/u?a=1&b=2"));
        assert_eq!(link_in(r#"<a href="http://shop.test/unsubscribe">Unsubscribe</a>"#), None, "nothing in the clear");
        assert_eq!(link_in(r#"<a href="mailto:x@shop.test">Unsubscribe</a><a href="https://a.test">Café ☕ menu</a>"#), None);
        assert_eq!(link_in("<a href=\"https://a.test/opt-out"), None, "cut short");
        assert_eq!(link_in("<a name=x>unsubscribe</a><a"), None);
    }

    #[test]
    fn the_button_says_what_it_will_do() {
        let s = |way| Sender { address: "a".into(), name: "A".into(), account: "b".into(), id: 1, n: 1, way, part: Part::Never };
        let (a, b, c) = (s(Way::Once), s(Way::Block), s(Way::Site));
        assert_eq!(plan(&[&a, &a]).0, "Unsubscribe From 2");
        assert_eq!(plan(&[&b]).0, "Block 1");
        let (name, told) = plan(&[&a, &b, &c]);
        assert_eq!(name, "Unsubscribe From 2, Block 1");
        assert!(told.contains("its own page"));
    }
}
