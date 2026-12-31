//! How other things on this Mac get to Letters: letters:// links, mailto: links, Spotlight, Raycast,
//! and scripts of someone's own. Links only show things and begin drafts. Nothing here sends.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::app::{App, folder, now};
use crate::compose::{Draft, people};
use crate::store::Mail;

const DAY: i64 = 86_400;
/// How many messages are put in Spotlight at once, and how much of each.
const MOST: usize = 5000;
const TEXT: usize = 600;
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Message(i64),
    Search(String),
    Page(&'static str),
    Write { to: String, cc: String, subject: String, body: String },
}

pub fn unescaped(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).chars().filter(|c| !c.is_control() || *c == '\n').collect()
}

/// The pages a link can name, and what opens each.
pub const PAGES: [(&str, &str); 13] = [("feeds", "feeds"), ("today", "today"), ("calendar", "agenda"), ("files", "files"), ("trips", "trips"), ("money", "money"), ("dev", "dev"), ("developer", "dev"), ("people", "folk"), ("projects", "projects"), ("drafts", "drafts"), ("inbox", "inbox"), ("ai", "ai")];

/// What a link asks for. Anything it doesn't know is nothing.
pub fn read(link: &str) -> Option<Link> {
    let (scheme, rest) = link.trim().split_once(':')?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query = query.split('#').next().unwrap_or_default();
    let of = |want: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case(want)).map(|(_, v)| unescaped(v)).unwrap_or_default();
    // Files named by a link aren't attached: whoever wrote it could pick any on this Mac.
    let write = |to: String| Link::Write { to, cc: of("cc").replace('\n', " "), subject: of("subject").replace('\n', " "), body: of("body") };
    match scheme.to_ascii_lowercase().as_str() {
        "mailto" => {
            let mut to = unescaped(path);
            if !of("to").is_empty() {
                to = [to, of("to")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            }
            Some(write(to.replace('\n', " ")))
        }
        "letters" => {
            let path = path.trim_matches('/');
            match path.split_once('/').unwrap_or((path, "")) {
                ("message", id) => id.parse().ok().map(Link::Message),
                ("search", q) => Some(unescaped(q)).filter(|q| !q.is_empty()).or(Some(of("q"))).filter(|q| !q.trim().is_empty()).map(Link::Search),
                ("write", _) => Some(write(of("to").replace('\n', " "))),
                (page, "") => PAGES.iter().find(|(p, _)| *p == page).map(|(_, id)| Link::Page(id)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn helper() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = exe.parent()?.parent()?.join("Library/LettersLink.app");
    app.join("Contents/MacOS/LettersLink").exists().then_some(app)
}

/// Runs the app that Spotlight and links belong to, with something on its input.
fn run_link(what: &str, input: &[u8]) -> bool {
    let Some(app) = helper() else { return false };
    let child = Command::new(app.join("Contents/MacOS/LettersLink")).arg(what).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut c) = child else { return false };
    if let Some(mut to) = c.stdin.take() {
        to.write_all(input).ok();
    }
    c.wait().is_ok_and(|s| s.success())
}

/// Tells macOS where letters:// goes. An app inside another isn't found by itself.
pub fn register() {
    if let Some(app) = helper().filter(|_| !cfg!(test)) {
        Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister").arg("-f").arg(app).stdout(Stdio::null()).stderr(Stdio::null()).status().ok();
    }
}

/// One of someone's own scripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    pub path: PathBuf,
}

/// What a script answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub say: String,
    pub reply: String,
    pub archive: bool,
}

pub fn answered(out: &str) -> Answer {
    if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(out.trim()) {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        return Answer { say: s("say").chars().take(200).collect(), reply: s("reply"), archive: v["archive"] == true };
    }
    Answer { say: out.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().chars().take(200).collect(), ..Answer::default() }
}

/// Runs one, with the message on its input. Mail never becomes part of a command.
pub fn run(script: &std::path::Path, input: &str, patience: Duration) -> Result<String, String> {
    let mut child = Command::new(script).current_dir(script.parent().unwrap_or(std::path::Path::new("/")))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("It didn’t start: {e}"))?;
    if let Some(mut to) = child.stdin.take() {
        let input = input.to_string();
        std::thread::spawn(move || to.write_all(input.as_bytes()));
    }
    let read = |from: Option<Box<dyn Read + Send>>| std::thread::spawn(move || {
        let mut all = Vec::new();
        if let Some(f) = from {
            f.take(1 << 20).read_to_end(&mut all).ok();
        }
        String::from_utf8_lossy(&all).into_owned()
    });
    let out = read(child.stdout.take().map(|o| Box::new(o) as _));
    let err = read(child.stderr.take().map(|o| Box::new(o) as _));
    let began = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if began.elapsed() < patience => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                child.kill().ok();
                child.wait().ok();
                return Err("It took too long, so it was stopped".into());
            }
        }
    };
    if ended.success() {
        return out.join().map_err(|_| "It gave no answer".into());
    }
    let why = err.join().unwrap_or_default();
    Err(why.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("It ended with an error").trim().chars().take(200).collect())
}

