//! What's attached to messages, coming and going.

use std::path::{Path, PathBuf};
use std::process::Command;

use mail_parser::MessageParser;
use rune::{FileDialogOptions, Tx};

use crate::app::{App, folder, plural};
use crate::sync::Job;

/// The most to send, which is what both services take once it's encoded.
const MOST: u64 = 18 << 20;

/// What to do with a message's files once they're here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Want {
    Open(String),
    /// Show it without opening an app for it. With no name, all of them.
    Look(Option<String>),
    /// Show a PDF at a page, with some words marked.
    Page(String, usize, String),
    Save(String),
    SaveAll,
    /// Add them to the draft that forwards the message.
    Forward,
    /// Keep it with the receipts.
    Receipt,
    /// Read the words in its files, for searching.
    Inside,
    /// Show the whole message as it came, or save that as a file.
    Source,
    Eml,
    /// Read the DMARC reports in it.
    Report,
    /// Read it again, since what's kept of it came from an early version.
    Again,
}

/// Kinds of file that run when opened. These can be saved, and then it's up to the person.
const RUNS: [&str; 24] = [
    "app", "command", "sh", "zsh", "bash", "tool", "pkg", "mpkg", "dmg", "iso", "scpt", "applescript", "workflow", "terminal", "jar",
    "py", "rb", "pl", "exe", "webloc", "inetloc", "fileloc", "mobileconfig", "html",
];

pub fn runs(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    RUNS.contains(&ext.as_str())
}

/// A name that is only a name, whatever the sender wrote.
pub fn plain(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || matches!(c, '/' | ':' | '\\') { '-' } else { c }).collect();
    let name = name.trim().trim_start_matches('.').trim();
    let name: String = name.chars().take(180).collect();
    if name.is_empty() { "file".into() } else { name }
}

/// The files in a message, with their names.
pub fn files(raw: &[u8]) -> Vec<(String, Vec<u8>)> {
    let Some(m) = MessageParser::default().parse(raw) else { return Vec::new() };
    (m.attachments()).filter_map(|a| Some((a.attachment_name()?.to_string(), a.decoded().into_owned()))).collect()
}

/// A path in `dir` that nothing has yet.
fn free(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    (1..).map(|n| dir.join(if n == 1 { name.to_string() } else { format!("{stem} {n}{ext}") })).find(|p| !p.exists()).unwrap_or_default()
}

/// Writes a file that came by mail, marked as downloaded so macOS checks it before it can run.
pub fn put(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = free(dir, &plain(name));
    std::fs::write(&path, bytes)?;
    if cfg!(target_os = "macos") {
        Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", "0083;00000000;Letters;"]).arg(&path).status().ok();
    }
    Ok(path)
}

fn downloads() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Downloads"))
}

impl App {
    /// Gets a message's files from the server, to do something with.
    pub fn fetch_files(&mut self, id: i64, want: Want) {
        let Ok(Some((account, key))) = self.store.place(id) else { return };
        if let Want::Open(name) = &want {
            if runs(name) {
                return self.say("Files like that can run programs, so Letters only saves them");
            }
        }
        self.wanted.push((id, want));
        if let Some(a) = self.accounts.iter().find(|a| a.email == account) {
            a.tell(Job::Whole(id, key));
        }
        self.say("Getting the file…");
    }

    /// Previews what's attached to the open conversation, or takes the preview down.
    pub fn quick_look(&mut self) {
        if self.stop_looking() {
            return;
        }
        let with = self.letters.iter().rev().find(|l| l.attachments.iter().any(|a| !runs(a))).map(|l| l.mail.id);
        match with {
            Some(id) => self.fetch_files(id, Want::Look(None)),
            None => self.say("Nothing here to preview"),
        }
    }

    /// Takes a preview down. False when there wasn't one up.
    pub fn stop_looking(&mut self) -> bool {
        let Some(mut c) = self.preview.take() else { return false };
        // One that was closed by hand has already ended.
        if matches!(c.try_wait(), Ok(Some(_))) {
            return false;
        }
        c.kill().ok();
        c.wait().ok();
        true
    }

