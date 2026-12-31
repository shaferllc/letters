//! Reading in peace: any message as clean text, the week's newsletters as one issue, words worth
//! keeping, notes and names only you see, and having a message read aloud.

use std::process::{Child, Command, Stdio};

use rune::{El, TextEdit, Tx, col, el, icon, row, text, text_input};

use rune_kit::ScrollBar as _;

use crate::app::{App, Letter, Page, now, plural};
use crate::pages::{button, group, soft, words};
use crate::theme::{Theme, font, icons, leaded, read_in};

const WEEK: i64 = 7 * 86_400;

/// A piece of a message as reader view shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Head(String),
    Words(String),
    Item(String),
}

/// What a newsletter says to everyone, and isn't what it's about.
const FURNITURE: [&str; 26] = [
    "view in browser", "view this email", "view online", "view in your browser", "read online", "open in browser", "unsubscribe", "manage preferences", "manage your preferences", "update your preferences",
    "email preferences", "privacy policy", "terms of service", "terms of use", "all rights reserved", "you received this email", "you are receiving this", "you're receiving this", "was sent to", "forward to a friend",
    "forwarded this email", "add us to your address book", "no longer wish to receive", "copyright ©", "© 20", "having trouble viewing",
];

fn is_furniture(line: &str) -> bool {
    let low = line.to_lowercase().replace('’', "'");
    // A long paragraph can speak of any of these. A short line that does is only that.
    low.chars().count() < 170 && FURNITURE.iter().any(|f| low.contains(f))
}

/// Takes the addresses out of a line, with the brackets that held them.
fn without_links(line: &str) -> String {
    let kept: Vec<&str> = line.split_whitespace().filter(|w| !w.trim_start_matches(['(', '<', '[']).starts_with("http")).collect();
    kept.join(" ").replace("[]", "").replace("()", "").trim().to_string()
}

/// A message without its furniture, in the pieces it reads in.
pub fn parts(body: &str) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for block in body.replace('\r', "").split("\n\n") {
        let lines: Vec<String> = block.lines().map(without_links).filter(|l| l.chars().any(char::is_alphanumeric) && !is_furniture(l)).collect();
        if lines.is_empty() {
            continue;
        }
        let bullet = |l: &str| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).or_else(|| l.strip_prefix("• ")).map(|r| r.trim().to_string());
        let mut run = String::new();
        let end = |run: &mut String, out: &mut Vec<Part>| {
            if !run.is_empty() {
                out.push(Part::Words(std::mem::take(run)));
            }
        };
        for l in &lines {
            if let Some(item) = bullet(l) {
                end(&mut run, &mut out);
                out.push(Part::Item(item));
            } else {
                // Lines broken to fit a width are one paragraph again.
                if !run.is_empty() {
                    run.push(' ');
                }
                run.push_str(l);
            }
        }
        end(&mut run, &mut out);
    }
    // A short line with no end to it is what the next part is called.
    let n = out.len();
    for i in 0..n {
        if let Part::Words(w) = &out[i] {
            let long = w.chars().count();
            let next = matches!(out.get(i + 1), Some(Part::Words(x)) if x.chars().count() > long.max(60)) || matches!(out.get(i + 1), Some(Part::Item(_)));
            if long <= 80 && next && !w.ends_with(['.', ',', '!', ';', ':']) && w.split_whitespace().count() <= 12 {
                out[i] = Part::Head(w.trim_start_matches('#').trim().to_string());
            }
        }
    }
    // The same line twice in a row is a picture's words beside its link.
    out.dedup();
    out
}

/// A message in pieces: a newsletter without its furniture, and everything anyone wrote themselves.
fn pieces(bulk: bool, body: &str) -> Vec<Part> {
    let own = crate::thread::parted(body).0;
    if bulk {
        return parts(own);
    }
    own.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).map(|p| Part::Words(p.to_string())).collect()
}

/// Whether text is likely in another language than English, to know when to offer a translation.
pub fn is_foreign(body: &str) -> bool {
    let start: String = body.chars().take(1500).collect();
    let letters = start.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 40 {
        return false;
    }
    if start.chars().filter(|c| c.is_alphabetic() && *c > '\u{24F}').count() * 2 > letters {
        return true;
    }
    const ENGLISH: [&str; 16] = ["the", "and", "of", "to", "is", "you", "for", "your", "with", "this", "that", "are", "we", "it", "have", "from"];
    const OTHERS: [&str; 44] = [
        "de", "la", "el", "los", "las", "que", "por", "para", "una", "con", "su", "le", "les", "des", "du", "est", "vous", "votre", "nous", "pour", "avec", "der", "die", "das", "und", "ist", "nicht", "sie", "wir", "mit",
        "ein", "eine", "il", "di", "che", "per", "não", "uma", "você", "het", "een", "van", "og", "och",
    ];
    let (mut own, mut other) = (0, 0);
    for w in start.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_lowercase) {
        own += usize::from(ENGLISH.contains(&w.as_str()));
        other += usize::from(OTHERS.contains(&w.as_str()));
    }
    other >= 4 && other > own * 2
}

