//! Made one's own: what's in the sidebar, the tabs, the buttons and every menu, in what order, and what's left out. Each
//! place has a name, and what's kept for it is only how it differs from how Letters comes.

use std::collections::{BTreeMap, HashMap};

use rune::{Align, Drag, El, FileDialogOptions, Phase, TextEdit, PopupAnchor, PopupEntry, PopupItem, PopupMenu, PointerPress, Tx, col, el, icon, row, text, text_input};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::pages::{button, soft};
use crate::theme::{Theme, font, icons};

/// How one place is arranged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub order: Vec<String>,
    pub off: Vec<String>,
    /// Brought up from a menu inside this one, each with its name.
    pub up: Vec<(String, String)>,
}

pub struct Place {
    pub word: &'static str,
    pub name: &'static str,
    /// What kind of place it is, which is what it's listed under.
    pub part: &'static str,
    /// Everything that can be there, in the order it comes in. A word that begins with "-" is a line.
    all: &'static [(&'static str, &'static str)],
    /// What's there only once someone asks.
    extra: &'static [&'static str],
    /// What has to stay.
    stays: &'static [&'static str],
}

impl Place {
    /// Everything that can be there.
    pub fn ids(&self) -> impl Iterator<Item = &'static str> + use<> {
        self.all.iter().map(|(i, _)| *i)
    }

    pub fn has_to_stay(&self, id: &str) -> bool {
        self.stays.contains(&id)
    }
}

const LINE: &str = "Line";

