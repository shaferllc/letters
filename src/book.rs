//! Contacts: everyone in Apple Contacts beside everyone who writes here, each with one card that has how to reach
//! them and everything with them. A card is only changed in Apple Contacts when someone presses Save or Add.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::process::{Command, Stdio};

use rune::{Align, El, GrowthSpec, PointerPress, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_kit::{Kit, ScrollBar};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app::{App, LIST, Page, plural};
use crate::card::{Brought, Order, plain, tail};
use crate::folk::Day;
use crate::pages::{button, group, soft};
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::{LIST_W, avatar, icon_button, month};

/// One way to reach someone, with what it's called, such as work or mobile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub id: String,
    pub label: String,
    pub value: String,
}

/// A street address, as it's written on an envelope and in its parts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: String,
    pub label: String,
    pub value: String,
    pub street: String,
    pub city: String,
    pub state: String,
    pub zip: String,
}

/// A day on a card besides a birthday, such as an anniversary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Dated {
    pub label: String,
    pub month: u32,
    pub day: u32,
    pub year: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Born {
    pub month: u32,
    pub day: u32,
    /// 0 when it isn't known.
    pub year: i32,
}

/// Someone in Apple Contacts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Contact {
    pub id: String,
    pub given: String,
    pub family: String,
    pub nick: String,
    pub company: String,
    pub title: String,
    pub emails: Vec<Line>,
    pub phones: Vec<Line>,
    pub places: Vec<Place>,
    pub sites: Vec<Line>,
    pub dates: Vec<Dated>,
    pub birthday: Option<Born>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Listed {
    pub name: String,
    pub emails: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Told {
    cards: Vec<Contact>,
    lists: Vec<Listed>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    Everyone,
    /// In Apple Contacts.
    Cards,
    /// Only in the mail here.
    Mail,
}

/// Someone in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// An address, or `card ` and an id for someone without one.
    pub key: String,
    pub name: String,
    pub about: String,
    pub card: bool,
    pub star: bool,
    /// What it's put in order by, and when they last wrote.
    sort: String,
    heard: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Letter(char),
    /// A part that isn't a letter, such as Favorites.
    Title(&'static str),
    Who(usize),
}

/// A card being written.
#[derive(Default)]
pub struct Edit {
    /// Empty for someone new.
    pub id: String,
    pub given: TextEdit,
    pub family: TextEdit,
    pub company: TextEdit,
    pub title: TextEdit,
    pub birthday: TextEdit,
    pub emails: Vec<(Line, TextEdit)>,
    pub phones: Vec<(Line, TextEdit)>,
    pub sites: Vec<(Line, TextEdit)>,
    /// Street, city, state and ZIP.
    pub places: Vec<(Place, [TextEdit; 4])>,
    pub trouble: Option<String>,
    /// Everything on it when it was opened, to know whether something changed.
    was: String,
    /// Where someone wanted to go while there was something unsaved: to a person, or only away.
    pub leaving: Option<Option<String>>,
}

#[derive(Default)]
pub struct Book {
    pub all: Vec<Contact>,
    pub lists: Vec<Listed>,
    /// Which card each address is on.
    by: HashMap<String, usize>,
    pub reading: bool,
    /// Whether Contacts has been read since Letters opened.
    pub read: bool,
    pub query: TextEdit,
    pub which: Which,
    pub people: Vec<Entry>,
    pub rows: Vec<Row>,
    pub picked: Option<String>,
    pub edit: Option<Edit>,
    /// In a narrow window, whether the overview is showing where the list would be.
    pub home: bool,
    /// What the list was last worked out for.
    asked: String,
    /// Whether a card is on its way to Contacts, so it isn't sent twice.
    pub saving: bool,
    pub order: Order,
    pub stars: Vec<String>,
    /// People picked together, and where a run of them begins.
    pub several: BTreeSet<String>,
    pub anchor: Option<String>,
    /// A card file that's open.
    pub brought: Option<Brought>,
    /// Cards that look like the same person, by their ids.
    pub doubles: Vec<Vec<String>>,
}

impl Contact {
    pub fn name(&self) -> String {
        let whole = format!("{} {}", self.given.trim(), self.family.trim()).trim().to_string();
        [whole, self.nick.clone(), self.company.clone()].into_iter().find(|s| !s.is_empty())
            .or_else(|| self.emails.first().map(|e| e.value.clone())).or_else(|| self.phones.first().map(|p| p.value.clone())).unwrap_or_else(|| "No name".into())
    }

    /// What they do, and where.
    pub fn work(&self) -> String {
        let company = if self.given.is_empty() && self.family.is_empty() && self.nick.is_empty() { "" } else { self.company.as_str() };
        [self.title.as_str(), company].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
    }

    pub fn has_phone(&self, number: &str) -> bool {
        self.phones.iter().any(|p| tail(&p.value) == tail(number))
    }
}

pub fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// A number as something that dials takes it. Only what can be in one is let through.
pub fn dialed(number: &str) -> Option<String> {
    let number = number.split(['x', 'X', ',', ';']).next().unwrap_or_default();
    let d = digits(number);
    (d.len() >= 3).then(|| if number.trim_start().starts_with('+') { format!("+{d}") } else { d })
}

/// Reads a birthday the way people type one: March 3, 3 March 1980, 3/14/1980 or 1980-03-14. Nothing typed is none.
pub fn born(typed: &str) -> Result<Option<Born>, ()> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Ok(None);
    }
    let words: Vec<&str> = typed.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let n = |w: &str| w.trim_end_matches(|c: char| c.is_alphabetic()).parse::<u32>().ok();
    let named = words.iter().position(|w| w.chars().next().is_some_and(char::is_alphabetic) && w.get(..3).is_some_and(|w| MONTHS.contains(&w)));
    let (month, day, year) = match named {
        Some(i) => {
            let month = MONTHS.iter().position(|m| words[i].get(..3) == Some(m)).ok_or(())? as u32 + 1;
            let rest: Vec<u32> = words.iter().enumerate().filter(|(j, _)| *j != i).filter_map(|(_, w)| n(w)).collect();
            match rest.as_slice() {
                [d] => (month, *d, 0),
                [d, y] if *y > 31 => (month, *d, *y),
                [y, d] if *y > 31 => (month, *d, *y),
                _ => return Err(()),
            }
        }
        None => match words.iter().map(|w| n(w)).collect::<Option<Vec<u32>>>().ok_or(())?.as_slice() {
            [y, m, d] if *y > 31 => (*m, *d, *y),
            [m, d, y] => (*m, *d, *y),
            [m, d] => (*m, *d, 0),
            _ => return Err(()),
        },
    };
    let long = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let fine = (1..=12).contains(&month) && (1..=long[month as usize - 1]).contains(&day) && (year == 0 || (1900..=2100).contains(&year));
    if fine { Ok(Some(Born { month, day, year: year as i32 })) } else { Err(()) }
}

fn said(b: Born) -> String {
    if b.year > 0 { format!("{} {}, {}", month(b.month), b.day, b.year) } else { format!("{} {}", month(b.month), b.day) }
}