    pub fn got_files(&mut self, id: i64, raw: Option<Vec<u8>>) {
        let wants: Vec<Want> = self.wanted.iter().filter(|(w, _)| *w == id).map(|(_, w)| w.clone()).collect();
        self.wanted.retain(|(w, _)| *w != id);
        let (again, wants): (Vec<Want>, Vec<Want>) = wants.into_iter().partition(|w| *w == Want::Again);
        if !again.is_empty() {
            self.got_again(id, raw.as_deref());
        }
        let (receipts, wants): (Vec<Want>, Vec<Want>) = wants.into_iter().partition(|w| *w == Want::Receipt);
        if !receipts.is_empty() {
            self.got_receipt(id, raw.as_deref());
        }
        let (inside, wants): (Vec<Want>, Vec<Want>) = wants.into_iter().partition(|w| *w == Want::Inside);
        if !inside.is_empty() {
            self.got_inside(id, raw.as_deref());
        }
        let (reports, wants): (Vec<Want>, Vec<Want>) = wants.into_iter().partition(|w| *w == Want::Report);
        if !reports.is_empty() && let Some(raw) = &raw {
            self.got_report(raw);
        }
        if wants.is_empty() {
            return;
        }
        let Some(raw) = raw else { return self.say("That message isn’t on the server any more") };
        let (whole, wants): (Vec<Want>, Vec<Want>) = wants.into_iter().partition(|w| matches!(w, Want::Source | Want::Eml));
        for want in whole {
            self.keep_whole(id, &raw, &want);
        }
        if wants.is_empty() {
            return;
        }
        let files = files(&raw);
        for want in wants {
            self.do_with(&files, want);
        }
    }

    /// Fetches messages that 0.1 kept only the text of, so they can be shown as they were made.
    pub fn read_again(&mut self, letters: &[crate::app::Letter]) {
        for l in letters.iter().filter(|l| !l.has_html) {
            let id = l.mail.id;
            if self.again.contains(&id) || self.store.is_read_whole(id) && !self.store.is_lean(id) {
                continue;
            }
            if let Ok(Some((account, key))) = self.store.place(id)
                && let Some(a) = self.accounts.iter().find(|a| a.email == account && a.can_tell())
            {
                a.tell(Job::Whole(id, key));
                self.again.insert(id);
                self.wanted.push((id, Want::Again));
            }
        }
    }

    fn got_again(&mut self, id: i64, raw: Option<&[u8]>) {
        let Some(p) = raw.and_then(crate::message::read) else { return };
        self.store.reread(id, &p).ok();
        if self.letters.iter().any(|l| l.mail.id == id) {
            self.webs.remove(&id);
            self.reload();
        }
    }

    /// The message as it came: opened as plain text, so nothing in it runs, or saved to Downloads.
    fn keep_whole(&mut self, id: i64, raw: &[u8], want: &Want) {
        let subject = self.store.get(id).ok().flatten().map(|m| m.subject).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Message".into());
        let name: String = subject.chars().map(|c| if c.is_control() || "/:\\".contains(c) { '-' } else { c }).take(80).collect();
        if *want == Want::Eml {
            let saved = downloads().and_then(|d| put(&d, &format!("{name}.eml"), raw).ok());
            return self.say(&saved.map_or_else(|| "It couldn’t be saved".into(), |p| format!("Saved {} to Downloads", shown(&p))));
        }
        let path = folder().and_then(|d| put(&d.join("opened"), &format!("{name}.txt"), raw).ok());
        match path.map(|p| if cfg!(test) { Ok(()) } else { Command::new("/usr/bin/open").arg("-t").arg(p).spawn().map(|_| ()) }) {
            Some(Ok(())) => self.notice = None,
            _ => self.say("The source didn’t open"),
        }
    }