/// How long it takes to read, in minutes.
pub fn minutes(parts: &[Part]) -> usize {
    length(parts).div_ceil(230).max(1)
}

/// How many words there are to read.
fn length(parts: &[Part]) -> usize {
    parts.iter().map(|p| match p {
        Part::Head(w) | Part::Words(w) | Part::Item(w) => w.split_whitespace().count(),
    }).sum()
}

/// Words kept from a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub n: i64,
    pub mail: i64,
    pub thread: i64,
    pub words: String,
    pub who: String,
    pub subject: String,
    pub at: i64,
}

/// A newsletter in the week's issue.
#[derive(Clone, Debug)]
pub struct Story {
    pub thread: i64,
    pub id: i64,
    pub name: String,
    pub address: String,
    pub subject: String,
    pub start: String,
    pub minutes: usize,
    pub received: i64,
    pub seen: bool,
}

#[derive(Default)]
pub struct Reading {
    /// The messages shown as clean text.
    pub clean: std::collections::HashSet<i64>,
    /// The note being written, with its conversation, or a new name for one.
    pub noting: Option<(i64, TextEdit)>,
    pub renaming: Option<(i64, TextEdit)>,
    pub clips: Vec<Clip>,
    pub issue: Vec<Story>,
    /// The conversation shown beside the open one.
    pub beside: Option<(i64, Vec<(crate::store::Mail, Vec<Part>)>)>,
    /// Messages in this Mac's language: what they were in, and what they say. None while that's worked out.
    pub turned: std::collections::HashMap<i64, Option<(String, Vec<Part>)>>,
    /// The messages being read on one page.
    pub together: Vec<(crate::store::Mail, Vec<Part>)>,
    /// The voice, and what it's reading.
    voice: Option<(i64, Child)>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.hush();
    }
}

impl Reading {
    fn hush(&mut self) -> bool {
        self.voice.take().is_some_and(|(_, mut v)| {
            v.kill().ok();
            v.wait().ok();
            true
        })
    }

    /// Whether a message is being read aloud now.
    pub fn is_heard(&mut self) -> bool {
        if self.voice.as_mut().is_some_and(|(_, v)| !matches!(v.try_wait(), Ok(None))) {
            self.voice = None;
        }
        self.voice.is_some()
    }
}

impl App {
    /// The last message that can be read in the open conversation.
    fn being_read(&self) -> Option<&Letter> {
        self.letters.last()
    }

    /// Shows the open message as clean text, or as it was.
    pub fn toggle_clean(&mut self) {
        let Some(id) = self.being_read().map(|l| l.mail.id) else { return };
        if !self.reading_in.clean.remove(&id) {
            self.reading_in.clean.insert(id);
        }
    }

    // Notes and names

    pub fn edit_note(&mut self, tx: &mut Tx) {
        let Some(t) = self.open else { return };
        self.reading_in.noting = Some((t, TextEdit::new(self.store.note(t).unwrap_or_default())));
        tx.focus("note", false);
    }

    pub fn save_note(&mut self) {
        if let Some((t, e)) = self.reading_in.noting.take() {
            self.store.set_note(t, e.text.trim()).ok();
        }
    }

    pub fn edit_name(&mut self, tx: &mut Tx) {
        let Some(t) = self.open else { return };
        let now = self.called.get(&t).cloned().or_else(|| self.letters.first().map(|l| l.mail.subject.clone())).unwrap_or_default();
        self.reading_in.renaming = Some((t, TextEdit::new(now)));
        tx.focus("called", true);
    }

    /// Keeps a name for a conversation. The subject itself, or nothing, takes the name off.
    pub fn save_name(&mut self) {
        if let Some((t, e)) = self.reading_in.renaming.take() {
            let name = e.text.trim();
            let own = self.letters.first().is_some_and(|l| l.mail.thread == t && l.mail.subject == name);
            self.store.set_called(t, if own { "" } else { name }).ok();
            self.called = self.store.all_called().unwrap_or_default();
            self.refresh();
        }
    }

    // Clips

    pub fn keep_clip(&mut self, words: &str) {
        let Some(l) = self.being_read() else { return };
        // From whichever message in the conversation says it.
        let from = self.letters.iter().rev().find(|l| l.body.contains(words)).unwrap_or(l);
        let clip = Clip { n: 0, mail: from.mail.id, thread: from.mail.thread, words: words.trim().into(), who: from.mail.name.clone(), subject: from.mail.subject.clone(), at: now() };
        if clip.words.is_empty() {
            return self.say("Select some words first");
        }
        match self.store.add_clip(&clip) {
            Ok(()) => self.say("Kept. Clips are in the Go menu"),
            Err(_) => self.say("That couldn’t be kept"),
        }
    }