pub const PLACES: [Place; 18] = [
    Place { word: "parts", name: "Sections", part: "Sidebar", extra: &[], stays: &["mail"],
        all: &[("mail", "Your Mail"), ("folders", "Folders"), ("searches", "Searches"), ("people", "People"), ("lists", "Checklists"), ("tools", "Tools")] },
    Place { word: "side", name: "Your Mail", part: "Sidebar", extra: &[], stays: &["inbox"],
        all: &[("today", "Today"), ("inbox", "Inboxes"), ("gate", "Who Gets In"), ("-1", LINE), ("pins", "Pins"), ("show-later", "Reply Later"), ("show-aside", "Set Aside"), ("snoozed", "Snoozed"), ("agenda", "Calendar"), ("drafts", "Drafts"), ("sent", "Sent"), ("trash", "Trash")] },
    Place { word: "side-folders", name: "Folders", part: "Sidebar", extra: &[], stays: &[],
        all: &[("folders", "All Folders"), ("kept", "Archive"), ("digest", "Digest"), ("junk", "Junk"), ("blocked", "Blocked"), ("suspects", "Maybe Junk"), ("own", "Your Categories")] },
    Place { word: "side-tools", name: "Tools", part: "Sidebar", extra: &[], stays: &[],
        all: &[("feeds", "Feeds"), ("files", "Files and Links"), ("money", "Money and Home"), ("privacy", "Privacy"), ("dev", "Developer"), ("trips", "Trips"), ("projects", "Projects"), ("folk", "People"), ("room", "Make Room"), ("ai", "AI Activity")] },
    Place { word: "mailboxes", name: "Mailboxes", part: "Sidebar", extra: &[], stays: &[], all: &[] },
    Place { word: "tabs", name: "Tabs", part: "Buttons", extra: &[], stays: &["tab-all"],
        all: &[("tab-people", "People"), ("tab-invites", "Invites"), ("tab-rest", "Other"), ("tab-all", "All")] },
    Place { word: "hover", name: "On a Message You Point At", part: "Buttons", extra: &["pin", "later", "aside", "reply"], stays: &[],
        all: &[("archive", "Archive"), ("delete", "Delete"), ("block-gone", "Delete and Block"), ("snooze", "Snooze"), ("mark", "Read or Unread"), ("leave", "Unsubscribe"), ("pin", "Pin"), ("later", "Reply Later"), ("aside", "Set Aside"), ("reply", "Reply"), ("more", "More")] },
    Place { word: "bar", name: "Over an Open Message", part: "Buttons", extra: &["pin", "later", "aside", "clean", "note"], stays: &[],
        all: &[("reply", "Reply"), ("reply-all", "Reply All"), ("forward", "Forward"), ("archive", "Archive"), ("delete", "Delete"), ("block-gone", "Delete and Block"), ("snooze", "Snooze"), ("unread", "Mark as Unread"), ("web", "Open on the Web"), ("pin", "Pin"), ("later", "Reply Later"), ("aside", "Set Aside"), ("clean", "Reader View"), ("note", "Note to Yourself")] },
    Place { word: "menu-message", name: "A Message", part: "Right-Click Menus", extra: &[], stays: &[],
        all: &[("reply", "Reply"), ("reply-all", "Reply All"), ("forward", "Forward"), ("-1", LINE), ("archive", "Archive"), ("delete", "Delete"), ("read", "Mark as Read or Unread"), (">snooze", "Snooze"), ("pin", "Pin"), ("later", "Reply Later"), ("aside", "Set Aside"), ("-2", LINE),
            ("let-in", "Let In"), ("gone-all", "Delete and Block Sender"), ("spam", "Junk or Not Junk"), (">folder in junk", "Folder in Junk"), ("leave", "Unsubscribe"), (">block", "Block"), ("-3", LINE),
            (">read", "Read"), (">organize", "Organize"), (">from", "From the Sender"), (">copy and find", "Copy and Find"), (">scripts", "Scripts"), ("save-files", "Save Attachments")] },
    Place { word: "menu-several", name: "Several Messages", part: "Right-Click Menus", extra: &[], stays: &[],
        all: &[("archive", "Archive"), ("delete", "Delete"), ("-1", LINE), ("beside", "Open Side by Side"), ("later", "Reply Later"), ("aside", "Set Aside"), ("together", "Read Together"), ("compare", "Compare"), ("merge", "Make One Conversation"), ("-2", LINE),
            ("read", "Mark as Read or Unread"), (">snooze", "Snooze"), ("-3", LINE), ("leave", "Unsubscribe From These"), ("spam", "Mark as Junk"), ("block-all", "Block Everyone"), (">add to checklist", "Add to Checklist"), (">add to project", "Add to Project")] },
    Place { word: "menu-account", name: "A Mailbox", part: "Right-Click Menus", extra: &[], stays: &["remove"],
        all: &[("today", "Today and Brief"), ("brief", "Brief Me"), ("-1", LINE), ("pass", "Clear the Inbox"), ("read", "Mark All as Read"), ("junk", "Show Junk"), ("check", "Check for Mail"), ("write", "New Message From Here"), ("-2", LINE),
            ("copy", "Copy Address"), ("web", "Open on the Web"), ("away", "Away Message"), (">color", "Color"), ("settings", "Account Settings"), ("hide", "Hide Until Touch ID"), ("-3", LINE), ("again", "Sign In Again"), ("-4", LINE), ("remove", "Remove Account"), (">number beside them", "Number Beside Them")] },
    Place { word: "menu-event", name: "An Event", part: "Right-Click Menus", extra: &[], stays: &[],
        all: &[("join", "Join"), ("copy-join", "Copy Link to Join"), ("-1", LINE), ("open", "Open"), ("edit", "Edit"), ("-2", LINE), ("copy", "Copy"), (">duplicate", "Duplicate"), ("-3", LINE), (">move", "Move"), (">make it", "Make It Longer or Shorter"), (">remind me", "Remind Me"), (">calendar", "Calendar"), ("-4", LINE),
            ("write", "Write to Everyone on It"), (">chat with them", "Chat With Them"), ("mail", "Email the Details"), ("find", "Find Mail About This"), ("map", "Open in Maps"), ("app", "Open in Calendar"), ("-5", LINE), ("only", "Show Only This Calendar"), ("hide", "Hide This Calendar"), ("-6", LINE), (">delete", "Delete")] },
    Place { word: "menu-sender", name: "A Sender", part: "Right-Click Menus", extra: &[], stays: &[],
        all: &[("person", "Everything With Them"), ("-1", LINE), ("all", "Archive All"), ("all-gone", "Delete All"), ("-2", LINE), ("rule", "Always Archive"), ("rule-form", "Make a Rule"), ("list-form", "Make a Checklist"), (">show in", "Show In"), ("-3", LINE), ("digest", "Daily Digest"), ("watch", "Notify Me")] },
    // What's in these comes from the menus themselves.
    Place { word: "mac-File", name: "File", part: "Menu Bar at the Top", extra: &[], stays: &[], all: &[] },
    Place { word: "mac-Edit", name: "Edit", part: "Menu Bar at the Top", extra: &[], stays: &[], all: &[] },
    Place { word: "mac-View", name: "View", part: "Menu Bar at the Top", extra: &[], stays: &[], all: &[] },
    Place { word: "mac-Go", name: "Go", part: "Menu Bar at the Top", extra: &[], stays: &[], all: &[] },
    Place { word: "mac-Message", name: "Message", part: "Menu Bar at the Top", extra: &[], stays: &[], all: &[] },
];

pub fn place(word: &str) -> Option<&'static Place> {
    PLACES.iter().find(|p| p.word == word)
}

pub fn is_line(id: &str) -> bool {
    id.starts_with('-')
}

/// A heading someone put in the sidebar, which goes by its words.
pub fn heading_of(id: &str) -> Option<&str> {
    id.strip_prefix('=')
}

/// The parts of the sidebar a heading can go in.
fn can_head(word: &str) -> bool {
    matches!(word, "side" | "side-folders" | "side-tools")
}

/// Where the number beside a row can count something else.
const COUNTED: [&str; 10] = ["blocked", "inbox", "pins", "show-later", "show-aside", "snoozed", "digest", "junk", "suspects", "feeds"];

/// The choices for what a number counts.
pub fn count_menu(app: &App, id: &str) -> PopupMenu {
    let now = app.prefs.count_as.get(id).map_or("", String::as_str);
    [("", "Everything There"), ("unread", "Only What’s Unread"), ("none", "No Number")].iter().filter(|(k, _)| !(id == "feeds" && *k == "unread")).fold(PopupMenu::new(), |m, (k, n)| m.item(PopupItem::new(format!("count {k}"), *n).checked(now == *k)))
}

