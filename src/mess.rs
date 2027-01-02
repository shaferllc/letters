//! What a list is divided into, each with its own color: the kinds of mail in the inbox, and the folders in Junk.

use std::collections::{HashMap, HashSet};

use rune::{Color, Icon, PopupItem, PopupMenu, Tx};

use crate::app::{App, Shelf};
use crate::sorts::Sort;
use crate::store::{Mail, Store};
use crate::theme::{Theme, icons};

/// A folder in Junk. They're only here: a mail service has one junk folder, and empties it itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mess {
    Scams,
    Dating,
    Money,
    Health,
    Selling,
    Lists,
    Blocked,
    Rest,
}

const SCAMS: &[&str] = &[
    "verify your", "account has been", "account will be", "unusual activity", "confirm your identity", "you have won", "you've won", "you won", "claim your", "claim it", "winner", "wire transfer",
    "gift card", "bitcoin", "crypto", "final warning", "final notice", "payment declined", "update your payment", "call us immediately", "remote access", "parcel is waiting", "package is waiting",
    "delivery failed", "storage is full", "account suspended", "suspended", "inheritance", "beneficiary", "lottery", "toll", "unpaid", "refund is ready", "password expires",
];
const DATING: &[&str] = &[
    "she's looking", "she is looking", "near you", "nearby", "singles", "wants to meet", "meet tonight", "hookup", "hook up", "naughty", "private photos", "dating", "lonely", "flirt", "real conversation", "adult",
];
const MONEY: &[&str] = &[
    "loan", "funding", "line of credit", "credit score", "credit card", "insurance", "mortgage", "refinance", "debt", "interest rate", "retirement", "annuity", "invest", "stocks", "trading", "wealth", "cash advance", "payday",
    "pre-approved", "preapproved", "you qualify", "tax relief", "coverage", "premiums",
];
const HEALTH: &[&str] = &[
    "lose weight", "weight loss", "miracle", "keto", "supplement", "pills", "blood sugar", "blood pressure", "diabetes", "joint pain", "back pain", "knee", "neuropathy", "hearing", "vision", "memory loss", "prostate", "testosterone",
    "belly fat", "doctors", "remedy", "cure", "detox", "medicare",
];
const SELLING: &[&str] = &[
    "first page of", "backlink", "seo", "rank", "web design", "your website", "leads", "quote for", "warranty", "solar", "roof", "windows", "gutter", "bath", "free gift", "save", "clearance", "last chance", "ends tonight",
    "limited time", "exclusive", "free shipping", "hurry", "shop", "casino", "free spins", "bonus", "% off", "discount", "deal", "sale", "offer",
];

impl Mess {
    pub const EACH: [Self; 8] = [Self::Scams, Self::Dating, Self::Money, Self::Health, Self::Selling, Self::Lists, Self::Blocked, Self::Rest];

    pub fn name(self) -> &'static str {
        match self {
            Self::Scams => "Scams and Fakes",
            Self::Dating => "Dating",
            Self::Money => "Loans and Money",
            Self::Health => "Cures and Diets",
            Self::Selling => "Sales Pitches",
            Self::Lists => "Mailing Lists",
            Self::Blocked => "Blocked",
            Self::Rest => "Everything Else",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Scams => "scams",
            Self::Dating => "dating",
            Self::Money => "money",
            Self::Health => "health",
            Self::Selling => "selling",
            Self::Lists => "lists",
            Self::Blocked => "blocked",
            Self::Rest => "rest",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        Self::EACH.into_iter().find(|m| m.word() == word)
    }

    /// What a message in junk is, by its words and by what the filter held against it.
    fn guess(m: &Mail, why: &str) -> Option<Self> {
        let text = format!("{} {}", m.subject, m.snippet).to_lowercase().replace('’', "'");
        // Whole words, or a "toll" is found in every "stollen".
        let says = |all: &[&str]| all.iter().any(|w| text.match_indices(w).any(|(i, _)| {
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            // A short one has to end there too, or Seoul is about search engines.
            (edge(text[..i].chars().next_back()) || w.starts_with('%')) && (w.len() > 4 || edge(text[i + w.len()..].chars().next()))
        }));
        let why = why.to_lowercase();
        Some(if ["calls itself", "its name says", "may not really be"].iter().any(|w| why.contains(w)) || says(SCAMS) {
            Self::Scams
        } else if why.contains("dating") || says(DATING) {
            Self::Dating
        } else if says(HEALTH) {
            Self::Health
        } else if says(MONEY) {
            Self::Money
        } else if says(SELLING) {
            Self::Selling
        } else if m.bulk {
            Self::Lists
        } else {
            return None;
        })
    }
}

/// What a part of a list is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    People,
    Invites,
    Sort(Sort),
    Mess(Mess),
}