const SAMPLE: &str = "#!/usr/bin/python3\n# Letters runs this when you pick it from a message’s right-click menu, under Scripts.\n# The message comes on standard input as JSON: id, account, name, address, to, subject, received, text and files.\n# What it was sent by a stranger, so don’t run any of it.\n#\n# Print a line and Letters shows it. Or print JSON with any of these:\n#   {\"say\": \"Done\", \"reply\": \"Words for a draft that answers it\", \"archive\": true}\nimport json, sys\n\nm = json.load(sys.stdin)\nprint(f\"{len(m['text'].split())} words from {m['name']}\")\n";

/// What Raycast shows for each: its file, title, whether it takes words, and what it runs.
const RAYCAST: [(&str, &str, bool, &str); 5] = [
    ("search-letters.sh", "Search Letters", true, "link \"letters://search?q=$(printf %s \"$1\" | /usr/bin/od -An -v -tx1 | /usr/bin/tr -d ' \\n' | /usr/bin/sed 's/../%&/g')\""),
    ("write-letter.sh", "Write an Email", false, "link letters://write"),
    ("letters-today.sh", "Letters: Today", false, "link letters://today"),
    ("letters-calendar.sh", "Letters: Calendar", false, "link letters://calendar"),
    ("letters-unread.sh", "Unread Mail", false, "list --unread"),
];

pub fn raycast(exe: &str) -> Vec<(&'static str, String)> {
    let exe = format!("'{}'", exe.replace('\'', "'\\''"));
    RAYCAST.iter().map(|(file, title, takes, runs)| {
        let mode = if runs.starts_with("list") { "fullOutput" } else { "silent" };
        let arg = if *takes { "# @raycast.argument1 { \"type\": \"text\", \"placeholder\": \"What to look for\" }\n" } else { "" };
        (*file, format!("#!/bin/bash\n# @raycast.schemaVersion 1\n# @raycast.title {title}\n# @raycast.mode {mode}\n# @raycast.packageName Letters\n# @raycast.icon ✉️\n{arg}exec {exe} {runs}\n"))
    }).collect()
}

fn put_script(dir: &std::path::Path, name: &str, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(name), text)?;
    std::fs::set_permissions(dir.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o700))
}

impl App {
    /// Shows what a link asks for.
    pub fn follow_link(&mut self, link: &str, tx: &mut Tx) -> Result<(), String> {
        let link = read(link).ok_or("Letters doesn’t know that link.")?;
        if self.lock.on {
            tx.focus_window("main");
            return Err("Letters is locked. Unlock it, then open the link again.".into());
        }
        match link {
            Link::Message(id) => {
                self.store.get(id).ok().flatten().ok_or("That message isn’t in Letters any more.")?;
                self.open_task(id, tx);
            }
            Link::Search(q) => {
                self.command("inbox", tx);
                self.search = TextEdit::new(q);
                self.search_everywhere();
            }
            Link::Page(p) => self.command(p, tx),
            Link::Write { to, cc, subject, body } => {
                self.write_new(tx);
                let w = self.writing.as_mut().ok_or("Sign in to an account first.")?;
                w.to = TextEdit::new(to);
                w.cc = TextEdit::new(cc);
                w.subject = TextEdit::new(subject);
                w.body = TextEdit::new(body);
            }
        }
        tx.focus_window("main");
        Ok(())
    }

    // Spotlight

    /// What Spotlight is told about a message, or nothing for what shouldn't be lying around.
    pub fn spotlight_line(&self, m: &Mail) -> Option<Value> {
        let body = self.store.body(m.id).ok().flatten().map(|(b, _)| b).unwrap_or_default();
        if self.suspects.contains_key(&m.id) || self.held.contains(&m.id) || crate::codes::find(&m.subject, &body).is_some() {
            return None;
        }
        Some(json!({"id": m.id.to_string(), "subject": m.subject, "name": m.name, "address": m.address, "at": m.received as f64,
            "about": format!("{} · {}", m.name, m.snippet.chars().take(120).collect::<String>()), "text": body.chars().take(TEXT).collect::<String>()}))
    }

