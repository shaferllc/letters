//! Settings as text: all of them as JSON in groups, with a note over each, colored and checked as it's typed, kept a few versions back, and
//! saved to a file that's safe to share or brought in from one.

use std::collections::HashSet;
use std::ops::Range;

use rune::{Align, El, FileDialogOptions, Key, KeyEvent, PopupItem, PopupMenu, Span, TextEdit, Tx, col, el, icon, row, text, text_input};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app::{App, now, plural};
use crate::pages::button;
use crate::prefs::Prefs;
use crate::theme::{Theme, font, icons, leaded};

/// What a setting can be. Each word is as it's typed, then as it's kept.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Yes,
    One(&'static [(&'static str, &'static str)]),
    /// A whole number, from and to.
    Num(i64, i64),
    Words,
    /// A number for each category.
    Each(i64, i64),
    /// How a list is arranged.
    Layout,
}

/// A setting: what it's called here, what it's called where it's kept, what it's for, and what it can be.
pub struct Spec {
    pub key: &'static str,
    pub kept: &'static str,
    pub about: &'static str,
    pub kind: Kind,
}

pub struct Group {
    pub key: &'static str,
    pub about: &'static str,
    pub all: &'static [Spec],
}

const fn one(key: &'static str, kept: &'static str, about: &'static str, kind: Kind) -> Spec {
    Spec { key, kept, about, kind }
}

const SWIPES: Kind = Kind::One(&[("archive", "archive"), ("delete", "delete"), ("read", "mark"), ("snooze", "snooze"), ("nothing", "nothing")]);
/// What a list's arrangement is made of, as typed and as kept.
const LAYOUT: [(&str, &str, &[&str]); 4] = [
    ("groupBy", "group", &["none", "sections", "sender", "company", "category", "day", "effort", "account"]),
    ("thenBy", "inner", &["none", "sender", "company", "category", "day", "effort", "account"]),
    ("groupOrder", "groups", &["newest", "most", "name"]),
    ("order", "order", &["newest", "oldest", "unread", "subject", "name"]),
];