impl Kind {
    /// Where it comes in the list: what needs someone first, and what's only selling last.
    pub fn rank(self) -> i64 {
        match self {
            Self::People => 0,
            Self::Invites => 1,
            Self::Sort(Sort::Own(_)) => 2,
            Self::Sort(Sort::SignIns) => 3,
            Self::Sort(Sort::Bills) => 4,
            Self::Sort(Sort::Orders) => 5,
            Self::Sort(Sort::Deliveries) => 6,
            Self::Sort(Sort::Travel) => 7,
            Self::Sort(Sort::Systems) => 8,
            Self::Sort(Sort::Updates) => 9,
            Self::Sort(Sort::Social) => 10,
            Self::Sort(Sort::Letters) => 11,
            Self::Sort(Sort::Offers) => 12,
            Self::Mess(m) => Mess::EACH.iter().position(|x| *x == m).unwrap_or_default() as i64,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::People => "People",
            Self::Invites => "Invites",
            Self::Sort(s) => s.name(),
            Self::Mess(m) => m.name(),
        }
    }

    /// Whether it begins shut, with only its heading showing.
    pub fn is_low(self) -> bool {
        matches!(self, Self::Sort(Sort::Social | Sort::Letters | Sort::Offers))
    }

    /// How many lines it shows before the rest are behind a button.
    pub fn most(self) -> usize {
        if self == Self::People { 8 } else { 4 }
    }

    /// Its color, dark enough to read on light and light enough to read on dark.
    pub fn color(self, t: &Theme) -> Color {
        if let Some((light, dark)) = crate::kinds::color_for(self.name()) {
            return t.readable(Color::srgb(if t.dark { dark } else { light }));
        }
        let (light, dark) = match self {
            Self::People => (0x1d4ed8, 0x7fb0ff),
            Self::Invites => (0x7c3aed, 0xb99cff),
            Self::Sort(Sort::SignIns) | Self::Mess(Mess::Health) => (0x0e7490, 0x5cc8dc),
            Self::Sort(Sort::Bills) | Self::Mess(Mess::Money) => (0x15803d, 0x6bcb8b),
            Self::Sort(Sort::Orders) => (0x854d0e, 0xe3bf4f),
            Self::Sort(Sort::Deliveries) | Self::Mess(Mess::Selling) => (0xc2410c, 0xfb9a6b),
            Self::Sort(Sort::Travel) => (0x0369a1, 0x67bdf0),
            Self::Sort(Sort::Systems) | Self::Mess(Mess::Scams) => (0xb91c1c, 0xff8a85),
            Self::Sort(Sort::Updates) | Self::Mess(Mess::Rest) => (0x475569, 0xa3b0c2),
            Self::Sort(Sort::Social) | Self::Mess(Mess::Dating) => (0xbe185d, 0xf58bbb),
            Self::Sort(Sort::Letters) | Self::Mess(Mess::Lists) => (0x4338ca, 0xa0a4ff),
            Self::Sort(Sort::Offers) => (0xa21caf, 0xe48cf0),
            Self::Mess(Mess::Blocked) => (0x854d0e, 0xe3bf4f),
            // One's own has a color that goes by its name, so it's the same each time.
            Self::Sort(Sort::Own(name)) => [(0x0f766e, 0x5fd0c0), (0x4d7c0f, 0xa7d05c), (0x9a3412, 0xf3a57c), (0x6d28d9, 0xc3a6ff)][name.bytes().map(usize::from).sum::<usize>() % 4],
        };
        t.readable(Color::srgb(if t.dark { dark } else { light }))
    }

    pub fn icon(self) -> &'static Icon {
        if let Some(i) = crate::kinds::icon_for(self.name()) {
            return i;
        }
        match self {
            Self::People => &icons::PEOPLE,
            Self::Invites => &icons::CALENDAR,
            Self::Sort(s) => crate::ui::sort_icon(s),
            Self::Mess(Mess::Scams) => &icons::SHIELD,
            Self::Mess(Mess::Dating) => &icons::CHAT,
            Self::Mess(Mess::Money) => &icons::MONEY,
            Self::Mess(Mess::Health) => &icons::SUN,
            Self::Mess(Mess::Selling) => &icons::TAG,
            Self::Mess(Mess::Lists) => &icons::NEWS,
            Self::Mess(Mess::Blocked) => &icons::BLOCK,
            Self::Mess(Mess::Rest) => &icons::BIN,
        }
    }
}

/// Sorts the inbox into sections for everyone once. Whoever likes another way can go back to it.
pub fn begin(store: &Store) {
    if store.setting("sections begun").is_some() {
        return;
    }
    let mut p = crate::prefs::Prefs::read(store);
    let sections = crate::prefs::Layout { group: "sections".into(), inner: "sender".into(), ..Default::default() };
    (p.layout, p.rest, p.tab) = (sections.clone(), sections, crate::tabs::Tab::All.word().into());
    store.set_setting("prefs", &serde_json::to_string(&p).unwrap_or_default()).ok();
    store.set_setting("sections begun", "yes").ok();
}

