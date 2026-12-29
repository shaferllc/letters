//! Searching inside attachments. The words of PDFs, documents and pictures are read on this Mac, by
//! the helper, and kept beside the mail. The files themselves are fetched for that and dropped.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::app::App;
use crate::files::{Want, plain};
use crate::sync::Job;

/// How far back to read, in seconds.
const BACK: i64 = 2 * 365 * 86_400;
const LONGEST: usize = 200_000;
/// The largest file to read, and how long to give one.
const LARGEST: usize = 25 << 20;
/// Whether macOS's better reader of pictures didn't answer, so the simpler one is used until Letters is opened again.
static QUICK: AtomicBool = AtomicBool::new(false);
const PATIENCE: Duration = Duration::from_secs(60);
const KINDS: [&str; 14] = ["pdf", "png", "jpg", "jpeg", "heic", "tif", "tiff", "gif", "docx", "doc", "rtf", "txt", "csv", "md"];

pub fn readable(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| KINDS.contains(&e.to_lowercase().as_str()))
}

fn cut(s: &str) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s[..s.floor_char_boundary(LONGEST)].to_string()
}

/// The words in one file.
fn words(name: &str, bytes: &[u8]) -> String {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    if bytes.len() > LARGEST {
        return String::new();
    }
    if ["txt", "csv", "md"].contains(&ext.as_str()) {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let read = || -> Option<String> {
        let dir = std::env::temp_dir().join(format!("letters-inside-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        std::fs::create_dir_all(&dir).ok()?;
        let (from, to) = (dir.join(format!("file.{ext}")), dir.join("words.txt"));
        let once = || {
            std::fs::write(&from, bytes).ok()?;
            let mut child = Command::new(crate::web::helper()?).arg("words").args([&from, &to]).args(QUICK.load(Ordering::Relaxed).then_some("quick")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
            let began = Instant::now();
            // Someone else made the file, so it doesn't get forever.
            let ended = loop {
                if let Some(s) = child.try_wait().ok()? {
                    break s;
                }
                if began.elapsed() > PATIENCE {
                    child.kill().ok();
                    child.wait().ok();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            if ended.code() == Some(3) {
                QUICK.store(true, Ordering::Relaxed);
                return None;
            }
            Some(String::from_utf8_lossy(&std::fs::read(&to).ok()?).into_owned())
        };
        let was = QUICK.load(Ordering::Relaxed);
        // It may have just turned out that the better reader is stuck. The simpler one gets this file then.
        let done = once().or_else(|| (!was && QUICK.load(Ordering::Relaxed)).then(&once)?);
        std::fs::remove_dir_all(&dir).ok();
        done
    };
    read().unwrap_or_default()
}

/// The words around the first one looked for, to show where a search found something.
pub fn around(all: &str, query: &str) -> Option<String> {
    let first = query.split_whitespace().next()?.to_lowercase();
    // Lowercase can be longer than what it came from, so places are counted in characters.
    let low: Vec<char> = all.chars().flat_map(|c| c.to_lowercase().next()).collect();
    let want: Vec<char> = first.chars().collect();
    let at = low.windows(want.len()).position(|w| w == want.as_slice())?;
    let from = at.saturating_sub(40);
    let said: String = all.chars().skip(from).take(130).collect();
    Some(format!("{}{}{}", if from > 0 { "…" } else { "" }, said.trim(), if low.len() > from + 130 { "…" } else { "" }))
}

impl App {
    /// Before 0.26.1 files could be given up on that can be read, so those get another go.
    pub fn read_blanks_again(&self) {
        if self.store.setting("inside").as_deref() != Some("2") && self.store.drop_blank_inside().is_ok() {
            self.store.set_setting("inside", "2").ok();
        }
    }

    /// Reads the files of the next message that hasn't been read. One at a time, with a rest
    /// between, so mail isn't held up.
    pub fn next_inside(&mut self) {
        if self.reading_inside || !self.prefs.inside || !crate::web::can_draw() || self.wanted.iter().any(|(_, w)| *w == Want::Inside) {
            return;
        }
        let since = crate::app::now() - BACK;
        let waiting = self.store.unread_inside(since).unwrap_or_default();
        let next = waiting.into_iter().find_map(|(id, names)| {
            if !names.lines().any(readable) {
                self.store.set_inside(id, "").ok();
                return None;
            }
            let (account, key) = self.store.place(id).ok()??;
            let a = self.accounts.iter().find(|a| a.email == account && a.can_tell())?;
            a.tell(Job::Whole(id, key));
            Some(id)
        });
        if let Some(id) = next {
            self.wanted.push((id, Want::Inside));
        }
    }

    pub fn got_inside(&mut self, id: i64, raw: Option<&[u8]>) {
        let Some(raw) = raw else {
            self.store.set_inside(id, "").ok();
            return self.next_inside();
        };
        let files = crate::files::files(raw);
        let Some(handle) = self.handle.clone() else { return };
        self.reading_inside = true;
        std::thread::spawn(move || {
            let all: Vec<String> = files.iter().filter(|(n, _)| readable(n)).take(10).map(|(n, b)| words(&plain(n), b)).filter(|s| !s.trim().is_empty()).collect();
            let all = cut(&all.join(" "));
            std::thread::sleep(Duration::from_secs(1));
            handle.update(move |app, _| {
                app.reading_inside = false;
                app.store.set_inside(id, &all).ok();
                app.next_inside();
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_word_was_found_is_shown() {
        assert!(readable("Invoice.PDF") && !readable("invite.ics") && !readable("pdf"));
        assert_eq!(around("Total due 40", "DUE now").as_deref(), Some("Total due 40"));
        let long = format!("{} İnvoice 77 {}", "é ".repeat(60), "x ".repeat(100));
        let s = around(&long, "77").unwrap();
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("77"));
        assert_eq!(around("abc", "zz"), None);
        assert_eq!(cut(" a\n\n b "), "a b");
    }
}