    /// Puts new mail in Spotlight, and starts over once a week so what's deleted leaves it.
    pub fn spotlight_if_due(&mut self) {
        if !self.prefs.spotlight || self.spotlighting {
            return;
        }
        let (now, set) = (now(), |s: &Self, k: &str| s.store.setting(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0));
        let (last, whole) = (set(self, "spotlight at"), set(self, "spotlight whole"));
        let over = now - whole > 7 * DAY;
        let all: Vec<Mail> = self.store.lately(MOST).unwrap_or_default();
        // Mail can come in a little after it was sent.
        let newest = self.store.setting("spotlight newest").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        if !over && (now - last < 900 || all.first().is_none_or(|m| m.received <= newest)) {
            return;
        }
        let Some(handle) = self.handle.clone().filter(|_| helper().is_some()) else { return };
        let top = all.first().map_or(0, |m| m.received);
        let lines: String = all.iter().filter(|m| over || m.received > newest - DAY).filter_map(|m| self.spotlight_line(m)).map(|v| format!("{v}\n")).collect();
        self.spotlighting = true;
        std::thread::spawn(move || {
            let done = (!over || run_link("clear", b"")) && run_link("index", lines.as_bytes());
            handle.update(move |s, _| {
                s.spotlighting = false;
                s.store.set_setting("spotlight at", &now.to_string()).ok();
                if !s.prefs.spotlight {
                    // Turned off meanwhile.
                    return s.leave_spotlight();
                }
                if done {
                    s.store.set_setting("spotlight newest", &top.to_string()).ok();
                    if over {
                        s.store.set_setting("spotlight whole", &now.to_string()).ok();
                    }
                }
            });
        });
    }

    pub fn use_spotlight(&mut self, on: bool, tx: &mut Tx) {
        self.prefer(move |p| p.spotlight = on, tx);
        for k in ["spotlight at", "spotlight whole", "spotlight newest"] {
            self.store.set_setting(k, "0").ok();
        }
        if on { self.spotlight_if_due() } else { self.leave_spotlight() }
    }

    fn leave_spotlight(&self) {
        if !cfg!(test) {
            std::thread::spawn(|| run_link("clear", b""));
        }
    }

    pub fn be_default(&mut self) {
        let Some(handle) = self.handle.clone().filter(|_| !cfg!(test)) else { return };
        std::thread::spawn(move || {
            register();
            let done = run_link("default", b"");
            handle.update(move |s, _| s.say(if done { "Email links open in Letters now" } else { "macOS didn’t change it" }));
        });
    }

    // Scripts

