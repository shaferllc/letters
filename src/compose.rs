//! Writing and sending. A message waits ten seconds before it goes, so it can be called back.
//! Agents can put drafts here. Only the Send button and the answers to an invitation send.

use std::path::PathBuf;
use std::process::Command;

use mail_builder::MessageBuilder;
use mail_builder::mime::MimePart;
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};

use crate::app::{App, Letter, Page, Undo, now, plural};
use crate::event::Answer;
use crate::provider::{Kind, domain, is_address};
use crate::smtp;
use crate::sync::Job;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    #[serde(skip)]
    pub id: i64,
    /// The account it goes from.
    pub from: String,
    pub to: String,
    pub cc: String,
    /// Who gets it without the others seeing.
    pub bcc: String,
    pub subject: String,
    pub body: String,
    /// The message it answers, as it will be repeated underneath.
    pub quoted: String,
    /// The Message-ID it answers, and the ones before that.
    pub answers: String,
    pub references: Vec<String>,
    /// A calendar file, when it answers an invitation, and that invitation's id.
    pub calendar: String,
    pub event: String,
    /// Whether it passes a message on.
    pub forwards: bool,
    /// How many days to wait for an answer before saying there's been none. 0 for not at all.
    pub remind: i64,
    /// Its own Message-ID, once it's on its way.
    pub message: String,
    /// The address of the account's it goes from, when that isn't its main one.
    pub alias: String,
    /// Whether its account's signature is left out.
    pub unsigned: bool,
    /// When someone asked for it to go, if not straight away.
    pub later: i64,
    /// Copies of what goes with it.
    pub files: Vec<PathBuf>,
    /// Whether each person it's to gets one of their own.
    pub apart: bool,
    /// What went wrong last time.
    pub trouble: String,
}

impl Draft {
    /// The address it goes from.
    pub fn sender(&self) -> &str {
        if self.alias.is_empty() { &self.from } else { &self.alias }
    }

    /// Whether nothing has been written. An answer comes with its people and subject filled in.
    fn is_blank(&self) -> bool {
        self.body.trim().is_empty() && self.files.is_empty() && !self.forwards && (!self.answers.is_empty() || (self.to.is_empty() && self.subject.is_empty()))
    }
}

/// The draft on screen.
pub struct Writing {
    pub draft: Draft,
    pub name: TextEdit,
    pub to: TextEdit,
    pub cc: TextEdit,
    pub bcc: TextEdit,
    /// Whether the line for Bcc is open.
    pub bcc_shown: bool,
    pub subject: TextEdit,
    pub body: TextEdit,
    pub files: Vec<PathBuf>,
    pub trouble: Option<String>,
    /// What to look at before it goes.
    pub notes: Vec<crate::check::Note>,
    /// Whether it's shown the way it will look.
    pub looks: bool,
    /// When a version was last kept.
    pub kept_at: i64,
    /// What the message it answers asks, and an answer to each while they're being filled in.
    pub asked: Vec<String>,
    pub blanks: Vec<TextEdit>,
    /// The signature for one person, while it's being changed.
    pub signing: Option<TextEdit>,
}

impl Writing {
    pub fn new(draft: Draft, name: String) -> Self {
        Self {
            name: TextEdit::new(name),
            to: TextEdit::new(draft.to.clone()),
            cc: TextEdit::new(draft.cc.clone()),
            bcc: TextEdit::new(draft.bcc.clone()),
            bcc_shown: !draft.bcc.is_empty(),
            subject: TextEdit::new(draft.subject.clone()),
            body: TextEdit::new(draft.body.clone()),
            files: draft.files.clone(),
            trouble: (!draft.trouble.is_empty()).then(|| draft.trouble.clone()),
            notes: Vec::new(),
            looks: false,
            kept_at: now(),
            asked: Vec::new(),
            blanks: Vec::new(),
            signing: None,
            draft,
        }
    }

    /// The draft as typed so far.
    fn typed(&self) -> Draft {
        Draft {
            to: self.to.text.to_string(),
            cc: self.cc.text.to_string(),
            bcc: self.bcc.text.to_string(),
            subject: self.subject.text.to_string(),
            body: self.body.text.to_string(),
            files: self.files.clone(),
            ..self.draft.clone()
        }
    }
}

/// People in a To or Cc line, or what's wrong with it. Takes `Name <address>` and bare addresses.
pub fn people(line: &str) -> Result<Vec<(String, String)>, String> {
    let (mut parts, mut quoted, mut from) = (Vec::new(), false, 0);
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' | ';' if !quoted => {
                parts.push(&line[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&line[from..]);
    let mut out: Vec<(String, String)> = Vec::new();
    for p in parts.into_iter().map(str::trim).filter(|p| !p.is_empty()) {
        let (name, address) = match p.rsplit_once('<') {
            Some((n, a)) => (n.trim().trim_matches('"').to_string(), a.trim_end_matches('>').trim()),
            None => (String::new(), p),
        };
        if !is_address(address) || !address.is_ascii() {
            return Err(format!("“{p}” isn’t an email address."));
        }
        let address = address.to_lowercase();
        if out.iter().all(|(_, a)| *a != address) {
            out.push((name, address));
        }
    }
    Ok(out)
}

/// The name on this Mac's account.
fn owner() -> String {
    if cfg!(test) {
        return "Alex Morgan".into();
    }
    let said = Command::new("/usr/bin/id").arg("-F").output().ok();
    said.and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default().trim().into()
}

/// What kind of file it is, for the few kinds mail apps show in place.
fn kind_of(f: &std::path::Path) -> &'static str {
    match f.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("heic") => "image/heic",
        Some("txt" | "log") => "text/plain",
        Some("csv") => "text/csv",
        Some("zip") => "application/zip",
        // Only Letters makes these, and only to invite people.
        Some("ics") => "text/calendar; charset=utf-8; method=REQUEST",
        _ => "application/octet-stream",
    }
}