/// Every setting that can be typed, in the groups Settings has.
pub const ALL: [Group; 12] = [
    Group { key: "look", about: "How Letters looks and feels", all: &[
        one("appearance", "theme", "Light, dark, or the same as your Mac", Kind::One(&[("match-mac", "system"), ("light", "light"), ("dark", "dark")])),
        one("colors", "look", "The colors behind everything", Kind::One(&[("standard", ""), ("paper", "paper"), ("midnight", "midnight"), ("desert", "desert"), ("high-contrast", "contrast")])),
        one("accent", "accent", "The color of buttons and what’s picked", Kind::One(&[("blue", ""), ("violet", "violet"), ("pink", "pink"), ("red", "red"), ("orange", "orange"), ("green", "green"), ("teal", "teal"), ("graphite", "graphite")])),
        one("listSize", "density", "How tall the rows in the list are", Kind::One(&[("compact", "compact"), ("comfortable", "comfortable"), ("roomy", "roomy")])),
        one("movement", "motion", "How much moves. Calm keeps only the fades", Kind::One(&[("match-mac", ""), ("full", "all"), ("calm", "none")])),
        one("listWidth", "wide", "How wide the list of mail is", Kind::One(&[("narrow", "narrow"), ("usual", ""), ("wide", "wide")])),
        one("sidebarCounts", "side_counts", "Say how much is in each place in the sidebar", Kind::Yes),
        one("sounds", "sounds", "Soft sounds for sending, archiving and a clear inbox", Kind::Yes),
    ] },
    Group { key: "general", about: "How Letters starts, and where it shows", all: &[
        one("openOnToday", "home", "Open on Today instead of your mail", Kind::Yes),
        one("firstTab", "tab", "The tab your mail opens on", Kind::One(&[("people", "tab-people"), ("invites", "tab-invites"), ("other", "tab-rest"), ("all", "tab-all")])),
        one("weekBesideMail", "strip", "Show your week beside your mail", Kind::Yes),
        one("clock24Hours", "day_long", "17:30 instead of 5:30 PM", Kind::Yes),
        one("weekBeginsMonday", "monday", "The calendar’s weeks begin on Monday", Kind::Yes),
        one("showInMenuBar", "menu_bar", "Keep Letters in the menu bar. This Mac only", Kind::Yes),
        one("menuBarIconMoves", "rings", "Move the icon in the menu bar when mail comes or goes", Kind::Yes),
        one("count", "counts", "What the number in the menu bar counts", Kind::One(&[("people", "people"), ("everything", "all"), ("nothing", "none")])),
        one("countOnDock", "badge", "Show that number on the Dock icon. This Mac only", Kind::Yes),
        one("lookForUpdates", "updates", "Look for new versions. This Mac only", Kind::Yes),
    ] },
    Group { key: "reading", about: "Messages once they’re open", all: &[
        one("textSize", "size", "The size of messages shown as text, in points", Kind::Num(11, 24)),
        one("typeface", "face", "The typeface of messages shown as text", Kind::One(&[("standard", ""), ("serif", "serif"), ("charter", "charter"), ("mono", "mono")])),
        one("markReadWhenOpened", "marks_read", "Mark a message as read when you open it", Kind::Yes),
        one("afterArchiving", "after", "What comes after archiving or deleting", Kind::One(&[("open-next", "next"), ("back-to-list", "list")])),
        one("foldWhatYouRead", "folds", "Fold read messages in long conversations to a line", Kind::Yes),
        one("showPeopleAsDesigned", "designed", "Show people’s mail as designed, not as plain text", Kind::Yes),
        one("darkenDesignedMail", "dark_mail", "Darken newsletters when Letters is dark", Kind::Yes),
    ] },
    Group { key: "list", about: "The list of mail", all: &[
        one("arrangement", "layout", "How your mail is grouped and sorted", Kind::Layout),
        one("otherTabArrangement", "rest", "The same, for the Other tab", Kind::Layout),
        one("groupsStartFolded", "folded", "Groups begin shut", Kind::Yes),
        one("cardsOverMessages", "hats", "A card about a bill, a delivery or a trip is drawn over its message", Kind::Yes),
        one("mapsOnDeliveries", "maps", "A delivery’s card has a map of the city it’s going to, from Apple", Kind::Yes),
        one("showWhatMailIsAbout", "glance", "Bills, codes, packages and files show on each message, to press there", Kind::Yes),
        one("categoryMap", "map", "A map of categories over the Other and All tabs", Kind::Yes),
        one("sidebar", "side_show", "How much of the sidebar shows", Kind::One(&[("full", ""), ("icons", "icons"), ("hidden", "hidden")])),
        one("sidebarWidthInPoints", "side_wide", "How wide the sidebar is, up to 360. 0 is the usual", Kind::Num(0, 360)),
        one("listWidthInPoints", "list_wide", "How wide the list was pulled, up to 640. 0 goes by listWidth", Kind::Num(0, 640)),
        one("hideListWhileReading", "tucks", "The list goes away while a message is open", Kind::Yes),
        one("rememberCategories", "keeps_kinds", "Each mailbox and tab keeps the categories picked on its map", Kind::Yes),
        one("whenPointedAt", "hover", "What shows on a message you point at", Kind::One(&[("icons", "icons"), ("words", "words"), ("nothing", "off")])),
        one("coverWhatYouSaw", "cover", "Put what you’ve seen under a cover", Kind::Yes),
    ] },
    Group { key: "mouse", about: "Pointing, pressing and swiping", all: &[
        one("keysActOnPointed", "points", "Keys act on the message you point at", Kind::Yes),
        one("rightClickOpensWheel", "wheel", "A right-click opens the wheel, not the menu", Kind::Yes),
        one("swipeRight", "right", "What a long swipe to the right does", SWIPES),
        one("swipeLeft", "left", "What a long swipe to the left does", SWIPES),
    ] },
    Group { key: "writing", about: "Before a message goes, and after", all: &[
        one("sendFrom", "from", "The address new messages go from. Empty is your first account", Kind::Words),
        one("secondsToUndo", "wait", "How long a message can be called back", Kind::Num(5, 120)),
        one("daysToWaitForAnswer", "remind", "Say so when no one has answered by then. 0 is never", Kind::Num(0, 60)),
        one("checkBeforeSending", "checks", "Bring up a missing attachment or the wrong account", Kind::Yes),
        one("mentionTone", "tone", "Say when a message may sound sharp or run long", Kind::Yes),
        one("formatting", "rich", "Bold, links and lists while you write", Kind::Yes),
        one("noticePromises", "promises", "Offer a reminder when you promise something", Kind::Yes),
        one("writeFromAnyApp", "anywhere", "The keys that start a message from any app. This Mac only", Kind::One(&[("off", ""), ("ctrl+alt+m", "ctrl+alt+m"), ("ctrl+alt+n", "ctrl+alt+n"), ("ctrl+alt+space", "ctrl+alt+space")])),
    ] },
    Group { key: "notifications", about: "What you’re told about, and when", all: &[
        one("quietAtNight", "quiet", "From 10 PM to 7 AM, only sign-in codes come through", Kind::Yes),
        one("copySignInCodes", "copies_codes", "Copy a new sign-in code by itself", Kind::Yes),
    ] },
    Group { key: "categories", about: "Mail that isn’t from people. Each has a number by category, such as \"orders\": 7", all: &[
        one("daysToKeep", "stays", "Days each stays in the inbox. 0 is always", Kind::Each(0, 365)),
        one("hourToArrive", "arrives", "The hour each comes in, from 0 to 23", Kind::Each(0, 23)),
    ] },
    Group { key: "junk", about: "Who gets in, and what doesn’t", all: &[
        one("whoGetsIn", "gate", "Whose first message reaches your inbox", Kind::One(&[("people-i-allow", "allowed"), ("people-who-wrote-before", "known"), ("everyone", "all")])),
        one("moveToJunk", "junk", "What Letters moves to Junk by itself", Kind::One(&[("when-sure", "sure"), ("any-suspect", "all"), ("never", "never")])),
        one("blockingUnsubscribes", "block_leaves", "Blocking a sender also unsubscribes, where that’s safe", Kind::Yes),
        one("searchFindsBlocked", "finds_blocked", "Search finds mail from blocked senders too", Kind::Yes),
        one("suspect", "spam", "How much mail to suspect", Kind::One(&[("less", "low"), ("normal", "normal"), ("more", "high")])),
    ] },
    Group { key: "tidying", about: "What puts itself away", all: &[
        one("archiveSignInCodes", "codes", "When sign-in codes leave the inbox", Kind::One(&[("once-copied", "used"), ("after-a-day", "day"), ("never", "never")])),
        one("putAwayFixedAlerts", "closes", "Archive alerts once what broke is back", Kind::Yes),
        one("putAwayEndedOffers", "expires", "Archive offers the day after they end", Kind::Yes),
        one("clearOldInvitations", "invites", "Archive invitations a day after the event", Kind::Yes),
        one("makeChecklists", "finds_lists", "Make checklists when mail shows there’s one to keep", Kind::Yes),
        one("digestHour", "digest_hour", "The hour the day’s digest is made up, from 0 to 23", Kind::Num(0, 23)),
        one("saveReceipts", "receipts", "Save receipts as PDFs. This Mac only", Kind::Yes),
    ] },
    Group { key: "privacy", about: "What senders can tell, and what’s looked at first", all: &[
        one("loadPictures", "pictures", "Load pictures in mail. Senders can tell when you open it", Kind::Yes),
        one("skipStoriesWith", "feed_mutes", "Words whose stories are skipped in Feeds, with commas between", Kind::Words),
        one("loadPicturesInFeeds", "feed_pictures", "Load pictures in feeds", Kind::Yes),
        one("checkLinks", "wary", "Say when a link isn’t what it seems", Kind::Yes),
    ] },
    Group { key: "ai", about: "What’s asked for by itself", all: &[
        one("briefHour", "hour", "The hour the daily brief is made, from 0 to 23", Kind::Num(0, 23)),
        one("briefForEachMailbox", "each_brief", "One brief for each mailbox, instead of one for all", Kind::Yes),
        one("draftFollowUps", "follows", "Draft a follow-up when an answer is late. Uses AI by itself", Kind::Yes),
        one("sumUpOnThisMac", "gist_here", "Sum up with the model in macOS. Nothing leaves this Mac", Kind::Yes),
        one("model", "model", "The model that answers, smallest first. Larger uses more", Kind::One(&[("haiku", "haiku"), ("sonnet", "sonnet"), ("opus", "opus")])),
    ] },
];

/// Settings that do something the moment they're chosen, or say where a server is. Those stay in their own place.
pub const OUT: [&str; 19] = ["hats_off", "mine", "made", "kind_looks", "count_as", "keys", "menu_keys", "mine_each", "thinker", "own_at", "own_model", "own_key", "lock", "offline", "offline_most", "spotlight", "inside", "receipts_dir", "shut"];
/// What's about this Mac, this person or what they pay for, which a file for someone else leaves out.
const MINE: [&str; 7] = ["menu_bar", "badge", "receipts", "anywhere", "updates", "follows", "from"];
/// How many versions are kept.
const KEPT: usize = 10;
const MOST: usize = 200_000;
const LINE: f32 = 19.0;
/// How long a description may be before it goes on to another line. The numbers beside the text count on no line wrapping.
const ACROSS: usize = 56;

pub fn every() -> impl Iterator<Item = (&'static Group, &'static Spec)> {
    ALL.iter().flat_map(|g| g.all.iter().map(move |s| (g, s)))
}

