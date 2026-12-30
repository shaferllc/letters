//! Someone who looks like a person you know and isn't, or is writing from somewhere new.

use crate::app::App;
use crate::provider::domain;
use crate::store::Mail;

/// A site's name with letters that pass for others made the same.
fn plain(site: &str) -> String {
    site.to_lowercase().replace("rn", "m").replace("vv", "w").replace("cl", "d").replace('0', "o").replace(['1', 'i'], "l").replace('5', "s").replace(['-', '_'], "")
}

/// Whether one site's name could be taken for another's.
pub fn passes_for(site: &str, known: &str) -> bool {
    let (Some((a, _)), Some((b, _))) = (site.rsplit_once('.'), known.rsplit_once('.')) else { return false };
    if site == known || b.len() < 5 || site.ends_with(&format!(".{known}")) || known.ends_with(&format!(".{site}")) {
        return false;
    }
    // The same name at another ending, letters that look alike, or one letter off in a long name.
    a == b || plain(a) == plain(b) || (b.len() >= 8 && crate::check::apart(a, b) == 1)
}

impl App {
    /// What to know about a sender who looks like someone familiar.
    pub fn looks_like(&self, m: &Mail) -> Option<String> {
        if self.is_mine(&m.account, &m.address) || self.store.is_trusted(&m.address) || self.store.sent_before(&m.address, m.id) >= 3 || self.suspects.contains_key(&m.id) {
            return None;
        }
        let from = domain(&m.address);
        // Apple's hidden addresses all come from one place and say nothing about who's behind them.
        if from == "privaterelay.appleid.com" {
            return None;
        }
        let known = self.store.regulars().unwrap_or_default();
        let name = m.name.trim();
        if !m.bulk && name.split_whitespace().count() >= 2 && !crate::tabs::is_machine(&m.address)
            && let Some((_, usual)) = known.iter().find(|(n, a)| n.eq_ignore_ascii_case(name) && !a.eq_ignore_ascii_case(&m.address))
        {
            return Some(format!("{name} usually writes from {usual}. This came from {}.", m.address));
        }
        let (_, usual) = known.iter().find(|(_, a)| !crate::spam::is_free(a) && passes_for(from, domain(a)))?;
        // The other one may be just as familiar.
        if known.iter().any(|(_, a)| domain(a) == from) {
            return None;
        }
        Some(format!("{from} is easily taken for {}, which writes to you often.", domain(usual)))
    }

    /// Takes someone's word that it's them.
    pub fn is_them(&mut self, address: &str) {
        self.store.trust(address, true).ok();
        self.store.meet(address).ok();
        self.strange.clear();
        self.refresh();
        self.say("Letters knows this address now");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_that_pass_for_others_are_noticed() {
        for (a, b) in [("northfork.co", "northfork.test"), ("n0rthfork.test", "northfork.test"), ("rnicrosoft.com", "microsoft.com"), ("washingtonlan.com", "washingtonian.com"), ("north-fork.test", "northfork.test")] {
            assert!(passes_for(a, b), "{a} {b}");
        }
        for (a, b) in [("mail.northfork.test", "northfork.test"), ("northfork.test", "northfork.test"), ("dply.io", "dplx.io"), ("target.com", "forget.com"), ("a.com", "b.com")] {
            assert!(!passes_for(a, b), "{a} {b}");
        }
    }
}