fn mime(d: &Draft, name: &str, sign: &str, message_id: &str, now: i64, rich: bool) -> Result<(Vec<String>, Vec<u8>), String> {
    let (to, cc) = (people(&d.to)?, people(&d.cc)?);
    let mut all: Vec<String> = to.iter().chain(&cc).map(|(_, a)| a.clone()).collect();
    // Given to the mail server and nowhere in the message, which is what keeps them from being seen.
    for (_, a) in people(&d.bcc)? {
        if !all.contains(&a) {
            all.push(a);
        }
    }
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // A picture that isn't attached any more leaves nothing behind.
    let mut body = d.body.clone();
    let inside: Vec<String> = crate::md::pictures(&body);
    for name in inside.iter().filter(|n| d.files.iter().all(|f| crate::files::shown(f) != **n)) {
        body = body.replace(&format!("![{name}]"), "");
    }
    let rich = rich && d.calendar.is_empty() && crate::md::is_formatted(&body);
    let words = if rich { crate::md::plain(&body) } else { body.replace("![", "[") };
    let own = if sign.is_empty() { words } else { format!("{}\n\n{sign}", words.trim_end()) };
    let text = if d.quoted.is_empty() { own } else { format!("{}\n\n{}", own.trim_end(), d.quoted) };
    let mut m = MessageBuilder::new()
        .from((one_line(name), d.sender().to_string()))
        .to(to)
        .subject(one_line(&d.subject))
        .date(now)
        .message_id(message_id.to_string());
    if !cc.is_empty() {
        m = m.cc(cc);
    }
    if !d.answers.is_empty() {
        m = m.in_reply_to(d.answers.clone());
        let mut ids = d.references.clone();
        ids.push(d.answers.clone());
        m = m.references(ids);
    }
    for f in &d.files {
        let bytes = std::fs::read(f).map_err(|_| format!("{} is missing.", crate::files::shown(f)))?;
        let name = crate::files::shown(f);
        m = if rich && inside.contains(&name) {
            m.inline(kind_of(f), crate::md::cid(&name), bytes)
        } else {
            m.attachment(kind_of(f), name, bytes)
        };
    }
    m = if rich {
        m.text_body(text).html_body(crate::md::page(&body, sign, &d.quoted))
    } else if d.calendar.is_empty() {
        m.text_body(text)
    } else {
        m.body(MimePart::new(
            "multipart/alternative",
            vec![
                MimePart::new("text/plain; charset=utf-8", text),
                MimePart::new("text/calendar; charset=utf-8; method=REPLY", d.calendar.clone()),
            ],
        ))
    };
    m.write_to_vec().map(|raw| (all, raw)).map_err(|e| e.to_string())
}

/// Who a draft goes to and what's sent, for tests.
#[cfg(test)]
pub fn made(d: &Draft) -> (Vec<String>, Vec<u8>) {
    mime(d, "Alex", "", "m@x", 1_798_830_000, true).unwrap()
}

impl App {
    /// The name mail from an account carries.
    pub fn my_name(&self, account: &str) -> String {
        self.store.setting(&format!("name {account}")).filter(|n| !n.is_empty()).unwrap_or_else(owner)
    }

    /// What goes under mail from an account.
    pub fn signature(&self, account: &str) -> String {
        self.store.setting(&format!("signature {account}")).unwrap_or_default()
    }

    /// What goes under this message. An answer to an invitation is the calendar's to word.
    pub fn signed(&self, d: &Draft) -> String {
        if d.unsigned || !d.calendar.is_empty() { String::new() } else {
            Self::only_to(&d.to).and_then(|(_, a)| self.signature_for(&a)).unwrap_or_else(|| self.signature(&d.from))
        }
    }

    fn start_writing(&mut self, draft: Draft, focus: &'static str, tx: &mut Tx) {
        self.save_writing();
        let name = self.my_name(&draft.from);
        self.contacts = self.store.contacts().unwrap_or_default();
        let asked = self.asked_in(&draft);
        self.writing = Some(Writing { asked, ..Writing::new(draft, name) });
        self.page = Page::Write;
        self.ink = None;
        self.read_shots();
        self.read_drafts();
        tx.focus(focus, false);
    }

    pub fn write_new(&mut self, tx: &mut Tx) {
        let mut here = self.accounts.iter().filter(|a| self.shows(None, &a.email));
        let chosen = here.clone().find(|a| a.email == self.prefs.from).map(|a| a.email.clone());
        let from = self.only.clone().or(chosen).or_else(|| here.next().map(|a| a.email.clone()));
        if let Some(from) = from {
            self.start_writing(Draft { from, remind: self.prefs.remind, ..Draft::default() }, "to", tx);
        }
    }

    pub fn write_new_from(&mut self, email: &str, tx: &mut Tx) {
        self.start_writing(Draft { from: email.into(), remind: self.prefs.remind, ..Draft::default() }, "to", tx);
    }

    pub fn write_to(&mut self, name: &str, address: &str, tx: &mut Tx) {
        self.write_new(tx);
        // From the account they know.
        if let Some((a, _)) = self.store.writes_to(address).into_iter().next().filter(|(a, _)| self.accounts.iter().any(|x| x.email == *a)) {
            self.write_from(&a);
        }
        if let Some(w) = &mut self.writing {
            w.to = TextEdit::new(if name.is_empty() || name.contains('@') { address.to_string() } else { format!("\"{}\" <{address}>", name.replace('"', "")) });
            tx.focus("subject", false);
        }
    }