pub fn helper(what: &str, input: Option<Vec<u8>>) -> Result<Vec<u8>, i32> {
    let mut c = Command::new(crate::web::helper().ok_or(-1)?);
    c.arg(what).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut c = c.spawn().map_err(|_| -1)?;
    if let (Some(said), Some(mut to)) = (input, c.stdin.take()) {
        to.write_all(&said).map_err(|_| -1)?;
    }
    let o = c.wait_with_output().map_err(|_| -1)?;
    if o.status.success() { Ok(o.stdout) } else { Err(o.status.code().unwrap_or(-1)) }
}

pub const REFUSED: &str = "macOS didn’t let Letters see Contacts. You can allow it in System Settings, under Privacy & Security";

impl Book {
    pub fn take(&mut self, cards: Vec<Contact>, lists: Vec<Listed>) {
        self.all = cards;
        self.lists = lists;
        self.by.clear();
        for (i, c) in self.all.iter().enumerate() {
            for e in &c.emails {
                self.by.entry(e.value.to_lowercase()).or_insert(i);
            }
            self.by.insert(format!("card {}", c.id), i);
        }
        self.read = true;
    }

    /// What a card goes by in the list: its first address, or its own id when another card has that address too.
    pub fn key(&self, c: &Contact) -> String {
        let first = c.emails.first().map(|e| e.value.to_lowercase());
        first.filter(|a| self.by.get(a).and_then(|i| self.all.get(*i)).is_none_or(|x| x.id == c.id)).unwrap_or_else(|| format!("card {}", c.id))
    }

    /// Every address on the card an address is on, and nothing when it's on none.
    pub fn same(&self, key: &str) -> impl Iterator<Item = String> {
        self.of(key).into_iter().flat_map(|c| &c.emails).map(|e| e.value.to_lowercase())
    }

    /// The card someone's on, by an address or by `card ` and an id.
    pub fn of(&self, key: &str) -> Option<&Contact> {
        let at = if key.starts_with("card ") { self.by.get(key) } else { self.by.get(&key.to_lowercase()) };
        at.and_then(|i| self.all.get(*i))
    }
}

impl App {
    /// Whether there's only room for the list or for what's beside it.
    pub fn is_slim(&self) -> bool {
        self.space.get().0 < 1040.0
    }

    pub fn uses_contacts(&self) -> bool {
        self.store.setting("contacts").as_deref() == Some("on")
    }

    pub fn use_contacts(&mut self, on: bool) {
        self.store.set_setting("contacts", if on { "on" } else { "off" }).ok();
        if on {
            self.read_book();
        } else {
            self.book.take(Vec::new(), Vec::new());
            self.book.read = false;
            self.list_book();
        }
    }

    /// Reads Apple Contacts again, off to the side.
    pub fn read_book(&mut self) {
        if !self.uses_contacts() || self.book.reading {
            return;
        }
        let Some(handle) = self.handle.clone() else { return };
        self.book.reading = true;
        std::thread::spawn(move || {
            // An answer that can't be read is no answer, not an empty address book.
            let said = helper("contacts", None).and_then(|o| serde_json::from_slice::<Told>(&o).map_err(|_| -1));
            handle.update(move |s, _| {
                s.book.reading = false;
                match said {
                    Ok(t) => {
                        s.book.take(t.cards, t.lists);
                        s.find_doubles();
                        s.list_book();
                        if s.page == Page::Person || s.book.picked.is_some() {
                            s.person = s.read_person(&s.person.key.clone());
                        }
                    }
                    Err(7) => {
                        s.use_contacts(false);
                        s.say(REFUSED);
                    }
                    Err(_) => s.say("Contacts couldn’t be read. Try again in a moment"),
                }
            });
        });
    }

    /// Works out the list again once something else is typed.
    pub fn poll_book(&mut self, tx: &mut Tx) -> bool {
        let new = self.page == Page::Folk && self.book.query.text != self.book.asked;
        if new {
            self.list_book();
            tx.scroll_to_instant(LIST, 0.0, 0.0);
        }
        new
    }

