//! Saved replies, put in by typing a slash.

use rune::{Key, TextEdit, Tx};

use crate::app::App;

/// Its name is the first line of what's kept, and the reply is the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snip {
    pub key: String,
    pub name: String,
    pub text: String,
}

impl Snip {
    fn read(key: &str, kept: &str) -> Option<Self> {
        let (name, text) = kept.trim().split_once('\n').unwrap_or((kept.trim(), ""));
        let text = if text.trim().is_empty() { name } else { text.trim() };
        (!name.trim().is_empty()).then(|| Self { key: key.into(), name: name.trim().into(), text: text.into() })
    }
}

/// What the slash menu offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    Put(Snip),
    /// Keep what's written so far as a reply.
    Keep,
    Emoji(&'static str, &'static str),
}

const EMOJI: &str = include_str!("emoji.txt");

/// Where an emoji's name being typed begins, after a colon that starts a word.
pub fn colon(e: &TextEdit) -> Option<(usize, String)> {
    let before = e.text.get(..e.focus)?;
    let at = before.rfind(':')?;
    let word = &before[at + 1..];
    let alone = before[..at].chars().next_back().is_none_or(char::is_whitespace);
    (alone && word.len() >= 2 && word.len() <= 20 && word.chars().all(|c| c.is_ascii_lowercase() || c == '_')).then(|| (at, word.to_string()))
}

/// Emoji whose words start like this, the closest first.
fn emoji(word: &str) -> Vec<(&'static str, &'static str)> {
    let mut all: Vec<(usize, &str, &str)> = EMOJI.lines().filter_map(|l| {
        let (face, names) = l.split_once(' ')?;
        let at = names.split(' ').position(|n| n.starts_with(word))?;
        Some((at, face, names.split(' ').next()?))
    }).collect();
    all.sort_by_key(|(at, ..)| *at);
    all.into_iter().map(|(_, face, name)| (face, name)).take(7).collect()
}

/// Where a slash being typed begins, and what follows it.
pub fn slash(e: &TextEdit) -> Option<(usize, String)> {
    let before = e.text.get(..e.focus)?;
    let at = before.rfind('/')?;
    let word = &before[at + 1..];
    let alone = before[..at].chars().next_back().is_none_or(char::is_whitespace);
    (alone && !word.contains(char::is_whitespace) && word.chars().count() <= 24).then(|| (at, word.to_lowercase()))
}

impl App {
    pub fn snips(&self) -> Vec<Snip> {
        self.store.settings_like("reply ").into_iter().filter_map(|(k, v)| Snip::read(&k, &v)).collect()
    }

    /// The key a new one is kept under.
    pub fn next_snip(&self) -> String {
        let last = self.store.settings_like("reply ").iter().filter_map(|(k, _)| k.trim_start_matches("reply ").parse::<i64>().ok()).max();
        format!("reply {:04}", last.unwrap_or(0) + 1)
    }

    /// What's being written, in the writing page or under someone on Today.
    fn typing(&self) -> Option<&TextEdit> {
        self.quick.as_ref().map(|(_, e)| e).or_else(|| self.writing.as_ref().map(|w| &w.body))
    }

    fn typing_mut(&mut self) -> Option<&mut TextEdit> {
        match &mut self.quick {
            Some((_, e)) => Some(e),
            None => self.writing.as_mut().map(|w| &mut w.body),
        }
    }

    /// Whether a message is open to write, with formatting to put in it.
    pub fn is_writing(&self) -> bool {
        self.prefs.rich && self.writing.is_some() && self.quick.is_none()
    }

    /// Formats what's picked in the message being written.
    pub fn put_mark(&mut self, m: crate::md::Mark, tx: &mut Tx) {
        if let Some(w) = self.writing.as_mut().filter(|w| !w.looks) {
            crate::md::mark(&mut w.body, m);
            tx.focus("body", false);
        }
    }

    pub fn offers(&self) -> Vec<Offer> {
        let Some(e) = self.typing().filter(|e| e.focused) else { return Vec::new() };
        if let Some((_, word)) = colon(e).filter(|(at, _)| self.slash_off != Some(*at)) {
            return emoji(&word).into_iter().map(|(face, name)| Offer::Emoji(face, name)).collect();
        }
        let Some((at, word)) = slash(e).filter(|(at, _)| self.slash_off != Some(*at)) else { return Vec::new() };
        let mut out: Vec<Offer> = self.snips().into_iter()
            .filter(|s| s.name.to_lowercase().split_whitespace().any(|w| w.starts_with(&word)) || s.name.to_lowercase().starts_with(&word))
            .take(7).map(Offer::Put).collect();
        if "save".starts_with(&word) && e.text[..at].trim().chars().count() > 3 {
            out.push(Offer::Keep);
        }
        out
    }