    pub fn open_clips(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Clips, tx);
        self.reading_in.clips = self.store.clips().unwrap_or_default();
    }

    pub fn drop_clip(&mut self, n: i64) {
        self.store.drop_clip(n).ok();
        self.reading_in.clips.retain(|c| c.n != n);
    }

    // The week's issue

    pub fn open_issue(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Issue, tx);
        self.make_issue(now());
    }

    pub fn make_issue(&mut self, now: i64) {
        let all = self.store.lately(1200).unwrap_or_default();
        // One that came to two addresses is one story, and a line or two isn't something to read.
        let mut told = std::collections::HashSet::new();
        let mut out: Vec<Story> = all.iter()
            .filter(|m| m.received > now - WEEK && m.bulk && !self.is_blocked(&m.address) && !self.suspects.contains_key(&m.id))
            .filter(|m| matches!(self.sort_of(m), Some(crate::sorts::Sort::Letters)))
            .filter_map(|m| {
                let body = self.store.body(m.id).ok().flatten()?.0;
                let p = parts(&body);
                if length(&p) < 120 || !told.insert((m.address.clone(), m.subject.clone())) {
                    return None;
                }
                let start = p.iter().find_map(|p| match p { Part::Words(w) if w.chars().count() > 60 => Some(w.clone()), _ => None })?;
                Some(Story { thread: m.thread, id: m.id, name: m.name.clone(), address: m.address.clone(), subject: m.subject.clone(), start: start.chars().take(280).collect(), minutes: minutes(&p), received: m.received, seen: m.seen })
            })
            .collect();
        // The longest unread one leads, and the rest follow by day.
        out.sort_by_key(|s| std::cmp::Reverse(s.received));
        if let Some(i) = (0..out.len()).filter(|i| !out[*i].seen).min_by_key(|i| std::cmp::Reverse(out[*i].minutes)) {
            let lead = out.remove(i);
            out.insert(0, lead);
        }
        self.reading_in.issue = out;
    }

    /// Opens a story as clean text.
    pub fn read_story(&mut self, thread: i64, id: i64, tx: &mut Tx) {
        self.reading_in.clean.insert(id);
        self.show(thread, tx);
    }

    // Several at once

    /// Shows several conversations on one page, oldest first, as clean text.
    pub fn read_together(&mut self, threads: &[i64], tx: &mut Tx) {
        let mut all: Vec<crate::store::Mail> = self.pool().iter().chain(&self.mail).filter(|m| threads.contains(&m.thread)).cloned().collect();
        if all.is_empty() {
            all = self.store.lately(1200).unwrap_or_default().into_iter().filter(|m| threads.contains(&m.thread)).collect();
        }
        all.sort_by_key(|m| (m.received, m.id));
        all.dedup_by_key(|m| m.id);
        let unread: Vec<i64> = all.iter().filter(|m| self.prefs.marks_read && !m.seen).map(|m| m.id).collect();
        let pages = all.into_iter().filter_map(|m| {
            let body = self.store.body(m.id).ok().flatten()?.0;
            let p = pieces(m.bulk, &body);
            Some((m, p))
        }).collect();
        self.unpick();
        self.turn_to(Page::Together, tx);
        self.reading_in.together = pages;
        if !unread.is_empty() {
            self.change(&unread, crate::store::Change::Read);
            self.refresh();
        }
    }

    /// The conversation beside the open one, while there's room given to it.
    pub fn beside(&self) -> Option<&(i64, Vec<(crate::store::Mail, Vec<Part>)>)> {
        self.reading_in.beside.as_ref().filter(|(t, _)| self.alone && self.page == Page::Read && self.open.is_some_and(|o| o != *t))
    }

    /// Opens two picked conversations side by side, or one beside what's open.
    pub fn open_beside(&mut self, threads: &[i64], tx: &mut Tx) {
        let (first, second) = match (threads, self.open) {
            ([a, b], _) => (*a, *b),
            ([b], Some(a)) if a != *b => (a, *b),
            _ => return self.say("Open one conversation first, then right-click another"),
        };
        self.show(first, tx);
        let mut all: Vec<crate::store::Mail> = self.mail.iter().chain(&self.results).filter(|m| m.thread == second).cloned().collect();
        all.sort_by_key(|m| (m.received, m.id));
        all.dedup_by_key(|m| m.id);
        let pages: Vec<_> = all.into_iter().filter_map(|m| {
            let p = pieces(m.bulk, &self.store.body(m.id).ok().flatten()?.0);
            Some((m, p))
        }).collect();
        if pages.is_empty() {
            return self.say("That one isn’t here anymore");
        }
        self.reading_in.beside = Some((second, pages));
        self.alone = true;
    }

    pub fn close_beside(&mut self) {
        self.reading_in.beside = None;
        self.alone = false;
    }

    /// Puts the open message in this Mac's language, or back as it came.
    pub fn translate(&mut self) {
        let Some(l) = self.being_read() else { return };
        let (id, p) = (l.mail.id, pieces(l.mail.bulk, &l.body));
        if self.reading_in.turned.remove(&id).is_some() {
            return;
        }
        let (Some(helper), Some(handle)) = (crate::web::helper(), self.handle.clone()) else {
            return self.say("Only the installed app can translate");
        };
        let said: Vec<String> = p.iter().map(|p| match p { Part::Head(w) | Part::Words(w) | Part::Item(w) => w.clone() }).collect();
        if said.is_empty() {
            return self.say("There’s no text to translate in this message");
        }
        self.reading_in.turned.insert(id, None);
        std::thread::spawn(move || {
            let got = turn(&helper, &said);
            handle.update(move |s: &mut App, _| {
                // They may have gone back to the original while this ran.
                if !s.reading_in.turned.contains_key(&id) {
                    return;
                }
                match got {
                    Ok((from, out)) => {
                        let p = p.into_iter().zip(out).map(|(p, w)| match p { Part::Head(_) => Part::Head(w), Part::Words(_) => Part::Words(w), Part::Item(_) => Part::Item(w) }).collect();
                        s.reading_in.turned.insert(id, Some((from, p)));
                    }
                    Err(why) => {
                        s.reading_in.turned.remove(&id);
                        s.say(&why);
                    }
                }
            });
        });
    }

    /// Makes several conversations one, here only.
    pub fn merge(&mut self, threads: &[i64], tx: &mut Tx) {
        let of: Vec<(i64, String, i64)> = self.mail.iter().filter(|m| threads.contains(&m.thread)).map(|m| (m.thread, m.account.clone(), m.received)).collect();
        let Some((whole, account, _)) = of.iter().max_by_key(|(_, _, at)| *at).cloned() else { return };
        if of.iter().any(|(_, a, _)| *a != account) {
            return self.say("Those are in different accounts, so they can’t be one conversation");
        }
        let rest: Vec<i64> = threads.iter().copied().filter(|t| *t != whole).collect();
        if rest.is_empty() {
            return;
        }
        if self.store.merge(whole, &rest).is_err() {
            return self.say("Those couldn’t be merged");
        }
        self.unpick();
        self.refresh();
        self.show(whole, tx);
        self.say("Now one conversation. Right-click it to separate them again");
    }

    pub fn part(&mut self, whole: i64, tx: &mut Tx) {
        if self.store.part(whole).is_ok() {
            self.refresh();
            if self.open == Some(whole) {
                self.show(whole, tx);
            }
            self.say("Separated");
        }
    }

    /// Copies the biggest table in the open conversation, ready to paste into cells.
    pub fn copy_table(&mut self, tx: &mut Tx) {
        let found = self.letters.iter().rev().filter(|l| l.has_html).find_map(|l| crate::cells::biggest(&self.store.html(l.mail.id)?));
        match found {
            Some(rows) => {
                tx.copy(&crate::cells::tabbed(&rows));
                self.say(&format!("Copied {}. Paste into a spreadsheet", plural(rows.len(), "row")));
            }
            None => self.say("There’s no table in this message"),
        }
    }

    // Read aloud

    /// Reads the open message aloud with the Mac's own voice, or stops.
    pub fn read_aloud(&mut self) {
        if self.reading_in.is_heard() {
            self.reading_in.hush();
            return self.say("Stopped reading");
        }
        let Some(l) = self.being_read() else { return };
        let (id, name, subject) = (l.mail.id, l.mail.name.clone(), l.mail.subject.clone());
        let said: Vec<String> = parts(crate::thread::parted(&l.body).0).into_iter().map(|p| match p { Part::Head(w) | Part::Words(w) | Part::Item(w) => w }).collect();
        if said.is_empty() {
            return self.say("There’s no text to read in this message");
        }
        let all = format!("From {name}. {subject}. {}", said.join("\n\n"));
        self.speak(id, all);
    }

    /// Reads the morning brief aloud, or stops.
    pub fn speak_brief(&mut self) {
        if self.reading_in.is_heard() {
            self.reading_in.hush();
            return self.say("Stopped reading");
        }
        let Some(b) = self.brief_of(self.today_of.as_deref()) else { return };
        let mut all = vec![format!("{}. {}", crate::today::date(crate::app::now()), b.summary)];
        for (name, list) in [("Waiting on you", &b.answer), ("Coming up", &b.due)] {
            if !list.is_empty() {
                all.push(format!("{name}. {}", list.iter().map(|x| x.text.trim_end_matches('.').to_string()).collect::<Vec<_>>().join(". ")));
            }
        }
        self.speak(0, all.join("\n\n"));
    }

    fn speak(&mut self, id: i64, all: String) {
        if cfg!(test) || !cfg!(target_os = "macos") {
            return self.say("Reading aloud. Choose it again to stop");
        }
        // Handed over on its input, so no words of a message are ever taken for an option.
        let voice = Command::new("/usr/bin/say").args(["-f", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let Ok(mut voice) = voice else { return self.say("macOS didn’t start its voice") };
        if let Some(mut to) = voice.stdin.take() {
            std::thread::spawn(move || std::io::Write::write_all(&mut to, all.as_bytes()).ok());
        }
        self.reading_in.voice = Some((id, voice));
        self.say("Reading aloud. Choose it again to stop");
    }

    /// Stops the voice when its conversation is left.
    pub fn hush_reading(&mut self) {
        let left = self.reading_in.voice.as_ref().is_some_and(|(id, _)| *id != 0 && self.letters.iter().all(|l| l.mail.id != *id));
        if left {
            self.reading_in.hush();
        }
    }
}

/// Has the helper translate paragraphs with what macOS keeps on this Mac.
fn turn(helper: &std::path::Path, said: &[String]) -> Result<(String, Vec<String>), String> {
    #[derive(serde::Deserialize)]
    struct Out {
        from: String,
        out: Vec<String>,
    }
    let failed = || "macOS couldn’t translate this one".to_string();
    let mut run = Command::new(helper).arg("translate").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| failed())?;
    let asked = serde_json::to_vec(said).map_err(|_| failed())?;
    let mut to = run.stdin.take().ok_or_else(failed)?;
    std::thread::spawn(move || std::io::Write::write_all(&mut to, &asked).ok());
    let done = run.wait_with_output().map_err(|_| failed())?;
    let out: Option<Out> = serde_json::from_slice(&done.stdout).ok();
    match (done.status.code(), out) {
        (Some(0), Some(o)) if o.out.len() == said.len() => Ok((o.from, o.out)),
        (Some(8), _) => Err("This is already in your language".into()),
        (Some(10), Some(o)) => Err(format!("{} isn’t on this Mac yet. Add it in System Settings, Language & Region, Translation Languages", o.from)),
        _ => Err(failed()),
    }
}