/// How Letters is arranged, to take to another Mac or give to someone. There's no address or message in it.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Layout {
    letters_layout: u32,
    places: BTreeMap<String, Way>,
    tabs_and_buttons: Vec<crate::kinds::Made>,
    category_looks: BTreeMap<String, (String, String)>,
    numbers: BTreeMap<String, String>,
    keys: BTreeMap<String, String>,
    menu_keys: BTreeMap<String, String>,
    when_pointed_at: String,
    list_width: String,
}

/// The most a layout file could ever be.
const MOST: u64 = 300_000;

/// What a place could hold, in the order it comes in.
pub fn catalog(app: &App, word: &str) -> Vec<(String, String)> {
    if word == "mailboxes" {
        return app.accounts.iter().map(|a| (a.email.clone(), a.email.clone())).collect();
    }
    if let Some(menu) = word.strip_prefix("mac-") {
        return crate::mac_items(menu);
    }
    place(word).map(|p| p.all.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()).unwrap_or_default()
}

/// The word something in a menu goes by, whichever way round it is now.
fn known(e: &PopupEntry) -> Option<String> {
    Some(match e {
        PopupEntry::Item(i) => match i.id() {
            "unread" => "read",
            "not-spam" => "spam",
            "to-inbox" => "archive",
            "stop-hiding" => "hide",
            "unblock" => ">block",
            "wake" => ">snooze",
            other => other,
        }.to_string(),
        PopupEntry::Submenu { title, .. } => if title.starts_with("From ") { ">from".into() } else { format!(">{}", title.to_lowercase()) },
        _ => return None,
    })
}

/// A menu without some of what's in the menus inside it, which are shown higher up.
fn without(menu: &PopupMenu, ids: &[&str]) -> PopupMenu {
    let mut out = menu.clone();
    out.entries.retain(|e| !matches!(e, PopupEntry::Item(i) if ids.contains(&i.id())));
    for e in &mut out.entries {
        if let PopupEntry::Submenu { menu, .. } = e {
            *menu = without(menu, ids);
        }
    }
    out
}

/// Takes out lines with nothing above or below them, and all but one of several together.
fn tidy(entries: &mut Vec<PopupEntry>) {
    let mut line = true;
    entries.retain(|e| {
        let is = matches!(e, PopupEntry::Separator);
        let keep = !(is && line);
        line = is;
        keep
    });
    if matches!(entries.last(), Some(PopupEntry::Separator)) {
        entries.pop();
    }
}

/// What's at the top of a menu.
#[cfg(test)]
pub fn tops(menu: &PopupMenu) -> Vec<String> {
    menu.entries().iter().filter_map(known).collect()
}

impl Way {
    fn has_off(&self, id: &str) -> bool {
        self.off.iter().any(|o| o == id)
    }

    /// A menu arranged this way. What it doesn't know of stays at the end, or at the start if it was there.
    pub fn arrange(&self, menu: PopupMenu) -> PopupMenu {
        let up: Vec<(PopupItem, &str)> = self.up.iter().filter_map(|(id, _)| Some((menu.find(id)?.clone(), id.as_str()))).collect();
        let ids: Vec<&str> = up.iter().map(|(_, id)| *id).collect();
        let mut menu = if ids.is_empty() { menu } else { without(&menu, &ids) };
        let (mut first, mut by, mut rest): (Vec<PopupEntry>, HashMap<String, Vec<PopupEntry>>, Vec<PopupEntry>) = Default::default();
        for e in std::mem::take(&mut menu.entries) {
            match known(&e) {
                None if by.is_empty() => first.push(e),
                None => {}
                Some(k) if self.order.contains(&k) => by.entry(k).or_default().push(e),
                Some(_) if by.is_empty() => first.push(e),
                Some(_) => rest.push(e),
            }
        }
        for (item, id) in up {
            by.entry(id.to_string()).or_default().push(PopupEntry::Item(item));
        }
        let mut out = first;
        for id in self.order.iter().filter(|id| !self.has_off(id)) {
            if is_line(id) { out.push(PopupEntry::Separator) } else { out.extend(by.remove(id).unwrap_or_default()) }
        }
        out.extend(rest);
        tidy(&mut out);
        menu.entries = out;
        menu
    }
}

impl App {
    /// How a place is arranged, with what's been added to Letters since at the end.
    pub fn way_of(&self, word: &str) -> Way {
        let all = catalog(self, word);
        let extra = place(word).map_or(&[][..], |p| p.extra);
        let mut w = self.kept_way(word).cloned().unwrap_or_default();
        let new: Vec<String> = all.iter().map(|(id, _)| id.clone()).filter(|id| !w.order.contains(id)).collect();
        w.off.extend(new.iter().filter(|id| extra.contains(&id.as_str()) && !w.off.contains(id)).cloned().collect::<Vec<_>>());
        // In the place it comes in, after whatever it usually follows.
        for id in new {
            let before = all.iter().take_while(|(x, _)| *x != id).filter_map(|(x, _)| w.order.iter().position(|o| o == x)).max();
            let at = before.map_or(0, |i| i + 1).min(w.order.len());
            w.order.insert(if before.is_none() && !w.order.is_empty() && all[0].0 != id { w.order.len() } else { at }, id);
        }
        let up = &w.up;
        w.order.retain(|id| all.iter().any(|(x, _)| x == id) || up.iter().any(|(x, _)| x == id) || (can_head(word) && heading_of(id).is_some()));
        w.off.retain(|id| !place(word).is_some_and(|p| p.stays.contains(&id.as_str())));
        w
    }