    /// Works out the list: everyone, in the order chosen, or those a search finds.
    pub fn list_book(&mut self) {
        self.book.asked = self.book.query.text.to_string();
        let asked = plain(self.book.query.text.trim());
        let number = digits(&asked);
        let hit = |words: &str, c: Option<&Contact>| {
            let words = plain(words);
            asked.split_whitespace().all(|w| words.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w)) || words.contains(w) && w.len() > 2)
                || (number.len() > 2 && number.len() * 2 > asked.len() && c.is_some_and(|c| c.phones.iter().any(|p| digits(&p.value).contains(&number))))
        };
        let order = self.book.order;
        let heard = if order == Order::Heard { self.store.heard().unwrap_or_default() } else { HashMap::new() };
        let latest = |c: Option<&Contact>, key: &str| c.into_iter().flat_map(|c| &c.emails).map(|e| e.value.to_lowercase()).chain([key.to_string()]).filter_map(|a| heard.get(&a)).max().copied().unwrap_or_default();
        // By last name, someone without one goes by the name they have.
        let by_last = |first: &str, last: &str| if last.trim().is_empty() { plain(first) } else { plain(&format!("{} {first}", last.trim())) };
        let mut out: Vec<Entry> = Vec::new();
        if self.book.which != Which::Mail {
            for c in &self.book.all {
                let (name, work) = (c.name(), c.work());
                let emails = c.emails.iter().map(|e| e.value.as_str()).collect::<Vec<_>>().join(" ");
                let places = c.places.iter().map(|p| p.city.as_str()).collect::<Vec<_>>().join(" ");
                if hit(&format!("{name} {} {work} {emails} {places}", c.nick), Some(c)) {
                    let key = self.book.key(c);
                    let at = latest(Some(c), &key);
                    let about = [work, c.emails.first().map(|e| e.value.clone()).unwrap_or_default(), c.phones.first().map(|p| p.value.clone()).unwrap_or_default()].into_iter().find(|s| !s.is_empty() && *s != name).unwrap_or_default();
                    let sort = if order == Order::Last && !(c.given.is_empty() && c.family.is_empty()) { by_last(&c.given, &c.family) } else { plain(&name) };
                    out.push(Entry { star: self.is_star(&key), key, name, about, card: true, sort, heard: at });
                }
            }
        }
        if self.book.which != Which::Cards {
            for (name, address) in &self.contacts {
                let address = address.to_lowercase();
                if self.book.of(&address).is_some() || crate::tabs::is_machine(&address) || self.accounts.iter().any(|a| self.is_mine(&a.email, &address)) {
                    continue;
                }
                let name = if name.trim().is_empty() { address.clone() } else { name.trim().to_string() };
                if hit(&format!("{name} {address}"), None) {
                    let (first, last) = name.rsplit_once(' ').unwrap_or((&name, ""));
                    let sort = if order == Order::Last { by_last(first, last) } else { plain(&name) };
                    out.push(Entry { star: self.is_star(&address), about: if name == address { String::new() } else { address.clone() }, heard: latest(None, &address), key: address, name, card: false, sort });
                }
            }
        }
        let first = |n: &str| n.chars().next().filter(|c| c.is_alphabetic()).map_or('#', |c| c.to_uppercase().next().unwrap_or(c));
        // Favorites come first, and numbers and signs last, as they do in Contacts.
        let stars = asked.is_empty();
        out.sort_by_cached_key(|e| (!(stars && e.star), std::cmp::Reverse(e.heard), first(&e.sort) == '#', e.sort.clone(), !e.card));
        let mut once = HashSet::new();
        out.retain(|e| once.insert(e.key.clone()));
        let now = crate::app::now();
        let mut rows = Vec::with_capacity(out.len() + 30);
        for (i, e) in out.iter().enumerate() {
            let part = if stars && e.star { Row::Title("Favorites") } else if order == Order::Heard {
                Row::Title(match (now - e.heard) / 86_400 { _ if e.heard == 0 => "Haven’t written", ..7 => "The last week", ..31 => "The last month", ..365 => "The last year", _ => "Longer ago" })
            } else { Row::Letter(first(&e.sort)) };
            if rows.iter().rev().find(|r| !matches!(r, Row::Who(_))) != Some(&part) {
                rows.push(part);
            }
            rows.push(Row::Who(i));
        }
        if order == Order::Heard {
            for e in out.iter_mut().filter(|e| e.heard > 0) {
                e.about = format!("Wrote {}", crate::ui::when(e.heard));
            }
        }
        (self.book.people, self.book.rows) = (out, rows);
    }

    /// Whether the card being written can be put aside. One with something unsaved on it asks first, and remembers
    /// where someone was going.
    pub fn may_leave(&mut self, to: Option<String>) -> bool {
        match &mut self.book.edit {
            Some(e) if e.is_changed() => {
                e.leaving = Some(to);
                false
            }
            _ => {
                self.book.edit = None;
                true
            }
        }
    }

    /// Goes where someone was going, without what was written.
    pub fn leave_card(&mut self, tx: &mut Tx) {
        if let Some(Some(Some(key))) = self.book.edit.take().map(|e| e.leaving) {
            self.pick_person(&key, tx);
        }
    }

    /// Opens someone's card beside the list.
    pub fn pick_person(&mut self, key: &str, tx: &mut Tx) {
        if !self.may_leave(Some(key.into())) {
            return;
        }
        self.book.several.clear();
        self.book.brought = None;
        self.book.picked = Some(key.into());
        self.person = self.read_person(key);
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// Goes to the next one in the list, or the one before.
    pub fn step_person(&mut self, by: i64, tx: &mut Tx) {
        let all = &self.book.people;
        if all.is_empty() {
            return;
        }
        let at = self.book.picked.as_ref().and_then(|k| all.iter().position(|e| e.key == *k));
        let next = at.map_or(0, |i| (i as i64 + by).clamp(0, all.len() as i64 - 1) as usize);
        let key = all[next].key.clone();
        self.pick_person(&key, tx);
        tx.scroll_into_view_in(LIST, format!("who-{key}"));
    }

    // Changing a card

    /// Opens a card to write on: an empty one, or someone's as it is, with what their mail says where it says more.
    pub fn edit_card(&mut self, key: Option<&str>, tx: &mut Tx) {
        if !self.may_leave(None) {
            return;
        }
        let new = |label: &str, t: TextEdit| (Line { label: label.into(), ..Line::default() }, t);
        let mut e = match key.and_then(|k| self.book.of(k)) {
            Some(c) => Edit::of(c),
            None => match key {
                Some(address) => {
                    let (name, sig) = (self.person.name.clone(), self.person.card.clone());
                    let (given, family) = if name.contains('@') { ("", "") } else { name.split_once(' ').unwrap_or((&name, "")) };
                    let day = self.folk(address).days.into_iter().find(|d| d.what == "Birthday").map(|d| said(Born { month: d.month, day: d.day, year: 0 })).unwrap_or_default();
                    Edit {
                        given: TextEdit::new(given), family: TextEdit::new(family), company: TextEdit::new(sig.company), title: TextEdit::new(sig.title), birthday: TextEdit::new(day),
                        emails: vec![new("work", TextEdit::new(address))], phones: if sig.phone.is_empty() { Vec::new() } else { vec![new("mobile", TextEdit::new(sig.phone))] }, ..Edit::default()
                    }
                }
                None => {
                    self.book.picked = None;
                    Edit::default()
                }
            },
        };
        if e.emails.is_empty() {
            e.emails.push(new("work", TextEdit::default()));
        }
        if e.phones.is_empty() {
            e.phones.push(new("mobile", TextEdit::default()));
        }
        e.was = e.whole();
        self.book.brought = None;
        self.book.several.clear();
        self.book.edit = Some(e);
        tx.focus("card-given", false);
    }

    /// Saves what's written to Apple Contacts.
    pub fn save_card(&mut self) {
        // Pressed twice, it's still one card.
        if self.book.saving {
            return;
        }
        let Some(e) = &mut self.book.edit else { return };
        e.leaving = None;
        let s = |t: &TextEdit| t.text.trim().to_string();
        let lines = |all: &[(Line, TextEdit)]| all.iter().map(|(l, t)| json!({"id": l.id, "label": l.label, "value": s(t)})).filter(|l| l["value"] != "").collect::<Vec<_>>();
        let (emails, phones, sites) = (lines(&e.emails), lines(&e.phones), lines(&e.sites));
        let places: Vec<_> = e.places.iter().map(|(p, [a, b, c, d])| json!({"id": p.id, "label": p.label, "street": s(a), "city": s(b), "state": s(c), "zip": s(d)})).collect();
        if s(&e.given).is_empty() && s(&e.family).is_empty() && s(&e.company).is_empty() {
            e.trouble = Some("Give them a name, or a company.".into());
            return;
        }
        if let Some(bad) = emails.iter().filter_map(|l| l["value"].as_str()).find(|a| !crate::provider::is_address(a)) {
            e.trouble = Some(format!("{bad} isn’t an email address."));
            return;
        }
        if let Some(bad) = sites.iter().filter_map(|l| l["value"].as_str()).find(|a| web_page(a).is_none()) {
            e.trouble = Some(format!("{bad} isn’t a web address."));
            return;
        }
        let Ok(day) = born(&e.birthday.text) else {
            e.trouble = Some("That birthday wasn’t understood. Try March 3, or March 3, 1980.".into());
            return;
        };
        let day = day.unwrap_or_default();
        let name = [s(&e.given), s(&e.family)].join(" ").trim().to_string();
        let name = if name.is_empty() { s(&e.company) } else { name };
        let key = emails.first().and_then(|l| l["value"].as_str()).map(str::to_lowercase);
        let what = json!({"id": e.id, "given": s(&e.given), "family": s(&e.family), "company": s(&e.company), "title": s(&e.title), "emails": emails, "phones": phones, "sites": sites, "places": places, "birthday": {"month": day.month, "day": day.day, "year": day.year}});
        let done = if e.id.is_empty() { format!("{name} is in Contacts now") } else { format!("Saved {name}") };
        self.keep_card(what.to_string(), done, key);
    }

    /// Puts a number from someone's signature on their card.
    pub fn add_found(&mut self) {
        let (sig, key) = (self.person.card.clone(), self.person.key.clone());
        let Some(c) = self.book.of(&key) else { return };
        let mut what = json!({"id": c.id});
        if !sig.phone.is_empty() && !c.has_phone(&sig.phone) {
            what["phones"] = c.phones.iter().map(|p| json!({"id": p.id, "value": p.value})).chain([json!({"id": "", "value": sig.phone})]).collect();
        }
        if c.title.is_empty() && !sig.title.is_empty() {
            what["title"] = sig.title.into();
        }
        if c.company.is_empty() && !sig.company.is_empty() {
            what["company"] = sig.company.into();
        }
        let name = c.name();
        self.keep_card(what.to_string(), format!("Saved {name}"), None);
    }

    fn keep_card(&mut self, what: String, done: String, key: Option<String>) {
        let Some(handle) = self.handle.clone() else { return };
        self.book.saving = true;
        std::thread::spawn(move || {
            let said = helper("contact", Some(what.into_bytes()));
            handle.update(move |s, tx| match (said, std::mem::take(&mut s.book.saving)).0 {
                Ok(o) => {
                    s.book.edit = None;
                    s.say(&done);
                    s.store.set_setting("contacts", "on").ok();
                    let id = serde_json::from_slice::<serde_json::Value>(&o).ok().and_then(|v| v["id"].as_str().map(|i| format!("card {i}")));
                    if s.page == Page::Folk && let Some(k) = key.or(id) {
                        s.pick_person(&k, tx);
                    }
                    s.read_book();
                }
                Err(n) => {
                    let why = match n {
                        7 => REFUSED,
                        11 => "That card isn’t in Contacts any more",
                        _ => "Contacts didn’t take that. Nothing was changed",
                    };
                    match &mut s.book.edit {
                        Some(e) => e.trouble = Some(format!("{why}.")),
                        None => s.say(why),
                    }
                }
            });
        });
    }

    /// Makes groups here out of lists in Apple Contacts.
    pub fn bring_lists(&mut self) {
        let mut n = 0;
        for l in self.book.lists.clone() {
            if l.emails.is_empty() || self.people.circles.iter().any(|c| c.name.eq_ignore_ascii_case(&l.name)) {
                continue;
            }
            self.people.circles.push(crate::folk::Circle { name: l.name, who: l.emails, ..Default::default() });
            n += 1;
        }
        self.keep_circles();
        self.say(&format!("Added {}", plural(n, "group")));
    }

    /// The lists in Contacts there's no group for yet.
    pub fn lists_left(&self) -> Vec<&str> {
        self.book.lists.iter().filter(|l| !l.emails.is_empty() && !self.people.circles.iter().any(|c| c.name.eq_ignore_ascii_case(&l.name))).map(|l| l.name.as_str()).collect()
    }

    /// Everyone's days: the ones kept here, and birthdays in Contacts, which are believed over one found in mail.
    pub fn all_days(&self) -> Vec<(String, Day)> {
        let known = self.people.known.iter().flat_map(|(a, f)| f.days.iter().map(move |d| (a.clone(), d.clone())));
        let mut out: Vec<(String, Day)> = known.filter(|(a, d)| !(d.what == "Birthday" && self.has_birthday(a))).collect();
        for c in &self.book.all {
            let key = self.book.key(c);
            if let Some(b) = c.birthday.filter(|b| (1..=12).contains(&b.month)) {
                out.push((key.clone(), Day { what: "Birthday".into(), month: b.month, day: b.day }));
            }
            out.extend(c.dates.iter().map(|d| (key.clone(), Day { what: capital(if d.label.is_empty() { "day" } else { &d.label }), month: d.month, day: d.day })));
        }
        // Someone on two cards, or whose day was also found in their mail, still has it once.
        let mut once = HashSet::new();
        out.retain(|(k, d)| once.insert((plain(&self.called(k)), d.what.to_lowercase(), d.month, d.day)));
        out
    }

    /// Whether their card says when they were born.
    pub fn has_birthday(&self, address: &str) -> bool {
        self.book.of(address).is_some_and(|c| c.birthday.is_some())
    }

    /// Events coming up that someone's on.
    pub fn events_with(&self, addresses: &[String]) -> Vec<crate::cal::Busy> {
        let now = crate::app::now();
        let mut out: Vec<crate::cal::Busy> = self.agenda.coming.iter().chain(&self.agenda.all)
            .filter(|b| b.ends > now && b.people.iter().any(|p| !p.me && addresses.iter().any(|a| *a == p.address))).cloned().collect();
        out.sort_by_key(|b| b.starts);
        out.dedup_by(|a, b| a.id == b.id && a.starts == b.starts);
        out.truncate(6);
        out
    }

    /// The account someone's written to from, or the usual one.
    fn account_for(&self, address: &str) -> String {
        let here = |e: &String| self.accounts.iter().any(|a| a.email == *e);
        self.store.writes_to(address).into_iter().map(|(a, _)| a).find(here).or_else(|| Some(self.prefs.from.clone()).filter(here)).or_else(|| self.accounts.first().map(|a| a.email.clone())).unwrap_or_default()
    }

    /// Starts an event with someone on it.
    pub fn meet(&mut self, tx: &mut Tx) {
        let (name, address) = (self.person.name.clone(), self.person.address.clone());
        let account = self.account_for(&address);
        let first = if name.contains('@') { name.as_str() } else { name.split_whitespace().next().unwrap_or(&name) };
        self.plan(crate::diary::Seed { title: format!("Meet with {first}"), account, guests: Some(address).filter(|a| !a.is_empty()).into_iter().collect(), ..Default::default() }, None, tx);
    }
}

