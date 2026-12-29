//! The inbox in parts: people, invitations, newsletters and alerts.

use std::collections::HashMap;

use rune::Tx;

use crate::app::{App, LIST, Shelf};
use crate::store::Mail;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    People,
    Invites,
    News,
    Alerts,
    All,
}

impl Tab {
    pub const EACH: [Self; 5] = [Self::People, Self::Invites, Self::News, Self::Alerts, Self::All];

    pub fn name(self) -> &'static str {
        match self {
            Self::People => "People",
            Self::Invites => "Invites",
            Self::News => "News",
            Self::Alerts => "Alerts",
            Self::All => "All",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::People => "tab-people",
            Self::Invites => "tab-invites",
            Self::News => "tab-news",
            Self::Alerts => "tab-alerts",
            Self::All => "tab-all",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        Self::EACH.into_iter().find(|t| t.word() == word)
    }
}

/// Whether a subject is about something that happened to this reader's own account or order.
fn tells(subject: &str) -> bool {
    const SAYS: [&str; 30] = [
        "exception", "error", "failed", "failure", "is down", "cron", "critical", "incident", "outage", "receipt",
        "invoice", "your bill", "payment", "statement", "your order", "order #", "order confirm", "shipped", "delivered",
        "out for delivery", "tracking number", "appointment", "verify", "verification", "confirm your", "security",
        "sign-in", "password", "renewal", "agreement",
    ];
    let subject = subject.to_lowercase();
    SAYS.iter().any(|w| subject.contains(w))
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
        match m.bulk {
            false => Tab::People,
            true if self.leavable.contains(&m.id) && !tells(&m.subject) => Tab::News,
            true => Tab::Alerts,
        }
    }

    /// Shows a sender's mail in one tab from now on.
    pub fn place(&mut self, address: &str, tab: Tab) {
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
        self.list();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::tells;

    #[test]
    fn news_is_told_from_what_happened() {
        assert!(tells("Your order has shipped") && tells("dply queue is down") && tells("Security alert"));
        assert!(!tells("Unwrap 25% off") && !tells("Free delivery and a promo code") && !tells("December updates"));
    }
}
