//! Folders and Gmail's labels: seeing what's in them, moving mail there and making new ones. Also taking
//! a copy of a whole account away as MBOX files, and putting such files in an account.
//!
//! What's in a folder is asked of the server when it's opened, so nothing here goes stale.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{El, FileDialogOptions, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::Kit;

use crate::app::{App, Page, Undo, plural};
use crate::home::wide;
use crate::imap::Light;
use crate::pages::{button, group, soft, words};
use crate::provider::Kind;
use crate::sync::Job;
use crate::theme::{Theme, font, icons};

/// How many of a folder's newest messages are listed.
pub const LISTED: usize = 200;
/// How many folders a menu lists before it says to look at the page.
const MENU: usize = 25;

/// A folder on the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// Its name as the server has it, and as someone would read it.
    pub name: String,
    pub shown: String,
    /// Whether it's one Letters has its own place for, such as Sent or Trash.
    pub own: bool,
}

/// Messages that were moved to a folder, to take back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub account: String,
    pub folder: String,
    pub mail: Vec<(i64, String)>,
}

/// A copy being taken, or put in.
pub struct Copying {
    pub account: String,
    pub out: bool,
    pub done: usize,
    pub all: usize,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Places {
    pub account: String,
    pub folders: std::collections::HashMap<String, Vec<Folder>>,
    /// The folder that's open, and what's in it once the server has said.
    pub open: Option<Folder>,
    pub mail: Vec<Light>,
    pub looking: bool,
    pub bringing: Option<i64>,
    pub new: TextEdit,
    pub moved: Option<Moved>,
    pub copying: Option<Copying>,
    /// A file waiting for a yes: where it goes, what it is, and how many messages are in it.
    pub to_import: Option<(String, PathBuf, usize)>,
}

// Names. Folders outside plain ASCII are written in a form of base64 that only IMAP uses.

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";

pub fn encode(name: &str) -> String {
    let mut out = String::new();
    let mut run: Vec<u16> = Vec::new();
    fn flush(run: &mut Vec<u16>, out: &mut String) {
        if run.is_empty() {
            return;
        }
        out.push('&');
        let bytes: Vec<u8> = run.drain(..).flat_map(u16::to_be_bytes).collect();
        for c in bytes.chunks(3) {
            let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            for i in 0..=c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        out.push('-');
    }
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut run, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            run.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
    }
    flush(&mut run, &mut out);
    out
}

pub fn decode(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(end) = rest.find('-') else { out.push('&'); break };
        if end == 0 {
            out.push('&');
        } else {
            let (mut bits, mut n, mut bytes) = (0u32, 0, Vec::new());
            for b in rest[..end].bytes().filter_map(|b| B64.iter().position(|x| *x == b)) {
                bits = bits << 6 | b as u32;
                n += 6;
                if n >= 8 {
                    n -= 8;
                    bytes.push((bits >> n) as u8);
                }
            }
            let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            out.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The folders worth showing, from what the server lists: each name with its marks.
pub fn sorted(all: Vec<(String, Vec<String>)>) -> Vec<Folder> {
    const OWN: [&str; 26] = ["inbox", "sent", "sent messages", "sent items", "sent mail", "drafts", "trash", "deleted messages", "deleted items", "junk", "spam", "junk e-mail", "bulk mail", "archive", "all mail", "starred", "important", "notes", "outbox", "[gmail]", "[google mail]", "bulk", "deleted", "junk mail", "draft", "snoozed"];
    let mut out: Vec<Folder> = all.into_iter().filter(|(_, marks)| !marks.iter().any(|m| m.eq_ignore_ascii_case("\\Noselect") || m.eq_ignore_ascii_case("\\NonExistent"))).map(|(name, marks)| {
        let read = decode(&name);
        let shown = ["INBOX.", "INBOX/", "[Gmail]/", "[Google Mail]/"].iter().find_map(|p| read.strip_prefix(p)).unwrap_or(&read).to_string();
        let special = marks.iter().any(|m| ["\\All", "\\Sent", "\\Drafts", "\\Trash", "\\Junk", "\\Flagged", "\\Archive", "\\Important"].iter().any(|s| m.eq_ignore_ascii_case(s)));
        Folder { own: special || OWN.contains(&shown.to_lowercase().as_str()), shown, name }
    }).collect();
    out.sort_by_key(|f| (f.own, f.shown.to_lowercase()));
    out
}

// MBOX

/// Adds a message to an MBOX file. Lines that would look like the start of another are marked.
pub fn append(to: &mut impl Write, raw: &[u8], at: i64) -> std::io::Result<()> {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = date(at.div_euclid(86_400));
    let s = at.rem_euclid(86_400);
    writeln!(to, "From letters@localhost {} {} {d:2} {:02}:{:02}:{:02} {y}", DAYS[at.div_euclid(86_400).rem_euclid(7) as usize], MONTHS[m as usize - 1], s / 3600, s / 60 % 60, s % 60)?;
    for line in raw.split_inclusive(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\n").map_or(line, |l| l.strip_suffix(b"\r").unwrap_or(l));
        if line.iter().skip_while(|b| **b == b'>').copied().take(5).eq(*b"From ") {
            to.write_all(b">")?;
        }
        to.write_all(line)?;
        to.write_all(b"\n")?;
    }
    to.write_all(b"\n")
}

/// The day a number of days after 1970 is.
pub fn date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// Goes through an MBOX file a message at a time, however big it is. Stops when `with` says so.
pub fn each(file: &Path, mut with: impl FnMut(Vec<u8>) -> bool) -> std::io::Result<()> {
    let mut from = std::io::BufReader::new(std::fs::File::open(mbox_in(file))?);
    let (mut line, mut one, mut blank, mut begun) = (Vec::new(), Vec::new(), true, false);
    loop {
        line.clear();
        let n = from.read_until(b'\n', &mut line)?;
        let starts = blank && line.starts_with(b"From ");
        if n == 0 || starts {
            if begun && !one.is_empty() {
                while one.ends_with(b"\r\n\r\n") {
                    one.truncate(one.len() - 2);
                }
                if !with(std::mem::take(&mut one)) {
                    return Ok(());
                }
            }
            one.clear();
            begun = true;
            blank = false;
            if n == 0 {
                return Ok(());
            }
            continue;
        }
        if !begun {
            return Err(std::io::Error::other("That isn’t an MBOX file."));
        }
        let end = line.strip_suffix(b"\n").map_or(line.as_slice(), |l| l.strip_suffix(b"\r").unwrap_or(l));
        blank = end.is_empty();
        // One mark comes off what was marked going in.
        let end = if end.first() == Some(&b'>') && end.iter().skip_while(|b| **b == b'>').copied().take(5).eq(*b"From ") { &end[1..] } else { end };
        one.extend_from_slice(end);
        one.extend_from_slice(b"\r\n");
        if one.len() > 100 << 20 {
            return Err(std::io::Error::other("One of its messages is over 100 MB."));
        }
    }
}

/// Apple Mail exports a folder named something.mbox with the file inside.
fn mbox_in(p: &Path) -> PathBuf {
    if p.is_dir() { p.join("mbox") } else { p.to_path_buf() }
}

/// A name a file can have.
pub fn safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "/:\\".contains(c) { '-' } else { c }).take(100).collect();
    let s = s.trim_start_matches('.').trim().to_string();
    if s.is_empty() { "Folder".into() } else { s }
}

impl App {
    pub fn open_places(&mut self, account: Option<String>, tx: &mut Tx) {
        let now = account.or_else(|| self.only.clone()).or_else(|| Some(self.places.account.clone()).filter(|a| self.accounts.iter().any(|x| x.email == *a))).or_else(|| self.accounts.first().map(|a| a.email.clone()));
        self.turn_to(Page::Places, tx);
        self.stop_pointing();
        if let Some(a) = now {
            if a != self.places.account {
                self.places.open = None;
            }
            self.places.account = a;
        }
        self.ask_folders(&self.places.account.clone());
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    pub fn ask_folders(&self, account: &str) {
        if let Some(a) = self.accounts.iter().find(|a| a.email == account && a.can_tell()) {
            a.tell(Job::Folders);
        }
    }

    pub fn open_place(&mut self, f: Folder, tx: &mut Tx) {
        let Some(a) = self.accounts.iter().find(|a| a.email == self.places.account && a.can_tell()) else { return self.say("Letters isn’t connected to that account right now") };
        a.tell(Job::Folder(f.name.clone()));
        self.places.open = Some(f);
        self.places.mail.clear();
        self.places.looking = true;
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    pub fn got_folders(&mut self, account: &str, all: Vec<Folder>) {
        self.places.folders.insert(account.into(), all);
    }

    pub fn got_folder(&mut self, account: &str, name: &str, mail: Vec<Light>, last: bool) {
        if account == self.places.account && self.places.open.as_ref().is_some_and(|f| f.name == name) {
            self.places.mail.extend(mail);
            self.places.mail.sort_by_key(|l| std::cmp::Reverse(l.at));
            self.places.looking = !last;
        }
    }

    pub fn read_place(&mut self, id: i64, tx: &mut Tx) {
        if let Ok(Some(m)) = self.store.get(id) {
            return self.show(m.thread, tx);
        }
        let Some(l) = self.places.mail.iter().find(|l| l.entry.id == id).cloned() else { return };
        if let Some(a) = self.accounts.iter().find(|a| a.email == l.account && a.can_tell()) {
            a.tell(Job::Bring(l));
            self.places.bringing = Some(id);
            self.say("Getting the message…");
        }
    }

    pub fn make_folder(&mut self) {
        let name = self.places.new.text.trim().to_string();
        let account = self.places.account.clone();
        if name.is_empty() || name.chars().any(char::is_control) {
            return self.say("Type a name for it");
        }
        if self.places.folders.get(&account).into_iter().flatten().any(|f| f.shown.eq_ignore_ascii_case(&name)) {
            return self.say("There’s one by that name already");
        }
        if let Some(a) = self.accounts.iter().find(|a| a.email == account && a.can_tell()) {
            a.tell(Job::NewFolder(encode(&name)));
            self.places.new = TextEdit::new("");
        }
    }

    // Moving

    /// Moves conversations to a folder. The server does it, and nothing here says it's there until then.
    pub fn move_to_folder(&mut self, threads: &[i64], folder: &str) {
        let mail: Vec<crate::store::Mail> = self.mail.iter().filter(|m| threads.contains(&m.thread)).cloned().collect();
        let Some(account) = mail.first().map(|m| m.account.clone()) else { return };
        if mail.iter().any(|m| m.account != account) {
            return self.say("Those are in different accounts. Move one account’s at a time");
        }
        let mine: Vec<(i64, String)> = mail.iter().filter_map(|m| Some((m.id, self.store.place(m.id).ok()??.1))).collect();
        let Some(a) = self.accounts.iter().find(|a| a.email == account && a.can_tell()) else { return self.say("Letters isn’t connected to that account right now") };
        a.tell(Job::Put(mine.clone(), folder.into()));
        let shown = self.places.folders.get(&account).into_iter().flatten().find(|f| f.name == folder).map_or_else(|| decode(folder), |f| f.shown.clone());
        // Only taken off the list. If the server says no, its next word on the inbox puts them back.
        self.store.together(|s| mine.iter().try_for_each(|(id, _)| s.set_inbox(*id, false))).ok();
        self.places.moved = Some(Moved { account, folder: folder.into(), mail: mine });
        self.refresh();
        self.say_with(&format!("Moved {} to {shown}", plural(threads.len(), "conversation")), Undo::Folder);
    }

    /// Takes the last such move back.
    pub fn unmove(&mut self) {
        let Some(m) = self.places.moved.take() else { return };
        let Some(a) = self.accounts.iter().find(|a| a.email == m.account && a.can_tell()) else { return self.say("Letters isn’t connected to that account right now") };
        a.tell(Job::Unput(m.mail.iter().map(|(_, k)| k.clone()).collect(), m.folder.clone()));
        self.store.together(|s| m.mail.iter().try_for_each(|(id, _)| s.set_inbox(*id, true))).ok();
        self.refresh();
        self.say("Back in the inbox");
    }

    /// Where a conversation can be moved, by its account.
    pub fn folder_menu(&self, account: &str) -> PopupMenu {
        let all: Vec<&Folder> = self.places.folders.get(account).into_iter().flatten().filter(|f| !f.own).collect();
        let menu = all.iter().take(MENU).fold(PopupMenu::new(), |m, f| m.item(PopupItem::new(format!("folder {}", f.name), f.shown.clone())));
        let menu = if all.is_empty() { menu } else { menu.separator() };
        menu.item(PopupItem::new("folders", if all.is_empty() { "Make a Folder First…" } else { "All Folders…" }))
    }

    // Copies

    /// Asks where, then takes a copy of everything in an account.
    pub fn export(&mut self, account: &str, tx: &mut Tx) {
        if self.places.copying.is_some() {
            return self.say("One copy is still going");
        }
        let account = account.to_string();
        let options = FileDialogOptions { title: "Where should the copy go?".into(), ..FileDialogOptions::default() };
        tx.open_folder(options, move |s: &mut Self, picked, _| {
            if let Ok(Some(dir)) = picked {
                s.export_to(&account, &dir);
            }
        });
    }

    fn begin_copy(&mut self, account: &str, out: bool) -> Option<(crate::sync::Login, rune::AppHandle<Self>, Arc<AtomicBool>)> {
        let who = self.accounts.iter().find(|a| a.email == account).and_then(|a| self.login_of(a))?;
        let stop = Arc::new(AtomicBool::new(false));
        self.places.copying = Some(Copying { account: account.into(), out, done: 0, all: 0, stop: stop.clone() });
        Some((who, self.handle.clone()?, stop))
    }

    pub fn stop_copy(&mut self) {
        if let Some(c) = &self.places.copying {
            c.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn copy_told(&mut self, done: usize, all: usize) {
        if let Some(c) = &mut self.places.copying {
            (c.done, c.all) = (done, all);
        }
    }

    fn copy_ended(&mut self, said: &str) {
        self.places.copying = None;
        self.say(said);
    }

    /// On a connection of its own, so mail keeps coming meanwhile. It only reads.
    fn export_to(&mut self, account: &str, dir: &Path) {
        let dir = dir.join(safe(&format!("{account} mail")));
        let Some((who, handle, stop)) = self.begin_copy(account, true) else { return self.copy_ended("Sign in to that account again first") };
        std::thread::spawn(move || {
            let tell = |done, all| handle.update(move |s: &mut Self, _| s.copy_told(done, all));
            let went = crate::sync::on_its_own(&who).and_then(|mut imap| export(&mut imap, &dir, &stop, &tell));
            handle.update(move |s: &mut Self, _| {
                let said = match went {
                    Ok(n) => format!("Copied {} to {}", plural(n, "message"), dir.file_name().unwrap_or_default().to_string_lossy()),
                    Err(e) => format!("The copy stopped: {e}"),
                };
                s.copy_ended(&said);
            });
        });
    }

    /// Asks which file, then counts what's in it and asks again.
    pub fn import(&mut self, account: &str, tx: &mut Tx) {
        if self.places.copying.is_some() {
            return self.say("One copy is still going");
        }
        let account = account.to_string();
        let options = FileDialogOptions { title: "Choose an MBOX file".into(), ..FileDialogOptions::default() };
        tx.open_file(options, move |s: &mut Self, picked, _| {
            if let Ok(Some(file)) = picked {
                s.count_import(&account, file);
            }
        });
    }

    pub fn count_import(&mut self, account: &str, file: PathBuf) {
        let mut n = 0;
        match each(&file, |_| { n += 1; true }) {
            Ok(()) if n > 0 => self.places.to_import = Some((account.into(), file, n)),
            Ok(()) => self.say("There’s no mail in that file"),
            Err(e) => self.say(&format!("It couldn’t be read: {e}")),
        }
    }

    pub fn import_now(&mut self) {
        let Some((account, file, all)) = self.places.to_import.take() else { return };
        let Some((who, handle, stop)) = self.begin_copy(&account, false) else { return self.copy_ended("Sign in to that account again first") };
        self.copy_told(0, all);
        std::thread::spawn(move || {
            let mut done = 0;
            let went = crate::sync::on_its_own(&who).and_then(|mut imap| {
                let folder = imap.ready_folder("Imported")?;
                let mut went = Ok(());
                each(&file, |raw| {
                    went = imap.put_in(&folder, &raw);
                    done += usize::from(went.is_ok());
                    let n = done;
                    handle.update(move |s: &mut Self, _| s.copy_told(n, all));
                    went.is_ok() && !stop.load(Ordering::Relaxed)
                })?;
                went
            });
            handle.update(move |s: &mut Self, _| {
                s.ask_folders(&account);
                s.copy_ended(&match went {
                    Ok(()) => format!("Put {} in the Imported folder", plural(done, "message")),
                    Err(e) => format!("It stopped after {}: {e}", plural(done, "message")),
                });
            });
        });
    }
}

/// Writes each folder to a file of its own. Junk and the trash are left.
pub fn export<S: std::io::Read + Write>(imap: &mut crate::imap::Imap<S>, dir: &Path, stop: &AtomicBool, tell: &dyn Fn(usize, usize)) -> crate::imap::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let google = imap.kind == Kind::Google;
    let (trash, junk) = (imap.trash().ok(), imap.junk().ok());
    let folders: Vec<Folder> = if google {
        // Everything at Gmail is in All Mail, once.
        let all = imap.archive()?;
        vec![Folder { shown: "All Mail".into(), name: all, own: true }]
    } else {
        imap.every_folder()?.into_iter().filter(|f| Some(&f.name) != trash.as_ref() && Some(&f.name) != junk.as_ref()).collect()
    };
    let (mut done, mut all) = (0, 0);
    let mut used = std::collections::HashSet::new();
    for f in folders {
        let uids = imap.all_in(&f.name)?;
        all += uids.len();
        tell(done, all);
        if uids.is_empty() {
            continue;
        }
        let mut name = safe(&f.shown);
        while !used.insert(name.to_lowercase()) {
            name.push('_');
        }
        // A copy made before isn't written over until this one is whole.
        let (part, whole) = (dir.join(format!("{name}.part")), dir.join(format!("{name}.mbox")));
        let mut to = std::io::BufWriter::new(std::fs::File::create(&part)?);
        for some in uids.chunks(10) {
            if stop.load(Ordering::Relaxed) {
                drop(to);
                std::fs::remove_file(&part).ok();
                return Err(crate::imap::Error::Refused("you stopped it".into()));
            }
            for m in imap.fetch_whole(some)? {
                append(&mut to, &m.raw, m.received)?;
                done += 1;
            }
            tell(done, all);
        }
        to.flush()?;
        drop(to);
        std::fs::rename(&part, &whole)?;
    }
    Ok(done)
}

pub fn page(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let p = &app.places;
    let google = app.accounts.iter().any(|a| a.email == p.account && a.kind == Kind::Google);
    let what = if google { "label" } else { "folder" };
    let mut body = col().w_full().gap(8.0).child(text(if google { "Labels" } else { "Folders" }).font(font(13.0, 600.0)).color(t.soft));
    if let Some(f) = &p.open {
        body = body.child(words(t, f.shown.clone(), 21.0, 700.0))
            .child(row().w_full().gap(10.0).items_center().child(button(t, "places-back", "All Folders", false).on_press(|s: &mut App, tx: &mut Tx| {
                s.places.open = None;
                tx.scroll_to_instant("page", 0.0, 0.0);
            })).child(soft(t, &p.account)));
        if p.mail.is_empty() {
            return wide(t, kit, "page", body.child(soft(t, if p.looking { "Looking…" } else { "Nothing in it." })), 760.0);
        }
        body = body.child(group(t, hair, p.mail.iter().map(|l| {
            let id = l.entry.id;
            row().key(format!("place-m{id:x}")).role("button").label(format!("{}: {}", l.name, l.subject)).focusable(true).w_full().px(14.0).py(9.0).gap(12.0).items_center().hover(t.hover)
                .child(crate::ui::avatar(app, &l.address, &l.name, l.list, 30.0))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(l.name.clone()).font(font(13.5, if l.entry.seen { 500.0 } else { 700.0 })).color(t.text).truncate().w_full())
                    .child(text(if l.subject.is_empty() { "No subject".into() } else { l.subject.clone() }).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .child(text(crate::ui::when(l.at)).font(font(12.5, 400.0)).color(t.soft))
                .on_press(move |s: &mut App, tx: &mut Tx| s.read_place(id, tx))
        }).collect()));
        if p.looking {
            body = body.child(soft(t, "Looking…"));
        } else if p.mail.len() >= LISTED {
            body = body.child(soft(t, format!("The newest {LISTED}. Search finds the rest.")));
        }
        return wide(t, kit, "page", body, 760.0);
    }
    body = body.child(words(t, if google { "Your labels" } else { "Your folders" }, 21.0, 700.0));
    if app.accounts.len() > 1 {
        body = body.child(row().w_full().gap(6.0).flex_wrap().children(app.in_sight().enumerate().map(|(i, a)| {
            let email = a.email.clone();
            button(t, &format!("places-{i}"), &a.email, a.email == p.account).on_press(move |s: &mut App, tx: &mut Tx| s.open_places(Some(email.clone()), tx))
        })));
    }
    let Some(all) = p.folders.get(&p.account) else {
        return wide(t, kit, "page", body.child(soft(t, "Asking the server…")), 760.0);
    };
    body = body.child(row().w_full().gap(8.0).items_center()
        .child(row().grow(1.0).h(36.0).px(12.0).items_center().radius(8.0).fill(t.field).child(text_input(&p.new, font(14.0, 400.0)).key("new-folder").label(format!("A new {what}’s name")).placeholder(format!("New {what}"), t.faint)
            .on_edit(|s: &mut App| &mut s.places.new).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(rune::Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.make_folder())))
        .child(button(t, "make-folder", "Make It", true).on_press(|s: &mut App| s.make_folder())));
    let line = |i: usize, f: &Folder| {
        let pick = f.clone();
        row().key(format!("place-{i}")).role("button").label(f.shown.clone()).focusable(true).w_full().px(14.0).h(40.0).gap(10.0).items_center().hover(t.hover)
            .child(icon(if google { &icons::TAG } else { &icons::BOX }, 16.0).color(t.soft))
            .child(text(f.shown.clone()).font(font(13.5, 500.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
            .child(icon(&icons::CHEVRON, 12.0).color(t.faint))
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_place(pick.clone(), tx))
    };
    let (own, theirs): (Vec<_>, Vec<_>) = all.iter().enumerate().partition(|(_, f)| f.own);
    if theirs.is_empty() {
        body = body.child(soft(t, format!("No {what}s of your own yet.")));
    } else {
        body = body.child(group(t, hair, theirs.into_iter().map(|(i, f)| line(i, f)).collect()));
    }
    if !own.is_empty() {
        body = body.child(el().h(6.0)).child(soft(t, "That come with the account")).child(group(t, hair, own.into_iter().map(|(i, f)| line(i, f)).collect()));
    }
    body = body.child(soft(t, "To move a conversation, right-click it, then Organize, Move to Folder."));
    wide(t, kit, "page", body, 760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_any_language_go_there_and_back() {
        for (plain, sent) in [("Receipts", "Receipts"), ("R&D", "R&-D"), ("Entwürfe", "Entw&APw-rfe"), ("台北", "&U,BTFw-"), ("Fun 🎉", "Fun &2DzfiQ-")] {
            assert_eq!(encode(plain), sent);
            assert_eq!(decode(sent), plain);
        }
        assert_eq!(decode("a&"), "a&");
        assert_eq!(decode("&-&-"), "&&");
    }

    #[test]
    fn folders_of_ones_own_come_first() {
        let f = |n: &str, m: &[&str]| (n.to_string(), m.iter().map(ToString::to_string).collect());
        let all = sorted(vec![f("INBOX", &[]), f("[Gmail]", &["\\Noselect"]), f("[Gmail]/All Mail", &["\\All"]), f("Work", &[]), f("Entw&APw-rfe", &["\\Drafts"]), f("INBOX.House", &[])]);
        assert_eq!(all.iter().map(|f| (f.shown.as_str(), f.own)).collect::<Vec<_>>(), [("House", false), ("Work", false), ("All Mail", true), ("Entwürfe", true), ("INBOX", true)]);
    }

    #[test]
    fn a_copy_can_be_read_back_word_for_word() {
        let path = std::env::temp_dir().join(format!("letters-mbox-{}.mbox", std::process::id()));
        let all: [&[u8]; 3] = [b"Subject: One\r\n\r\nHi\r\n\r\nFrom here on\r\n>From there\r\n", b"Subject: Two\r\n\r\nLast\r\n", b"Subject: \xff raw\r\n\r\nx\r\n"];
        let mut out = Vec::new();
        for m in all {
            append(&mut out, m, 1_798_600_000).unwrap();
        }
        assert!(out.starts_with(b"From letters@localhost Wed Dec 30 "), "{}", String::from_utf8_lossy(&out[..60]));
        std::fs::write(&path, &out).unwrap();
        let mut back = Vec::new();
        each(&path, |m| { back.push(m); true }).unwrap();
        assert_eq!(back.len(), 3);
        assert!(back.iter().zip(all).all(|(a, b)| a == b), "{:?}", back.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect::<Vec<_>>());
        std::fs::write(&path, "not mail").unwrap();
        assert!(each(&path, |_| true).is_err());
        std::fs::remove_file(path).ok();
        assert_eq!((safe("../a/b:c"), safe("")), ("-a-b-c".into(), "Folder".into()));
        assert_eq!(date(20_816), (2026, 12, 29));
    }
}