impl Edit {
    pub fn of(c: &Contact) -> Self {
        let new = |s: &str| TextEdit::new(s.to_string());
        let line = |l: &Line| (l.clone(), new(&l.value));
        let mut e = Self {
            id: c.id.clone(), given: new(&c.given), family: new(&c.family), company: new(&c.company), title: new(&c.title), birthday: new(&c.birthday.map(said).unwrap_or_default()),
            emails: c.emails.iter().map(line).collect(), phones: c.phones.iter().map(line).collect(), sites: c.sites.iter().map(line).collect(),
            places: c.places.iter().map(|p| (p.clone(), [new(&p.street), new(&p.city), new(&p.state), new(&p.zip)])).collect(), ..Self::default()
        };
        e.was = e.whole();
        e
    }

    /// Everything written on it, to compare.
    fn whole(&self) -> String {
        let lines = |all: &[(Line, TextEdit)]| all.iter().filter(|(_, t)| !t.text.trim().is_empty()).map(|(l, t)| format!("{}\u{1}{}", l.label, t.text)).collect::<Vec<_>>().join("\u{2}");
        let places = self.places.iter().map(|(p, t)| format!("{}\u{1}{}", p.label, t.iter().map(|t| t.text.to_string()).collect::<Vec<_>>().join("\u{1}"))).filter(|p| p.chars().any(char::is_alphanumeric)).collect::<Vec<_>>().join("\u{2}");
        [self.given.text.to_string(), self.family.text.to_string(), self.company.text.to_string(), self.title.text.to_string(), self.birthday.text.to_string(), lines(&self.emails), lines(&self.phones), lines(&self.sites), places].join("\u{3}")
    }