#[cfg(test)]
fn kept_as(name: &str) -> Option<(&'static Group, &'static Spec)> {
    every().find(|(_, s)| s.kept == name)
}

/// Settings by the name they're kept under. Two that are really one choice are one here.
fn values(p: &Prefs) -> Map<String, Value> {
    let Ok(Value::Object(mut m)) = serde_json::to_value(p) else { return Map::new() };
    for two in ["compact", "airy", "door", "strict"] {
        m.remove(two);
    }
    m.insert("density".into(), if p.compact { "compact" } else if p.airy { "roomy" } else { "comfortable" }.into());
    m.insert("gate".into(), if !p.door { "all" } else if p.strict { "allowed" } else { "known" }.into());
    m
}

/// And back.
fn made(mut m: Map<String, Value>) -> Option<Prefs> {
    let (d, g) = (m.remove("density")?, m.remove("gate")?);
    for (name, on) in [("compact", d == "compact"), ("airy", d == "roomy"), ("door", g != "all"), ("strict", g == "allowed")] {
        m.insert(name.into(), on.into());
    }
    serde_json::from_value(Value::Object(m)).ok()
}

/// A value as it's typed.
fn shown(k: Kind, v: &Value) -> Value {
    match (k, v) {
        (Kind::One(all), Value::String(s)) => all.iter().find(|(_, kept)| kept == s).map_or_else(|| v.clone(), |(w, _)| (*w).into()),
        (Kind::Layout, Value::Object(m)) => Value::Object(LAYOUT.iter().filter_map(|(w, kept, _)| Some(((*w).to_string(), m.get(*kept)?.clone()))).collect()),
        // In order, so the same settings are always the same text.
        (Kind::Each(..), Value::Object(m)) => {
            let mut all: Vec<(String, Value)> = m.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            all.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(all.into_iter().collect())
        }
        _ => v.clone(),
    }
}

/// A value as it's kept, from one that's been found right.
fn stored(k: Kind, v: &Value) -> Value {
    match (k, v) {
        (Kind::One(all), Value::String(s)) => all.iter().find(|(w, _)| w == s).map_or_else(|| v.clone(), |(_, kept)| (*kept).into()),
        (Kind::Layout, Value::Object(m)) => {
            let usual = serde_json::to_value(crate::prefs::Layout::default()).unwrap_or_default();
            Value::Object(LAYOUT.iter().map(|(w, kept, _)| ((*kept).to_string(), m.get(*w).unwrap_or(&usual[*kept]).clone())).collect())
        }
        _ => v.clone(),
    }
}

/// Some words on lines no longer than they may be.
fn lines_of(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for w in s.split_whitespace() {
        if out.last().is_some_and(|l| !l.is_empty() && l.chars().count() + 1 + w.chars().count() > ACROSS) {
            out.push(String::new());
        }
        if let Some(l) = out.last_mut() {
            if !l.is_empty() {
                l.push(' ');
            }
            l.push_str(w);
        }
    }
    out
}

/// What's said over a setting: what it's for, and what it can be when that's a word.
fn notes(s: &Spec) -> Vec<String> {
    let mut out = lines_of(s.about);
    let words = match s.kind {
        Kind::One(all) => all.iter().map(|(w, _)| *w).collect::<Vec<_>>().join(", "),
        Kind::Num(a, b) if !s.about.contains("from 0") => format!("{a} to {b}"),
        _ => String::new(),
    };
    if !words.is_empty() {
        out.extend(lines_of(&format!("→ {words}")));
    }
    out
}

/// Settings as they're typed, in their groups. `whole` has every one, and otherwise only what isn't the usual.
/// `said` puts what each is for over it.
pub fn told(p: &Prefs, whole: bool, file: bool, said: bool) -> String {
    let (all, usual) = (values(p), values(&Prefs::default()));
    let mut groups: Vec<String> = Vec::new();
    for g in &ALL {
        let some: Vec<String> = g.all.iter().filter(|s| (whole || usual.get(s.kept) != all.get(s.kept)) && !(file && MINE.contains(&s.kept))).filter_map(|s| {
            let v = serde_json::to_string_pretty(&shown(s.kind, all.get(s.kept)?)).ok()?.replace('\n', "\n    ");
            let notes: String = if said { notes(s).iter().map(|n| format!("    // {n}\n")).collect() } else { String::new() };
            Some(format!("{notes}    \"{}\": {v}", s.key))
        }).collect();
        if !some.is_empty() {
            let note: String = if said { lines_of(g.about).iter().map(|n| format!("  // {n}\n")).collect() } else { String::new() };
            groups.push(format!("{note}  \"{}\": {{\n{}\n  }}", g.key, some.join(if said { ",\n\n" } else { ",\n" })));
        }
    }
    if groups.is_empty() { "{\n}".into() } else { format!("{{\n{}\n}}", groups.join(if said { ",\n\n" } else { ",\n" })) }
}

// Reading it

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Name,
    Words,
    Number,
    Mark,
    Note,
}

/// The pieces of some JSON, whether it's finished or not. Notes begin with two slashes.
pub fn pieces(s: &str) -> Vec<(Range<usize>, Tok)> {
    let b = s.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let from = i;
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                while !s.is_char_boundary(i) {
                    i += 1;
                }
                // One with a colon after it is a name.
                let name = s[i..].trim_start().starts_with(':');
                out.push((from..i, if name { Tok::Name } else { Tok::Words }));
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                out.push((from..i, Tok::Note));
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = s[i..].find("*/").map_or(b.len(), |e| i + e + 2);
                out.push((from..i, Tok::Note));
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                i += 1;
                out.push((from..i, Tok::Mark));
            }
            c if c.is_ascii_alphanumeric() || c == b'-' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b'.' | b'+')) {
                    i += 1;
                }
                out.push((from..i, Tok::Number));
            }
            _ => i += 1,
        }
    }
    out
}

/// The same text with blanks for the notes, and for a comma with nothing after it. Everything else stays where it is.
fn bare(s: &str) -> String {
    let all = pieces(s);
    let mut out = s.as_bytes().to_vec();
    let mut blank = |r: &Range<usize>| out[r.clone()].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
    let real: Vec<&Range<usize>> = all.iter().filter(|(_, k)| *k != Tok::Note).map(|(r, _)| r).collect();
    all.iter().filter(|(_, k)| *k == Tok::Note).for_each(|(r, _)| blank(r));
    for two in real.windows(2).filter(|w| &s[w[0].clone()] == "," && matches!(&s[w[1].clone()], "}" | "]")) {
        blank(two[0]);
    }
    // Only whole characters were blanked, so it's still text.
    String::from_utf8(out).unwrap_or_default()
}

/// Something typed with a name: the group it's in, if it's in one, its name, where that is, and where its value is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub group: Option<String>,
    pub key: String,
    pub at: Range<usize>,
    pub value: Range<usize>,
}

