//! Keys changed to suit someone: the single letters that act on mail, and the shortcuts in the menus. Letters' own code goes on
//! listening for the letter it came with, and what's pressed is turned into that first.

use std::collections::BTreeMap;
use std::sync::RwLock;

use rune::{El, Key, KeyEvent, PopupItem, PopupMenu, Tx, icon, row, text};

use crate::app::App;
use crate::theme::{Theme, font, icons};

/// The letters that can be changed, and what each does.
pub const LETTERS: [(&str, &str); 34] = [
    ("e", "Archive"), ("#", "Delete"), ("D", "Delete and block the sender"), ("r", "Reply"), ("a", "Reply all"), ("f", "Forward"), ("c", "New message"), ("s", "Snooze"), ("u", "Mark as unread, or read"), ("z", "Undo"), ("!", "Junk, or not junk"), ("U", "Unsubscribe"),
    ("j", "Next"), ("k", "Previous"), (".", "Pin to the top, or not"), ("q", "Reply later, or not"), ("d", "Set aside, or put back"), ("n", "Mute, or not"), ("l", "Categorize"), ("x", "The menu for a message"), ("w", "The wheel"),
    ("m", "Sum up a conversation"), ("v", "Reader view"), ("h", "Headers"), ("I", "Details about a message"), ("i", "Everything with this person"), ("y", "Note to yourself"), ("o", "Open on the web"), ("b", "Add to Manifest"), ("g", "Group by sender, or don’t"),
    ("t", "Today"), ("p", "Clear the inbox"), ("J", "Join the next meeting"), ("/", "Search"),
];
const FREE: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789,.;'[]-=`#!/";

static NOW: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// The same for what's in the menus.
static MENUS: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// What a button's tip says: its name, and the key that does the same if there is one.
pub fn tip(id: &str, label: &str) -> String {
    if label.ends_with(')') {
        return said(label);
    }
    let own = MENUS.read().ok().and_then(|m| m.get(id).cloned());
    match own.as_deref().unwrap_or_else(|| crate::every_key(id)) {
        "" => label.into(),
        k => format!("{label} ({})", drawn(k)),
    }
}

pub fn keep(k: &BTreeMap<String, String>, menus: &BTreeMap<String, String>) {
    if !cfg!(test) && let Ok(mut all) = MENUS.write() && *all != *menus {
        all.clone_from(menus);
    }
    // Tests run side by side, and share this.
    if !cfg!(test) && let Ok(mut all) = NOW.write() && *all != *k {
        all.clone_from(k);
    }
}

/// Only the changes that make sense: a letter there is, for one that's free, and never two for the same.
pub fn sound(k: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = k.into_iter().filter(|(a, b)| a != b && b.chars().count() == 1 && FREE.contains(b.as_str()) && LETTERS.iter().any(|(l, _)| l == a)).collect();
    let all = out.clone();
    out.retain(|a, b| all.iter().filter(|(_, x)| *x == b).count() == 1 && (all.contains_key(b) || !LETTERS.iter().any(|(l, _)| l == b)) && !a.is_empty());
    out
}

/// How a letter is shown: capitals, with the shift that makes one.
pub fn shown(k: &str) -> String {
    match k.chars().next() {
        Some(c) if c.is_ascii_uppercase() => format!("⇧{c}"),
        Some(c) => c.to_uppercase().to_string(),
        None => String::new(),
    }
}

fn now_in(all: &BTreeMap<String, String>, said: &str) -> String {
    all.iter().find(|(from, _)| shown(from) == said).map_or_else(|| said.to_string(), |(_, to)| shown(to))
}

/// The key that does what the one Letters came with did.
pub fn now(said: &str) -> String {
    NOW.read().map_or_else(|_| said.to_string(), |all| now_in(&all, said))
}

/// A button's words with its key as it is now, such as Archive (E).
pub fn said(label: &str) -> String {
    let Some((name, key)) = label.rsplit_once(" (").and_then(|(n, k)| Some((n, k.strip_suffix(')')?))) else { return label.into() };
    if key.trim_start_matches('⇧').chars().count() == 1 { format!("{name} ({})", now(key)) } else { label.into() }
}

/// What a letter means now. Nothing when what it did has moved to another and nothing's taken its place.
fn meant<'a>(all: &'a BTreeMap<String, String>, pressed: &'a str) -> Option<&'a str> {
    if let Some((from, _)) = all.iter().find(|(_, to)| *to == pressed) {
        return Some(from);
    }
    (!all.contains_key(pressed)).then_some(pressed)
}

impl App {
    /// A key as Letters came with it, or nothing when it does nothing now.
    pub fn as_it_came(&self, e: &KeyEvent) -> Option<KeyEvent> {
        let Key::Text(t) = &e.key else { return Some(e.clone()) };
        if self.prefs.keys.is_empty() {
            return Some(e.clone());
        }
        meant(&self.prefs.keys, t).map(|k| KeyEvent { key: Key::Text(k.into()), ..e.clone() })
    }