impl App {
    /// The folder in Junk a message goes in: where its sender was put, or what it looks like.
    pub fn mess_of(&self, m: &Mail) -> Mess {
        // Whoever was blocked by hand has a place of their own, whatever it is they send.
        if self.is_turned_away(&m.address) { Mess::Blocked } else { self.looks(m) }
    }

    /// What it looks like, whoever it's from.
    pub fn looks(&self, m: &Mail) -> Mess {
        if let Some(x) = self.messes.get(&m.address).and_then(|w| Mess::of(w)) {
            return x;
        }
        // Its words are read once, since there can be thousands.
        let known = *self.mess_known.borrow_mut().entry(m.id).or_insert_with(|| Mess::guess(m, self.suspects.get(&m.id).map_or("", String::as_str)));
        known.unwrap_or(if self.blocked.contains(&m.address) { Mess::Blocked } else { Mess::Rest })
    }

    /// What a row of the list is, for its color.
    pub fn kind_of(&self, r: &crate::app::Row) -> Option<Kind> {
        if self.shelf == Shelf::Junk {
            return r.mess.map(Kind::Mess);
        }
        Some(match (r.sort, r.tab) {
            (Some(s), _) => Kind::Sort(s),
            (None, crate::tabs::Tab::Invites) => Kind::Invites,
            _ => Kind::People,
        })
    }

    /// How many conversations are in each folder in Junk.
    pub fn count_messes(&mut self) {
        let mut all: HashMap<Mess, HashSet<i64>> = HashMap::new();
        for m in &self.junk {
            all.entry(self.mess_of(m)).or_default().insert(m.thread);
        }
        self.mess_counts = Mess::EACH.map(|m| all.get(&m).map_or(0, HashSet::len));
    }

    pub fn open_mess(&mut self, m: Option<Mess>, tx: &mut Tx) {
        if self.shelf != Shelf::Junk || self.page != crate::app::Page::Read {
            self.turn_to(crate::app::Page::Read, tx);
            self.open_junk(tx);
        }
        self.mess = m;
        self.close_reader();
        self.list();
        tx.scroll_to_instant(crate::app::LIST, 0.0, 0.0);
    }

    /// Puts a sender's junk in one folder from now on.
    pub fn put_mess(&mut self, threads: &[i64], to: Mess) {
        let who: HashSet<String> = self.junk.iter().filter(|m| threads.contains(&m.thread)).map(|m| m.address.clone()).collect();
        let was = self.messes.clone();
        self.did("Moved a sender to another Junk folder", move |s, _| {
            s.store.set_setting("junk folders", &serde_json::to_string(&was).unwrap_or_default()).ok();
            s.messes = was;
            s.count_messes();
            s.list();
        });
        for a in who {
            self.messes.insert(a, to.word().into());
        }
        self.store.set_setting("junk folders", &serde_json::to_string(&self.messes).unwrap_or_default()).ok();
        self.count_messes();
        self.list();
        self.done(&format!("In {} from now on", to.name()));
    }

    pub fn kept_messes(store: &Store) -> HashMap<String, String> {
        store.setting("junk folders").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
}

pub fn menu(now: Option<Mess>) -> PopupMenu {
    Mess::EACH.iter().fold(PopupMenu::new(), |m, x| m.item(PopupItem::new(format!("mess {}", x.word()), x.name()).checked(Some(*x) == now)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_goes_in_the_folder_it_belongs_in() {
        let of = |subject: &str, snippet: &str, bulk: bool| Mess::guess(&Mail { subject: subject.into(), snippet: snippet.into(), bulk, ..Mail::default() }, "");
        assert_eq!(of("Final warning", "Verify your account now", true), Some(Mess::Scams));
        assert_eq!(of("She’s looking for you", "", false), Some(Mess::Dating));
        assert_eq!(of("First page of Google", "Guaranteed backlinks", false), Some(Mess::Selling));
        assert_eq!(of("Our January issue", "Stollen and other bakes", true), Some(Mess::Lists));
        assert_eq!((of("Hello", "", false), of("A week in Seoul", "", false)), (None, None));
        assert_eq!(Mess::guess(&Mail::default(), "It calls itself Chase but it’s from a.test"), Some(Mess::Scams));
    }

    #[test]
    fn every_color_can_be_read() {
        let kinds = [Kind::People, Kind::Invites, Kind::Sort(Sort::Own("House")), Kind::Sort(Sort::Own("Clients"))].into_iter().chain(Sort::EACH.map(Kind::Sort)).chain(Mess::EACH.map(Kind::Mess));
        for k in kinds {
            for dark in [false, true] {
                let t = crate::theme::theme(dark);
                assert!(t.reads(k.color(&t)) >= 4.5, "{} {dark}", k.name());
            }
        }
    }
}
