//! The inbox in parts: people, invitations, and everything else.

use std::collections::HashMap;

use rune::Tx;

use crate::app::{App, LIST, Shelf};
use crate::store::Mail;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    People,
    Invites,
    /// What machines and lists send, which sorts itself into categories.
    Rest,
    All,
    /// One someone made, by its place among the ones they have.
    Mine(usize),
}

impl Tab {
    pub const EACH: [Self; 4] = [Self::People, Self::Invites, Self::Rest, Self::All];

    pub fn name(self) -> &'static str {
        match self {
            Self::People => "People",
            Self::Invites => "Invites",
            Self::Rest => "Other",
            Self::All | Self::Mine(_) => "All",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::People => "tab-people",
            Self::Invites => "tab-invites",
            Self::Rest => "tab-rest",
            Self::All | Self::Mine(_) => "tab-all",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        // What these were called before they were one.
        let word = if matches!(word, "tab-news" | "tab-alerts") { "tab-rest" } else { word };
        Self::EACH.into_iter().find(|t| t.word() == word)
    }
}

/// Whether an address is a machine's, whatever its mail looks like.
pub fn is_machine(address: &str) -> bool {
    let name = address.split('@').next().unwrap_or_default().replace(['-', '_', '.', '+'], "");
    ["noreply", "donotreply", "notification", "mailer", "automated", "bounce", "postmaster", "invoice", "receipt", "statements"].iter().any(|w| name.contains(w))
}

/// Whether an address is a company's front desk, which software writes from as often as people do.
fn is_desk(address: &str) -> bool {
    matches!(address.split('@').next().unwrap_or_default(), "hello" | "hi" | "info" | "team" | "support" | "billing" | "sales" | "contact" | "admin" | "office" | "accounts" | "help" | "service")
}

/// Whether what a front desk sent reads like software wrote it.
fn is_form(address: &str, subject: &str, snippet: &str) -> bool {
    is_desk(address) && !subject.to_lowercase().starts_with("re:") && (subject.starts_with('[') || crate::sorts::guess(subject, snippet, address, false) != crate::sorts::Sort::Updates)
}

impl App {
    pub fn kept_tabs(store: &crate::store::Store) -> HashMap<String, String> {
        store.setting("tabs").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Where a message belongs: where its sender was put, or else what it looks like.
    pub fn tab_of(&self, m: &Mail) -> Tab {
        if self.invites.contains_key(&m.id) {
            return Tab::Invites;
        }
        if let Some(t) = self.placed.get(&m.address).and_then(|w| Tab::of(w)) {
            return t;
        }
        if m.bulk || is_machine(&m.address) || (is_form(&m.address, &m.subject, &m.snippet) && !self.store.is_trusted(&m.address)) { Tab::Rest } else { Tab::People }
    }

    /// Shows a sender's mail in one tab from now on.
    pub fn place(&mut self, address: &str, tab: Tab) {
        if let Some(m) = self.mail.iter().find(|m| m.address == address).cloned() {
            let was = self.tab_of(&m);
            if was != tab {
                self.missed("tab", &m, was.name(), tab.name());
            }
        }
        self.placed.insert(address.into(), tab.word().into());
        self.store.set_setting("tabs", &serde_json::to_string(&self.placed).unwrap_or_default()).ok();
        self.list();
    }

    pub fn unplace(&mut self, address: &str) {
        self.placed.remove(address);
        self.store.set_setting("tabs", &serde_json::to_string(&self.placed).unwrap_or_default()).ok();
        self.list();
    }

    /// Whether the list is the inbox as a whole, which is what the tabs divide.
    pub fn is_tabbed(&self) -> bool {
        self.shelf == Shelf::Inbox && self.sort.is_none() && self.sender.is_none() && self.search.text.trim().is_empty()
    }

    pub fn turn_tab(&mut self, tab: Tab, tx: &mut Tx) {
        self.choose(self.only.clone(), tx);
        self.search.clear();
        self.tab = tab;
        self.recall_kinds();
        self.list();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machines_are_told_from_people() {
        assert!(is_machine("no-reply@a.test") && is_machine("notifications+x@a.test") && !is_machine("nora@a.test"));
        assert!(is_form("hello@a.test", "[A] Subscription cancelled", "") && is_form("hello@a.test", "Verify your email address", ""));
        assert!(!is_form("hello@a.test", "Thursday", "Are you free?") && !is_form("nora@a.test", "[A] Plans", ""));
        assert_eq!(Tab::of("tab-news"), Some(Tab::Rest));
    }
}
