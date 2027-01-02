//! More that can be done with the cards in Apple Contacts: finding the same person twice, putting two together,
//! deleting one, several at once, and card files. All of it only on a press, and what changes a card can be undone.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use rune::{El, FileDialogOptions, PopupItem, PopupMenu, TextEdit, Tx, col, icon, row, text};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::{App, LIST, Page, plural};
use crate::book::{Contact, REFUSED, digits, helper};
use crate::pages::{button, group, soft};
use crate::theme::{Theme, font, icons, leaded};
use crate::ui::avatar;

/// How the list is put in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    First,
    Last,
    Heard,
}

impl Order {
    const ALL: [(Self, &'static str, &'static str); 3] = [(Self::First, "first", "By First Name"), (Self::Last, "last", "By Last Name"), (Self::Heard, "heard", "By Last Heard From")];

    pub fn of(word: &str) -> Self {
        Self::ALL.iter().find(|(_, w, _)| *w == word).map_or(Self::First, |o| o.0)
    }
}

/// A card file that was opened, and who's in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brought {
    pub file: String,
    pub cards: Vec<Coming>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Coming {
    pub card: Contact,
    /// The card as the file has it, picture and all.
    pub raw: Value,
    #[serde(skip)]
    pub added: bool,
}

/// Words without capitals or accents, so José is found by jose.
pub fn plain(s: &str) -> String {
    let low = s.to_lowercase();
    if low.is_ascii() {
        return low;
    }
    low.chars().flat_map(|c| {
        let (one, two) = match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => ('a', None),
            'æ' => ('a', Some('e')),
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => ('c', None),
            'ď' | 'đ' | 'ð' => ('d', None),
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => ('e', None),
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => ('g', None),
            'ĥ' | 'ħ' => ('h', None),
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => ('i', None),
            'ķ' => ('k', None),
            'ĺ' | 'ļ' | 'ľ' | 'ł' => ('l', None),
            'ñ' | 'ń' | 'ņ' | 'ň' => ('n', None),
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => ('o', None),
            'œ' => ('o', Some('e')),
            'ŕ' | 'ř' => ('r', None),
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => ('s', None),
            'ß' => ('s', Some('s')),
            'ţ' | 'ť' | 'ț' => ('t', None),
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => ('u', None),
            'ŵ' => ('w', None),
            'ý' | 'ÿ' | 'ŷ' => ('y', None),
            'ź' | 'ż' | 'ž' => ('z', None),
            // An accent typed after its letter.
            '\u{300}'..='\u{36f}' => return [None, None].into_iter().flatten(),
            c => (c, None),
        };
        [Some(one), two].into_iter().flatten()
    }).collect()
}

/// The last ten digits of a number, without an extension, which is enough to tell two apart.
pub fn tail(number: &str) -> String {
    let d = digits(number.to_lowercase().split(['x', ',', ';', '#']).next().unwrap_or_default());
    d[d.len().saturating_sub(10)..].to_string()
}

/// Whether two cards that have something in common are the same person. Two people at one address aren't, and
/// neither is a company and someone who works there.
fn are_one(a: &Contact, b: &Contact) -> bool {
    if a.birthday.zip(b.birthday).is_some_and(|(x, y)| (x.month, x.day) != (y.month, y.day)) {
        return false;
    }
    let of = |c: &Contact| (plain(c.given.trim()), plain(c.family.trim()));
    let ((ag, af), (bg, bf)) = (of(a), of(b));
    let bare = |c: &Contact, g: &str, f: &str| g.is_empty() && f.is_empty() && c.nick.is_empty() && c.company.is_empty();
    if (ag.is_empty() && af.is_empty()) || (bg.is_empty() && bf.is_empty()) {
        let shares = points(a).iter().any(|p| points(b).contains(p));
        let company = ag.is_empty() && af.is_empty() && bg.is_empty() && bf.is_empty() && !a.company.is_empty() && plain(&a.company) == plain(&b.company);
        return shares && (bare(a, &ag, &af) || bare(b, &bg, &bf) || company);
    }
    if ag == bg && af == bf {
        // One name alone could be anyone, unless they can be reached the same way.
        return !(ag.is_empty() || af.is_empty()) || points(a).iter().any(|p| points(b).contains(p));
    }
    ag == bg && (af.is_empty() || bf.is_empty()) && points(a).iter().any(|p| points(b).contains(p))
}