    /// The first name of who's being written to, for a reply that says {name}.
    fn their_name(&self) -> String {
        let to = match &self.quick {
            Some((id, _)) => self.store.get(*id).ok().flatten().map(|m| m.name),
            None => self.writing.as_ref().and_then(|w| {
                let (name, address) = crate::compose::people(&w.to.text).ok()?.into_iter().next()?;
                Some(if name.is_empty() { self.contacts.iter().find(|(_, a)| *a == address).map(|(n, _)| n.clone()).unwrap_or_default() } else { name })
            }),
        };
        to.filter(|n| !n.contains('@')).and_then(|n| n.split_whitespace().next().map(ToString::to_string)).unwrap_or_else(|| "there".into())
    }

    pub fn take_offer(&mut self, i: usize, tx: &mut Tx) {
        let mut all = self.offers();
        if i >= all.len() {
            return;
        }
        let name = self.their_name();
        let key = self.next_snip();
        let Some(e) = self.typing_mut() else { return };
        let Some((at, _)) = colon(e).or_else(|| slash(e)) else { return };
        let to = e.focus;
        let put = match all.swap_remove(i) {
            Offer::Put(s) => s.text.replace("{name}", &name),
            Offer::Keep => String::new(),
            Offer::Emoji(face, _) => format!("{face} "),
        };
        let kept = e.text[..at].trim().to_string();
        e.text.replace_range(at..to, &put);
        e.focus = at + put.len();
        e.anchor = e.focus;
        self.slash_at = 0;
        if put.is_empty() {
            let title: String = kept.split_whitespace().take(5).collect::<Vec<_>>().join(" ");
            self.store.set_setting(&key, &format!("{title}\n{kept}")).ok();
            self.say(&format!("Saved. Type / to use it again, and rename it in Settings under Writing"));
        }
        tx.instant();
    }

    /// Return in a message: takes what the slash menu has picked, or starts a new line.
    pub fn new_line(&mut self, tx: &mut Tx) {
        if self.offers().is_empty() {
            let rich = self.prefs.rich;
            if let Some(e) = self.typing_mut() {
                // In a list, the next line is the next thing on it. Return on an empty one ends it.
                let at = e.focus;
                let start = e.text[..at].rfind('\n').map_or(0, |i| i + 1);
                let (head, rest) = (e.text[start..at].to_string(), e.text[at..].chars().next().is_none_or(|c| c == '\n'));
                if rich && rest && (head == "- " || head == "☐ ") && e.anchor == at {
                    e.set_selection(start, at);
                    e.insert("");
                } else {
                    e.insert(if rich && head.starts_with("- ") { "\n- " } else if rich && head.starts_with(['☐', '☑']) { "\n☐ " } else { "\n" });
                }
            }
        } else {
            self.take_offer(self.slash_at, tx);
        }
    }

    /// The keys that work while the slash menu is open.
    pub fn slash_key(&mut self, key: &Key, tx: &mut Tx) -> bool {
        let n = self.offers().len();
        if n == 0 {
            self.slash_at = 0;
            return false;
        }
        self.slash_at = self.slash_at.min(n - 1);
        match key {
            Key::Down => self.slash_at = (self.slash_at + 1) % n,
            Key::Up => self.slash_at = (self.slash_at + n - 1) % n,
            Key::Tab => self.take_offer(self.slash_at, tx),
            Key::Escape => self.slash_off = self.typing().and_then(|e| colon(e).or_else(|| slash(e))).map(|(at, _)| at),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slash_opens_the_menu_only_as_a_word_of_its_own() {
        let e = |s: &str| {
            let mut e = TextEdit::new(s);
            e.focus = s.len();
            e.anchor = s.len();
            slash(&e)
        };
        assert_eq!(e("Hi /th"), Some((3, "th".into())));
        assert_eq!(e("/"), Some((0, String::new())));
        assert_eq!(e("and/or"), None);
        assert_eq!(e("https://a.test"), None);
        assert_eq!(e("/thanks so"), None);
        let c = |s: &str| {
            let mut e = TextEdit::new(s);
            e.focus = s.len();
            colon(&e)
        };
        assert_eq!(c("Great :tada"), Some((6, "tada".into())));
        assert!(c("at 10:30").is_none() && c("Note: ok").is_none() && c("https://a").is_none() && c(":)").is_none());
        assert_eq!(emoji("tada")[0].0, "🎉");
        assert!(EMOJI.lines().all(|l| l.split_once(' ').is_some_and(|(f, n)| !f.is_ascii() && !n.is_empty())));
        assert_eq!(Snip::read("reply 1", "Thanks\nThanks, {name}!").unwrap().text, "Thanks, {name}!");
    }
}