/// A message in this Mac's language, once asked for.
pub fn in_words(app: &App, t: &Theme, l: &Letter) -> Option<El> {
    let id = l.mail.id;
    let link = |name: &str| text(name.to_string()).key(format!("turned-{id:x}")).align_y(rune::Align::Center).h(24.0).role("button").focusable(true).font(font(12.5, 600.0)).color(t.accent);
    match app.reading_in.turned.get(&id) {
        Some(Some((from, p))) => Some(col().w_full().max_w(640.0).pt(12.0).gap(14.0)
            .child(row().w_full().gap(14.0).items_center()
                .child(text(format!("Translated from {from}, on this Mac")).font(font(12.5, 500.0)).color(t.soft))
                .child(link("Show Original").on_press(move |s: &mut App| drop(s.reading_in.turned.remove(&id)))))
            .children(set(app, t, p))),
        Some(None) => Some(text("Translating…").font(font(13.0, 400.0)).color(t.soft).mt(16.0)),
        None => None,
    }
}

/// A long conversation at a glance: who wrote, and how long the next one took. Press one to go to it.
pub fn timeline(app: &App, t: &Theme, shown: &[Letter]) -> Option<El> {
    const MOST: usize = 12;
    if shown.len() < 5 {
        return None;
    }
    let from = shown.len().saturating_sub(MOST);
    let mut line = row().key("timeline").w_full().mt(12.0).gap(5.0).items_center();
    if from > 0 {
        line = line.child(text(format!("{from} earlier")).font(font(12.0, 500.0)).color(t.soft));
    }
    for (i, l) in shown.iter().enumerate().skip(from) {
        let m = &l.mail;
        if i > from {
            let gap = m.received - shown[i - 1].mail.received;
            let took = match gap {
                g if g >= 2 * 86_400 => format!("{}d", g / 86_400),
                g if g >= 86_400 => "1d".into(),
                _ => String::new(),
            };
            line = line.child(row().grow(1.0).min_w(6.0).max_w(56.0).gap(4.0).items_center()
                .child(el().grow(1.0).h(1.5).radius(1.0).fill(t.edge))
                .children((!took.is_empty()).then(|| text(took).font(font(11.0, 600.0)).color(t.soft)))
                .children((gap >= 86_400).then(|| el().grow(1.0).h(1.5).radius(1.0).fill(t.edge))));
        }
        let id = m.id;
        line = line.child(el().key(format!("time-{id:x}")).role("button").label(format!("Go to {}, {}", m.name, crate::ui::moment(m.received))).help(format!("{}, {}", m.name, crate::ui::moment(m.received))).focusable(true)
            .radius(12.0).padding(2.0).hover(t.hover).press_scale(0.94)
            .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 22.0))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.unroll(id);
                tx.scroll_into_view_in(crate::app::READER, format!("m{id:x}"));
            }));
    }
    Some(line)
}