    /// What's shown in a place, in order.
    pub fn in_order(&self, word: &str) -> Vec<String> {
        let w = self.way_of(word);
        w.order.iter().filter(|id| !w.has_off(id)).cloned().collect()
    }

    /// Puts what a place has in its order, and leaves out what someone has.
    pub fn arranged<T>(&self, word: &str, mut have: Vec<(&str, T)>) -> Vec<T> {
        if self.kept_way(word).is_none() && place(word).is_none_or(|p| p.extra.is_empty()) {
            return have.into_iter().map(|(_, x)| x).collect();
        }
        let w = self.way_of(word);
        have.retain(|(id, _)| !w.has_off(id));
        have.sort_by_key(|(id, _)| w.order.iter().position(|o| o == id).unwrap_or(usize::MAX));
        have.into_iter().map(|(_, x)| x).collect()
    }

    /// Opens a menu as it's been arranged, with a way to arrange it at the end.
    pub fn popup(&mut self, word: &'static str, menu: PopupMenu, at: impl Into<PopupAnchor>, tx: &mut Tx, then: impl FnOnce(&mut Self, Option<&str>, &mut Tx) + 'static) {
        let menu = if self.kept_way(word).is_some() { self.way_of(word).arrange(menu) } else { menu };
        let menu = menu.separator().item(PopupItem::new("mine", "Change This Menu…"));
        tx.popup_menu(menu, at, move |s: &mut Self, picked, tx| if picked == Some("mine") { s.make_mine(word, tx) } else { then(s, picked, tx) });
    }

    /// Opens Settings where a place is arranged.
    pub fn make_mine(&mut self, word: &'static str, tx: &mut Tx) {
        self.mine_at = word;
        self.arranging = true;
        self.setting_find.clear();
        self.open_settings_at(crate::settings::Pane::Mine, tx);
    }

    fn set_way(&mut self, word: &str, w: Way, tx: &mut Tx) {
        let word = self.way_key(word);
        self.prefer(move |p| { p.mine.insert(word, w); }, tx);
        self.menus = u64::MAX;
    }

    /// What a place's arrangement is kept under: with one for each profile, the one that's picked comes first.
    fn way_key(&self, word: &str) -> String {
        match self.profile().filter(|_| self.prefs.mine_each) {
            Some(p) => format!("{}/{word}", p.name),
            None => word.to_string(),
        }
    }

    /// The arrangement in use for a place. A profile without its own has the one for everything.
    pub fn kept_way(&self, word: &str) -> Option<&Way> {
        self.prefs.mine.get(&self.way_key(word)).or_else(|| self.prefs.mine.get(word))
    }

    /// The number to put beside a row in the sidebar.
    pub fn side_count(&self, id: &str, n: usize, unread: impl FnOnce() -> usize) -> usize {
        match self.prefs.count_as.get(id).map(String::as_str) {
            _ if !self.prefs.side_counts => 0,
            Some("none") => 0,
            Some("unread") if n > 0 => unread(),
            _ => n,
        }
    }

    pub fn count_by(&mut self, id: &str, how: &str, tx: &mut Tx) {
        let (id, how) = (id.to_string(), how.to_string());
        self.prefer(|p| {
            p.side_counts = true;
            if how.is_empty() { p.count_as.remove(&id); } else { p.count_as.insert(id, how); }
        }, tx);
    }

    /// Starts a heading of someone's own.
    fn new_heading(&mut self, tx: &mut Tx) {
        self.mine_name = Some(TextEdit::new(""));
        tx.focus("mine-name", false);
    }

    pub fn add_heading(&mut self, word: &str, tx: &mut Tx) {
        let Some(e) = self.mine_name.take() else { return };
        tx.blur();
        let name: String = e.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(24).collect();
        let id = format!("={name}");
        let mut w = self.way_of(word);
        if name.is_empty() || w.order.contains(&id) {
            return;
        }
        // Over what's last, where there's something under it to see.
        let at = w.order.len().saturating_sub(1);
        w.order.insert(at, id);
        self.set_way(word, w, tx);
    }

    fn layout_file(&self) -> Layout {
        let mine = |s: &str| self.accounts.iter().any(|a| s.to_lowercase().contains(&a.email.to_lowercase()));
        let p = &self.prefs;
        Layout {
            letters_layout: 1,
            places: p.mine.iter().filter(|(k, _)| !k.ends_with("mailboxes") && !k.contains('/')).map(|(k, w)| (k.clone(), w.clone())).collect(),
            tabs_and_buttons: p.made.iter().filter(|m| !mine(&m.asks) && !m.asks.contains('@')).cloned().collect(),
            category_looks: p.kind_looks.clone(),
            numbers: p.count_as.clone(),
            keys: p.keys.clone(),
            menu_keys: p.menu_keys.clone(),
            when_pointed_at: p.hover.clone(),
            list_width: p.wide.clone(),
        }
    }