    pub fn is_changed(&self) -> bool {
        self.whole() != self.was
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A page on the web, from what's on a card. Nothing else is ever opened from one.
pub fn web_page(s: &str) -> Option<String> {
    let s = s.trim();
    let low = s.to_lowercase();
    if s.is_empty() || s.contains(char::is_whitespace) || !s.contains('.') {
        return None;
    }
    if low.starts_with("https://") || low.starts_with("http://") { Some(s.into()) } else { (!low.split('/').next().unwrap_or_default().contains(':')).then(|| format!("https://{s}")) }
}

/// How old someone turns on the next of a day, and in how many days that is.
pub fn turns(b: Born, now: i64) -> (Option<i32>, i64) {
    let days = crate::folk::until(&Day { what: String::new(), month: b.month, day: b.day }, now);
    let year = rune::LocalTime::at((now + days * 86_400) * 1000).year as i32;
    ((b.year > 0 && year > b.year).then(|| year - b.year), days)
}

/// Opens something of the Mac's for someone, such as the phone.
pub fn open_with(what: &str) {
    if !cfg!(test) {
        Command::new("/usr/bin/open").arg(what).spawn().ok();
    }
}

// The list

pub fn list(app: &App, t: &Theme, kit: &Kit, hair: f32) -> El {
    let b = &app.book;
    let tab = |key: &str, name: &str, which: Which| crate::pages::tab(t, key, name, b.which == which).grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| {
        s.book.which = which;
        s.list_book();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    });
    let top = col().w_full().px(14.0).pt(12.0).pb(10.0).gap(10.0).window_drag()
        .child(row().w_full().gap(4.0).items_center()
            .child(row().key("people-home").role("button").label("People: groups, birthdays and who’s been quiet").focusable(true).grow(1.0).min_w(0.0).px(4.0).py(3.0).radius(7.0).hover(t.hover)
                .child(text("People").font(font(16.0, 700.0)).color(t.text)).on_press(|s: &mut App| if s.may_leave(None) { (s.book.picked, s.book.brought, s.book.home) = (None, None, true); s.book.several.clear(); }))
            .children(b.reading.then(|| text("Reading…").font(font(12.0, 400.0)).color(t.soft)))
            .child(icon_button(t, "card-new", "New Contact", &icons::ADD).on_press(|s: &mut App, tx: &mut Tx| s.edit_card(None, tx)))
            .child(icon_button(t, "people-more", "Order and Card Files", &icons::MORE).on_press(|s: &mut App, tx: &mut Tx| s.people_menu(tx))))
        .child(row().w_full().h(30.0).px(8.0).gap(6.0).items_center().radius(8.0).fill(t.field)
            .child(icon(&icons::SEARCH, 15.0).color(t.soft))
            .child(text_input(&b.query, font(13.0, 400.0)).key("book-find").label("Find someone").placeholder("Name, address, company or number", t.soft).single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25))
                .align_y(Align::Center).no_focus_ring().grow(1.0).h_full().on_edit(|s: &mut App| &mut s.book.query)
                .on_submit(|s: &mut App, tx: &mut Tx| if let Some(k) = s.book.people.first().map(|e| e.key.clone()) { s.pick_person(&k, tx) })))
        .children((!b.all.is_empty()).then(|| crate::pages::track(t, "tablist", vec![tab("book-all", "Everyone", Which::Everyone), tab("book-cards", "Contacts", Which::Cards), tab("book-mail", "Only in Mail", Which::Mail)]).w_full()));
    let th = *t;
    let body = if b.rows.is_empty() {
        col().w_full().grow(1.0).items_center().pt(70.0).gap(12.0).child(crate::lively::picture(app, t, &icons::PERSON)).child(text(if b.query.text.trim().is_empty() { "No one yet" } else { "No one by that name" }).font(font(14.0, 400.0)).color(t.soft))
    } else {
        col().key(LIST).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().key("book-in").label("People").focus_group().focus_group_axis(rune::FocusGroupAxis::Vertical).focus_group_memory(true).w_full().px(8.0).pb(10.0).growth(GrowthSpec::default()).virtual_rows(
                b.rows.len(),
                46.0,
                |s: &App, i| match &s.book.rows[i] {
                    Row::Letter(l) => Cow::Owned(format!("letter-{l}")),
                    Row::Title(l) => Cow::Owned(format!("part-{l}")),
                    Row::Who(n) => Cow::Owned(format!("who-{}", s.book.people[*n].key)),
                },
                move |s: &App, i| match &s.book.rows[i] {
                    Row::Letter(l) => text(l.to_string()).font(font(12.0, 700.0)).color(th.soft).px(10.0).pt(10.0).pb(3.0),
                    Row::Title(l) => text(*l).font(font(12.0, 700.0)).color(th.soft).px(10.0).pt(10.0).pb(3.0),
                    Row::Who(n) => entry(s, &th, &s.book.people[*n]),
                },
            ))
            .scroll_bar(kit)
    };
    let ask = (!app.uses_contacts()).then(|| col().w_full().px(14.0).py(12.0).gap(8.0)
        .child(text("Apple Contacts isn’t here yet").font(font(13.0, 650.0)).color(t.text))
        .child(soft(t, "With it, everyone’s number, birthday and address is beside their mail. macOS asks you first, and it stays on this Mac."))
        .child(row().child(button(t, "book-on", "Show My Contacts", true).on_press(|s: &mut App| s.use_contacts(true)))));
    let whole = if app.is_slim() { col().grow(1.0).min_w(0.0) } else { col().w(LIST_W - 52.0) };
    // The letters down the side, once there are enough people to jump over.
    let letters: Vec<char> = b.rows.iter().filter_map(|r| if let Row::Letter(c) = r { Some(*c) } else { None }).collect();
    let strip = (b.people.len() > 40 && letters.len() > 4).then(|| col().w(18.0).h_full().py(6.0).justify_center().a11y_hidden().children(letters.into_iter().map(|c| el().key(format!("az-{c}")).w_full().grow(1.0).max_h(17.0).min_h(0.0).center().radius(4.0).hover(t.hover)
        .child(text(c.to_string()).font(font(10.0, 700.0)).color(t.accent))
        .on_press(move |_: &mut App, tx: &mut Tx| tx.scroll_key_to(format!("letter-{c}"), 0.0)))));
    whole.h_full().fill(t.list).child(top).child(el().w_full().h(hair).fill(t.edge)).children(ask).child(row().w_full().grow(1.0).min_h(0.0).child(body.h_full().grow(1.0).min_w(0.0)).children(strip))
}