/// Every group and every setting typed, in order.
pub fn typed(s: &str) -> Vec<Typed> {
    let all: Vec<(Range<usize>, Tok)> = pieces(s).into_iter().filter(|(_, k)| *k != Tok::Note).collect();
    let (mut out, mut deep, mut group): (Vec<Typed>, usize, Option<String>) = (Vec::new(), 0, None);
    for (i, (at, tok)) in all.iter().enumerate() {
        match (&s[at.clone()], tok) {
            ("{" | "[", _) => deep += 1,
            ("}" | "]", _) => deep = deep.saturating_sub(1),
            (name, Tok::Name) if deep == 1 || deep == 2 => {
                let key = name.trim_matches('"').to_string();
                // Its value goes to the comma or the end that's as deep as it is.
                let (mut j, mut d) = (i + 2, 0_usize);
                let begin = all.get(j).map_or(at.end, |(r, _)| r.start);
                let mut end = begin;
                while let Some((r, _)) = all.get(j) {
                    match &s[r.clone()] {
                        "{" | "[" => d += 1,
                        "}" | "]" if d == 0 => break,
                        "}" | "]" => d -= 1,
                        "," if d == 0 => break,
                        _ => {}
                    }
                    end = r.end;
                    j += 1;
                }
                if deep == 1 {
                    group = Some(key.clone());
                }
                out.push(Typed { group: (deep == 2).then(|| group.clone()).flatten(), key, at: at.clone(), value: begin..end.max(begin) });
            }
            _ => {}
        }
    }
    out
}

fn line_at(s: &str, at: usize) -> usize {
    s.as_bytes()[..at.min(s.len())].iter().filter(|b| **b == b'\n').count() + 1
}

/// Something that can't be used, and the line it's on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub line: usize,
    pub what: String,
}

/// "a, b or c".
fn either(all: &[&str]) -> String {
    let all: Vec<String> = all.iter().map(|a| format!("\"{a}\"")).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => all.join(""),
    }
}

/// The nearest of some names to one that isn't there.
fn nearest(name: &str, all: impl Iterator<Item = &'static str>) -> Option<&'static str> {
    let far = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut was: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut now = vec![i + 1];
            for (j, y) in b.iter().enumerate() {
                now.push((was[j] + usize::from(x != y)).min(was[j + 1] + 1).min(now[j] + 1));
            }
            was = now;
        }
        was[b.len()]
    };
    let plain = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    let name = plain(name);
    all.map(|n| (far(&name, &plain(n)), n)).min().filter(|(d, n)| *d <= 1 + n.len() / 4).map(|(_, n)| n)
}

/// What's wrong with a value, in words.
fn wrong(name: &str, k: Kind, v: &Value) -> Option<String> {
    let whole = |v: &Value, a: i64, b: i64| v.as_i64().is_some_and(|n| (a..=b).contains(&n));
    match k {
        Kind::Yes => (!v.is_boolean()).then(|| format!("{name} can be true or false, without quotes")),
        Kind::One(all) => (!v.as_str().is_some_and(|s| all.iter().any(|(w, _)| *w == s))).then(|| format!("{name} can be {}", either(&all.iter().map(|(w, _)| *w).collect::<Vec<_>>()))),
        Kind::Num(a, b) => (!whole(v, a, b)).then(|| format!("{name} is a whole number from {a} to {b}")),
        Kind::Words => (!v.is_string()).then(|| format!("{name} goes in quotes")),
        Kind::Each(a, b) => (!v.as_object().is_some_and(|m| m.values().all(|v| whole(v, a, b)))).then(|| format!("{name} has a category and a number from {a} to {b} for each, in {{ }}")),
        Kind::Layout => match v.as_object() {
            None => Some(format!("{name} has {} in {{ }}", either(&LAYOUT.map(|(w, ..)| w)).replace(" or ", " and "))),
            Some(m) => m.iter().find_map(|(k, v)| match LAYOUT.iter().find(|(w, ..)| w == k) {
                None => Some(format!("{name} has {}, and not {k}", either(&LAYOUT.map(|(w, ..)| w)).replace(" or ", " and "))),
                Some((w, _, can)) => (!v.as_str().is_some_and(|s| can.contains(&s))).then(|| format!("{w} can be {}", either(can))),
            }),
        },
    }
}

/// What's typed, by the names it's kept under, and everything wrong with it. What's wrong isn't in it.
pub fn read(text: &str) -> (Map<String, Value>, Vec<Trouble>) {
    let s = &bare(text);
    let all = match serde_json::from_str::<Value>(s) {
        Ok(Value::Object(m)) => m,
        Ok(_) => return (Map::new(), vec![Trouble { line: 1, what: "Settings begin with { and end with }".into() }]),
        Err(e) => {
            let (said, mut line) = (e.to_string(), e.line().max(1));
            // The last line before some other that has anything on it but a note.
            let before = |n: usize| s.lines().take(n).collect::<Vec<_>>().iter().rposition(|l| !l.trim().is_empty()).map_or(n.max(1), |i| i + 1);
            let what = if s.trim().is_empty() {
                "There’s nothing here. Undo Changes brings it back"
            } else if said.contains("EOF") {
                line = before(usize::MAX);
                "It isn’t finished. A \" or a } is missing at the end"
            } else if said.contains("expected `,`") {
                line = before(line - 1);
                "A comma is missing at the end of this line"
            } else if said.contains("expected `:`") {
                "A colon is missing after the name"
            } else if said.contains("key must be a string") {
                "A name goes in quotes"
            } else if said.contains("control character") {
                line = if e.column() == 0 { before(line - 1) } else { line };
                "A quote is missing at the end"
            } else if said.contains("trailing characters") {
                "There’s something after the last }"
            } else {
                "This can’t be read. Words go in quotes, and true, false and numbers don’t"
            };
            return (Map::new(), vec![Trouble { line, what: what.into() }]);
        }
    };
    let at = typed(s);
    let (mut out, mut seen, mut bad) = (Map::new(), HashSet::new(), Vec::new());
    for x in &at {
        let line = line_at(s, x.at.start);
        let mut trouble = |what: String| bad.push(Trouble { line, what });
        if !seen.insert((x.group.clone(), x.key.clone())) {
            trouble(format!("{} is here twice", x.key));
            continue;
        }
        let Some(group) = &x.group else {
            // A group, or a setting that isn't in one.
            if ALL.iter().any(|g| g.key == x.key) {
                if !all[&x.key].is_object() {
                    trouble(format!("{} is a group, so its settings go in {{ }}", x.key));
                }
            } else if let Some((g, _)) = every().find(|(_, s)| s.key == x.key) {
                trouble(format!("{} goes inside \"{}\"", x.key, g.key));
            } else {
                trouble(match nearest(&x.key, ALL.iter().map(|g| g.key)) {
                    Some(n) => format!("There’s no group named {}. Did you mean {n}?", x.key),
                    None => format!("There’s no group named {}", x.key),
                });
            }
            continue;
        };
        let Some(g) = ALL.iter().find(|g| g.key == group) else { continue };
        let Some(v) = all.get(group).and_then(|m| m.get(&x.key)) else { continue };
        match g.all.iter().find(|s| s.key == x.key) {
            Some(spec) => match wrong(spec.key, spec.kind, v) {
                Some(w) => trouble(w),
                None => { out.insert(spec.kept.into(), stored(spec.kind, v)); }
            },
            None => trouble(match every().find(|(_, s)| s.key == x.key) {
                Some((g, _)) => format!("{} goes inside \"{}\"", x.key, g.key),
                None => match nearest(&x.key, every().map(|(_, s)| s.key)) {
                    Some(n) => format!("There’s no setting named {}. Did you mean {n}?", x.key),
                    None => format!("There’s no setting named {}", x.key),
                },
            }),
        }
    }
    bad.sort_by_key(|t| t.line);
    (out, bad)
}