    fn do_with(&mut self, files: &[(String, Vec<u8>)], want: Want) {
        let named = |n: &str| files.iter().find(|(f, _)| crate::message::tidy(f) == n);
        let said = match want {
            // A card file shows who's in it, to add or not.
            Want::Open(name) if self.handle.is_some() && name.to_lowercase().ends_with(".vcf") && named(&name).is_some() => {
                let bytes = named(&name).map(|(_, b)| b.clone()).unwrap_or_default();
                self.bring_cards(name, bytes);
                None
            }
            Want::Open(name) => {
                let dir = folder().map(|d| d.join("opened"));
                let path = named(&name).zip(dir).and_then(|((n, b), d)| put(&d, n, b).ok());
                match path.map(|p| Command::new("/usr/bin/open").arg(p).spawn()) {
                    Some(Ok(_)) => None,
                    _ => Some(format!("{name} didn’t open")),
                }
            }
            Want::Page(name, page, words) => {
                let path = named(&name).zip(folder().map(|d| d.join("opened"))).and_then(|((n, b), d)| put(&d, n, b).ok());
                let shown = path.zip(crate::web::helper()).map(|(p, h)| Command::new(h).arg("show").arg(p).args([page.to_string(), words]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn());
                match shown {
                    Some(Ok(mut c)) => {
                        // It's waited for, so it doesn't stay behind once its window is shut.
                        std::thread::spawn(move || c.wait());
                        None
                    }
                    _ => Some(format!("{name} didn’t open")),
                }
            }
            Want::Look(name) => {
                let dir = folder().map(|d| d.join("looked at"));
                if let Some(d) = &dir {
                    std::fs::remove_dir_all(d).ok();
                }
                // What could run a program isn't shown either.
                let paths: Vec<PathBuf> = dir.map(|d| files.iter().filter(|(n, _)| !runs(n) && name.as_ref().is_none_or(|w| crate::message::tidy(n) == *w)).filter_map(|(n, b)| put(&d, n, b).ok()).collect()).unwrap_or_default();
                self.stop_looking();
                if paths.is_empty() {
                    Some("There’s nothing here that can be previewed".into())
                } else {
                    let up = Command::new("/usr/bin/qlmanage").arg("-p").args(&paths).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
                    match up {
                        Ok(c) => {
                            self.preview = Some(c);
                            None
                        }
                        Err(_) => Some("The preview didn’t open".into()),
                    }
                }
            }
            Want::Save(name) => {
                let saved = named(&name).zip(downloads()).and_then(|((n, b), d)| put(&d, n, b).ok());
                Some(saved.map_or_else(|| format!("{name} couldn’t be saved"), |p| format!("Saved {} to Downloads", shown(&p))))
            }
            Want::SaveAll => {
                let n = downloads().map_or(0, |d| files.iter().filter(|(n, b)| put(&d, n, b).is_ok()).count());
                Some(format!("Saved {} to Downloads", plural(n, "file")))
            }
            Want::Receipt | Want::Inside | Want::Again | Want::Source | Want::Eml | Want::Report => None,
            Want::Forward => {
                let dir = self.outgoing();
                let paths: Vec<PathBuf> = dir.map(|d| files.iter().filter_map(|(n, b)| put(&d, n, b).ok()).collect()).unwrap_or_default();
                let whole = paths.len() == files.len();
                if let Some(w) = &mut self.writing {
                    w.files.extend(paths);
                }
                self.save_writing();
                Some(if whole { "The files are attached".into() } else { "Some of the files couldn’t be attached".to_string() })
            }
        };
        match said {
            Some(s) => self.say(&s),
            None => self.notice = None,
        }
    }

    /// Where copies of a draft's files are kept until it goes.
    fn outgoing(&self) -> Option<PathBuf> {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
        Some(folder()?.join("outgoing").join(n.to_string()))
    }

    /// Asks which files to attach.
    pub fn attach(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Attach".into(), ..FileDialogOptions::default() };
        tx.open_files(options, |s: &mut Self, picked, _| {
            if let Ok(Some(paths)) = picked {
                s.attach_files(&paths);
            }
        });
    }

    /// Copies files to go with the draft, so changing or removing the originals does no harm.
    pub fn attach_files(&mut self, paths: &[PathBuf]) {
        let had: u64 = self.writing.iter().flat_map(|w| &w.files).filter_map(|p| Some(p.metadata().ok()?.len())).sum();
        let new: u64 = paths.iter().filter_map(|p| Some(p.metadata().ok()?.len())).sum();
        if had + new > MOST {
            self.bulky.draft = self.writing.as_ref().map_or(0, |w| w.draft.id);
            self.bulky.waiting = paths.iter().filter(|p| p.is_file()).cloned().collect();
            return self.say("That’s more than 18 MB, which mail services won’t take");
        }
        let Some(dir) = self.outgoing() else { return };
        for p in paths.iter().filter(|p| p.is_file()) {
            let to = dir.join(shown(p));
            let copied = std::fs::create_dir_all(&dir).and_then(|()| std::fs::copy(p, &to));
            match (copied, &mut self.writing) {
                (Ok(_), Some(w)) => w.files.push(to),
                _ => self.say(&format!("{} couldn’t be attached", shown(p))),
            }
        }
        self.read_shots();
        self.save_writing();
    }

    pub fn detach(&mut self, i: usize) {
        if let Some(w) = self.writing.as_mut().filter(|w| i < w.files.len()) {
            let f = w.files.remove(i);
            let mark = format!("![{}]", shown(&f));
            if w.body.text.contains(&mark) {
                w.body = rune::TextEdit::new(w.body.text.replace(&mark, ""));
            }
            forget(&[f]);
        }
        self.save_writing();
    }
}

/// Removes copies that aren't needed any more.
pub fn forget(files: &[PathBuf]) {
    for f in files.iter().filter(|f| f.components().any(|c| c.as_os_str() == "outgoing")) {
        std::fs::remove_file(f).ok();
        if let Some(dir) = f.parent() {
            std::fs::remove_dir(dir).ok();
        }
    }
}

pub fn shown(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_strangers_stay_names() {
        assert_eq!(plain("../../.ssh/config"), "-..-.ssh-config");
        assert_eq!(plain("a/b:c\u{0}.pdf"), "a-b-c-.pdf");
        assert_eq!(plain("..."), "file");
        assert!(runs("Invoice.PDF.command") && runs("x.html") && !runs("Invoice.pdf") && !runs("photo"));
        let raw = b"MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHi\r\n--b\r\nContent-Type: text/csv; name=a.csv\r\nContent-Disposition: attachment; filename=a.csv\r\nContent-Transfer-Encoding: base64\r\n\r\nMSwy\r\n--b--\r\n";
        assert_eq!(files(raw), [("a.csv".to_string(), b"1,2".to_vec())]);
    }
}