fn entry(app: &App, t: &Theme, e: &Entry) -> El {
    let on = if app.book.several.is_empty() { app.book.picked.as_ref() == Some(&e.key) } else { app.book.several.contains(&e.key) };
    let (key, menu) = (e.key.clone(), e.clone());
    row().key(format!("who-{}", e.key)).role("button").label(format!("{}{}{}", e.name, if e.about.is_empty() { "" } else { ", " }, e.about)).focusable(true).w_full().h(46.0).px(10.0).gap(11.0).items_center().radius(9.0)
        .fill(if on { t.accent.alpha(if t.dark { 0.22 } else { 0.12 }) } else { rune::Color::TRANSPARENT }).hover(t.hover)
        .child(avatar(app, &e.key, &e.name, false, 30.0))
        .child(col().grow(1.0).min_w(0.0)
            .child(text(e.name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
            .children((!e.about.is_empty()).then(|| text(e.about.clone()).font(font(12.0, 400.0)).color(t.soft).truncate().w_full())))
        .children(e.star.then(|| icon(&icons::STAR, 13.0).color(t.accent)))
        .on_press(move |s: &mut App, tx: &mut Tx| match tx.mods() {
            m if m.shift => s.pick_more(&key, true, tx),
            m if m.cmd => s.pick_more(&key, false, tx),
            _ => s.pick_person(&key, tx),
        })
        .on_secondary_press(move |_: &mut App, at: PointerPress, tx: &mut Tx| {
            let m = PopupMenu::new();
            let m = if menu.key.starts_with("card ") { m } else { m.item(PopupItem::new("write", "Write")).item(PopupItem::new("copy", "Copy Address")) };
            let m = m.item(PopupItem::new("edit", if menu.card { "Edit" } else { "Add to Contacts" })).separator()
                .item(PopupItem::new("star", if menu.star { "Not a Favorite" } else { "Favorite" })).item(PopupItem::new("pick", "Pick, With Others")).item(PopupItem::new("file", "Save as a Card File…"));
            let e = menu.clone();
            tx.popup_menu(m, at, move |s: &mut App, picked, tx| match picked {
                Some("write") => s.write_to(&e.name, &e.key, tx),
                Some("copy") => {
                    tx.copy(&e.key);
                    s.say("Copied");
                }
                Some("star") => s.star(std::slice::from_ref(&e.key), !e.star),
                Some("pick") => s.pick_more(&e.key, false, tx),
                Some("file") => s.save_cards(vec![e.key.clone()]),
                Some(_) => {
                    s.pick_person(&e.key, tx);
                    s.edit_card(Some(&e.key), tx);
                }
                None => {}
            });
        })
}

// The card

/// The things to do with someone, as a row of the same size.
pub fn doings(app: &App, t: &Theme) -> El {
    let p = &app.person;
    let c = app.book.of(&p.key);
    let numbers: Vec<Line> = c.map(|c| c.phones.iter().filter(|l| dialed(&l.value).is_some()).cloned().collect()).filter(|n: &Vec<Line>| !n.is_empty())
        .or_else(|| dialed(&p.card.phone).map(|_| vec![Line { value: p.card.phone.clone(), ..Line::default() }])).unwrap_or_default();
    let tile = |key: &'static str, name: &str, glyph: &'static rune::Icon| col().key(key).role("button").label(name.to_string()).focusable(true).grow(1.0).flex_basis(0.0).h(54.0).gap(4.0).center().radius(11.0).fill(t.field).hover(t.hover).press(t.press).press_scale(0.97)
        .child(icon(glyph, 19.0).color(t.accent)).child(text(name.to_string()).font(font(12.0, 600.0)).color(t.text));
    // With several numbers, it asks which.
    let calls = |key: &'static str, name: &str, glyph: &'static rune::Icon, by: &'static str| {
        let all = numbers.clone();
        tile(key, name, glyph).on_press(move |_: &mut App, tx: &mut Tx| {
            let go = move |n: &str| if let Some(d) = dialed(n) { open_with(&format!("{by}{d}")) };
            if let [one] = all.as_slice() {
                return go(&one.value);
            }
            let menu = all.iter().fold(PopupMenu::new(), |m, l| m.item(PopupItem::new(l.value.clone(), if l.label.is_empty() { l.value.clone() } else { format!("{}: {}", l.label, l.value) })));
            tx.popup_menu(menu, key, move |_: &mut App, picked, _| if let Some(n) = picked { go(n) });
        })
    };
    let (name, address) = (p.name.clone(), p.address.clone());
    let any = !numbers.is_empty();
    let mut who = app.reached(&p.name, if p.address.is_empty() { &p.key } else { &p.address });
    if who.phone.is_empty() {
        who.phone = dialed(&p.card.phone).unwrap_or_default();
    }
    row().w_full().gap(8.0)
        .children((!p.address.is_empty()).then(|| tile("person-write", "Write", &icons::WRITE).on_press(move |s: &mut App, tx: &mut Tx| s.write_to(&name, &address, tx))))
        .children(any.then(|| calls("person-call", "Call", &icons::PHONE, "tel:")))
        .children(any.then(|| calls("person-message", "Message", &icons::CHAT, "sms:")))
        .children((!who.address.is_empty() || any).then(|| tile("person-chat", "Chat", &icons::PEOPLE).help("In Telegram, Slack and the other chat apps on this Mac").on_press(move |s: &mut App, tx: &mut Tx| s.chat_menu(vec![who.clone()], Vec::new(), "person-chat", tx))))
        .children(any.then(|| calls("person-facetime", "FaceTime", &icons::VIDEO, "facetime:")))
        .child(tile("person-meet", "Schedule", &icons::CALENDAR).on_press(|s: &mut App, tx: &mut Tx| s.meet(tx)))
}

/// What's on their card: each line says what it is, and pressing it does what it's for.
pub fn lines(app: &App, t: &Theme, hair: f32) -> Option<El> {
    let c = app.book.of(&app.person.key)?;
    let line = |key: String, glyph: &'static rune::Icon, label: &str, value: String| row().key(key).role("button").label(format!("{label} {value}")).focusable(true).w_full().px(14.0).py(9.0).gap(12.0).items_center().hover(t.hover).press(t.press)
        .child(icon(glyph, 16.0).color(t.accent))
        .child(text(value).font(leaded(13.5, 500.0, 19.0)).color(t.text).wrap().grow(1.0).flex_basis(0.0).min_w(0.0))
        .child(text(label.to_string()).font(font(12.0, 400.0)).color(t.soft));
    let copy = |what: String| move |s: &mut App, at: PointerPress, tx: &mut Tx| {
        let _ = (at, &s);
        tx.copy(&what);
        s.say("Copied");
    };
    let mut all: Vec<El> = Vec::new();
    for (i, l) in c.phones.iter().enumerate() {
        let n = l.value.clone();
        all.push(line(format!("card-phone-{i}"), &icons::PHONE, &l.label, l.value.clone()).help("Calls it. Right-click copies it").on_press(move |_: &mut App| if let Some(d) = dialed(&n) { open_with(&format!("tel:{d}")) }).on_secondary_press(copy(l.value.clone())));
    }
    for (i, l) in c.emails.iter().enumerate() {
        let (name, a) = (c.name(), l.value.clone());
        all.push(line(format!("card-email-{i}"), &icons::LETTER, &l.label, l.value.clone()).help("Writes to it. Right-click copies it").on_press(move |s: &mut App, tx: &mut Tx| s.write_to(&name, &a, tx)).on_secondary_press(copy(l.value.clone())));
    }
    for (i, l) in c.places.iter().enumerate() {
        let shown = l.value.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ");
        let q: String = shown.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
        all.push(line(format!("card-place-{i}"), &icons::MAP, &l.label, shown).help("Opens Maps. Right-click copies it").on_press(move |_: &mut App| open_with(&format!("maps://?q={q}"))).on_secondary_press(copy(l.value.clone())));
    }
    for (i, l) in c.sites.iter().enumerate() {
        let Some(page) = web_page(&l.value) else { continue };
        all.push(line(format!("card-site-{i}"), &icons::OUT, if l.label.is_empty() { "website" } else { &l.label }, l.value.clone()).help("Opens it. Right-click copies it").on_press(move |_: &mut App, tx: &mut Tx| { tx.open_url(&page).ok(); }).on_secondary_press(copy(l.value.clone())));
    }
    let now = crate::app::now();
    let soon = |days: i64| match days { 0 => "today".to_string(), 1 => "tomorrow".into(), n if n < 60 => format!("in {n} days"), _ => String::new() };
    for (i, d) in c.dates.iter().enumerate() {
        let b = Born { month: d.month, day: d.day, year: d.year };
        let (_, days) = turns(b, now);
        let value = [said(b), soon(days)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        all.push(row().key(format!("card-date-{i}")).w_full().px(14.0).py(9.0).gap(12.0).items_center().child(icon(&icons::GIFT, 16.0).color(t.accent))
            .child(text(value).font(font(13.5, 500.0)).color(t.text).grow(1.0)).child(text(capital(if d.label.is_empty() { "day" } else { &d.label })).font(font(12.0, 400.0)).color(t.soft)));
    }
    if let Some(b) = c.birthday {
        let (age, days) = turns(b, now);
        let coming = match (age, soon(days)) { (Some(n), s) if s.is_empty() => format!(", turns {n} next"), (Some(n), s) => format!(", turns {n} {s}"), (None, s) if s.is_empty() => s, (None, s) => format!(", {s}") };
        all.push(row().key("card-birthday").w_full().px(14.0).py(9.0).gap(12.0).items_center().child(icon(&icons::GIFT, 16.0).color(t.accent))
            .child(text(format!("{}{coming}", said(b))).font(font(13.5, 500.0)).color(t.text).grow(1.0)).child(text("Birthday").font(font(12.0, 400.0)).color(t.soft)));
    }
    (!all.is_empty()).then(|| group(t, hair, all))
}

/// What their signature says that their card doesn't, with a button that adds it.
pub fn found(app: &App, t: &Theme) -> Option<El> {
    let (sig, c) = (&app.person.card, app.book.of(&app.person.key)?);
    let new: Vec<&str> = [(&sig.phone, !c.has_phone(&sig.phone)), (&sig.title, c.title.is_empty()), (&sig.company, c.company.is_empty())].into_iter().filter(|(s, new)| !s.is_empty() && *new).map(|(s, _)| s.as_str()).collect();
    (!new.is_empty()).then(|| row().w_full().px(14.0).py(10.0).gap(12.0).items_center().radius(11.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.07 }))
        .child(text(format!("Their signature has more: {}", new.join(", "))).font(leaded(13.0, 500.0, 19.0)).color(t.text).wrap().grow(1.0).flex_basis(0.0))
        .child(button(t, "card-add-found", "Add to Card", true).on_press(|s: &mut App| s.add_found())))
}