/// Settings with what's typed in place of theirs. What isn't typed is as `base` has it.
fn onto(base: &Prefs, all: &Map<String, Value>) -> Prefs {
    let mut v = values(base);
    all.iter().for_each(|(name, said)| { v.insert(name.clone(), said.clone()); });
    made(v).unwrap_or_else(|| base.clone())
}

/// The usual settings, with the ones that aren't typed here as they are now.
fn usual(now: &Prefs) -> Prefs {
    let (mut v, mine) = (values(&Prefs::default()), values(now));
    for name in OUT {
        if let Some(m) = mine.get(name) {
            v.insert(name.into(), m.clone());
        }
    }
    made(v).unwrap_or_default()
}

/// What would be different: the setting, what it is and what it becomes, as they're typed.
pub fn changes(a: &Prefs, b: &Prefs) -> Vec<(&'static Spec, Value, Value)> {
    let (a, b) = (values(a), values(b));
    every().filter_map(|(_, s)| {
        let (x, y) = (a.get(s.kept)?, b.get(s.kept)?);
        (x != y).then(|| (s, shown(s.kind, x), shown(s.kind, y)))
    }).collect()
}

/// What a change gives up, when it gives something up.
fn gives_up(name: &str, v: &Value) -> Option<&'static str> {
    Some(match (name, v) {
        ("pictures", Value::Bool(true)) => "Senders will be able to tell when you open their mail",
        ("wary", Value::Bool(false)) => "Links won’t be checked before they open",
        ("gate", Value::String(s)) if s == "everyone" => "Anyone’s first message will land in your inbox",
        ("junk", Value::String(s)) if s == "never" => "Junk will stay in your inbox until you move it",
        _ => return None,
    })
}

fn short(v: &Value) -> String {
    let s = match v {
        Value::String(s) if s.is_empty() => "none".into(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "on" } else { "off" }.into(),
        Value::Object(m) if m.is_empty() => "none".into(),
        Value::Object(m) => m.iter().map(|(k, v)| format!("{k} {}", v.as_str().map_or_else(|| v.to_string(), Into::into))).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    };
    if s.chars().count() > 60 { s.chars().take(58).collect::<String>() + "…" } else { s }
}

/// A version from before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Before {
    pub at: i64,
    /// What replaced it.
    pub why: String,
    pub said: String,
}

/// What's being typed.
#[derive(Default)]
pub struct Sheet {
    pub edit: TextEdit,
    /// What it said to begin with.
    was: String,
    /// Whether only what isn't the usual is shown.
    pub few: bool,
    /// Whether the notes are left out.
    pub terse: bool,
    /// Where it came from, when that's a file.
    pub from: Option<String>,
}

impl App {
    /// Fills the sheet with the settings as they are, unless something's been typed.
    pub fn open_sheet(&mut self) {
        let clean = self.sheet.edit.text == self.sheet.was;
        if clean {
            self.fill_sheet();
        }
    }

    pub fn fill_sheet(&mut self) {
        let now = told(&self.prefs, !self.sheet.few, false, !self.sheet.terse);
        self.sheet.edit = TextEdit::new(now.clone());
        (self.sheet.edit.anchor, self.sheet.edit.focus) = (0, 0);
        (self.sheet.was, self.sheet.from) = (now, None);
    }

    /// What the sheet would make the settings, when nothing's wrong with it.
    fn sheet_means(&self) -> Result<Prefs, Vec<Trouble>> {
        let (all, wrong) = read(&self.sheet.edit.text);
        if wrong.is_empty() { Ok(onto(&usual(&self.prefs), &all)) } else { Err(wrong) }
    }

    pub fn save_sheet(&mut self, tx: &mut Tx) {
        let Ok(new) = self.sheet_means() else { return self.say("Fix what’s marked first") };
        if new == self.prefs {
            return self.fill_sheet();
        }
        let n = changes(&self.prefs, &new).len();
        self.wear(new, "Settings as text", tx);
        self.fill_sheet();
        self.say(&format!("Saved {}", plural(n, "change")));
    }

    /// Changes many settings at once, and keeps what they were.
    pub fn wear(&mut self, new: Prefs, why: &str, tx: &mut Tx) {
        let mut all = self.befores();
        all.insert(0, Before { at: now(), why: why.into(), said: told(&self.prefs, true, false, false) });
        all.truncate(KEPT);
        self.store.set_setting("settings before", &serde_json::to_string(&all).unwrap_or_default()).ok();
        self.prefer(|p| *p = new, tx);
    }