/// The ways to reach someone, in a form that can be compared.
fn points(c: &Contact) -> Vec<String> {
    c.emails.iter().map(|e| e.value.to_lowercase()).chain(c.phones.iter().map(|p| tail(&p.value)).filter(|t| t.len() >= 7)).collect()
}

/// The cards that look like the same person, by where they are in the list. The fullest one comes first.
pub fn doubles(all: &[Contact]) -> Vec<Vec<usize>> {
    let mut near: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, c) in all.iter().enumerate() {
        for p in points(c).into_iter().chain([format!("name {} {}", plain(c.given.trim()), plain(c.family.trim()))]).collect::<BTreeSet<_>>() {
            near.entry(p).or_default().push(i);
        }
    }
    let mut of: Vec<usize> = (0..all.len()).collect();
    fn root(of: &[usize], mut i: usize) -> usize {
        while of[i] != i {
            i = of[i];
        }
        i
    }
    for group in near.values().filter(|g| (2..=12).contains(&g.len())) {
        for (n, a) in group.iter().enumerate() {
            for b in &group[n + 1..] {
                if are_one(&all[*a], &all[*b]) {
                    let (x, y) = (root(&of, *a), root(&of, *b));
                    of[x.max(y)] = x.min(y);
                }
            }
        }
    }
    let mut sets: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..all.len() {
        sets.entry(root(&of, i)).or_default().push(i);
    }
    // Everyone in a set has to be the same as everyone else in it, or a name in the middle would join two people.
    let mut out: Vec<Vec<usize>> = sets.into_values().filter(|s| s.len() > 1 && s.iter().enumerate().all(|(n, a)| s[n + 1..].iter().all(|b| are_one(&all[*a], &all[*b])))).collect();
    let full = |c: &Contact| c.emails.len() + c.phones.len() + c.places.len() + usize::from(!c.company.is_empty()) + usize::from(c.birthday.is_some()) + usize::from(!c.family.is_empty());
    for s in &mut out {
        s.sort_by_key(|i| (std::cmp::Reverse(full(&all[*i])), *i));
    }
    out.sort_by_key(|s| all[s[0]].name().to_lowercase());
    out
}

/// A card for someone who's only in the mail, the way card files are written.
fn written(name: &str, address: &str) -> String {
    let safe = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(['\r', '\n'], " ");
    let (given, family) = name.split_once(' ').unwrap_or((name, ""));
    format!("BEGIN:VCARD\r\nVERSION:3.0\r\nN:{};{};;;\r\nFN:{}\r\nEMAIL;TYPE=INTERNET:{}\r\nEND:VCARD\r\n", safe(family), safe(given), safe(name), safe(address))
}