    /// Takes on a layout from a file, and can be undone.
    pub fn take_layout(&mut self, said: &str, tx: &mut Tx) {
        let Some(l) = serde_json::from_str::<Layout>(said).ok().filter(|l| l.letters_layout > 0) else {
            return self.say("That isn’t a layout from Letters");
        };
        let was = self.prefs.clone();
        self.tab = crate::tabs::Tab::All;
        self.prefer(|p| {
            // Mailboxes stay as they are here, and so does what each profile has.
            p.mine.retain(|k, _| k.ends_with("mailboxes") || k.contains('/'));
            p.mine.extend(l.places.into_iter().filter(|(k, _)| place(k).is_some() && k != "mailboxes"));
            p.made = l.tabs_and_buttons.into_iter().take(20).collect();
            let mut tabs = 0;
            p.made.retain(|m| { tabs += usize::from(m.tab); !m.name.trim().is_empty() && (!m.tab || tabs <= crate::kinds::TABS) });
            p.kind_looks = l.category_looks;
            p.count_as = l.numbers;
            p.keys = crate::keys::sound(l.keys);
            p.menu_keys = l.menu_keys.into_iter().filter(|(_, k)| k.parse::<rune::Shortcut>().is_ok()).collect();
            if ["", "icons", "words", "off"].contains(&l.when_pointed_at.as_str()) { p.hover = l.when_pointed_at }
            if ["", "narrow", "wide"].contains(&l.list_width.as_str()) { p.wide = l.list_width }
        }, tx);
        self.menus = u64::MAX;
        self.list();
        self.did("Changed the layout", move |s, tx| { s.tab = crate::tabs::Tab::All; s.prefer(|p| *p = was, tx); s.menus = u64::MAX; s.list(); });
        self.done("That’s the new layout. ⌘Z puts yours back");
    }

    #[cfg(test)]
    pub fn layout_said(&self) -> String {
        serde_json::to_string_pretty(&self.layout_file()).unwrap()
    }

    fn open_layout(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Choose a layout".into(), ..FileDialogOptions::default() }.filter("Letters Layout", &["json"]);
        tx.open_file(options, |s: &mut Self, picked, tx| if let Ok(Some(f)) = picked {
            let small = std::fs::metadata(&f).is_ok_and(|m| m.is_file() && m.len() < MOST);
            match small.then(|| std::fs::read_to_string(&f).ok()).flatten() {
                Some(said) => s.take_layout(&said, tx),
                None => s.say("That isn’t a layout from Letters"),
            }
        });
    }

    fn save_layout(&mut self, tx: &mut Tx) {
        let said = serde_json::to_string_pretty(&self.layout_file()).unwrap_or_default();
        let options = FileDialogOptions { title: "Save this layout".into(), file_name: Some("Letters Layout.json".into()), ..FileDialogOptions::default() }.filter("Letters Layout", &["json"]);
        tx.save_file(options, move |s: &mut Self, picked, _| if let Ok(Some(f)) = picked {
            s.say(&match std::fs::write(&f, said + "\n") {
                Ok(()) => format!("Saved {}", f.file_name().unwrap_or_default().to_string_lossy()),
                Err(_) => "It couldn’t be saved there".into(),
            });
        });
    }

    pub fn show_mine(&mut self, word: &str, id: &str, on: bool, tx: &mut Tx) {
        let mut w = self.way_of(word);
        w.off.retain(|o| o != id);
        if heading_of(id).is_some() {
            // One's own heading is there or it isn't.
            w.order.retain(|o| o != id);
            return self.set_way(word, w, tx);
        }
        if let Some(i) = w.up.iter().position(|(u, _)| u == id).filter(|_| !on) {
            // What was brought up goes back where it came from.
            w.up.remove(i);
            w.order.retain(|o| o != id);
        } else if !on {
            w.off.push(id.into());
        }
        self.set_way(word, w, tx);
        // The tab that's open may be the one that's gone.
        if word == "tabs" && !self.in_order("tabs").iter().any(|t| t == self.tab.word()) {
            self.tab = crate::tabs::Tab::All;
            self.list();
        }
    }

    /// Moves something by so many places.
    pub fn move_mine(&mut self, word: &str, id: &str, by: i64, tx: &mut Tx) {
        let mut w = self.way_of(word);
        let Some(from) = w.order.iter().position(|o| o == id) else { return };
        let to = (from as i64 + by).clamp(0, w.order.len() as i64 - 1) as usize;
        if to != from {
            let x = w.order.remove(from);
            w.order.insert(to, x);
            self.set_way(word, w, tx);
        }
    }