    pub fn befores(&self) -> Vec<Before> {
        self.store.setting("settings before").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Goes back to a version from before. What's there now is kept too.
    pub fn settings_back_to(&mut self, n: usize, tx: &mut Tx) {
        let Some(b) = self.befores().into_iter().nth(n) else { return };
        let (all, wrong) = read(&b.said);
        if !wrong.is_empty() {
            return self.say("That version can’t be read any more");
        }
        let new = onto(&usual(&self.prefs), &all);
        self.wear(new, "An earlier version", tx);
        self.fill_sheet();
        self.say("Your settings are back to how they were");
    }

    /// Shows what a file would change. Nothing does until Save.
    pub fn bring_sheet(&mut self, name: &str, said: &str) {
        let (mut all, wrong) = read(said);
        // What can't be read is shown as it is, with what's wrong.
        self.sheet.from = Some(name.into());
        if all.is_empty() && !wrong.is_empty() {
            self.sheet.edit = TextEdit::new(said);
            return;
        }
        // What's about one Mac isn't taken from another, whoever wrote the file, and neither is what makes no sense here.
        all.retain(|n, _| !MINE.contains(&n.as_str()));
        let new = onto(&self.prefs, &all);
        self.sheet.edit = TextEdit::new(told(&new, !self.sheet.few, false, !self.sheet.terse));
        if !wrong.is_empty() {
            self.say(&format!("Left out {} from that file", plural(wrong.len(), "line")));
        }
    }

    fn take_file(&mut self, file: &std::path::Path) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let small = std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() < MOST as u64);
        match small.then(|| std::fs::read_to_string(file).ok()).flatten() {
            Some(s) => self.bring_sheet(&name, &s),
            None => self.say("That isn’t a settings file"),
        }
    }

    fn pick_file(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Choose a settings file".into(), ..FileDialogOptions::default() }.filter("Letters Settings", &["json", "jsonc"]);
        tx.open_file(options, |s: &mut Self, picked, _| if let Ok(Some(f)) = picked { s.take_file(&f) });
    }

    fn save_file(&mut self, tx: &mut Tx) {
        let said = told(&self.prefs, true, true, !self.sheet.terse);
        let options = FileDialogOptions { title: "Save your settings".into(), file_name: Some(if self.sheet.terse { "Letters Settings.json" } else { "Letters Settings.jsonc" }.into()), ..FileDialogOptions::default() }.filter("Letters Settings", &["json", "jsonc"]);
        tx.save_file(options, move |s: &mut Self, picked, _| if let Ok(Some(f)) = picked {
            s.say(&match std::fs::write(&f, said + "\n") {
                Ok(()) => format!("Saved {}", f.file_name().unwrap_or_default().to_string_lossy()),
                Err(_) => "It couldn’t be saved there".into(),
            });
        });
    }

    /// Puts a value in for the setting on the line being typed.
    fn put_value(&mut self, group: &str, key: &str, v: &Value) {
        let s = self.sheet.edit.text.to_string();
        let Some(at) = typed(&s).into_iter().find(|x| x.group.as_deref() == Some(group) && x.key == key).map(|x| x.value) else { return };
        let said = v.to_string();
        self.sheet.edit = TextEdit::new(format!("{}{said}{}", &s[..at.start], &s[at.end..]));
        let to = at.start + said.len();
        (self.sheet.edit.anchor, self.sheet.edit.focus) = (to, to);
    }
}

// The page

pub fn page(app: &App, t: &Theme, hair: f32) -> El {
    let q = &app.sheet;
    let s: &str = &q.edit.text;
    let wrong = app.sheet_means().err().unwrap_or_default();
    let small = |key: &str, name: &str| button(t, key, name, false).h(28.0);
    let befores = app.befores();
    let few = q.few;
    let bar = row().w_full().gap(8.0).items_center().flex_wrap()
        .child(crate::pages::choices(t, vec![
            crate::pages::choice(t, "sheet-all".into(), "radio", "Every setting".into(), "Everything", !few).on_press(|s: &mut App| s.show_as(false, s.sheet.terse)),
            crate::pages::choice(t, "sheet-few".into(), "radio", "Only what you’ve changed".into(), "What I’ve Changed", few).on_press(|s: &mut App| s.show_as(true, s.sheet.terse)),
        ]))
        .child(crate::pages::choice(t, "sheet-notes".into(), "checkbox", "Descriptions".into(), "Descriptions", !q.terse).h(28.0).fill(if q.terse { t.field.alpha(0.0) } else { t.field }).on_press(|s: &mut App| s.show_as(s.sheet.few, !s.sheet.terse)))
        .child(el().grow(1.0))
        .child(small("sheet-open", "Open File…").on_press(|s: &mut App, tx: &mut Tx| s.pick_file(tx)))
        .child(small("sheet-file", "Save File…").help("Without passwords, accounts or anything about this Mac").on_press(|s: &mut App, tx: &mut Tx| s.save_file(tx)))
        .child(small("sheet-copy", "Copy").on_press(|s: &mut App, tx: &mut Tx| {
            tx.copy(&told(&s.prefs, !s.sheet.few, true, !s.sheet.terse));
            s.say("Copied your settings, without what’s only about this Mac");
        }))
        .children((!befores.is_empty()).then(|| small("sheet-before", "Earlier…").on_press(move |_: &mut App, tx: &mut Tx| {
            let menu = befores.iter().enumerate().fold(PopupMenu::new(), |m, (i, b)| m.item(PopupItem::new(i.to_string(), format!("{}, before {}", crate::ui::moment(b.at), b.why))));
            tx.popup_menu(menu, "sheet-before", |s: &mut App, picked, tx| if let Some(n) = picked.and_then(|p| p.parse().ok()) { s.settings_back_to(n, tx) });
        })));

    // The text, with a number beside each line.
    let here = line_at(s, q.edit.focus);
    let style = leaded(12.5, 450.0, LINE).mono();
    let ink = |k: Tok| match k {
        Tok::Name => t.accent,
        Tok::Words => t.good,
        Tok::Number => t.readable(rune::Color::srgb(if t.dark { 0xF0A35E } else { 0xA4520A })),
        Tok::Mark | Tok::Note => t.faint,
    };
    let spans: Vec<Span> = if s.len() > MOST { Vec::new() } else { pieces(s).into_iter().map(|(r, k)| if k == Tok::Note { Span::new(r.start, r.end).color(ink(k)).italic() } else { Span::new(r.start, r.end).color(ink(k)) }).collect() };
    let lines = s.as_bytes().iter().filter(|b| **b == b'\n').count() + 1;
    let numbers = col().w(34.0).pt(12.0).a11y_hidden().children((1..=lines.min(600)).map(|n| {
        let bad = wrong.iter().any(|w| w.line == n);
        row().w_full().h(LINE).pr(9.0).items_center().justify_end().fill(if bad { t.danger.alpha(0.2) } else if n == here && q.edit.focused { t.accent.alpha(0.12) } else { t.accent.alpha(0.0) })
            .child(text(n.to_string()).font(font(11.0, if bad { 700.0 } else { 500.0 }).mono()).color(if bad { t.danger } else { t.faint }))
    }));
    let box_ = row().key("sheet-box").w_full().radius(12.0).clip_rounded(12.0).fill(t.field.alpha(if t.dark { 0.07 } else { 0.05 })).border(if wrong.is_empty() { hair } else { 1.5 }, if wrong.is_empty() { t.edge } else { t.danger.alpha(0.6) }).items_start()
        .child(numbers)
        .child(text_input(&q.edit, style).key("sheet").label("Settings as JSON").w_full().grow(1.0).min_w(0.0).py(12.0).pr(12.0).color(t.text).caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().spans(spans)
            .on_edit(|s: &mut App| &mut s.sheet.edit)
            .on_submit(|s: &mut App, _: &mut Tx| s.sheet.edit.insert("\n    ")));

    col().key("sheet-page").w_full().gap(12.0)
        .on_key_preview(|s: &mut App, e: &KeyEvent, tx: &mut Tx| matches!(&e.key, Key::Command('s')) && { s.save_sheet(tx); true })
        .on_drop_files(|s: &mut App, files, _| if let Some(f) = files.first() { s.take_file(f) })
        .child(bar).child(box_)
        .child(text("A line you take out goes back to the usual. Accounts, passwords, the lock and AI servers are never in here. You can drop a settings file anywhere on this page.").font(leaded(12.5, 400.0, 18.0)).color(t.soft).wrap().w_full().align(Align::Start))
}