    /// A draft that answers a message.
    pub fn answer(&self, l: &Letter, all: bool, body: &str) -> Draft {
        let mine = |a: &str| self.is_mine(&l.mail.account, a);
        let e = &l.extra;
        let sender = if e.reply_to.is_empty() { &l.mail.address } else { &e.reply_to };
        // Answering one's own message goes on to the people it was sent to.
        let own = mine(&l.mail.address);
        let mut to: Vec<&String> = if own { e.to.iter().filter(|a| !mine(a)).collect() } else { vec![sender] };
        if to.is_empty() {
            to = e.to.iter().collect();
        }
        let mut cc: Vec<&String> = Vec::new();
        if all {
            to.extend(e.to.iter().filter(|a| !mine(a)));
            cc.extend(e.cc.iter().filter(|a| !mine(a)));
        }
        // No one gets it twice.
        let mut seen: Vec<String> = Vec::new();
        let mut once = |list: Vec<&String>| -> String {
            let new: Vec<String> = list.into_iter().filter(|a| {
                let first = !seen.contains(a);
                if first {
                    seen.push((*a).clone());
                }
                first
            }).cloned().collect();
            new.join(", ")
        };
        let (to, cc) = (once(to), once(cc));
        // It goes from the address it came to.
        let others = self.aliases(&l.mail.account);
        let alias = e.to.iter().chain(&e.cc).find(|a| others.contains(a)).cloned().unwrap_or_default();
        let subject = &l.mail.subject;
        let again = subject.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("re:"));
        let quoted: String = l.body.lines().map(|line| format!("> {line}\n")).collect();
        let mut references = e.references.clone();
        references.retain(|r| *r != e.message_id);
        Draft {
            from: l.mail.account.clone(),
            alias,
            to,
            cc,
            subject: if again { subject.clone() } else { format!("Re: {subject}") },
            body: body.into(),
            quoted: format!("On {}, {} wrote:\n{quoted}", crate::ui::moment(l.mail.received), l.mail.name),
            answers: e.message_id.clone(),
            references,
            remind: self.prefs.remind,
            ..Draft::default()
        }
    }

    pub fn reply(&mut self, all: bool, tx: &mut Tx) {
        if let Some(l) = self.letters.last() {
            let draft = self.answer(l, all, "");
            self.start_writing(draft, "body", tx);
        }
    }

    /// Opens a place to answer someone on Today, under what they wrote.
    pub fn quick_reply(&mut self, id: i64, tx: &mut Tx) {
        self.quick_notes.clear();
        if self.quick.as_ref().is_some_and(|(q, _)| *q == id) {
            self.quick = None;
            return tx.blur();
        }
        self.quick = Some((id, TextEdit::new("")));
        self.contacts = self.store.contacts().unwrap_or_default();
        tx.focus("quick", false);
    }

    pub fn send_quick(&mut self, tx: &mut Tx) {
        let Some((id, e)) = &self.quick else { return };
        let body = e.text.trim().to_string();
        if body.is_empty() {
            return self.say("Write something first");
        }
        let Some(l) = self.store.get(*id).ok().flatten().and_then(|m| self.letter_of(m)) else { return };
        let draft = self.answer(&l, false, &body);
        if let Err(why) = people(&draft.to).and_then(|to| if to.is_empty() { Err("There’s no address to answer.".into()) } else { Ok(()) }) {
            return self.say(&why);
        }
        let notes = self.look_over(&draft);
        if notes.iter().any(|n| !self.quick_notes.contains(n)) {
            self.quick_notes = notes;
            return;
        }
        self.quick_notes.clear();
        self.quick = None;
        tx.blur();
        let who = l.mail.name.clone();
        self.queue(draft, &format!("Sending to {who}…"));
        self.look_at_today();
    }

    /// The messages that answers on their way out are to.
    pub fn being_answered(&self) -> Vec<String> {
        self.outbox.iter().filter_map(|(id, _)| self.store.draft(*id)).map(|d| d.answers).filter(|a| !a.is_empty()).collect()
    }

    /// Passes the open message on, with its files.
    pub fn forward(&mut self, tx: &mut Tx) {
        let Some(l) = self.letters.last() else { return };
        let m = &l.mail;
        let bare = m.subject.trim_start_matches("Fwd: ");
        let draft = Draft {
            from: m.account.clone(),
            subject: format!("Fwd: {bare}"),
            quoted: format!(
                "---------- Forwarded message ----------\nFrom: {} <{}>\nDate: {}\nSubject: {}\nTo: {}\n\n{}",
                m.name, m.address, crate::ui::moment(m.received), m.subject, l.extra.to.join(", "), l.body
            ),
            forwards: true,
            ..Draft::default()
        };
        let (id, files) = (m.id, !l.attachments.is_empty());
        self.start_writing(draft, "to", tx);
        if files {
            self.fetch_files(id, crate::files::Want::Forward);
        }
    }

    pub fn edit_draft(&mut self, id: i64, tx: &mut Tx) {
        if self.in_small_window(id) {
            return tx.focus_window("jot");
        }
        if let Some(key) = self.desk_of(id) {
            return tx.focus_window(key);
        }
        self.save_writing();
        let found = self.store.drafts().unwrap_or_default().into_iter().find(|d| d.id == id);
        if let Some(d) = found {
            self.start_writing(d, "body", tx);
        }
    }

    pub fn write_from(&mut self, address: &str) {
        let owner = self.accounts.iter().find(|a| a.email != address && self.aliases(&a.email).iter().any(|x| x == address)).map(|a| a.email.clone());
        let alias = if owner.is_some() { address.to_string() } else { String::new() };
        let account = owner.as_deref().unwrap_or(address);
        let name = self.my_name(account);
        if let Some(w) = &mut self.writing {
            w.draft.from = account.into();
            w.draft.alias = alias;
            w.name = TextEdit::new(name);
        }
    }

    /// Keeps what has been typed.
    pub fn save_writing(&mut self) {
        let Some(w) = &mut self.writing else { return };
        let typed = w.typed();
        if typed != w.draft || typed.trouble != w.trouble.clone().unwrap_or_default() {
            let (id, old) = (w.draft.id, w.draft.body.clone());
            // What a big cut took is kept straight away. Otherwise a version every two minutes will do.
            let cut = old.chars().count() > typed.body.chars().count() + 40;
            if id != 0 && old != typed.body && !old.trim().is_empty() && (cut || w.kept_at + 120 <= now()) {
                self.store.keep_version(id, now(), &old).ok();
                w.kept_at = now();
            }
            w.draft = typed;
            w.draft.trouble = w.trouble.clone().unwrap_or_default();
            // One with nothing in it isn't kept until there is.
            if w.draft.id == 0 && !w.draft.is_blank() {
                w.draft.id = self.store.add_draft(&w.draft).unwrap_or_default();
            } else if w.draft.id != 0 {
                self.store.set_draft(&w.draft, None).ok();
            }
        }
    }

    /// Lists earlier versions of the message being written, to go back to one.
    pub fn show_earlier(&mut self, tx: &mut Tx) {
        self.save_writing();
        let Some(id) = self.writing.as_ref().map(|w| w.draft.id) else { return };
        let all = self.store.earlier(id).unwrap_or_default();
        if all.is_empty() {
            return self.say("There are no earlier versions yet. One is kept every couple of minutes as you write");
        }
        let menu = all.iter().fold(rune::PopupMenu::new(), |m, (n, at, body)| {
            let start: String = body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(46).collect();
            m.item(rune::PopupItem::new(n.to_string(), format!("{}  {start}…", crate::ui::clock(&rune::LocalTime::at(at * 1000)))))
        });
        tx.popup_menu(menu, "earlier", move |s: &mut App, picked, tx| {
            if let Some(n) = picked.and_then(|p| p.parse().ok()) {
                s.go_back_to(n, tx);
            }
        });
    }

    /// Puts back an earlier version. What it takes the place of is kept too.
    pub fn go_back_to(&mut self, n: i64, tx: &mut Tx) {
        let Some(w) = &mut self.writing else { return };
        let Some((_, _, body)) = self.store.earlier(w.draft.id).unwrap_or_default().into_iter().find(|(x, _, _)| *x == n) else { return };
        self.store.keep_version(w.draft.id, now(), &w.body.text).ok();
        w.kept_at = now();
        w.body = TextEdit::new(body);
        self.save_writing();
        tx.focus("body", false);
        self.say("Went back to that version");
    }

    /// Takes a picture or files off the clipboard as attachments. False leaves the paste to the text.
    pub fn paste_in(&mut self, c: &rune::ClipboardContent) -> bool {
        if !c.text().is_empty() || self.writing.is_none() {
            return false;
        }
        let files: Vec<PathBuf> = c.files().iter().map(|f| f.to_path_buf()).collect();
        if !files.is_empty() {
            self.attach_files(&files);
            return true;
        }
        let Some(image) = c.image() else { return false };
        self.attach_picture(image.png());
        true
    }

    pub fn attach_picture(&mut self, png: &[u8]) {
        let t = rune::LocalTime::at(now() * 1000);
        let dir = std::env::temp_dir().join(format!("letters-paste-{}", std::process::id()));
        let file = dir.join(format!("Screenshot {:04}-{:02}-{:02} at {:02}.{:02}.{:02}.png", t.year, t.month, t.day, t.hour, t.minute, t.second));
        if std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, png)).is_ok() {
            self.attach_files(&[file]);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Leaves the draft for later, unless there's nothing in it.
    pub fn stop_writing(&mut self, tx: &mut Tx) {
        self.save_writing();
        let Some(w) = self.writing.take() else { return };
        if w.draft.is_blank() {
            self.store.drop_draft(w.draft.id).ok();
        } else {
            self.say("Saved in Drafts");
        }
        self.done_writing(tx);
    }

    fn done_writing(&mut self, tx: &mut Tx) {
        self.writing = None;
        self.read_drafts();
        self.page = Page::Read;
        tx.blur();
    }

    pub fn discard(&mut self, id: i64, tx: &mut Tx) {
        self.drop_holds(id);
        // Only the words come back. Copies of files go when the draft does, and the originals are where they were.
        if let Some(d) = self.store.draft(id) {
            crate::files::forget(&d.files);
            if !(d.body.trim().is_empty() && d.subject.is_empty() && d.to.is_empty()) {
                self.did("Threw away a draft", move |s, _| {
                    s.store.add_draft(&Draft { id: 0, files: Vec::new(), ..d }).ok();
                    s.read_drafts();
                });
            }
        }
        self.store.drop_draft(id).ok();
        if self.writing.as_ref().is_some_and(|w| w.draft.id == id) {
            self.done_writing(tx);
        }
        if self.in_small_window(id) {
            self.jot.writing = None;
        }
        if let Some(d) = self.desk_of(id).and_then(|k| self.desks.all.get_mut(&k)) {
            d.writing = None;
        }
        self.read_drafts();
        self.done("Draft thrown away");
    }

    /// Up to four people whose name or address starts like the last one being typed.
    pub fn suggested(&self) -> Vec<(String, String)> {
        self.writing.as_ref().map(|w| self.suggest_for(w)).unwrap_or_default()
    }

    pub fn suggest_for(&self, w: &Writing) -> Vec<(String, String)> {
        self.fitting(&w.to.text.rsplit(',').next().unwrap_or_default().trim().to_lowercase())
    }

    /// People whose name or address begins with what's typed.
    pub fn fitting(&self, last: &str) -> Vec<(String, String)> {
        if last.chars().count() < 2 || last.contains('>') || self.contacts.iter().any(|(_, a)| a == last) || self.book.of(last).is_some() {
            return Vec::new();
        }
        // Each word typed begins a word of the name, so a first and a last name find someone.
        let last = crate::card::plain(last);
        let fits = |n: &str, a: &str| a.starts_with(last.as_str()) || {
            let n = crate::card::plain(n);
            last.split_whitespace().all(|w| n.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w)))
        };
        let mut out: Vec<(String, String)> = self.contacts.iter().filter(|(n, a)| fits(n, a)).take(4).cloned().collect();
        // Then those in Contacts who haven't written, by what they're called or where they work too.
        for c in &self.book.all {
            let (name, known) = (c.name(), format!("{} {} {}", c.name(), c.nick, c.company));
            for e in &c.emails {
                let a = e.value.to_lowercase();
                if out.len() < 6 && fits(&known, &a) && !out.iter().any(|(_, x)| x.eq_ignore_ascii_case(&a)) {
                    out.push((name.clone(), a));
                }
            }
        }
        out
    }

    pub fn take_suggestion(&mut self, address: &str, tx: &mut Tx) {
        if let Some(w) = &mut self.writing {
            let before = w.to.text.rsplit_once(',').map(|(b, _)| format!("{b}, ")).unwrap_or_default();
            w.to = TextEdit::new(format!("{before}{address}"));
            tx.focus("subject", false);
        }
    }

    /// The Send button.
    pub fn send(&mut self, tx: &mut Tx) {
        self.send_at(None, tx);
    }

    /// Sends what's being written, in a moment or at a time someone picked.
    pub fn send_at(&mut self, later: Option<i64>, tx: &mut Tx) {
        self.save_writing();
        // A forwarded message waits for its files, so they aren't left behind.
        if self.wanted.iter().any(|(_, w)| *w == crate::files::Want::Forward) {
            return self.say("Still getting the files. Try again in a moment");
        }
        let Some(w) = &mut self.writing else { return };
        let checked = people(&w.draft.to).and_then(|to| {
            let mut cc = people(&w.draft.cc)?;
            cc.extend(people(&w.draft.bcc)?);
            if to.is_empty() {
                Err("Add who it’s to.".into())
            } else if w.draft.apart && to.len() > 1 && !cc.is_empty() {
                Err("Each gets their own, so there’s no one to copy. Move the people in Cc and Bcc to To, or turn off Send to Each Alone.".to_string())
            } else if w.draft.apart && to.len() > crate::pen::MOST_APART {
                Err(format!("That’s {} people. Letters sends to each alone for up to {}. More than that needs a mailing service, or yours may take it for junk.", to.len(), crate::pen::MOST_APART))
            } else {
                Ok(())
            }
        });
        if let Err(why) = checked {
            w.trouble = Some(why);
            return tx.focus("to", false);
        }
        if w.draft.subject.trim().is_empty() && w.trouble.as_deref() != Some(NO_SUBJECT) {
            w.trouble = Some(NO_SUBJECT.into());
            return tx.focus("subject", false);
        }
        let draft = w.draft.clone();
        let notes = self.look_over(&draft);
        let Some(w) = &mut self.writing else { return };
        w.trouble = None;
        // Said once. Sending again with nothing new to say sends it.
        if notes.iter().any(|n| !w.notes.contains(n)) {
            w.notes = notes;
            return tx.scroll_into_view_in("page", "notes");
        }
        w.draft.trouble.clear();
        w.draft.later = later.unwrap_or(0);
        let (draft, name) = (w.draft.clone(), w.name.text.trim().to_string());
        self.store.set_setting(&format!("name {}", draft.from), &name).ok();
        // Only an answer comes off the pile, not something passed on.
        let to = (!draft.answers.is_empty() && !draft.forwards).then_some(self.open).flatten();
        let first = people(&draft.to).ok().and_then(|p| p.first().map(|(_, a)| a.clone())).unwrap_or_default();
        self.done_writing(tx);
        let several = people(&draft.to).map_or(0, |p| p.len());
        if draft.apart && several > 1 {
            let whole = draft.clone();
            match self.send_apart(draft, later.unwrap_or_else(|| now() + self.prefs.wait)) {
                Ok(n) => {
                    let what = later.map_or_else(|| format!("Sending to {n} people, each alone…"), |at| format!("Goes to {n} people, each alone, on {}", crate::ui::moment(at)));
                    self.say_with(&what, Undo::Send);
                    if later.is_none() {
                        self.fly();
                    }
                }
                Err(why) => {
                    if whole.id != 0 {
                        self.edit_draft(whole.id, tx);
                    }
                    self.say(&why);
                }
            }
            return;
        }
        match later {
            Some(at) => self.queue_until(draft, &format!("Goes to {first} on {}", crate::ui::moment(at)), at),
            None => {
                self.queue(draft, &format!("Sending to {first}…"));
                self.fly();
            }
        }
        self.answered_one(to, tx);
    }

    /// Sends a message in ten seconds, unless it's called back.
    fn queue(&mut self, draft: Draft, what: &str) {
        self.queue_until(draft, what, now() + self.prefs.wait);
    }

    fn queue_until(&mut self, mut draft: Draft, what: &str, due: i64) {
        if draft.id == 0 {
            draft.id = self.store.add_draft(&draft).unwrap_or_default();
        }
        if draft.id == 0 || self.store.set_draft(&draft, Some(due)).is_err() {
            return self.say("Letters couldn’t save that, so it wasn’t sent");
        }
        self.outbox.push((draft.id, due));
        self.read_drafts();
        self.say_with(what, Undo::Send);
    }

    /// Calls back the last message that hasn't gone yet, and opens it.
    /// Whether a message is about to go and can still be called back.
    pub fn is_leaving(&self) -> bool {
        let just = self.notice.as_ref().is_some_and(|n| n.undo == Undo::Send);
        !self.outbox.is_empty() && (just || self.outbox.iter().any(|(id, _)| self.store.draft(*id).is_some_and(|d| d.later == 0)))
    }

    pub fn unsend(&mut self, tx: &mut Tx) -> bool {
        // One set for later is only called back this way while the notice about it is up.
        let just = self.notice.as_ref().is_some_and(|n| n.undo == Undo::Send);
        let near = |(id, _): &(i64, i64)| self.store.draft(*id).is_some_and(|d| d.later == 0);
        let Some(i) = (if just { self.outbox.len().checked_sub(1) } else { self.outbox.iter().rposition(near) }) else { return false };
        let (id, _) = self.outbox.remove(i);
        if let Some(keep) = self.call_back_batch(id) {
            self.notice = None;
            self.edit_draft(keep, tx);
            return true;
        }
        let Some(d) = self.store.draft(id) else { return false };
        self.notice = None;
        if d.calendar.is_empty() {
            self.store.set_draft(&Draft { later: 0, ..d }, None).ok();
            self.edit_draft(id, tx);
        } else {
            self.store.set_setting(&format!("answer {}", d.event), "").ok();
            self.store.drop_draft(id).ok();
            self.read_drafts();
            self.say("Answer called back");
        }
        true
    }

    /// Reads the drafts again, and what's set for later.
    pub fn read_drafts(&mut self) {
        self.drafts = self.store.drafts().unwrap_or_default();
        self.scheduled = self.store.scheduled().unwrap_or_default();
    }

    /// Takes a message set for later back to the drafts, and opens it.
    pub fn unschedule(&mut self, id: i64, tx: &mut Tx) {
        let Some(d) = self.store.draft(id) else { return };
        // Too late once it has started going.
        if self.outbox.iter().all(|(o, _)| *o != id) {
            return;
        }
        self.outbox.retain(|(o, _)| *o != id);
        self.store.set_draft(&Draft { later: 0, ..d }, None).ok();
        self.read_drafts();
        self.edit_draft(id, tx);
    }

    /// Sends what was set for a time that has come, while the app is closed. Returns copies for
    /// accounts whose service doesn't keep its own.
    pub fn post_scheduled(&mut self, now: i64) -> Vec<(String, Vec<u8>)> {
        let mut keep = Vec::new();
        for (d, _) in self.store.scheduled().unwrap_or_default().into_iter().filter(|(_, due)| *due <= now) {
            let d = self.stamp(d, now);
            let (done, raw) = match self.sealed(&d, now) {
                Ok((kind, user, password, letter)) => {
                    let done = smtp::send(kind, &user, &password, &letter);
                    if done.is_ok() && matches!(kind, Kind::Apple | Kind::Other) {
                        keep.push((d.from.clone(), letter.raw.clone()));
                    }
                    (done, letter.raw)
                }
                Err(why) => (Err(smtp::Error::Failed(why)), Vec::new()),
            };
            self.posted(d.id, done, raw);
        }
        keep
    }

    /// Marks a message as going, under an id of its own.
    fn stamp(&self, mut d: Draft, now: i64) -> Draft {
        let n = crate::provider::id(&d.from, &format!("{} {:?} {}", d.id, std::time::SystemTime::now(), d.body));
        d.message = format!("{n:x}.{now}@{}", domain(&d.from));
        self.store.set_draft(&d, Some(0)).ok();
        d
    }

    /// Sends what has waited long enough. Returns when to look again.
    pub fn post(&mut self, now: i64) -> Option<i64> {
        let ready: Vec<i64> = self.outbox.iter().filter(|(_, due)| *due <= now).map(|(id, _)| *id).collect();
        self.outbox.retain(|(_, due)| *due > now);
        for id in ready {
            let Some(d) = self.store.draft(id) else { continue };
            let d = self.stamp(d, now);
            if self.practice {
                match mime(&d, &self.my_name(&d.from), &self.signed(&d), &d.message, now, self.prefs.rich) {
                    Ok((_, raw)) => self.post_in_practice(&d, raw),
                    Err(why) => self.posted(id, Err(smtp::Error::Failed(why)), Vec::new()),
                }
                continue;
            }
            match self.sealed(&d, now) {
                Ok((kind, user, password, letter)) => {
                    let account = d.from.clone();
                    if let Some(handle) = self.handle.clone() {
                        std::thread::spawn(move || {
                            crate::wire::speak_for(&account);
                            let step = crate::wire::begin(&account, &format!("Sending to {}", letter.to.join(", ")), "Connecting");
                            let done = smtp::send(kind, &user, &password, &letter);
                            step.end(done.is_ok(), match &done {
                                Ok(()) => "Sent",
                                Err(smtp::Error::Failed(why)) => why,
                                Err(smtp::Error::Unsure) => "The connection dropped at the last moment",
                            });
                            handle.update(move |app, _| app.posted(id, done, letter.raw));
                        });
                    }
                }
                Err(why) => self.posted(id, Err(smtp::Error::Failed(why)), Vec::new()),
            }
        }
        self.outbox.iter().map(|(_, due)| *due).min()
    }

    #[cfg(test)]
    pub fn sealed_raw(&self, d: &Draft) -> Vec<u8> {
        mime(d, "Tom", &self.signed(d), &d.message, now(), self.prefs.rich).unwrap().1
    }

    /// A draft made ready to send, with what signing in to send takes.
    pub fn sealed(&self, d: &Draft, now: i64) -> Result<(Kind, String, String, smtp::Letter), String> {
        let a = self.accounts.iter().find(|a| a.email == d.from).ok_or("Its account is gone.")?;
        let password = self.password_of(a).ok_or("Sign in to this account again first.")?;
        let (to, raw) = mime(d, &self.my_name(&d.from), &self.signed(d), &d.message, now, self.prefs.rich)?;
        Ok((a.kind, a.login.clone(), password, smtp::Letter { account: d.from.clone(), from: d.sender().to_string(), to, raw }))
    }

    pub fn posted(&mut self, id: i64, done: Result<(), smtp::Error>, raw: Vec<u8>) {
        let Some(mut d) = self.store.draft(id) else { return };
        match done {
            Ok(()) => {
                crate::files::forget(&d.files);
                self.store.drop_draft(id).ok();
                if d.remind > 0 {
                    self.store.follow(&d.message, &Draft { files: Vec::new(), ..d.clone() }, now() + d.remind * 86_400).ok();
                    self.look_for_unanswered();
                }
                self.store.set_answered(&d.answers).ok();
                // Someone written to is someone known.
                for (_, a) in people(&d.to).into_iter().chain(people(&d.cc)).chain(people(&d.bcc)).flatten() {
                    self.store.trust(&a, true).ok();
                }
                // Gmail puts what it sends in Sent by itself. iCloud leaves that to the app.
                let a = self.accounts.iter().find(|a| a.email == d.from);
                if let Some(a) = a.filter(|a| matches!(a.kind, Kind::Apple | Kind::Other)) {
                    a.tell(Job::Keep(raw));
                }
                self.sent_with_promise(&d);
            }
            Err(e) => {
                let why = match e {
                    smtp::Error::Failed(why) => why,
                    smtp::Error::Unsure => "The connection dropped at the last moment, so this may have been sent. Check your Sent folder before sending it again.".into(),
                };
                if !d.event.is_empty() {
                    self.store.set_setting(&format!("answer {}", d.event), "").ok();
                }
                d.trouble = why.clone();
                d.later = 0;
                self.store.set_draft(&d, None).ok();
                self.say(&format!("Not sent, and kept in Drafts. {why}"));
            }
        }
        self.read_drafts();
    }

    /// Messages Letters closed on before they went become drafts again. None is sent unseen.
    pub fn recover_outbox(&mut self) {
        let n = self.store.recover_drafts().unwrap_or_default();
        self.read_drafts();
        self.outbox = self.scheduled.iter().map(|(d, due)| (d.id, *due)).collect();
        if n > 0 {
            self.say(&format!("{} didn’t finish sending. See Drafts", plural(n, "message")));
        }
    }

    // Waiting for answers

    /// Works out which messages have gone unanswered for as long as someone said to wait.
    pub fn look_for_unanswered(&mut self) {
        let all = self.store.following().unwrap_or_default();
        self.next_unanswered = all.iter().map(|(.., due)| *due).find(|d| *d > now());
        self.unanswered = all.into_iter().filter(|(.., due)| *due <= now()).map(|(m, d, _)| (m, d)).collect();
    }

    pub fn stop_waiting(&mut self, message: &str) {
        self.store.followed(&[message.to_string()]).ok();
        self.look_for_unanswered();
    }

    /// Starts another message to someone who hasn't answered, after the first.
    pub fn write_again(&mut self, message: &str, tx: &mut Tx) {
        let Some((_, d)) = self.unanswered.iter().find(|(m, _)| m == message).cloned() else { return };
        self.stop_waiting(message);
        let next = Self::again(&d, message, "");
        self.start_writing(next, "body", tx);
    }

    /// Another message to whoever a message went to, after it.
    pub fn again(d: &Draft, message: &str, body: &str) -> Draft {
        let mut references = d.references.clone();
        if !d.answers.is_empty() {
            references.push(d.answers.clone());
        }
        let subject = if d.subject.to_lowercase().starts_with("re:") { d.subject.clone() } else { format!("Re: {}", d.subject) };
        let quoted: String = d.body.lines().map(|l| format!("> {l}\n")).collect();
        Draft {
            from: d.from.clone(), to: d.to.clone(), cc: d.cc.clone(), subject, references, body: body.into(),
            quoted: format!("I wrote:\n{quoted}"),
            answers: message.into(),
            ..Draft::default()
        }
    }

    // Invitations

    /// What this person last answered to an invitation.
    pub fn answered(&self, uid: &str) -> Option<String> {
        self.store.setting(&format!("answer {uid}")).filter(|a| !a.is_empty())
    }

    /// Answers the invitation in the open conversation, by mail to its organizer.
    pub fn answer_event(&mut self, answer: Answer) {
        let Some((l, e)) = self.letters.last().and_then(|l| Some((l, l.extra.event.as_ref()?))) else { return };
        if !e.asks() || !is_address(&e.organizer) {
            return;
        }
        let account = l.mail.account.clone();
        // The invitation may be to another of this account's addresses.
        let who = e.guests.iter().map(|g| &g.address).find(|a| self.is_mine(&account, a)).unwrap_or(&account).clone();
        let name = self.my_name(&account);
        let draft = Draft {
            to: e.organizer.clone(),
            subject: format!("{}: {}", answer.word(), e.title),
            body: format!("{name} has answered “{}”: {}.", e.title, answer.word().to_lowercase()),
            answers: l.extra.message_id.clone(),
            calendar: e.answer(&who, &name, answer, now()),
            event: e.uid.clone(),
            from: account,
            ..Draft::default()
        };
        let organizer = e.organizer.clone();
        self.store.set_setting(&format!("answer {}", e.uid), answer.word()).ok();
        self.queue(draft, &format!("Telling {organizer}: {}…", answer.word().to_lowercase()));
    }

    /// Hands an invitation to this Mac's calendar app, which asks before adding it.
    pub fn open_event(&mut self) {
        let Some(e) = self.letters.last().and_then(|l| l.extra.event.as_ref()) else { return };
        let Some(dir) = crate::app::folder() else { return };
        let file = dir.join("invitation.ics");
        let opened = std::fs::write(&file, &e.file).is_ok() && Command::new("/usr/bin/open").arg(&file).spawn().is_ok();
        if !opened {
            self.say("Your calendar app didn’t open");
        }
    }

    /// Unsubscribes from a list that only takes mail.
    pub fn unsubscribe_by_mail(&mut self, account: &str, way: &str) {
        let (to, rest) = way.split_once('?').unwrap_or((way, ""));
        let field = |name: &str| {
            let v = rest.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case(name));
            v.map(|(_, v)| decode(v)).unwrap_or_default()
        };
        let to = decode(to);
        if !is_address(&to) {
            return self.say("This list doesn’t give a way to unsubscribe that Letters can use");
        }
        let subject = field("subject");
        let draft = Draft {
            from: account.into(),
            subject: if subject.is_empty() { "unsubscribe".into() } else { subject },
            body: field("body"),
            to: to.clone(),
            ..Draft::default()
        };
        self.queue(draft, &format!("Asking {to} to unsubscribe you…"));
    }
}