    /// Past whatever is showing above or below it, which may not be what's next to it in the whole list.
    pub fn nudge_mine(&mut self, word: &str, id: &str, up: bool, tx: &mut Tx) {
        let w = self.way_of(word);
        let Some(from) = w.order.iter().position(|o| o == id) else { return };
        let next = if up { (0..from).rev().find(|i| !w.has_off(&w.order[*i])) } else { (from + 1..w.order.len()).find(|i| !w.has_off(&w.order[*i])) };
        if let Some(to) = next {
            self.move_mine(word, id, to as i64 - from as i64, tx);
        }
    }

    fn bring_up(&mut self, word: &str, id: &str, name: &str, tx: &mut Tx) {
        let mut w = self.way_of(word);
        if w.up.iter().all(|(u, _)| u != id) && !w.order.iter().any(|o| o == id) {
            w.up.push((id.into(), name.into()));
            w.order.insert(0, id.into());
            self.set_way(word, w, tx);
        }
    }

    pub fn usual_again(&mut self, word: &str, tx: &mut Tx) {
        let word = self.way_key(word);
        self.prefer(move |p| { p.mine.remove(&word); }, tx);
        self.menus = u64::MAX;
    }

    /// The menu a place is for, as it would open on what's here, to see what's inside it.
    fn sample(&self, word: &str) -> Option<PopupMenu> {
        let m = self.mail.first()?;
        Some(match word {
            "menu-message" => crate::ui::thread_menu(self, m.thread, &m.account, &m.address, &m.name, PopupMenu::new()),
            _ => return None,
        })
    }

    /// Each menu that can be arranged, as it opens on something here.
    #[cfg(test)]
    pub fn sample_menus(&self) -> Vec<(&'static str, PopupMenu)> {
        let mut out = vec![("menu-account", crate::ui::account_menu(self, &self.accounts[0].email)), ("menu-account", crate::ui::whole_menu(self)), ("menu-several", crate::ui::several_menu(self, &self.rows.iter().take(2).map(|r| r.thread).collect::<Vec<_>>()))];
        out.extend(self.mail.iter().map(|m| ("menu-message", crate::ui::thread_menu(self, m.thread, &m.account, &m.address, &m.name, PopupMenu::new()))));
        out
    }

    /// Right-clicking a row in the sidebar.
    pub fn side_menu(&mut self, word: &'static str, id: &'static str, at: PointerPress, tx: &mut Tx) {
        let stays = place(word).is_some_and(|p| p.stays.contains(&id));
        let mut menu = PopupMenu::new();
        if !stays {
            menu = menu.item(PopupItem::new("hide", "Hide From the Sidebar"));
        }
        if COUNTED.contains(&id) {
            menu = menu.submenu("Number Beside It", count_menu(self, id));
        }
        let menu = menu.item(PopupItem::new("up", "Move Up")).item(PopupItem::new("down", "Move Down")).separator().item(PopupItem::new("wiggle", "Arrange It Here")).item(PopupItem::new("mine", "Arrange in Settings…"));
        tx.popup_menu(menu, at, move |s: &mut Self, picked, tx| match picked {
            Some("hide") => {
                s.show_mine(word, id, false, tx);
                s.say("Hidden. Settings, Menus and Sidebar brings it back");
            }
            Some(c) if c.starts_with("count ") => s.count_by(id, &c[6..], tx),
            Some(way @ ("up" | "down")) => s.nudge_mine(word, id, way == "up", tx),
            Some("wiggle") => s.start_wiggle(tx),
            Some(_) => s.make_mine(word, tx),
            None => {}
        });
    }
}

/// How tall a line is where things are put in order.
const TALL: f32 = 40.0;

/// Something being dragged to another place in the order: the place, what it is, where it was and how far it's gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    word: &'static str,
    id: String,
    from: usize,
    gone: f32,
}

impl Held {
    fn to(&self, n: usize) -> usize {
        (self.from as f32 + (self.gone / TALL).round()).clamp(0.0, n.saturating_sub(1) as f32) as usize
    }
}