/// What's said about the text while it's typed. It stays at the bottom of the window, so the text never moves
/// under the cursor and it's in sight from any line.
pub fn status(app: &App, t: &Theme, hair: f32) -> El {
    let q = &app.sheet;
    let s: &str = &q.edit.text;
    let means = app.sheet_means();
    let none = Vec::new();
    let wrong = means.as_ref().err().unwrap_or(&none);
    let differs = means.as_ref().ok().map(|n| changes(&app.prefs, n)).unwrap_or_default();
    let here = line_at(s, q.edit.focus);
    // The setting on the line being typed, with what it can be a press away.
    let on = typed(s).into_iter().rfind(|x| x.group.is_some() && (line_at(s, x.at.start)..=line_at(s, x.value.end)).contains(&here)).and_then(|x| {
        let g = ALL.iter().find(|g| Some(g.key) == x.group.as_deref())?;
        Some((g, g.all.iter().find(|s| s.key == x.key)?, s[x.value].to_string()))
    });
    let hint = row().key("sheet-hint").w_full().min_h(44.0).px(14.0).py(8.0).gap(8.0).items_center().radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.07 }));
    let hint = match on {
        None => hint.child(text("Press a line to see what it’s for and what it can be.").font(font(13.0, 450.0)).color(t.soft)),
        Some((g, spec, is)) => {
            let choices: Vec<Value> = match spec.kind {
                Kind::Yes => vec![Value::Bool(true), Value::Bool(false)],
                Kind::One(all) => all.iter().map(|(w, _)| Value::String((*w).into())).collect(),
                _ => Vec::new(),
            };
            let usual = values(&Prefs::default()).get(spec.kept).map(|v| shown(spec.kind, v));
            let more = match spec.kind {
                Kind::Num(a, b) if !spec.about.contains("from 0") => format!(". From {a} to {b}"),
                _ => String::new(),
            };
            hint.child(text(format!("{}{more}", spec.about)).key("sheet-about").font(font(13.0, 550.0)).color(t.text).wrap().grow(1.0).flex_basis(0.0).min_w(150.0))
                .child(row().gap(6.0).flex_wrap().justify_end().max_w_frac(0.68).children(choices.into_iter().map(|v| {
                    let said = v.to_string();
                    let name = match &v {
                        Value::String(s) => s.clone(),
                        v => v.to_string(),
                    };
                    let usual = usual.as_ref() == Some(&v);
                    button(t, &format!("sheet-put-{name}"), &name, said == is).h(26.0).help(if usual { "The usual" } else { "Put this in" }).on_press(move |s: &mut App, tx: &mut Tx| {
                        s.put_value(g.key, spec.key, &v);
                        tx.focus("sheet", false);
                    })
                })))
        }
    };

    // What Save will do, or what's in its way.
    let clean = s == q.was;
    let mut foot = col().w_full().gap(8.0);
    if !wrong.is_empty() {
        foot = foot.child(col().key("sheet-wrong").role("alert").w_full().gap(2.0).children(wrong.iter().take(3).enumerate().map(|(i, w)| {
            let line = w.line;
            row().key(format!("sheet-wrong-{i}")).role("button").focusable(true).label(format!("Line {line}: {}", w.what)).w_full().px(12.0).py(7.0).gap(10.0).items_center().radius(8.0).fill(t.danger.alpha(if t.dark { 0.14 } else { 0.08 })).hover(t.hover)
                .child(text(format!("Line {line}")).font(font(12.5, 700.0)).color(t.danger))
                .child(text(w.what.clone()).font(font(13.0, 500.0)).color(t.text).wrap().grow(1.0).min_w(0.0))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    let text = s.sheet.edit.text.to_string();
                    let to = text.split_inclusive('\n').take(line).map(str::len).sum::<usize>();
                    let to = if text[..to].ends_with('\n') { to - 1 } else { to };
                    (s.sheet.edit.anchor, s.sheet.edit.focus) = (to, to);
                    tx.focus("sheet", false);
                })
        })));
    } else if !differs.is_empty() {
        let from = q.from.as_ref().map(|f| format!("From {f}. ")).unwrap_or_default();
        foot = foot.child(text(format!("{from}{} will change when you save", plural(differs.len(), "setting"))).key("sheet-told").font(font(13.5, 650.0)).color(t.text))
            .child(col().w_full().gap(4.0).children(differs.iter().take(4).map(|(n, a, b)| {
                let care = gives_up(n.kept, b);
                col().w_full().gap(1.0)
                    .child(row().w_full().gap(8.0).items_center().child(text(n.key).font(font(12.5, 650.0).mono()).color(t.accent)).child(text(short(a)).font(font(12.5, 450.0)).color(t.soft).truncate()).child(icon(&icons::CHEVRON, 11.0).color(t.faint)).child(text(short(b)).font(font(12.5, 650.0)).color(t.text).truncate()))
                    .children(care.map(|c| text(c).font(font(12.5, 550.0)).color(t.danger).wrap().w_full()))
            })))
            .children((differs.len() > 4).then(|| text(format!("And {} more", differs.len() - 4)).font(font(12.5, 450.0)).color(t.soft)));
    }
    let ready = !clean && wrong.is_empty();
    foot = foot.children((!clean).then(|| row().gap(8.0)
        .children(ready.then(|| button(t, "sheet-save", "Save", true).help("⌘S").on_press(|s: &mut App, tx: &mut Tx| s.save_sheet(tx))))
        .child(button(t, "sheet-undo", "Undo Changes", false).on_press(|s: &mut App| s.fill_sheet()))));
    col().key("sheet-status").w_full().child(el().w_full().h(hair).fill(t.edge)).child(col().w_full().px(28.0).py(12.0).gap(10.0).fill(t.bg)
        .child(hint).children((!clean).then_some(foot)))
}

