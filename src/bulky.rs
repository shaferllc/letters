//! Files too large for mail, sent as a link. They're copied into a folder of someone's own that a web
//! server or a sync service already shares, each under a name nobody could guess.

use std::path::{Path, PathBuf};

use rune::{El, FileDialogOptions, Tx, col, row, text};

use crate::app::App;
use crate::files::shown;
use crate::pages::button;
use crate::room::size;
use crate::theme::{Theme, font};

/// What's kept: the folder, and the web address it's at.
pub const FOLDER: &str = "large files folder";
pub const ADDRESS: &str = "large files address";

#[derive(Default)]
pub struct Bulky {
    /// Files that were too much to attach, until it's said what to do with them.
    pub waiting: Vec<PathBuf>,
    /// The draft they were for.
    pub draft: i64,
    pub copying: bool,
}

/// The web address as it's joined to names. None if it isn't one.
fn base(address: &str) -> Option<String> {
    let a = address.trim().trim_end_matches('/');
    let rest = a.strip_prefix("https://").or_else(|| a.strip_prefix("http://"))?;
    let host = rest.split('/').next().unwrap_or_default();
    (host.contains('.') && !host.contains('@') && !a.contains([' ', '?', '#', '(', ')', '[', ']', '<', '>'])).then(|| a.to_string())
}