pub const NO_SUBJECT: &str = "There’s no subject. Press Send again to send it without one.";

/// Undoes the percent signs in a link.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_and_links_read_right() {
        let p = people("\"Shafer, Tom\" <Tom@a.test>, dana@b.test; tom@a.test,").unwrap();
        assert_eq!(p, [("Shafer, Tom".into(), "tom@a.test".into()), (String::new(), "dana@b.test".into())]);
        assert!(people("dana").is_err() && people("a@b.test\r\nBcc: x@y.test").is_err());
        assert_eq!(decode("stop%20it%zz"), "stop it%zz");
    }

    #[test]
    fn a_picture_in_the_text_goes_in_the_text() {
        let dir = std::env::temp_dir().join(format!("letters-inline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Plan.png");
        std::fs::write(&file, crate::ink::Picture { w: 2, h: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255] }.png()).unwrap();
        let d = Draft { from: "tom@a.test".into(), to: "dana@b.test".into(), subject: "Plan".into(), body: "Here:\n\n![Plan.png]\n\n![Gone.png]\n\nOK?".into(), files: vec![file.clone()], ..Draft::default() };
        let raw = mime(&d, "Tom", "", "9@a", 0, true).unwrap().1;
        let said = String::from_utf8_lossy(&raw).to_string();
        assert!(said.contains(&crate::md::cid("Plan.png")) && said.contains("inline") && !said.contains("Gone.png"), "{said}");
        let m = crate::message::read(&raw).unwrap();
        assert!(m.html.contains("data:image/png") && !m.html.contains("cid:"), "it's in place when it's read: {}", m.html);
        // Without formatting it's attached, as ever.
        let plain = String::from_utf8_lossy(&mime(&d, "Tom", "", "9@a", 0, false).unwrap().1).to_string();
        assert!(plain.contains("attachment") && plain.contains("[Plan.png]") && !plain.contains("![Plan"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_message_is_built_so_it_reads_back() {
        let d = Draft {
            from: "tom@a.test".into(),
            to: "Dana <dana@b.test>".into(),
            cc: "x@c.test".into(),
            subject: "Dinner ✨\r\nBcc: evil@z.test".into(),
            body: "Yes.\n.\nSee you — Tom".into(),
            quoted: "> hi\n".into(),
            answers: "2@b".into(),
            references: vec!["1@b".into()],
            ..Draft::default()
        };
        let (to, raw) = mime(&d, "Tom", "", "9@a", 0, true).unwrap();
        assert_eq!(to, ["dana@b.test", "x@c.test"]);
        let m = crate::message::read(&raw).unwrap();
        assert_eq!((m.name.as_str(), m.address.as_str(), m.body.as_str()), ("Tom", "tom@a.test", "Yes.\n.\nSee you — Tom\n\n> hi"));
        assert_eq!(m.subject, "Dinner ✨ Bcc: evil@z.test", "a line break can’t add a header");
        assert_eq!((m.root.as_str(), m.extra.message_id.as_str(), m.extra.references), ("1@b", "9@a", vec!["1@b".to_string(), "2@b".into()]));
    }
}