impl App {
    fn show_as(&mut self, few: bool, terse: bool) {
        let typed = self.sheet_means().ok().filter(|_| self.sheet.edit.text != self.sheet.was);
        let from = self.sheet.from.take();
        (self.sheet.few, self.sheet.terse) = (few, terse);
        self.fill_sheet();
        // What's been typed comes along, and isn't saved by looking at it another way.
        if let Some(p) = typed {
            self.sheet.edit = TextEdit::new(told(&p, !few, false, !terse));
            self.sheet.from = from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_can_be_typed_or_has_a_reason_not_to() {
        let all = values(&Prefs::default());
        for name in all.keys() {
            assert!(kept_as(name).is_some() != OUT.contains(&name.as_str()), "{name} is in neither list, or in both");
        }
        let mut keys = HashSet::new();
        for (_, s) in every() {
            assert_eq!(wrong(s.key, s.kind, &shown(s.kind, &all[s.kept])), None, "the usual has to be allowed");
            assert_eq!(stored(s.kind, &shown(s.kind, &all[s.kept])), all[s.kept]);
            assert!(keys.insert(s.key), "{} is the name of two", s.key);
            assert!(s.key.chars().all(|c| c.is_ascii_alphanumeric()) && s.key.starts_with(|c: char| c.is_ascii_lowercase()));
        }
        assert!(MINE.iter().all(|m| kept_as(m).is_some()));
        // And each choice in Settings is one here.
        let has = |n: &str, v: &str| matches!(kept_as(n), Some((_, Spec { kind: Kind::One(all), .. })) if all.iter().any(|(_, k)| *k == v));
        assert!(crate::theme::LOOKS.iter().all(|(w, _)| has("look", w)) && crate::theme::ACCENTS.iter().all(|(w, ..)| has("accent", w)) && crate::theme::FACES.iter().all(|(w, _)| has("face", w)));
        assert!(crate::jot::KEYS.iter().all(|(w, _)| has("anywhere", w)) && crate::groups::BY.iter().all(|(w, _)| LAYOUT[0].2.contains(w)));
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let mut p = Prefs { theme: "dark".into(), size: 18, compact: true, door: false, own_at: "http://secret.test".into(), from: "me@a.test".into(), ..Prefs::default() };
        p.stays.insert("orders".into(), 7);
        for (whole, said) in [(true, true), (false, true), (true, false), (false, false)] {
            let (all, wrong) = read(&told(&p, whole, false, said));
            assert_eq!(wrong, []);
            assert_eq!(onto(&usual(&p), &all).stays, p.stays);
            // Everyone getting in makes how strict the door is mean nothing.
            assert_eq!(Prefs { strict: true, ..onto(&usual(&p), &all) }, p);
        }
        assert_eq!(read(&told(&p, false, false, true)).0.len(), 6);
        let file = told(&p, true, true, true);
        assert!(!file.contains("secret") && !file.contains("me@a.test") && !file.contains("showInMenuBar"), "nothing of theirs in a file to share");
        // A line that's taken out goes back to the usual, and what can't be typed stays.
        let back = onto(&usual(&p), &read(r#"{"reading": {"textSize": 16}}"#).0);
        assert_eq!((back.theme.as_str(), back.size, back.own_at.as_str(), back.compact), ("system", 16, "http://secret.test", false));
    }

    #[test]
    fn it_is_in_groups_with_a_note_over_each() {
        let s = told(&Prefs::default(), true, false, true);
        assert!(s.starts_with("{\n  // How Letters looks and feels\n  \"look\": {\n    // Light, dark, or the same as your Mac\n    // → match-mac, light, dark\n    \"appearance\": \"match-mac\",\n"), "{}", &s[..300]);
        // No line is long enough to wrap, or the numbers beside them would be wrong.
        assert!(s.lines().all(|l| l.chars().count() <= ACROSS + 9), "{:?}", s.lines().max_by_key(|l| l.chars().count()));
        let t = typed(&s);
        assert_eq!(t.iter().filter(|x| x.group.is_none()).count(), ALL.len());
        assert!(every().all(|(g, s)| t.iter().any(|x| x.group.as_deref() == Some(g.key) && x.key == s.key)));
        assert!(!told(&Prefs::default(), true, false, false).contains("//"));
        assert_eq!(told(&Prefs::default(), false, false, true), "{\n}");
    }

    #[test]
    fn what_is_wrong_is_said_in_words_with_its_line() {
        let say = |s: &str| read(s).1.into_iter().map(|t| (t.line, t.what)).collect::<Vec<_>>();
        let first = |s: &str| say(s).first().map(|(l, w)| (*l, w.clone())).unwrap();
        assert_eq!(first("{\n\"look\": {\n  // Dark?\n  \"appearance\": \"drak\"\n}}"), (4, "appearance can be \"match-mac\", \"light\" or \"dark\"".into()));
        assert_eq!(first("{\"look\": {\n\"apearance\": \"dark\"}}"), (2, "There’s no setting named apearance. Did you mean appearance?".into()));
        assert_eq!(first("{\"look\": {\n\"textSize\": 14}}"), (2, "textSize goes inside \"reading\"".into()));
        assert_eq!(first("{\n\"textSize\": 14}"), (2, "textSize goes inside \"reading\"".into()));
        assert!(first("{\"raeding\": {}}").1.contains("Did you mean reading?") && first("{\"look\": 3}").1.contains("is a group"));
        // A note between two lines isn't the line with the comma missing.
        assert_eq!(first("{\"look\": {\n\"sounds\": true\n// Hm\n\"accent\": \"pink\"}}"), (2, "A comma is missing at the end of this line".into()));
        assert_eq!(say("{\"look\": {\"sounds\": true, // and\n},\n}"), [], "a comma at the end does no harm");
        assert!(first("{\n\"look\": {").1.contains("isn’t finished"));
        let of = |s: &str| first(&format!("{{\"reading\": {{{s}}}}}")).1;
        assert!(of("\"foldWhatYouRead\": \"yes\"").contains("without quotes") && of("\"textSize\": 99").contains("from 11 to 24") && of("\"textSize\": 14, \"textSize\": 15").contains("twice"));
        assert!(first("{\"list\": {\"arrangement\": {\"groupBy\": \"moon\"}}}").1.contains("groupBy can be"));
        assert!(first("[]").1.contains("begin with {"));
        assert_eq!(say("{}"), []);
    }

    #[test]
    fn pieces_are_found_in_half_typed_text() {
        for s in ["", "{", "{\"a", "{\"a\\", "{\"é\": [1, -2.5], \"b\": {\"c\": true}}", "\"☕\\", "{\"a\": \"☕", "/", "// ☕", "/* ☕", "{ // é\n,}", "{\"http://x\": 1}"] {
            for (r, _) in pieces(s) {
                assert!(s.get(r).is_some(), "{s}");
            }
            typed(s);
            read(s);
            assert_eq!(bare(s).len(), s.len());
        }
        assert_eq!(pieces("\"http://x\"").len(), 1, "slashes in quotes aren't a note");
        let s = "{\"categories\": {\"daysToKeep\": {\"orders\": 7}}, \"look\": {\"sounds\": true}}";
        assert_eq!(typed(s).iter().map(|x| (x.group.as_deref(), x.key.as_str(), &s[x.value.clone()])).skip(1).collect::<Vec<_>>(), [(Some("categories"), "daysToKeep", "{\"orders\": 7}"), (None, "look", "{\"sounds\": true}"), (Some("look"), "sounds", "true")]);
    }
}