/// The other conversation, beside the one that's open.
pub fn beside(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> Option<El> {
    let (thread, all) = app.beside()?;
    let last = &all.last()?.0;
    let subject = app.called.get(thread).cloned().unwrap_or_else(|| last.subject.clone());
    let thread = *thread;
    let mut body = col().w_full().px(28.0).pt(24.0).pb(60.0).gap(14.0)
        .child(words(t, subject, 21.0, 700.0));
    for (i, (m, p)) in all.iter().enumerate() {
        body = body.child(col().w_full().gap(12.0)
            .children((i > 0).then(|| el().w_full().h(hair).fill(t.edge)))
            .child(row().w_full().gap(8.0).items_center()
                .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 28.0))
                .child(text(m.name.clone()).font(font(14.0, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(text(crate::ui::when(m.received)).font(font(12.5, 400.0)).color(t.soft)))
            .children(set(app, t, p)));
    }
    Some(col().key("beside").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().fill(t.bg)
        .child(row().w_full().h(crate::ui::BAR_H).px(14.0).gap(8.0).items_center().window_drag()
            .child(button(t, "beside-swap", "Answer This One", false).on_press(move |s: &mut App, tx: &mut Tx| {
                if let Some(a) = s.open {
                    s.open_beside(&[thread, a], tx);
                }
            }))
            .child(el().grow(1.0))
            .child(button(t, "beside-close", "Close", false).on_press(|s: &mut App| s.close_beside())))
        .child(el().w_full().h(hair).fill(t.edge))
        .child(col().key("beside-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body).scroll_bar(kit)))
}

/// A message as clean text.
pub fn clean(app: &App, t: &Theme, body: &str) -> El {
    let p = parts(body);
    if p.is_empty() {
        return soft(t, "There’s no text to show this way.").mt(16.0);
    }
    col().key("clean").w_full().max_w(640.0).pt(14.0).gap(14.0)
        .child(text(plural(minutes(&p), "minute")).font(font(12.5, 500.0)).color(t.soft))
        .children(set(app, t, &p))
}

/// A message's own words, set for reading.
pub fn body(app: &App, t: &Theme, bulk: bool, body: &str) -> El {
    let p = pieces(bulk, body);
    if p.is_empty() { soft(t, "There’s no text to show this way.") } else { col().w_full().gap(12.0).children(set(app, t, &p[..p.len().min(60)])) }
}

/// Pieces of a message, set for reading.
fn set(app: &App, t: &Theme, p: &[Part]) -> Vec<El> {
    let size = app.prefs.size as f32 + 2.0;
    let face = |s: f32| read_in(if app.prefs.face.is_empty() { "serif" } else { &app.prefs.face }, s);
    p.iter().cloned().map(|p| match p {
            Part::Head(w) => text(w).font(leaded(size + 3.0, 700.0, (size + 3.0) * 1.35)).color(t.text).wrap().selectable(true).w_full().mt(8.0),
            Part::Words(w) => text(w).font(face(size)).color(t.text).wrap_anywhere().selectable(true).w_full(),
            Part::Item(w) => row().w_full().gap(10.0)
                .child(text("•").font(face(size)).color(t.accent))
                .child(text(w).font(face(size)).color(t.text).wrap_anywhere().selectable(true).grow(1.0).min_w(0.0)),
        }).collect()
}

/// Several messages, one after another.
pub fn together(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let all = &app.reading_in.together;
    let long: usize = all.iter().map(|(_, p)| minutes(p)).sum();
    let mut body = col().w_full().max_w(640.0).gap(14.0)
        .child(text("Read Together").font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, format!("{}, about {}", plural(all.len(), "message"), plural(long, "minute")), 21.0, 700.0));
    for (i, (m, p)) in all.iter().enumerate() {
        let thread = m.thread;
        body = body.children((i > 0).then(|| el().w_full().h(hair).fill(t.edge).mt(18.0).mb(4.0)))
            .child(row().key(format!("part-{:x}", m.id)).role("button").label(format!("Open {}", m.subject)).focusable(true).w_full().px(8.0).py(8.0).ml(-8.0).gap(10.0).items_center().radius(9.0).hover(t.hover)
                .child(crate::ui::avatar(app, &m.address, &m.name, m.bulk, 30.0))
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(app.called.get(&thread).cloned().unwrap_or_else(|| m.subject.clone())).font(font(15.0, 700.0)).color(t.text).truncate().w_full())
                    .child(text(m.name.clone()).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .child(text(crate::ui::when(m.received)).font(font(12.5, 400.0)).color(t.soft))
                .on_press(move |s: &mut App, tx: &mut Tx| s.show(thread, tx)))
            .children(if p.is_empty() { vec![soft(t, "There’s no text to show this way.")] } else { set(app, t, p) });
    }
    crate::home::wide(t, kit, "page", body, 760.0)
}

/// The note on the open conversation, or the box to write one.
pub fn note(app: &App, t: &Theme, thread: i64) -> Option<El> {
    let card = || col().w_full().mt(14.0).px(14.0).py(11.0).gap(8.0).radius(10.0).fill(rune::Color::srgb(0xE2A52B).alpha(if t.dark { 0.16 } else { 0.13 }));
    if let Some((_, e)) = app.reading_in.noting.as_ref().filter(|(n, _)| *n == thread) {
        return Some(card().key("note-box")
            .child(text_input(e, leaded(14.0, 400.0, 21.0)).key("note").label("Note on this conversation").placeholder("Only you see this", t.faint)
                .on_edit(|s: &mut App| &mut s.reading_in.noting.as_mut().expect("a note is being written").1).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().min_h(44.0))
            .child(row().gap(8.0)
                .child(button(t, "note-save", "Save", true).on_press(|s: &mut App| s.save_note()))
                .child(button(t, "note-drop", "Cancel", false).on_press(|s: &mut App| s.reading_in.noting = None))));
    }
    let said = app.store.note(thread)?;
    Some(card().key("note-shown").role("button").label("Change your note").focusable(true).hover(t.hover)
        .child(text("Your note").font(font(12.0, 700.0)).color(t.soft))
        .child(text(said).font(leaded(14.0, 400.0, 21.0)).color(t.text).wrap_anywhere().w_full())
        .on_press(|s: &mut App, tx: &mut Tx| s.edit_note(tx)))
}

/// The box to call a conversation something else.
pub fn name_box(app: &App, t: &Theme, thread: i64) -> Option<El> {
    let (_, e) = app.reading_in.renaming.as_ref().filter(|(n, _)| *n == thread)?;
    Some(row().key("called-box").w_full().gap(8.0).items_center()
        .child(el().grow(1.0).min_w(0.0).px(10.0).py(6.0).radius(8.0).fill(t.field).child(text_input(e, font(18.0, 700.0)).key("called").label("Your name for this conversation").placeholder("Empty puts its subject back", t.faint)
            .on_edit(|s: &mut App| &mut s.reading_in.renaming.as_mut().expect("a conversation is being named").1).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full()
            .on_submit(|s: &mut App, _: &mut Tx| s.save_name())))
        .child(button(t, "called-save", "Save", true).on_press(|s: &mut App| s.save_name()))
        .child(button(t, "called-drop", "Cancel", false).on_press(|s: &mut App| s.reading_in.renaming = None)))
}

pub fn clips(app: &App, t: &Theme, kit: &rune_kit::Kit, hair: f32) -> El {
    let all = &app.reading_in.clips;
    let mut body = col().w_full().gap(8.0)
        .child(text("Clips").font(font(13.0, 600.0)).color(t.soft))
        .child(words(t, if all.is_empty() { "Nothing kept yet".to_string() } else { plural(all.len(), "clip") }, 21.0, 700.0).mb(4.0));
    if all.is_empty() {
        body = body.child(soft(t, "Select words in a message, right-click them and choose Keep This Clip. They stay here with a way back to the message."));
    } else {
        body = body.child(group(t, hair, all.iter().map(|c| {
            let (n, thread, said) = (c.n, c.thread, c.words.clone());
            col().key(format!("clip-{n}")).w_full().px(16.0).py(13.0).gap(8.0)
                .child(text(c.words.clone()).font(leaded(14.5, 450.0, 22.0)).color(t.text).wrap_anywhere().selectable(true).w_full())
                .child(row().w_full().gap(8.0).items_center()
                    .child(text(format!("{} · {}", c.who, c.subject)).font(font(12.5, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0))
                    .child(button(t, &format!("clip-copy-{n}"), "Copy", false).on_press(move |s: &mut App, tx: &mut Tx| {
                        tx.copy(&said);
                        s.say("Copied");
                    }))
                    .child(button(t, &format!("clip-open-{n}"), "Open Message", false).on_press(move |s: &mut App, tx: &mut Tx| s.show(thread, tx)))
                    .child(button(t, &format!("clip-drop-{n}"), "Remove", false).on_press(move |s: &mut App| s.drop_clip(n))))
        }).collect()));
    }
    crate::home::wide(t, kit, "page", body, 760.0)
}

pub fn issue(app: &App, t: &Theme, kit: &rune_kit::Kit, _: f32) -> El {
    let all = &app.reading_in.issue;
    let long: usize = all.iter().map(|s| s.minutes).sum();
    let mut body = col().w_full().gap(10.0)
        .child(text(crate::today::date(now())).font(font(13.0, 600.0)).color(t.soft))
        .child(text("This Week’s Reading").font(rune::TextStyle { weight: 700.0, ..read_in("serif", 34.0) }).color(t.text).wrap().w_full())
        .child(text(if all.is_empty() { "No newsletters to read this week.".to_string() } else { format!("{}, about {} to read", plural(all.len(), "newsletter"), plural(long, "minute")) }).font(font(13.5, 400.0)).color(t.soft).mb(6.0))
        .children((all.len() > 1).then(|| row().child(button(t, "issue-all", "Read It All on One Page", false).on_press(|s: &mut App, tx: &mut Tx| {
            let threads: Vec<i64> = s.reading_in.issue.iter().map(|s| s.thread).collect();
            s.read_together(&threads, tx);
        }))));
    let by = |s: &Story, big: bool| {
        row().w_full().gap(8.0).items_center()
            .child(crate::ui::avatar(app, &s.address, &s.name, true, if big { 26.0 } else { 22.0 }))
            .child(text(s.name.clone()).font(font(12.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(text(format!("{} min", s.minutes)).font(font(12.0, 500.0)).color(t.soft))
    };
    let story = |i: usize, s: &Story, big: bool| {
        let (thread, id) = (s.thread, s.id);
        let size = if big { 25.0 } else { 16.5 };
        col().key(format!("story-{i}")).role("button").label(format!("{}, {}", s.subject, s.name)).focusable(true).grow(1.0).flex_basis(0.0).min_w(0.0)
            .px(if big { 22.0 } else { 16.0 }).py(if big { 20.0 } else { 14.0 }).gap(10.0).radius(14.0).fill(if big { t.accent.alpha(if t.dark { 0.14 } else { 0.08 }) } else { t.field }).hover(t.hover).press_scale(0.99)
            .child(by(s, big))
            .child(text(s.subject.clone()).font(rune::TextStyle { weight: 700.0, line_height: size * 1.25, ..read_in("serif", size) }).color(if s.seen { t.soft } else { t.text }).wrap().w_full())
            .child(text(s.start.clone()).font(leaded(if big { 14.5 } else { 13.0 }, 400.0, if big { 22.0 } else { 19.5 })).color(t.soft).wrap().max_lines(if big { 4 } else { 3 }).w_full())
            .on_press(move |s: &mut App, tx: &mut Tx| s.read_story(thread, id, tx))
    };
    if let Some((lead, rest)) = all.split_first() {
        body = body.child(row().w_full().child(story(0, lead, true)));
        for (r, pair) in rest.chunks(2).enumerate() {
            body = body.child(row().w_full().gap(10.0).items_stretch()
                .children(pair.iter().enumerate().map(|(k, s)| story(1 + r * 2 + k, s, false)))
                .children((pair.len() == 1).then(|| el().grow(1.0).flex_basis(0.0).px(16.0))));
        }
    } else {
        body = body.child(row().gap(10.0).items_center().child(icon(&icons::LETTER, 20.0).color(t.soft)).child(soft(t, "Mail in the Newsletters category shows here for a week, in your inbox or archived. What you’ve deleted doesn’t.")));
    }
    crate::home::wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newsletter_reads_without_its_furniture() {
        let body = "View in browser (https://x.test/v?id=9)\n\nThe Desert Dispatch\n\nThis week the monsoon came late, and\nthe washes ran for two days before\nanyone noticed the bridge was out.\n\nWhat to plant now\n\n- Desert marigold\n- Penstemon\n\nhttps://track.x.test/abc\n\nUnsubscribe | Manage preferences\n\n© 2026 Dispatch, 1 Main St";
        assert_eq!(parts(body), [
            Part::Head("The Desert Dispatch".into()),
            Part::Words("This week the monsoon came late, and the washes ran for two days before anyone noticed the bridge was out.".into()),
            Part::Head("What to plant now".into()),
            Part::Item("Desert marigold".into()),
            Part::Item("Penstemon".into()),
        ]);
        assert_eq!(minutes(&parts(body)), 1);
        assert!(parts("https://only.a/link\n\n---").is_empty());
        let long = format!("Our privacy policy changed, and {}", "here is a full account of why it matters to readers. ".repeat(6));
        assert_eq!(parts(&long).len(), 1, "a paragraph about it stays");
    }
}