    pub fn scripts(&self) -> Vec<Script> {
        let Some(dir) = self.scripts_dir() else { return Vec::new() };
        let mut out: Vec<Script> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
            let (path, file) = (e.path(), e.file_name().to_string_lossy().to_string());
            let mode = std::os::unix::fs::PermissionsExt::mode(&e.metadata().ok()?.permissions());
            (!file.starts_with('.') && path.is_file() && mode & 0o100 != 0).then(|| Script { name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path })
        }).collect();
        out.sort_by_key(|s| s.name.to_lowercase());
        out.truncate(30);
        out
    }

    fn scripts_dir(&self) -> Option<PathBuf> {
        #[cfg(test)]
        return self.test_scripts.clone();
        #[cfg(not(test))]
        folder().map(|d| d.join("scripts"))
    }

    /// Opens the folder of scripts, with one in it to begin from.
    pub fn open_scripts(&mut self) {
        let made = self.scripts_dir().and_then(|d| {
            if !d.exists() {
                put_script(&d, "Count the Words.py", SAMPLE).ok()?;
            }
            Command::new("/usr/bin/open").arg(d).spawn().ok()
        });
        if made.is_none() {
            self.say("The folder didn’t open");
        }
    }

    pub fn put_raycast(&mut self) {
        let made = std::env::current_exe().ok().zip(folder()).and_then(|(exe, d)| {
            let d = d.join("raycast");
            raycast(&exe.canonicalize().ok()?.to_string_lossy()).iter().try_for_each(|(name, text)| put_script(&d, name, text)).ok()?;
            Command::new("/usr/bin/open").arg("-R").arg(&d).spawn().ok()
        });
        self.say(if made.is_some() { "In Raycast, choose Extensions, Script Commands, Add Directories, and pick this folder" } else { "They couldn’t be made" });
    }

    pub fn script_input(&self, id: i64) -> Option<String> {
        let m = self.store.get(id).ok()??;
        let (text, files) = self.store.body(id).ok()??;
        Some(json!({"id": id.to_string(), "account": m.account, "name": m.name, "address": m.address, "to": m.to, "subject": m.subject, "received": m.received, "text": text, "files": files}).to_string())
    }

    pub fn run_script(&mut self, name: &str, id: i64) {
        let Some((script, input)) = self.scripts().into_iter().find(|s| s.name == name).zip(self.script_input(id)) else { return };
        let Some(handle) = self.handle.clone() else { return };
        self.say(&format!("Running {name}…"));
        let name = name.to_string();
        std::thread::spawn(move || {
            let said = run(&script.path, &input, PATIENCE);
            handle.update(move |s, _| s.got_script(&name, id, said));
        });
    }

    /// Does what a script may ask for: say something, leave a draft, archive. It can't send or delete.
    pub fn got_script(&mut self, name: &str, id: i64, said: Result<String, String>) {
        let a = match said {
            Ok(out) => answered(&out),
            Err(why) => return self.say(&format!("{name}: {why}")),
        };
        if !a.reply.trim().is_empty() && let Some((mail, (body, attachments))) = self.store.get(id).ok().flatten().zip(self.store.body(id).ok().flatten()) {
            let letter = crate::app::Letter { mail, body, attachments, extra: self.store.extra(id), has_html: false, code: None };
            let draft: Draft = self.answer(&letter, false, &a.reply);
            if people(&draft.to).is_ok() && self.store.add_draft(&draft).is_ok() {
                self.drafts = self.store.drafts().unwrap_or_default();
            }
        }
        if a.archive {
            self.archive_messages(&[id]);
        }
        self.say(&if a.say.is_empty() { format!("{name} is done") } else { a.say });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_show_things_and_begin_drafts_only() {
        assert_eq!(read("letters://message/-42"), Some(Link::Message(-42)));
        assert_eq!(read("letters://search?q=fence%20quote"), Some(Link::Search("fence quote".into())));
        assert_eq!(read("letters://today"), Some(Link::Page("today")));
        assert_eq!(read("letters://inbox"), Some(Link::Page("inbox")));
        assert_eq!(read("MAILTO:a@b.test,c@d.test?subject=Hi%20there&body=One%0D%0Atwo&attach=/etc/passwd"),
            Some(Link::Write { to: "a@b.test,c@d.test".into(), cc: String::new(), subject: "Hi there".into(), body: "One\ntwo".into() }));
        assert_eq!(read("mailto:?to=a@b.test&subject=x%0Abcc:evil@x.test"), Some(Link::Write { to: "a@b.test".into(), cc: String::new(), subject: "x bcc:evil@x.test".into(), body: String::new() }));
        for no in ["letters://send", "letters://delete/1", "letters://archive-all", "https://a.test", "letters://message/x", "", "letters://search?q="] {
            assert_eq!(read(no), None, "{no}");
        }
    }

    #[test]
    fn a_script_gets_the_message_and_answers() {
        let dir = std::env::temp_dir().join(format!("letters-script-{}", std::process::id()));
        put_script(&dir, "ok.sh", "#!/bin/sh\ncat\n").unwrap();
        put_script(&dir, "bad.sh", "#!/bin/sh\necho nope >&2\nexit 3\n").unwrap();
        put_script(&dir, "slow.sh", "#!/bin/sh\nexec sleep 30\n").unwrap();
        let go = |n: &str, ms: u64| run(&dir.join(n), "{\"say\":\"$(rm -rf x)\"}", Duration::from_millis(ms));
        assert_eq!(answered(&go("ok.sh", 5000).unwrap()), Answer { say: "$(rm -rf x)".into(), ..Answer::default() });
        assert_eq!(go("bad.sh", 5000), Err("nope".into()));
        assert!(go("slow.sh", 100).unwrap_err().contains("too long"));
        std::fs::remove_dir_all(dir).ok();
        assert_eq!(answered("\n Filed as #12 \nmore"), Answer { say: "Filed as #12".into(), ..Answer::default() });
        assert_eq!(answered(r#"{"reply":"Hi","archive":true,"send":true}"#), Answer { say: String::new(), reply: "Hi".into(), archive: true });
    }

    #[test]
    fn raycast_gets_scripts_that_quote_what_is_typed() {
        let all = raycast("/Applications/It's/Letters");
        assert_eq!(all.len(), 5);
        assert!(all[0].1.contains("exec '/Applications/It'\\''s/Letters' link") && all[0].1.contains("raycast.argument1"));
    }
}
