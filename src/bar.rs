//! The bar that finds anything by typing: commands, people, lists and accounts.

use rune::{Key, TextEdit, Tx};

use crate::app::App;

const MOST: usize = 8;

pub const COMMANDS: [(&str, &str); 130] = [
    ("Practice Inbox", "practice"),
    ("Next Profile", "next-profile"),     ("Folders and Labels", "folders"), ("Privacy: Trackers Stopped", "privacy"), ("Breaches at Companies You Use", "breaches"), ("Suggest a Change to This Screen", "suggest"), ("An Address for a Company", "company-addresses"), ("Show Hidden Accounts, or Hide Them", "hidden"), ("Links People Sent", "links"), ("Search by Meaning", "related"),     ("Dictate, or Stop", "dictate"), ("Talk to Letters", "talk"), ("Open the Scripts Folder", "scripts"), ("Make Letters the App for Email Links", "be-default"),
    ("New Message", "write"), ("Reply", "reply"), ("Reply All", "reply-all"), ("Forward", "forward"), ("Archive", "archive"),
    ("Delete", "delete"), ("Delete and Block Sender", "block-gone"), ("Mark as Read", "read"), ("Mark as Unread", "unread"), ("Mark as Junk", "spam"), ("Unsubscribe", "unsubscribe"), ("Unsubscribe From Several Senders", "quit"), ("Find an Event", "seek-event"),
    ("Undo", "undo-archive"), ("Check for Mail", "check"), ("All Mail", "inbox"), ("Snoozed", "snoozed"), ("Maybe Junk", "suspects"), ("Junk", "junk"),
    ("Drafts", "drafts"), ("Rules", "rules"), ("Settings", "settings"), ("Settings as Text (JSON)", "settings-text"), ("Looks and Colors", "settings-look"), ("Copy Sign-In Code", "copy-code"), ("Sender Logos, On or Off", "logos"), ("Photos From Contacts, On or Off", "photos"), ("Send Later", "send-later"), ("New Rule", "new-rule"), ("New Checklist", "new-list"), ("Activity", "activity"),
    ("Today", "today"), ("Feeds: Sites You Follow", "feeds"), ("Files", "files"), ("Subscriptions", "subs"), ("AI Activity", "ai"), ("Mute or Unmute", "mute"), ("Set Aside, or Put Back", "aside"), ("Reply Later, or Not", "later"), ("What’s Set Aside", "show-aside"), ("The Reply Later Pile", "show-later"), ("Answer the Reply Later Pile", "answer-all"), ("Categorize", "sort"), ("Quick Look at the Files", "look"), ("Who Gets In", "gate"), ("Everything With This Person", "person"), ("Add to Manifest", "to-board"), ("Clear the Inbox", "pass"), ("Two-Minute Sweep", "sweep"), ("Go Through New Mail", "power"), ("Cover What I’ve Seen, or Lift", "cover"), ("Show Headers", "headers"), ("Details About This Message", "details"), ("Live Server Activity", "live"), ("Brief Me", "make-brief"), ("What’s New", "news"), ("Check for Updates", "look-for-update"), ("Sum Up", "gist"), ("Pin or Unpin", "pin"), ("Group by Sender", "group"), ("People", "tab-people"), ("Invites", "tab-invites"), ("Other", "tab-rest"), ("All", "tab-all"), ("Add Account", "add-account"), ("Only the Message, or Everything", "focus"), ("Lock Letters", "lock"), ("Roadmap", "road"),
    ("Find Time for Something", "find-time"), ("Reader View", "clean"), ("Read Aloud, or Stop", "aloud"), ("Note to Yourself", "note"), ("Call It Something Else", "call"), ("Clips", "clips"), ("Your Week", "week"), ("Make Room", "room"), ("People: Groups, Birthdays and Who’s Been Quiet", "folk"), ("Projects", "projects"), ("Calendar", "agenda"), ("Join the Next Meeting", "join-next"), ("Blocked Mail", "blocked"), ("Sidebar: Full, Pictures or None", "side-next"), ("Arrange the Sidebar", "wiggle"), ("Trips", "trips"), ("What AI Remembers", "facts"), ("Money and Home: Bills, Refunds, Trials", "money"), ("Developer: What Broke", "dev"), ("Your Apps, 30 Days", "dev-apps"), ("Check a Domain’s Mail Setup", "dev-mail"), ("Letters in a Terminal", "dev-terminal"), ("Open in Claude Code", "fix"), ("View Source", "source"), ("Save as .eml", "eml"), ("Tune From Your Corrections", "tune"), ("Make an Event From This", "to-event"), ("Focus for an Hour", "hours-1"), ("Focus for Two Hours", "hours-2"), ("End Focus Hours", "hours-end"), ("Your Week Beside the Mail", "week-beside"), ("Offer Times You’re Free", "offer-times"), ("Pins", "pins"), ("Sent", "sent"), ("Archive, Everything Kept", "kept"), ("Trash", "trash"), ("Templates", "templates"), ("Open Message in Its Own Window", "own-window"), ("Save as a Template", "keep-template"), ("Answer Their Questions", "blanks"), ("Read Together", "together"), ("Open the Wheel", "wheel"), ("Translate, or Go Back", "translate"), ("Copy Table for a Spreadsheet", "copy-table"), ("This Week’s Reading", "issue"), ("Letters Help", "help"), ("Tutorials", "tutorials"), ("Keyboard Shortcuts", "keys"),
];