impl App {
    /// Has Contacts do something, off to the side.
    fn ask_contacts(&mut self, what: &'static str, said: Vec<u8>, then: impl FnOnce(&mut Self, Result<Vec<u8>, i32>, &mut Tx) + Send + 'static) {
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let out = helper(what, Some(said));
            handle.update(move |s, tx| then(s, out, tx));
        });
    }

    fn not_taken(&mut self, why: i32) {
        self.say(match why {
            7 => REFUSED,
            11 => "That card isn’t in Contacts any more",
            12 => "There are no cards in that file",
            _ => "Contacts didn’t take that. Nothing was changed",
        });
    }

    // Order and favorites

    pub fn read_ways(&mut self) {
        self.book.order = Order::of(&self.store.setting("people order").unwrap_or_default());
        self.book.stars = self.store.setting("people stars").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    }

    pub fn order_people(&mut self, word: &str, tx: &mut Tx) {
        self.store.set_setting("people order", word).ok();
        self.book.order = Order::of(word);
        self.list_book();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }

    /// Whether someone's a favorite, by any of their addresses.
    pub fn is_star(&self, key: &str) -> bool {
        !self.book.stars.is_empty() && (self.book.stars.iter().any(|s| s == key) || self.book.same(key).any(|a| self.book.stars.contains(&a)))
    }

    /// Makes people favorites, or takes them off.
    pub fn star(&mut self, keys: &[String], on: bool) {
        let was = self.book.stars.clone();
        for k in keys {
            let all: Vec<String> = self.book.same(k).chain([k.clone()]).collect();
            self.book.stars.retain(|s| !all.contains(s));
            if on {
                self.book.stars.push(k.clone());
            }
        }
        self.keep_stars();
        let who = match keys { [one] => self.called(one), _ => format!("{} people", keys.len()) };
        let said = if on { format!("{who} at the top now") } else { format!("{who} back among everyone") };
        self.did(if on { "Added a favorite" } else { "Took off a favorite" }, move |s, _| {
            s.book.stars = was;
            s.keep_stars();
        });
        self.done(&said);
    }

    fn keep_stars(&mut self) {
        self.store.set_setting("people stars", &serde_json::to_string(&self.book.stars).unwrap_or_default()).ok();
        self.list_book();
    }

    /// What can be done with the whole list.
    pub fn people_menu(&mut self, tx: &mut Tx) {
        let menu = Order::ALL.iter().fold(PopupMenu::new(), |m, (o, w, name)| m.item(PopupItem::new(*w, *name).checked(self.book.order == *o))).separator()
            .item(PopupItem::new("open", "Open a Card File…"));
        let menu = if self.book.all.is_empty() { menu } else { menu.item(PopupItem::new("save", "Save All Contacts as a File…")) };
        tx.popup_menu(menu, "people-more", |s: &mut Self, picked, tx| match picked {
            Some("open") => s.pick_card_file(tx),
            Some("save") => {
                let all = s.book.all.iter().map(|c| format!("card {}", c.id)).collect();
                s.save_cards(all);
            }
            Some(way) => s.order_people(way, tx),
            None => {}
        });
    }

    // Several at once

    /// Picks someone besides who's picked, or everyone up to them.
    pub fn pick_more(&mut self, key: &str, through: bool, tx: &mut Tx) {
        if !self.may_leave(Some(key.into())) {
            return;
        }
        if self.book.several.is_empty() && let Some(one) = self.book.picked.clone() {
            self.book.several.insert(one.clone());
            self.book.anchor = Some(one);
        }
        let at = |k: &str| self.book.people.iter().position(|e| e.key == k);
        if through && let Some((a, b)) = self.book.anchor.as_deref().and_then(at).zip(at(key)) {
            let run: Vec<String> = self.book.people[a.min(b)..=a.max(b)].iter().map(|e| e.key.clone()).collect();
            self.book.several.extend(run);
        } else if !self.book.several.remove(key) {
            self.book.several.insert(key.into());
            self.book.anchor = Some(key.into());
        }
        self.book.brought = None;
        tx.blur();
    }

    /// Their names and the address to write each at, without those who have none.
    fn addressed(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|k| {
            let a = if k.starts_with("card ") { self.book.of(k)?.emails.first()?.value.clone() } else { k.clone() };
            Some((self.called(k), a))
        }).collect()
    }

    pub fn write_several(&mut self, tx: &mut Tx) {
        let all: Vec<String> = self.book.several.iter().cloned().collect();
        let to: Vec<String> = self.addressed(&all).into_iter().map(|(n, a)| if n.contains('@') { a } else { format!("\"{}\" <{a}>", n.replace('"', "")) }).collect();
        if to.is_empty() {
            return self.say("None of them have an email address");
        }
        self.write_new(tx);
        if let Some(w) = &mut self.writing {
            w.to = TextEdit::new(to.join(", "));
            tx.focus("subject", false);
        }
        self.book.several.clear();
    }

    /// Puts everyone picked in a group.
    fn group_several(&mut self, i: usize) {
        let all: Vec<String> = self.book.several.iter().cloned().collect();
        let who: Vec<String> = self.addressed(&all).into_iter().map(|(_, a)| a.to_lowercase()).collect();
        let was = self.people.circles.clone();
        let Some(c) = self.people.circles.get_mut(i) else { return };
        let new: Vec<String> = who.into_iter().filter(|w| !c.who.contains(w)).collect();
        let (n, name) = (new.len(), c.name.clone());
        c.who.extend(new);
        self.keep_circles();
        self.did(&format!("Added to {name}"), move |s, _| {
            s.people.circles = was;
            s.keep_circles();
        });
        self.book.several.clear();
        self.done(&format!("Added {n} to {name}"));
    }

    // Cards

    /// Deletes cards from Contacts. They can be put back while Letters is open.
    pub fn drop_cards(&mut self, ids: Vec<String>, name: String) {
        let said = json!({"ids": ids}).to_string().into_bytes();
        self.ask_contacts("card-drop", said, move |s, out, _| match out.map(|o| serde_json::from_slice::<Value>(&o).unwrap_or_default()) {
            Ok(v) => {
                let was = v["was"].clone();
                (s.book.edit, s.book.picked) = (None, None);
                s.did(&format!("Deleted {name} from Contacts"), move |s, _| s.put_back(was, Vec::new(), "Back in Contacts".into()));
                s.done(&format!("Deleted {name} from Contacts"));
                s.read_book();
            }
            Err(n) => s.not_taken(n),
        });
    }

    /// Puts cards in Contacts the way they were, in place of others.
    fn put_back(&mut self, was: Value, drop: Vec<String>, done: String) {
        self.ask_contacts("card-back", json!({"was": was, "drop": drop}).to_string().into_bytes(), move |s, out, _| match out {
            Ok(_) => {
                s.book.picked = None;
                s.say(&done);
                s.read_book();
            }
            Err(n) => s.not_taken(n),
        });
    }

    /// Puts cards into the first of them.
    pub fn merge_cards(&mut self, ids: Vec<String>) {
        let [keep, drop @ ..] = ids.as_slice() else { return };
        if drop.is_empty() {
            return;
        }
        let name = self.book.of(&format!("card {keep}")).map(Contact::name).unwrap_or_default();
        self.ask_contacts("card-merge", json!({"keep": keep, "drop": drop}).to_string().into_bytes(), move |s, out, _| match out.map(|o| serde_json::from_slice::<Value>(&o).unwrap_or_default()) {
            Ok(v) => {
                let (was, one) = (v["was"].clone(), v["id"].as_str().unwrap_or_default().to_string());
                s.book.several.clear();
                s.did(&format!("Merged {name}"), move |s, _| s.put_back(was, vec![one], "They’re separate cards again".into()));
                s.done(&format!("{name} is one card now"));
                s.read_book();
            }
            Err(n) => s.not_taken(n),
        });
    }

    /// Looks for the same person on more than one card.
    pub fn find_doubles(&mut self) {
        let no: HashSet<String> = self.store.setting("people apart").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        self.book.doubles = doubles(&self.book.all).into_iter().map(|s| s.into_iter().map(|i| self.book.all[i].id.clone()).collect::<Vec<_>>()).filter(|s| !no.contains(&apart(s))).collect();
    }

    /// Leaves some cards apart, for good.
    pub fn keep_apart(&mut self, ids: &[String]) {
        let was = self.store.setting("people apart").unwrap_or_default();
        let mut no: Vec<String> = serde_json::from_str(&was).unwrap_or_default();
        no.push(apart(ids));
        self.store.set_setting("people apart", &serde_json::to_string(&no).unwrap_or_default()).ok();
        self.find_doubles();
        self.did_settings("Kept two cards apart", vec![("people apart", was)], |s, _| s.find_doubles());
        self.done("They won’t be brought up again");
    }

    // Card files

    /// Writes people to a card file, which Contacts and most other apps can open.
    pub fn save_cards(&mut self, keys: Vec<String>) {
        let ids: Vec<String> = keys.iter().filter_map(|k| self.book.of(k)).map(|c| c.id.clone()).collect();
        let rest: String = keys.iter().filter(|k| self.book.of(k).is_none()).map(|k| written(&self.called(k), k)).collect();
        let name = match keys.as_slice() { [one] => format!("{}.vcf", self.called(one).replace(['/', ':'], " ")), _ => "Contacts.vcf".into() };
        let n = keys.len();
        let asks = move |all: Vec<u8>, tx: &mut Tx| {
            let options = FileDialogOptions { title: "Save a card file".into(), file_name: Some(name), ..FileDialogOptions::default() }.filter("Card File", &["vcf"]);
            tx.save_file(options, move |s: &mut Self, picked, _| if let Ok(Some(f)) = picked {
                s.say(&match std::fs::write(&f, &all) {
                    Ok(()) => format!("Saved {} to {}", plural(n, "card"), f.file_name().unwrap_or_default().to_string_lossy()),
                    Err(_) => "It couldn’t be saved there".into(),
                });
            });
        };
        if ids.is_empty() {
            let Some(handle) = self.handle.clone() else { return };
            return handle.update(move |_, tx| asks(rest.into_bytes(), tx));
        }
        self.ask_contacts("card-file", json!({"ids": ids}).to_string().into_bytes(), move |s, out, tx| match out {
            Ok(mut all) => {
                all.extend(rest.into_bytes());
                asks(all, tx);
            }
            Err(n) => s.not_taken(n),
        });
    }

    fn pick_card_file(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Open a card file".into(), ..FileDialogOptions::default() }.filter("Card File", &["vcf", "vcard"]);
        tx.open_file(options, |s: &mut Self, picked, _| if let Ok(Some(f)) = picked { s.bring_file(&f) });
    }

    fn bring_file(&mut self, f: &Path) {
        let small = f.metadata().is_ok_and(|m| m.len() < 64 << 20);
        match small.then(|| std::fs::read(f).ok()).flatten() {
            Some(b) => self.bring_cards(f.file_name().unwrap_or_default().to_string_lossy().into(), b),
            None => self.say("That file couldn’t be read"),
        }
    }

    /// Shows who's in a card file, to add or not. Nothing goes into Contacts by itself.
    pub fn bring_cards(&mut self, file: String, bytes: Vec<u8>) {
        self.ask_contacts("card-read", bytes, move |s, out, tx| {
            #[derive(Default, Deserialize)]
            #[serde(default)]
            struct Told {
                cards: Vec<Coming>,
            }
            match out.map(|o| serde_json::from_slice::<Told>(&o).unwrap_or_default().cards) {
                Ok(cards) if !cards.is_empty() => {
                    if s.page != Page::Folk {
                        s.open_folk(tx);
                    }
                    if s.may_leave(None) {
                        s.book.several.clear();
                        s.book.brought = Some(Brought { file, cards });
                    }
                }
                Ok(_) => s.not_taken(12),
                Err(n) => s.not_taken(n),
            }
        });
    }

    /// Adds cards from the file that's open.
    pub fn take_cards(&mut self, which: Vec<usize>) {
        let Some(b) = &self.book.brought else { return };
        let which: Vec<usize> = which.into_iter().filter(|i| b.cards.get(*i).is_some_and(|c| !c.added)).collect();
        if which.is_empty() {
            return;
        }
        let was: Vec<Value> = which.iter().map(|i| b.cards[*i].raw.clone()).collect();
        let what = match which.as_slice() { [one] => b.cards[*one].card.name(), _ => plural(which.len(), "card") };
        self.ask_contacts("card-back", json!({"was": was}).to_string().into_bytes(), move |s, out, _| match out.map(|o| serde_json::from_slice::<Value>(&o).unwrap_or_default()) {
            Ok(v) => {
                for i in which {
                    if let Some(c) = s.book.brought.as_mut().and_then(|b| b.cards.get_mut(i)) {
                        c.added = true;
                    }
                }
                s.store.set_setting("contacts", "on").ok();
                let ids: Vec<String> = serde_json::from_value(v["ids"].clone()).unwrap_or_default();
                s.did(&format!("Added {what} to Contacts"), move |s, _| {
                    s.ask_contacts("card-drop", json!({"ids": ids}).to_string().into_bytes(), |s, out, _| match out {
                        Ok(_) => s.read_book(),
                        Err(n) => s.not_taken(n),
                    });
                });
                s.done(&format!("Added {what} to Contacts"));
                s.read_book();
            }
            Err(n) => s.not_taken(n),
        });
    }

    /// Whether someone in a card file is in Contacts already.
    fn is_here(&self, c: &Contact) -> bool {
        c.emails.iter().any(|e| self.book.of(&e.value).is_some()) || self.book.all.iter().any(|x| are_one(x, c))
    }
}