/// Which of the lists on a card some lines are in.
#[derive(Clone, Copy)]
enum Of {
    Phones,
    Emails,
    Sites,
}

impl Of {
    fn of(self, e: &mut Edit) -> &mut Vec<(Line, TextEdit)> {
        match self {
            Self::Phones => &mut e.phones,
            Self::Emails => &mut e.emails,
            Self::Sites => &mut e.sites,
        }
    }

    /// The words for one, and the one that's usual first.
    fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Phones => &["mobile", "home", "work", "main", "iPhone", "other"],
            Self::Emails => &["work", "home", "school", "other"],
            Self::Sites => &["homepage", "home", "work", "other"],
        }
    }
}

/// What a line is called, which opens a menu of the other names it could have.
fn label_of(t: &Theme, key: String, said: &str, all: &'static [&'static str], set: impl Fn(&mut Edit, String) + Clone + 'static) -> El {
    let (now, at) = (said.to_string(), key.clone());
    row().key(key).role("button").label(format!("Kind: {}", if said.is_empty() { "none" } else { said })).focusable(true).w(106.0).h(36.0).px(8.0).gap(4.0).items_center().radius(8.0).hover(t.hover)
        .child(text(if said.is_empty() { "kind".to_string() } else { said.to_string() }).font(font(12.5, 600.0)).color(t.accent).truncate().grow(1.0).min_w(0.0))
        .child(icon(&icons::DOWN, 10.0).color(t.soft))
        .on_press(move |_: &mut App, tx: &mut Tx| {
            let menu = all.iter().fold(PopupMenu::new(), |m, w| m.item(PopupItem::new(*w, *w).checked(now == *w)));
            // One of their own is kept on the list.
            let menu = if now.is_empty() || all.contains(&now.as_str()) { menu } else { menu.separator().item(PopupItem::new(now.clone(), now.clone()).checked(true)) };
            let set = set.clone();
            tx.popup_menu(menu, at.as_str(), move |s: &mut App, picked, _| if let (Some(w), Some(e)) = (picked, &mut s.book.edit) { set(e, w.to_string()) });
        })
}