/// Something to go to or do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Command(&'static str, &'static str),
    Sort(crate::sorts::Sort),
    List(i64, String),
    Account(String),
    /// Someone's mail in the inbox.
    From(String, String),
    /// Everything with someone.
    Person(String, String),
    /// A message to someone.
    To(String, String),
    Search(String),
    Ask(String),
}

impl Hit {
    pub fn told(&self) -> (String, &'static str) {
        match self {
            Self::Command(name, _) => ((*name).into(), ""),
            Self::Sort(s) => (s.name().into(), "Category"),
            Self::List(_, name) => (name.clone(), "Checklist"),
            Self::Account(email) => (email.clone(), "Account"),
            Self::From(name, _) => (format!("Mail from {name}"), "Inbox"),
            Self::Person(name, address) => (if name.is_empty() { address.clone() } else { name.clone() }, "Person"),
            Self::To(name, address) => (format!("Write to {}", if name.is_empty() { address } else { name }), ""),
            Self::Search(q) => (format!("Search all your mail for “{q}”"), ""),
            Self::Ask(q) => (format!("Ask your mail: “{q}”"), ""),
        }
    }
}

/// Whether every word typed starts a word of the name.
fn fits(name: &str, typed: &str) -> bool {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    typed.split_whitespace().all(|t| words.iter().any(|w| w.starts_with(t)))
}

impl App {
    pub fn open_bar(&mut self, tx: &mut Tx) {
        self.contacts = self.store.contacts().unwrap_or_default();
        self.bar = Some(TextEdit::new(""));
        self.bar_at = 0;
        tx.focus("bar", false);
    }

    pub fn close_bar(&mut self, tx: &mut Tx) {
        if self.is_heard(crate::ear::To::Bar) {
            self.ear = None;
        }
        self.bar = None;
        tx.blur();
    }

    pub fn hits(&self) -> Vec<Hit> {
        let Some(bar) = &self.bar else { return Vec::new() };
        let raw = bar.text.trim();
        let typed = raw.to_lowercase();
        let mut out: Vec<Hit> = COMMANDS.iter().filter(|(n, id)| fits(n, &typed) && self.can(id)).map(|(n, id)| Hit::Command(n, id)).take(5).collect();
        if typed.is_empty() {
            return out;
        }
        out.extend(self.sorts().into_iter().filter(|s| fits(s.name(), &typed)).map(Hit::Sort));
        out.extend(self.lists.iter().filter(|l| fits(&l.name, &typed)).map(|l| Hit::List(l.n, l.name.clone())));
        out.extend(self.accounts.iter().filter(|a| a.email.contains(&typed)).map(|a| Hit::Account(a.email.clone())));
        let person = |n: &str, a: &str| fits(n, &typed) || a.starts_with(&typed);
        out.extend(self.senders.iter().filter(|s| person(&s.name, &s.address)).take(3).map(|s| Hit::From(s.name.clone(), s.address.clone())));
        out.extend(self.contacts.iter().filter(|(n, a)| person(n, a)).take(2).map(|(n, a)| Hit::Person(n.clone(), a.clone())));
        out.extend(self.contacts.iter().filter(|(n, a)| person(n, a)).take(2).map(|(n, a)| Hit::To(n.clone(), a.clone())));
        out.truncate(MOST - 2);
        out.push(Hit::Search(raw.into()));
        out.extend(self.can_ask().then(|| Hit::Ask(raw.into())));
        out
    }

    pub fn take_hit(&mut self, i: usize, tx: &mut Tx) {
        let mut hits = self.hits();
        if hits.is_empty() {
            return;
        }
        let hit = hits.swap_remove(i.min(hits.len() - 1));
        self.close_bar(tx);
        match hit {
            Hit::Command(_, id) => self.command(id, tx),
            Hit::Sort(s) => self.show_sort(s, tx),
            Hit::List(n, _) => self.open_list(n, tx),
            Hit::Account(email) => self.choose(Some(email), tx),
            Hit::From(_, address) => {
                self.choose(None, tx);
                self.filter(Some(address), tx);
            }
            Hit::Person(_, address) => self.open_person(&address, tx),
            Hit::To(name, address) => {
                self.write_new(tx);
                if let Some(w) = &mut self.writing {
                    w.to = TextEdit::new(if name.is_empty() { address } else { format!("\"{}\" <{address}>", name.replace('"', "")) });
                    tx.focus("subject", false);
                }
            }
            Hit::Search(q) => {
                self.search = TextEdit::new(q);
                self.search_everywhere();
            }
            Hit::Ask(q) => self.ask_page(&q, tx),
        }
    }

    /// The keys that work while the bar is open.
    pub fn bar_key(&mut self, key: &Key, tx: &mut Tx) -> bool {
        let last = self.hits().len().saturating_sub(1);
        match key {
            Key::Down => self.bar_at = (self.bar_at + 1).min(last),
            Key::Up => self.bar_at = self.bar_at.saturating_sub(1),
            Key::Escape => self.close_bar(tx),
            _ => return false,
        }
        true
    }
}