/// A name as it goes in a web address.
fn coded(name: &str) -> String {
    name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Letters nobody would guess: 100 bits of them.
fn secret() -> Option<String> {
    use ring::rand::SecureRandom;
    let mut b = [0_u8; 20];
    ring::rand::SystemRandom::new().fill(&mut b).ok()?;
    Some(b.iter().map(|b| char::from(b"abcdefghjkmnpqrstuvwxyz23456789ACD"[*b as usize % 32])).collect())
}

/// Copies one into a folder of its own there, and gives its link as it goes in a message.
fn put(file: &Path, folder: &Path, base: &str) -> Result<String, String> {
    let name = crate::files::plain(&shown(file));
    let id = secret().ok_or("This Mac gave no random name for it.")?;
    let dir = folder.join(&id);
    let whole = std::fs::create_dir(&dir).and_then(|()| std::fs::copy(file, dir.join(&name)));
    let n = whole.map_err(|e| {
        std::fs::remove_file(dir.join(&name)).ok();
        std::fs::remove_dir(&dir).ok();
        format!("{name} couldn’t be copied to {}: {e}", shown(folder))
    })?;
    // Brackets would end the link early.
    let label: String = name.chars().filter(|c| !matches!(c, '[' | ']')).collect();
    Ok(format!("[{label}, {}]({base}/{id}/{})", size(n), coded(&name)))
}

impl App {
    /// Where large files go, once both are set.
    pub fn large_files(&self) -> Option<(PathBuf, String)> {
        let folder = self.store.setting(FOLDER).filter(|f| !f.is_empty())?;
        Some((folder.into(), base(&self.store.setting(ADDRESS)?)?))
    }

    pub fn pick_large_folder(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Which folder is on the web?".into(), ..FileDialogOptions::default() };
        tx.open_folder(options, |s: &mut Self, picked, _| {
            if let Ok(Some(p)) = picked {
                s.store.set_setting(FOLDER, &p.to_string_lossy()).ok();
            }
        });
    }

    /// Copies what's waiting to the folder, and puts the links where the caret is.
    pub fn link_large(&mut self) {
        let Some((folder, base)) = self.large_files() else { return };
        let files = std::mem::take(&mut self.bulky.waiting);
        let Some(draft) = self.writing.as_ref().map(|w| w.draft.id) else { return };
        let done = move |s: &mut Self, all: Vec<Result<String, String>>| {
            s.bulky.copying = false;
            let good: Vec<String> = all.iter().filter_map(|r| r.as_ref().ok().cloned()).collect();
            if let Some(Err(why)) = all.iter().find(|r| r.is_err()) {
                s.say(why);
            }
            if good.is_empty() {
                return;
            }
            match s.writing.as_mut().filter(|w| w.draft.id == draft) {
                Some(w) => {
                    w.body.insert(&format!("{}\n", good.join("\n")));
                    s.save_writing();
                }
                None => s.say("The files are in the folder, but the message they were for is closed"),
            }
        };
        self.bulky.copying = true;
        let Some(handle) = self.handle.clone() else {
            let all = files.iter().map(|f| put(f, &folder, &base)).collect();
            return done(self, all);
        };
        std::thread::spawn(move || {
            let all: Vec<_> = files.iter().map(|f| put(f, &folder, &base)).collect();
            handle.update(move |s, _| done(s, all));
        });
    }
}

/// What can be done with files that are too much to attach, over the message.
pub fn strip(app: &App, t: &Theme) -> Option<El> {
    let b = &app.bulky;
    if (b.waiting.is_empty() && !b.copying) || app.writing.as_ref().is_none_or(|w| w.draft.id != b.draft) {
        return None;
    }
    let total: u64 = b.waiting.iter().filter_map(|p| Some(p.metadata().ok()?.len())).sum();
    let place = app.large_files();
    let (what, why) = if b.copying {
        ("Copying the files…".to_string(), "The link goes in the message when they’re there.".to_string())
    } else {
        let what = match b.waiting.as_slice() { [one] => shown(one), all => format!("{} files", all.len()) };
        (format!("{what}, {}, is more than mail takes", size(total)), match &place {
            Some((folder, base)) => format!("Letters can copy it to {} and put a link in the message. Anyone with the link can get it, at {base}.", shown(folder)),
            None => "With a folder of yours that’s on the web, Letters can send a link instead. Set it once, in Settings, Writing.".into(),
        })
    };
    Some(col().key("bulky").w_full().px(16.0).py(12.0).gap(8.0).radius(10.0).fill(t.field)
        .child(text(what).font(font(13.5, 600.0)).color(t.text).wrap().w_full())
        .child(text(why).font(font(13.0, 400.0)).color(t.soft).wrap().w_full())
        .children((!b.copying).then(|| row().gap(8.0)
            .child(if place.is_some() { button(t, "bulky-link", "Send as a Link", true).on_press(|s: &mut App| s.link_large()) } else { button(t, "bulky-set", "Set It Up…", true).on_press(|s: &mut App, tx: &mut Tx| s.open_settings_at(crate::settings::Pane::Writing, tx)) })
            .child(button(t, "bulky-no", "Leave It Out", false).on_press(|s: &mut App| s.bulky.waiting.clear())))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_file_gets_a_link_nobody_could_guess() {
        assert_eq!(base("https://files.example.test/for-mail/"), Some("https://files.example.test/for-mail".into()));
        for no in ["files.example.test", "https://", "https://me@evil.test", "https://a.test/x?y", "javascript:alert(1)", "file:///etc"] {
            assert_eq!(base(no), None, "{no}");
        }
        let dir = std::env::temp_dir().join(format!("letters-bulky-{}", std::process::id()));
        let to = dir.join("web");
        std::fs::create_dir_all(&to).unwrap();
        let f = dir.join("Site plan [v2] (é).zip");
        std::fs::write(&f, vec![7; 3000]).unwrap();
        let (a, b) = (put(&f, &to, "https://f.test").unwrap(), put(&f, &to, "https://f.test").unwrap());
        assert!(a.starts_with("[Site plan v2 (é).zip, ") && a.ends_with("/Site%20plan%20%5Bv2%5D%20%28%C3%A9%29.zip)"), "{a}");
        assert_ne!(a, b);
        let id = a.split("https://f.test/").nth(1).unwrap().split('/').next().unwrap();
        assert!(id.len() == 20 && to.join(id).join("Site plan [v2] (é).zip").exists());
        assert!(put(&dir.join("gone"), &to, "https://f.test").is_err());
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2, "nothing is left of one that failed");
        std::fs::remove_dir_all(&dir).ok();
    }
}
