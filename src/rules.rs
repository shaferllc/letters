//! Rules that archive mail without being asked.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// Its number where rules are kept. 0 for one not kept yet.
    #[serde(skip)]
    pub n: i64,
    pub account: String,
    /// Who the mail is from. Empty for anyone.
    pub address: String,
    /// Only mail that says one of these, separated by commas. Empty for all of it.
    pub says: String,
    /// Leaves mail that says one of these.
    pub unless: String,
    /// How many days mail stays in the inbox first.
    pub days: i64,
    /// Leaves the mail where it is, for a rule that only tells something else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stay: bool,
    /// A web address told of each message as it comes in. Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hook: String,
}

fn phrases(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(',').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty())
}

impl Rule {
    /// Archives everything from a sender as it comes in.
    pub fn from(account: &str, address: &str) -> Self {
        Self { account: account.into(), address: address.into(), ..Self::default() }
    }

    pub fn is_plain(&self) -> bool {
        self.says.is_empty() && self.unless.is_empty() && self.days == 0 && !self.stay && self.hook.is_empty() && !self.address.is_empty()
    }

    /// Whether it says enough to be safe. One for anyone's mail has to look for something.
    pub fn is_whole(&self) -> bool {
        !self.address.is_empty() || phrases(&self.says).any(|p| p.chars().count() >= 3)
    }

    /// Whether an address is who it's about: that address, or anyone at a place like aol.com.
    fn is_from(&self, address: &str) -> bool {
        if self.address.is_empty() || self.address == address {
            return true;
        }
        let place = self.address.trim_start_matches('@');
        let at = crate::provider::domain(address);
        !place.contains('@') && !at.is_empty() && (at == place || at.strip_suffix(place).is_some_and(|r| r.ends_with('.')))
    }

    /// Whether it means a message from `address` in `account`, whatever its age.
    pub fn means(&self, account: &str, address: &str, subject: &str, body: &str) -> bool {
        if self.account != account || !self.is_whole() || !self.is_from(address) {
            return false;
        }
        if self.says.is_empty() && self.unless.is_empty() {
            return true;
        }
        let text = format!("{subject}\n{body}").to_lowercase();
        let mut says = phrases(&self.says).peekable();
        (says.peek().is_none() || says.any(|p| text.contains(&p))) && !phrases(&self.unless).any(|p| text.contains(&p))
    }

    /// Where it tells, without the rest of the address, which can hold a secret.
    pub fn host(&self) -> &str {
        self.hook.trim_start_matches("https://").split(['/', '?', '#']).next().unwrap_or_default()
    }

    pub fn due(&self, received: i64, now: i64) -> bool {
        received + self.days * 86_400 <= now
    }

    /// It in words.
    pub fn told(&self) -> String {
        let mut out = String::from(if self.stay { "Watch for " } else { "Archive " });
        out += &if self.address.is_empty() { "mail".into() } else { format!("mail from {}", self.address) };
        if !self.says.is_empty() {
            out += &format!(" that says {}", self.says);
        }
        if !self.unless.is_empty() {
            out += &format!(" unless it says {}", self.unless);
        }
        if !self.hook.is_empty() {
            out += &format!(" and tell {}", self.host());
        }
        if self.stay {
            return out;
        }
        out += &match self.days {
            0 => ", as it comes in".into(),
            1 => ", after a day".into(),
            n => format!(", after {n} days"),
        };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_match_what_they_say() {
        let cron = Rule { unless: "error, failed".into(), ..Rule::from("me", "cron@a.test") };
        assert!(cron.means("me", "cron@a.test", "Cron <run>", "all well"));
        assert!(!cron.means("me", "cron@a.test", "Cron <run>", "2 jobs FAILED"));
        assert!(!cron.means("other", "cron@a.test", "", "") && !cron.means("me", "x@a.test", "", ""));
        for place in ["aol.com", "@aol.com"] {
            let all = Rule::from("me", place);
            assert!(all.means("me", "bob@aol.com", "", "") && all.means("me", "x@mail.aol.com", "", ""));
            assert!(!all.means("me", "bob@notaol.com", "", "") && !all.means("me", "aol.com@x.test", "", ""));
        }
        let codes = Rule { account: "me".into(), says: "sign-in code, verification code".into(), days: 1, ..Rule::default() };
        assert!(codes.means("me", "any@a.test", "Your verification code", "") && !codes.means("me", "any@a.test", "Hi", ""));
        assert!(!codes.due(0, 86_399) && codes.due(0, 86_400));
        assert_eq!(codes.told(), "Archive mail that says sign-in code, verification code, after a day");
        let all = Rule { account: "me".into(), says: " , a".into(), ..Rule::default() };
        assert!(!all.means("me", "x@a.test", "a", "a"), "a rule for everyone has to look for something");
    }
}