pub fn page(app: &App, t: &Theme, hair: f32, wide: f32) -> El {
    let word = app.mine_at;
    let place = place(word).unwrap_or(&PLACES[0]);
    let mut list = col().w(210.0).gap(1.0).role("tablist").label("What to arrange");
    let mut part = "";
    for p in &PLACES {
        if p.part != part {
            part = p.part;
            list = list.child(text(part).font(font(11.5, 650.0)).color(t.soft).pl(9.0).mt(if p.word == "parts" { 0.0 } else { 10.0 }).mb(3.0));
        }
        let (on, w) = (p.word == word, p.word);
        let r = row().key(format!("mine-{w}")).role("tab").checked(on).label(format!("{}, {}", p.part, p.name)).focusable(true).w_full().h(28.0).px(9.0).gap(6.0).items_center().radius(7.0)
            .child(text(p.name).font(font(12.5, if on { 650.0 } else { 450.0 })).color(if on { t.accent } else { t.text }).truncate().grow(1.0).min_w(0.0))
            // What's been changed is marked.
            .children(app.kept_way(w).is_some().then(|| el().size(6.0, 6.0).radius(3.0).fill(t.accent)))
            .on_press(move |s: &mut App| s.mine_at = w);
        list = list.child(if on { r.fill(t.accent.alpha(if t.dark { 0.18 } else { 0.11 })) } else { r.hover(t.hover) });
    }
    let w = app.way_of(word);
    let names: HashMap<String, String> = catalog(app, word).into_iter().chain(w.up.iter().cloned()).collect();
    let n = w.order.len();
    let held = app.mine_held.as_ref().filter(|h| h.word == word);
    let mut order = w.order.clone();
    if let Some(h) = held && h.from < n {
        let x = order.remove(h.from);
        order.insert(h.to(n), x);
    }
    let rows = order.into_iter().enumerate().map(|(i, id)| {
        let name = names.get(&id).cloned().unwrap_or_else(|| heading_of(&id).unwrap_or(&id).to_string());
        let on = !w.has_off(&id);
        let mine = held.filter(|h| h.id == id);
        let up = w.up.iter().any(|(u, _)| *u == id);
        let stays = place.stays.contains(&id.as_str()) || word == "mailboxes";
        let (a, b, c, d) = (id.clone(), id.clone(), id.clone(), id.clone());
        let step = |key: &str, label: &str, back: bool| el().key(format!("{key}-{id}")).role("button").label(format!("{label} {name}")).help(label.to_string()).focusable(true).size(26.0, 26.0).center().radius(7.0).hover(t.hover)
            .child(icon(&icons::DOWN, 12.0).color(t.soft).rotate(if back { std::f32::consts::PI } else { 0.0 }));
        let grip = el().key(format!("grip-{id}")).label(format!("Drag {name}")).a11y_hidden().size(26.0, TALL).center().cursor(rune::Cursor::Grab)
            .child(col().gap(3.0).children((0..3).map(|_| el().size(13.0, 1.5).radius(1.0).fill(t.faint))))
            .on_drag(move |s: &mut App, g: &mut Drag, tx: &mut Tx| match g.phase {
                Phase::Down => s.mine_held = s.way_of(word).order.iter().position(|o| *o == d).map(|from| Held { word, id: d.clone(), from, gone: 0.0 }),
                Phase::Move => if let Some(h) = &mut s.mine_held { h.gone = g.dy },
                Phase::Up => if let Some(h) = s.mine_held.take() {
                    let by = h.to(s.way_of(word).order.len()) as i64 - h.from as i64;
                    s.move_mine(word, &h.id, by, tx);
                },
            });
        let line = is_line(&id);
        let label = if line { row().grow(1.0).min_w(0.0).gap(9.0).items_center().child(text("Line").font(font(12.0, 450.0)).color(t.soft)).child(el().grow(1.0).h(1.0).fill(t.edge)) } else {
            row().grow(1.0).min_w(0.0).gap(8.0).items_center()
                .child(text(name.clone()).font(font(13.0, 550.0)).color(if on { t.text } else { t.soft }).truncate())
                .children(heading_of(&id).is_some().then(|| text("your heading").font(font(11.5, 450.0)).color(t.soft)))
                .children(up.then(|| text("brought up").font(font(11.5, 450.0)).color(t.soft)))
        };
        let r = row().key(format!("mine-row-{id}")).w_full().h(TALL).pl(4.0).pr(12.0).gap(4.0).items_center()
            .child(grip).child(label)
            .child(step("raise", "Move Up", true).on_press(move |s: &mut App, tx: &mut Tx| s.nudge_mine(word, &a, true, tx)))
            .child(step("lower", "Move Down", false).on_press(move |s: &mut App, tx: &mut Tx| s.nudge_mine(word, &b, false, tx)))
            .child(if stays { el().size(42.0, 22.0) } else { crate::settings::switch(t, &format!("shows-{id}"), &format!("Show {name}"), on).on_press(move |s: &mut App, tx: &mut Tx| s.show_mine(word, &c, !on, tx)) });
        let r = match mine {
            Some(h) => r.radius(9.0).fill(t.bg).shadow(3.0, 12.0, t.shadow.alpha(0.25)).offset(0.0, h.gone - (i as f32 - h.from as f32) * TALL),
            None => r,
        };
        col().w_full().children((i > 0).then(|| el().w_full().h(hair).fill(t.edge))).child(r)
    }).collect::<Vec<_>>();
    let changed = app.prefs.mine.contains_key(&app.way_key(word));
    let about = match place.part {
        "Sidebar" if word == "mailboxes" => "Put your mailboxes in the order you like. To leave one out, right-click it and choose Hide Until Touch ID.",
        "Sidebar" => "Drag to move, and switch off what you don’t use. You can right-click a row in the sidebar too.",
        "Menu Bar at the Top" => "For the menus at the top of the screen. The keys still work for what’s switched off here unless it’s only in a menu.",
        "Right-Click Menus" => "Drag to move, and switch off what you don’t use. Each menu has Change This Menu at the bottom.",
        _ => "Drag to move, and switch off what you don’t use.",
    };
    let inside = app.sample(word);
    let right = col().grow(1.0).min_w(0.0).gap(10.0)
        .child(text(place.name).role("heading").font(font(16.0, 700.0)).color(t.text))
        .child(soft(t, about))
        .child({
            let list = col().w_full().radius(12.0).fill(t.field.alpha(if t.dark { 0.06 } else { 0.045 })).children(rows);
            let see = crate::shape::preview(app, t, word);
            // Beside it, and it changes as this does.
            if wide < 700.0 { col().w_full().gap(12.0).child(see).child(list) } else { row().w_full().gap(16.0).items_start().child(col().grow(1.0).min_w(0.0).child(list)).child(col().w(210.0).child(see)) }
        })
        .child(row().gap(8.0).flex_wrap()
            .children(inside.map(|menu| button(t, "mine-up", "Bring One Up…", false).help("Puts something from a menu inside this one where you see it first").on_press(move |_: &mut App, tx: &mut Tx| {
                // Only menus inside this one, each as it is.
                let mut m = PopupMenu::new();
                m.entries = menu.entries().iter().filter(|e| matches!(e, PopupEntry::Submenu { .. })).cloned().collect();
                let whole = m.clone();
                tx.popup_menu(m, "mine-up", move |s: &mut App, picked, tx| if let Some(i) = picked.and_then(|p| whole.find(p)) { s.bring_up(word, i.id(), i.title(), tx) });
            })))
            .children(app.mine_name.as_ref().filter(|_| can_head(word)).map(|e| row().gap(8.0).items_center()
                .child(row().w(200.0).h(32.0).px(10.0).items_center().radius(8.0).fill(t.field)
                    .child(text_input(e, font(13.0, 500.0)).key("mine-name").label("What the heading says").placeholder("What the heading says", t.faint).on_edit(|s: &mut App| s.mine_name.as_mut().expect("a heading is being named"))
                        .single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).align_y(Align::Center).no_focus_ring().w_full().h_full().on_submit(move |s: &mut App, tx: &mut Tx| s.add_heading(word, tx))))
                .child(button(t, "mine-head-add", "Add", true).on_press(move |s: &mut App, tx: &mut Tx| s.add_heading(word, tx)))))
            .children((can_head(word) && app.mine_name.is_none()).then(|| button(t, "mine-head", "Add a Heading…", false).on_press(|s: &mut App, tx: &mut Tx| s.new_heading(tx))))
            .children(changed.then(|| button(t, "mine-usual", "Back to the Usual", false).on_press(move |s: &mut App, tx: &mut Tx| s.usual_again(word, tx)))));
    let whose = app.profile().filter(|_| app.prefs.mine_each).map(|p| format!("This is for {}. The rest stays as it is.", p.name));
    let top = row().w_full().gap(8.0).flex_wrap().items_center()
        .child(button(t, "layout-save", "Save This Layout…", false).help("The order, your tabs, colors and keys, without any address or mail").on_press(|s: &mut App, tx: &mut Tx| s.save_layout(tx)))
        .child(button(t, "layout-open", "Bring One In…", false).on_press(|s: &mut App, tx: &mut Tx| s.open_layout(tx)))
        .children((!app.profiles.all.is_empty()).then(|| row().gap(9.0).pl(6.0).items_center().child(text("One for each profile").font(font(13.0, 500.0)).color(t.text))
            .child(crate::settings::switch(t, "mine-each", "One for each profile", app.prefs.mine_each).on_press(|s: &mut App, tx: &mut Tx| { s.prefer(|p| p.mine_each = !p.mine_each, tx); s.menus = u64::MAX; }))))
        .children(whose.map(|w| soft(t, &w)));
    let list = list.key("mine-places");
    let both = if wide < 560.0 { col().w_full().gap(18.0).child(list.w_full()).child(right) } else { row().w_full().gap(22.0).items_start().child(list).child(right) };
    col().w_full().gap(16.0).child(top).child(both)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(m: &PopupMenu) -> Vec<String> {
        m.entries().iter().map(|e| known(e).unwrap_or_else(|| "|".into())).collect()
    }

    #[test]
    fn a_menu_comes_in_the_order_asked_for() {
        let item = |id: &str| PopupItem::new(id, id);
        let menu = || PopupMenu::new().item(item("copy-text")).separator().item(item("reply")).item(item("forward")).separator().item(item("archive")).item(item("unread")).submenu("Organize", PopupMenu::new().item(item("note")).item(item("mute"))).item(item("newer"));
        let say = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let mut w = Way { order: say("-1 archive read -2 reply forward >organize"), off: say("forward"), up: Vec::new() };
        assert_eq!(ids(&w.arrange(menu())), say("copy-text | archive read | reply >organize newer"));
        // One from inside comes up, and isn't there twice.
        w.up.push(("mute".into(), "Mute".into()));
        w.order.insert(1, "mute".into());
        let m = w.arrange(menu());
        assert_eq!(ids(&m), say("copy-text | mute archive read | reply >organize newer"));
        assert_eq!(m.validate(&mut Default::default()), Ok(()));
        // With all of it off, no line is left over.
        w = Way { order: say("-1 reply -2"), off: say("reply"), up: Vec::new() };
        assert_eq!(ids(&w.arrange(PopupMenu::new().item(item("reply")))), Vec::<String>::new());
    }
}