/// A card being written.
pub fn form(app: &App, t: &Theme, e: &Edit) -> El {
    type One = fn(&mut Edit) -> &mut TextEdit;
    let boxed = |inside: El| row().grow(1.0).flex_basis(0.0).min_w(0.0).h(36.0).px(12.0).items_center().radius(8.0).fill(t.field)
        .child(inside.single_line().color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().w_full().h_full().align_y(Align::Center).on_submit(|s: &mut App, _: &mut Tx| s.save_card()));
    let one = |edit: &TextEdit, key: &'static str, name: &'static str, of: One| boxed(text_input(edit, font(14.0, 400.0)).key(key).label(name).placeholder(name, t.faint).on_edit_opt(move |s: &mut App| s.book.edit.as_mut().map(of)));
    let off = |key: String, name: &str| el().key(key).role("button").label(format!("Take off this {}", name.to_lowercase())).focusable(true).size(28.0, 28.0).center().radius(7.0).hover(t.hover).child(icon(&icons::CLOSE, 13.0).color(t.soft));
    let many = |all: &[(Line, TextEdit)], what: &'static str, name: &'static str, add: &'static str, of: Of| {
        col().w_full().gap(6.0).children(all.iter().enumerate().map(|(i, (l, edit))| row().key(format!("{what}-row-{i}")).w_full().gap(6.0).items_center()
            .child(label_of(t, format!("{what}-kind-{i}"), &l.label, of.labels(), move |e, w| if let Some((l, _)) = of.of(e).get_mut(i) { l.label = w }))
            .child(boxed(text_input(edit, font(14.0, 400.0)).key(format!("{what}-{i}")).label(name).placeholder(name, t.faint)
                .on_edit_opt(move |s: &mut App| s.book.edit.as_mut().and_then(|e| of.of(e).get_mut(i)).map(|(_, t)| t))))
            .child(off(format!("{what}-drop-{i}"), name).on_press(move |s: &mut App| if let Some(e) = &mut s.book.edit && i < of.of(e).len() { of.of(e).remove(i); }))))
            .child(row().child(button(t, &format!("{what}-add"), add, false).h(26.0).on_press(move |s: &mut App, tx: &mut Tx| if let Some(e) = &mut s.book.edit {
                of.of(e).push((Line { label: of.labels()[0].into(), ..Line::default() }, TextEdit::default()));
                tx.focus(format!("{what}-{}", of.of(e).len() - 1), false);
            })))
    };
    const PARTS: [(&str, &str); 4] = [("street", "Street"), ("city", "City"), ("state", "State"), ("zip", "ZIP")];
    const KINDS: [&str; 3] = ["home", "work", "other"];
    let places = col().w_full().gap(8.0).children(e.places.iter().enumerate().map(|(i, (p, parts))| {
        let part = |n: usize| {
            let (key, name) = PARTS[n];
            boxed(text_input(&parts[n], font(14.0, 400.0)).key(format!("card-place-{key}-{i}")).label(name).placeholder(name, t.faint).on_edit_opt(move |s: &mut App| s.book.edit.as_mut().and_then(|e| e.places.get_mut(i)).map(|(_, t)| &mut t[n])))
        };
        row().key(format!("card-place-row-{i}")).w_full().gap(6.0).items_start()
            .child(label_of(t, format!("card-place-kind-{i}"), &p.label, &KINDS, move |e, w| if let Some((p, _)) = e.places.get_mut(i) { p.label = w }))
            .child(col().grow(1.0).min_w(0.0).gap(6.0).child(row().w_full().child(part(0))).child(row().w_full().gap(6.0).child(part(1)).child(part(2)).child(part(3))))
            .child(off(format!("card-place-drop-{i}"), "address").on_press(move |s: &mut App| if let Some(e) = &mut s.book.edit && i < e.places.len() { e.places.remove(i); }))
    })).child(row().child(button(t, "card-place-add", "Add a Street Address", false).h(26.0).on_press(|s: &mut App, tx: &mut Tx| if let Some(e) = &mut s.book.edit {
        e.places.push((Place { label: "home".into(), ..Place::default() }, Default::default()));
        tx.focus(format!("card-place-street-{}", e.places.len() - 1), false);
    })));
    let label = |s: &str| text(s.to_string()).font(font(12.5, 600.0)).color(t.soft).mt(10.0);
    let asks = e.leaving.is_some().then(|| row().key("card-unsaved").role("alert").w_full().px(14.0).py(10.0).gap(8.0).items_center().radius(11.0).fill(t.accent.alpha(if t.dark { 0.16 } else { 0.08 }))
        .child(text("What you changed isn’t saved yet.").font(leaded(13.5, 600.0, 19.0)).color(t.text).wrap().grow(1.0).flex_basis(0.0))
        .child(button(t, "card-drop-changes", "Don’t Save", false).on_press(|s: &mut App, tx: &mut Tx| s.leave_card(tx)))
        .child(button(t, "card-keep-on", "Keep Writing", false).on_press(|s: &mut App| if let Some(e) = &mut s.book.edit { e.leaving = None }))
        .child(button(t, "card-save-changes", "Save", true).on_press(|s: &mut App| s.save_card())));
    col().w_full().gap(6.0)
        .children(asks)
        .child(text(if e.id.is_empty() { "New contact" } else { "Edit contact" }).role("heading").font(font(21.0, 700.0)).color(t.text))
        .child(soft(t, "It’s saved in Apple Contacts, so it’s on your other devices too."))
        .child(label("Name")).child(row().w_full().gap(8.0).child(one(&e.given, "card-given", "First name", |e| &mut e.given)).child(one(&e.family, "card-family", "Last name", |e| &mut e.family)))
        .child(label("Work")).child(row().w_full().gap(8.0).child(one(&e.title, "card-title", "Job title", |e| &mut e.title)).child(one(&e.company, "card-company", "Company", |e| &mut e.company)))
        .child(label("Phone")).child(many(&e.phones, "card-phones", "Number", "Add a Number", Of::Phones))
        .child(label("Email")).child(many(&e.emails, "card-emails", "Email address", "Add an Address", Of::Emails))
        .child(label("Street address")).child(places)
        .child(label("Website")).child(many(&e.sites, "card-sites", "Web address", "Add a Website", Of::Sites))
        .child(label("Birthday")).child(row().w_full().child(one(&e.birthday, "card-born", "March 3, or March 3, 1980", |e| &mut e.birthday)))
        .children(e.trouble.as_ref().map(|w| text(w.clone()).key("card-trouble").role("alert").font(leaded(13.0, 500.0, 19.0)).color(t.danger).wrap().w_full().mt(8.0)))
        .child(row().w_full().gap(8.0).mt(14.0).items_center()
            .child(button(t, "card-save", if app.book.saving { "Saving…" } else { "Save" }, true).on_press(|s: &mut App| s.save_card()))
            .child(button(t, "card-cancel", "Cancel", false).on_press(|s: &mut App| s.book.edit = None))
            .children((!e.id.is_empty()).then(|| {
                let id = e.id.clone();
                button(t, "card-open", "Open in Contacts", false).help("For its picture or its notes").on_press(move |_: &mut App| open_with(&format!("addressbook://{id}")))
            }))
            .child(el().grow(1.0))
            .children((!e.id.is_empty()).then(|| {
                let id = e.id.clone();
                button(t, "card-delete", "Delete…", false).label("Delete this contact").help("Undo puts it back, all but a note written in Contacts").on_press(move |s: &mut App, tx: &mut Tx| {
                    let (id, name) = (id.clone(), s.book.of(&format!("card {id}")).map(Contact::name).unwrap_or_default());
                    tx.popup_menu(PopupMenu::new().item(PopupItem::new("yes", format!("Delete {name} from Contacts"))), "card-delete", move |s: &mut App, picked, _| if picked.is_some() { s.drop_cards(vec![id], name) });
                })
            })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birthdays_are_read_the_way_people_type_them() {
        let b = |m, d, y| Ok(Some(Born { month: m, day: d, year: y }));
        assert_eq!(born("March 3"), b(3, 3, 0));
        assert_eq!(born("3rd of march, 1980"), b(3, 3, 1980));
        assert_eq!((born("3/14/1980"), born("1980-03-14"), born(" ")), (b(3, 14, 1980), b(3, 14, 1980), Ok(None)));
        for no in ["soon", "13/40", "Feb 30", "March", "May 5, 12"] {
            assert_eq!(born(no), Err(()), "{no}");
        }
    }

    #[test]
    fn only_a_number_is_ever_dialed() {
        assert_eq!(dialed("+1 (480) 555-0118 x22").as_deref(), Some("+14805550118"));
        assert_eq!(dialed("480.555.0118").as_deref(), Some("4805550118"));
        assert_eq!((dialed("-a Calculator"), dialed("")), (None, None));
    }
}