    /// Gives something another letter. Whatever had that one swaps with it, so nothing is lost.
    pub fn set_letter(&mut self, from: &str, to: &str, tx: &mut Tx) {
        let all = &self.prefs.keys;
        let had = all.get(from).cloned().unwrap_or_else(|| from.to_string());
        let other = meant(all, to).filter(|o| *o != from && LETTERS.iter().any(|(l, _)| l == o)).map(String::from);
        let (from, to) = (from.to_string(), to.to_string());
        self.prefer(|p| {
            let mut put = |k: &str, v: &str| if k == v { p.keys.remove(k); } else { p.keys.insert(k.into(), v.into()); };
            put(&from, &to);
            if let Some(o) = &other { put(o, &had) }
        }, tx);
    }

    /// Gives something in the menus another shortcut.
    pub fn set_menu_key(&mut self, id: &str, to: &str, tx: &mut Tx) {
        let (id, to) = (id.to_string(), to.to_string());
        self.prefer(|p| if to.is_empty() { p.menu_keys.remove(&id); } else { p.menu_keys.insert(id, to); }, tx);
        self.menus = u64::MAX;
    }
}

/// How a menu's shortcut is shown.
pub fn drawn(keys: &str) -> String {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let last = parts.pop().unwrap_or_default();
    let sign = |w: &str| match w { "ctrl" => "⌃", "alt" => "⌥", "shift" => "⇧", "cmd" => "⌘", _ => "" };
    let mut out: String = ["ctrl", "alt", "shift", "cmd"].iter().filter(|m| parts.contains(m)).map(|m| sign(m)).collect();
    out.push_str(&match last { "enter" => "Return".into(), "backspace" => "Delete".into(), "comma" => ",".into(), k => k.to_uppercase() });
    out
}

/// What can be pressed with each set of keys held, without what something else has.
fn shortcuts(taken: &[String]) -> PopupMenu {
    // Ones every Mac app has are left to mean what they always do.
    const KEPT: [&str; 14] = ["cmd+q", "cmd+w", "cmd+c", "cmd+v", "cmd+x", "cmd+z", "cmd+a", "cmd+h", "cmd+m", "cmd+,", "cmd+comma", "cmd+shift+z", "cmd+s", "cmd+p"];
    [("cmd+", "⌘"), ("cmd+shift+", "⇧⌘"), ("cmd+alt+", "⌥⌘"), ("cmd+ctrl+", "⌃⌘")].iter().fold(PopupMenu::new(), |m, (with, name)| {
        m.submenu(format!("{name} and…"), ('a'..='z').chain('0'..='9').map(|c| format!("{with}{c}")).filter(|k| !taken.contains(k) && !KEPT.contains(&k.as_str())).fold(PopupMenu::new(), |m, k| { let d = drawn(&k); m.item(PopupItem::new(k, d)) }))
    })
}

/// A button that says a key and changes it.
fn cap(t: &Theme, key: String, name: &str, said: String, own: bool) -> El {
    row().key(key).role("button").label(format!("{name}: {said}. Change it")).focusable(true).h(28.0).min_w(44.0).pl(10.0).pr(7.0).gap(5.0).center().radius(7.0).fill(if own { t.accent.alpha(if t.dark { 0.22 } else { 0.12 }) } else { t.field }).hover(t.hover)
        .child(text(said).font(font(13.0, 650.0)).color(if own { t.accent } else { t.text })).child(icon(&icons::DOWN, 10.0).color(t.soft))
}