/// How a set of cards is remembered.
fn apart(ids: &[String]) -> String {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.join(" ")
}

// What it looks like

/// The same person on more than one card, above the rest of People.
pub fn twice(app: &App, t: &Theme, hair: f32) -> Option<El> {
    let sets = &app.book.doubles;
    sets.first()?;
    let lines = sets.iter().take(8).enumerate().map(|(i, ids)| {
        let all: Vec<&Contact> = ids.iter().filter_map(|id| app.book.of(&format!("card {id}"))).collect();
        let name = all.first().map(|c| c.name()).unwrap_or_default();
        let (emails, phones): (HashSet<String>, HashSet<String>) = (all.iter().flat_map(|c| &c.emails).map(|e| e.value.to_lowercase()).collect(), all.iter().flat_map(|c| &c.phones).map(|p| tail(&p.value)).collect());
        let mut has = vec![format!("{} cards", all.len())];
        if !phones.is_empty() { has.push(plural(phones.len(), "number")) }
        if !emails.is_empty() { has.push(format!("{} address{}", emails.len(), if emails.len() == 1 { "" } else { "es" })) }
        let (key, merge, keep) = (app.book.key(all.first().copied().unwrap_or(&Contact::default())), ids.clone(), ids.clone());
        row().key(format!("twice-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
            .child(avatar(app, &key, &name, false, 30.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                .child(text(has.join(" · ")).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
            .child(button(t, &format!("twice-no-{i}"), "Not the Same", false).on_press(move |s: &mut App| s.keep_apart(&keep)))
            .child(button(t, &format!("twice-merge-{i}"), "Merge", true).label(format!("Merge the cards for {name}")).on_press(move |s: &mut App| s.merge_cards(merge.clone())))
    }).collect();
    Some(col().w_full().gap(10.0).child(crate::pages::title(t, &icons::PEOPLE, "The same person twice?")).child(group(t, hair, lines))
        .child(soft(t, "Merging puts every number, address and date on one card in Apple Contacts, and Undo makes them separate again. Apple keeps the notes field there from other apps, so a note on the second card would be lost for good. If one has a note you want, merge those two in Contacts.")))
}

/// Several people picked, and what can be done with them.
pub fn several(app: &App, t: &Theme, hair: f32) -> El {
    let keys: Vec<String> = app.book.several.iter().cloned().collect();
    let cards: Vec<String> = keys.iter().filter_map(|k| app.book.of(k)).map(|c| c.id.clone()).collect();
    let (stars, files) = (keys.clone(), keys.clone());
    let all_stars = keys.iter().all(|k| app.is_star(k));
    let n = keys.len();
    col().w_full().gap(12.0)
        .child(text(if n == 1 { "1 person picked".to_string() } else { format!("{n} people picked") }).role("heading").font(font(22.0, 700.0)).color(t.text))
        .child(row().w_full().gap(8.0).flex_wrap()
            .child(button(t, "several-write", "Write to Them", true).on_press(|s: &mut App, tx: &mut Tx| s.write_several(tx)))
            .child(button(t, "several-group", "Add to a Group…", false).on_press(|s: &mut App, tx: &mut Tx| {
                if s.people.circles.is_empty() {
                    return s.say("Name a group first. Press People at the top to make one");
                }
                let menu = s.people.circles.iter().enumerate().fold(PopupMenu::new(), |m, (i, c)| m.item(PopupItem::new(i.to_string(), c.name.clone())));
                tx.popup_menu(menu, "several-group", |s: &mut App, picked, _| if let Some(i) = picked.and_then(|p| p.parse().ok()) { s.group_several(i) });
            }))
            .child(button(t, "several-star", if all_stars { "Not Favorites" } else { "Make Favorites" }, false).on_press(move |s: &mut App| {
                s.star(&stars, !all_stars);
                s.book.several.clear();
            }))
            .child(button(t, "several-save", "Save as a Card File…", false).on_press(move |s: &mut App| s.save_cards(files.clone())))
            .children((cards.len() > 1 && cards.len() == n).then(|| {
                let ids = cards.clone();
                button(t, "several-merge", "Merge Into One…", false).on_press(move |s: &mut App, tx: &mut Tx| {
                    let (ids, n) = (ids.clone(), ids.len());
                    let keep = s.book.of(&format!("card {}", ids[0])).map(Contact::name).unwrap_or_default();
                    tx.popup_menu(PopupMenu::new().item(PopupItem::new("yes", format!("Merge {n} Cards Into {keep}"))), "several-merge", move |s: &mut App, picked, _| if picked.is_some() { s.merge_cards(ids) });
                })
            }))
            .child(button(t, "several-none", "Let Go", false).on_press(|s: &mut App| s.book.several.clear())))
        .child(group(t, hair, keys.iter().take(60).enumerate().map(|(i, k)| {
            let (name, key) = (app.called(k), k.clone());
            row().w_full().px(14.0).py(8.0).gap(12.0).items_center()
                .child(avatar(app, k, &name, false, 28.0))
                .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().grow(1.0).min_w(0.0))
                .child(row().key(format!("several-drop-{i}")).role("button").label(format!("Take out {name}")).focusable(true).size(26.0, 26.0).center().radius(6.0).hover(t.hover).child(icon(&icons::CLOSE, 13.0).color(t.soft)).on_press(move |s: &mut App| { s.book.several.remove(&key); }))
        }).collect()))
        .child(soft(t, "⌘-press adds one, and ⇧-press everyone in between."))
}

/// Who's in a card file.
pub fn brought(app: &App, t: &Theme, b: &Brought, hair: f32) -> El {
    let left: Vec<usize> = b.cards.iter().enumerate().filter(|(_, c)| !c.added && !app.is_here(&c.card)).map(|(i, _)| i).collect();
    let n = left.len();
    col().w_full().gap(12.0)
        .child(text(b.file.clone()).role("heading").font(font(22.0, 700.0)).color(t.text).truncate().w_full())
        .child(text(format!("{} in this file. Nothing’s added to Contacts until you press Add.", plural(b.cards.len(), "card"))).font(leaded(13.5, 400.0, 20.0)).color(t.soft).wrap().w_full())
        .child(group(t, hair, b.cards.iter().take(200).enumerate().map(|(i, c)| {
            let about: Vec<String> = c.card.emails.iter().chain(&c.card.phones).map(|l| l.value.clone()).take(3).collect();
            let name = c.card.name();
            let here = app.is_here(&c.card);
            row().key(format!("brought-{i}")).w_full().px(14.0).py(10.0).gap(12.0).items_center()
                .child(avatar(app, c.card.emails.first().map_or("", |e| e.value.as_str()), &name, false, 32.0))
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(name.clone()).font(font(13.5, 600.0)).color(t.text).truncate().w_full())
                    .child(text(about.join(" · ")).font(font(12.5, 400.0)).color(t.soft).truncate().w_full()))
                .child(if c.added { text("Added").font(font(12.5, 600.0)).color(t.soft) } else if here { text("In Contacts").font(font(12.5, 600.0)).color(t.soft) } else {
                    button(t, &format!("brought-add-{i}"), "Add", true).label(format!("Add {name}")).on_press(move |s: &mut App| s.take_cards(vec![i]))
                })
        }).collect()))
        .child(row().gap(8.0)
            .children((n > 1).then(|| button(t, "brought-all", &format!("Add All {n}"), true).on_press(move |s: &mut App| s.take_cards(left.clone()))))
            .child(button(t, "brought-done", "Done", false).on_press(|s: &mut App| s.book.brought = None)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{Born, Line};

    fn who(id: &str, given: &str, family: &str, emails: &[&str], phones: &[&str]) -> Contact {
        let line = |v: &&str| Line { value: (*v).into(), ..Line::default() };
        Contact { id: id.into(), given: given.into(), family: family.into(), emails: emails.iter().map(line).collect(), phones: phones.iter().map(line).collect(), ..Contact::default() }
    }

    #[test]
    fn accents_and_extensions_do_not_get_in_the_way() {
        assert_eq!((plain("José Núñez"), plain("Øyvind Strauß"), plain("Jose\u{301}")), ("jose nunez".into(), "oyvind strauss".into(), "jose".into()));
        assert_eq!(tail("+1 (480) 555-0118 x22"), tail("480.555.0118"));
        assert_eq!((tail("480-555-0118 ext. 7"), tail("")), ("4805550118".into(), String::new()));
    }

    #[test]
    fn only_the_same_person_is_found_twice() {
        let ids = |all: &[Contact]| doubles(all).into_iter().map(|s| s.into_iter().map(|i| all[i].id.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
        // The same name, and the fuller card first.
        assert_eq!(ids(&[who("a", "Priya", "Raman", &[], &["480 555 0118"]), who("b", "priya", "Raman", &["p@x.test"], &["(480) 555-0118", "1"])]), [["b", "a"]]);
        // Half a name with the same number is them too, and so is a card with no name.
        assert_eq!(ids(&[who("a", "Priya", "Raman", &["p@x.test"], &["480 555 0118"]), who("b", "Priya", "", &["P@X.test"], &[])]), [["a", "b"]]);
        assert_eq!(ids(&[who("a", "Priya", "Raman", &["p@x.test"], &["480 555 0118"]), who("b", "", "", &["p@x.test"], &[])]), [["a", "b"]]);
        // Two people who share an address or a phone aren't, nor are a company and someone at it, nor two with one first name.
        assert!(ids(&[who("a", "Dana", "Hale", &["hales@x.test"], &["480 555 0118"]), who("b", "Marcus", "Hale", &["hales@x.test"], &["480 555 0118"])]).is_empty());
        assert!(ids(&[Contact { company: "Northfork".into(), ..who("a", "", "", &[], &["480 555 0118"]) }, who("b", "Priya", "Raman", &[], &["480 555 0118"])]).is_empty());
        assert!(ids(&[who("a", "Dana", "", &["a@x.test"], &[]), who("b", "Dana", "", &["b@x.test"], &[])]).is_empty());
        // Nor two of a name born on different days.
        let born = |c: Contact, day| Contact { birthday: Some(Born { month: 3, day, year: 0 }), ..c };
        assert!(ids(&[born(who("a", "John", "Smith", &[], &[]), 1), born(who("b", "John", "Smith", &[], &[]), 2)]).is_empty());
        // Half a name between two people joins neither.
        assert!(ids(&[who("a", "Ann", "Lee", &["x@x.test"], &[]), who("b", "Ann", "", &["x@x.test", "y@x.test"], &[]), who("c", "Ann", "Ito", &["y@x.test"], &[])]).is_empty());
    }

    #[test]
    fn a_name_cannot_write_lines_of_its_own_in_a_card_file() {
        let s = written("Eve\r\nTEL:911; Inc", "e@x.test");
        assert_eq!(s.lines().count(), 6, "{s}");
        assert!(s.contains("FN:Eve  TEL:911\\; Inc"));
    }
}