/// The lines for letters, and the ones for shortcuts in the menus.
pub fn lines(app: &App, t: &Theme) -> (Vec<El>, Vec<El>) {
    let line = |name: String, end: El| row().w_full().px(16.0).h(42.0).gap(16.0).items_center().child(text(name).font(font(13.0, 450.0)).color(t.text).truncate().grow(1.0).min_w(0.0)).child(end);
    let letters = LETTERS.iter().filter(|(_, what)| app.here.covers(what)).map(|(from, what)| {
        let now = app.prefs.keys.get(*from).cloned().unwrap_or_else(|| (*from).to_string());
        let (from, at, own) = (*from, format!("letter-{from}"), app.prefs.keys.contains_key(*from));
        line((*what).into(), cap(t, at.clone(), what, shown(&now), own).on_press(move |s: &mut App, tx: &mut Tx| {
            let taken = |k: &str| meant(&s.prefs.keys, k).and_then(|m| LETTERS.iter().find(|(l, _)| *l == m)).map(|(_, w)| *w);
            let of = |all: &str| all.chars().map(|c| c.to_string()).fold(PopupMenu::new(), |m, k| { let name = taken(&k).map_or_else(|| shown(&k), |w| format!("{}, swapping with {w}", shown(&k))); m.item(PopupItem::new(format!("={k}"), name).checked(k == now)) });
            let mut menu = PopupMenu::new().submenu("A Letter", of(&FREE[..26])).submenu("⇧ and a Letter", of(&FREE[26..52])).submenu("Something Else", of(&FREE[52..]));
            if own {
                menu = menu.separator().item(PopupItem::new(format!("={from}"), format!("Back to {}", shown(from))));
            }
            tx.popup_menu(menu, at.as_str(), move |s: &mut App, picked, tx| if let Some(k) = picked.and_then(|p| p.strip_prefix('=')) { s.set_letter(from, k, tx) });
        }))
    }).collect();
    let all = crate::mac_keys();
    let now = |id: &str, came: &str| app.prefs.menu_keys.get(id).cloned().unwrap_or_else(|| came.to_string());
    let taken: Vec<String> = all.iter().map(|(_, id, _, k)| now(id, k)).filter(|k| !k.is_empty()).collect();
    let menus = all.iter().filter(|(_, _, name, _)| app.here.covers(name)).filter(|(_, id, _, came)| !came.is_empty() || app.prefs.menu_keys.contains_key(*id)).map(|(menu, id, name, came)| {
        let (at, id, came, own) = (format!("menu-key-{id}"), *id, *came, app.prefs.menu_keys.contains_key(*id));
        let taken = taken.clone();
        line(if menu.is_empty() { name.clone() } else { format!("{menu}: {name}") }, cap(t, at.clone(), name, drawn(&now(id, came)), own).on_press(move |_: &mut App, tx: &mut Tx| {
            let mut menu = shortcuts(&taken);
            if own {
                menu = menu.separator().item(PopupItem::new("back", if came.is_empty() { "No Shortcut".to_string() } else { format!("Back to {}", drawn(came)) }));
            }
            tx.popup_menu(menu, at.as_str(), move |s: &mut App, picked, tx| match picked {
                Some("back") => s.set_menu_key(id, "", tx),
                Some(k) => s.set_menu_key(id, k, tx),
                None => {}
            });
        }))
    }).collect::<Vec<_>>();
    (letters, menus)
}

/// Gives a shortcut to something in the menus that has none.
pub fn add(app: &App, t: &Theme) -> El {
    let without: Vec<(&'static str, &'static str, String)> = crate::mac_keys().into_iter().filter(|(_, id, n, k)| app.here.covers(n) && k.is_empty() && !app.prefs.menu_keys.contains_key(*id)).map(|(m, id, n, _)| (m, id, n)).collect();
    let taken: Vec<String> = crate::mac_keys().into_iter().map(|(_, id, _, k)| app.prefs.menu_keys.get(id).cloned().unwrap_or_else(|| k.to_string())).filter(|k| !k.is_empty()).collect();
    crate::pages::button(t, "menu-key-add", "Give Something a Shortcut…", false).on_press(move |_: &mut App, tx: &mut Tx| {
        let mut menus: Vec<(&str, PopupMenu)> = Vec::new();
        for (m, id, n) in &without {
            let m = if m.is_empty() { "Letters" } else { m };
            let i = menus.iter().position(|(x, _)| *x == m).unwrap_or_else(|| { menus.push((m, PopupMenu::new())); menus.len() - 1 });
            let had = std::mem::take(&mut menus[i].1);
            menus[i].1 = had.item(PopupItem::new(*id, n.clone()));
        }
        let taken = taken.clone();
        tx.popup_menu(menus.into_iter().fold(PopupMenu::new(), |m, (name, inside)| m.submenu(name, inside)), "menu-key-add", move |_: &mut App, picked, tx| if let Some(id) = picked.map(String::from) {
            tx.popup_menu(shortcuts(&taken), "menu-key-add", move |s: &mut App, picked, tx| if let Some(k) = picked { s.set_menu_key(&id, k, tx) });
        });
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_swap_and_none_is_lost() {
        let all: BTreeMap<String, String> = [("e".to_string(), "x".to_string()), ("x".into(), "e".into()), ("m".into(), "9".into())].into();
        assert_eq!((meant(&all, "x"), meant(&all, "e"), meant(&all, "9"), meant(&all, "m"), meant(&all, "r")), (Some("e"), Some("x"), Some("m"), None, Some("r")));
        assert_eq!((now_in(&all, "E").as_str(), now_in(&all, "R").as_str(), now_in(&all, "⌫").as_str()), ("X", "R", "⌫"));
        assert_eq!((drawn("cmd+shift+n").as_str(), drawn("cmd+ctrl+l").as_str(), drawn("cmd+enter").as_str()), ("⇧⌘N", "⌃⌘L", "⌘Return"));
        let mut seen = std::collections::HashSet::new();
        assert!(LETTERS.iter().all(|(l, _)| seen.insert(l)));
    }
}
