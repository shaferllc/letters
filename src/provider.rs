//! What differs between the mail services Letters can sign in to.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Google,
    Apple,
    /// Proton's Bridge app, which runs on this Mac and does the decrypting.
    Proton,
    /// Any other service, whose servers are in `servers.rs`.
    Other,
}

const PROTON: [&str; 3] = ["proton.me", "protonmail.com", "pm.me"];

/// The endings of addresses Apple gives out itself.
const APPLE: [&str; 3] = ["icloud.com", "me.com", "mac.com"];

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Apple => "apple",
            Self::Proton => "proton",
            Self::Other => "imap",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        [Self::Google, Self::Apple, Self::Proton, Self::Other].into_iter().find(|k| k.code() == s)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Gmail",
            Self::Apple => "iCloud",
            Self::Proton => "Proton",
            Self::Other => "The mail service",
        }
    }

    /// Its mail on the web.
    pub fn web(self) -> &'static str {
        match self {
            Self::Google => "Gmail",
            Self::Apple => "iCloud Mail",
            Self::Proton => "Proton Mail",
            Self::Other => "the Web",
        }
    }

    /// Where that is.
    pub fn inbox(self, email: &str) -> String {
        match self {
            Self::Google => format!("https://mail.google.com/mail/?authuser={email}"),
            Self::Apple => "https://www.icloud.com/mail/".into(),
            Self::Proton => "https://mail.proton.me/".into(),
            Self::Other => crate::servers::of(email).map(|s| s.web).filter(|w| !w.is_empty()).unwrap_or_else(|| format!("https://{}/", domain(email))),
        }
    }

    /// Where its away message is set. Only the service can send one while this Mac is asleep.
    pub fn away(self, email: &str) -> Option<String> {
        match self {
            Self::Google => Some(format!("https://mail.google.com/mail/?authuser={email}#settings/general")),
            Self::Apple => Some("https://www.icloud.com/mail/".into()),
            Self::Proton => Some("https://account.proton.me/mail/auto-reply".into()),
            Self::Other => None,
        }
    }

    pub fn host(self) -> &'static str {
        match self {
            Self::Google => "imap.gmail.com",
            Self::Apple => "imap.mail.me.com",
            Self::Proton => "127.0.0.1",
            Self::Other => "",
        }
    }

    /// What the password is kept under in the Keychain.
    pub fn service(self) -> &'static str {
        match self {
            Self::Google => "app.letters.gmail",
            Self::Apple => "app.letters.icloud",
            Self::Proton => "app.letters.proton",
            Self::Other => "app.letters.imap",
        }
    }

    /// Who runs an address's mail, when the address alone says so.
    pub fn of_address(email: &str) -> Option<Self> {
        match domain(email) {
            "gmail.com" | "googlemail.com" => Some(Self::Google),
            d if PROTON.contains(&d) => Some(Self::Proton),
            d if APPLE.contains(&d) => Some(Self::Apple),
            _ => None,
        }
    }

    /// Who runs a domain's mail, going by the servers it names for incoming mail.
    pub fn of_servers(servers: &str) -> Option<Self> {
        let named = |ends: &[&str]| {
            (servers.split_whitespace())
                .map(|s| s.trim_end_matches('.').to_lowercase())
                .any(|s| ends.iter().any(|e| s.strip_suffix(e).is_some_and(|r| r.is_empty() || r.ends_with('.'))))
        };
        if named(&["google.com", "googlemail.com"]) {
            Some(Self::Google)
        } else if named(&["mail.icloud.com"]) {
            Some(Self::Apple)
        } else if named(&["protonmail.ch"]) {
            Some(Self::Proton)
        } else {
            None
        }
    }

    /// The names to try signing in with. For its own addresses, Apple wants the part before the @,
    /// and for some accounts the whole address. The part before the @ at a person's own domain could
    /// be someone else's name at iCloud, so that is never tried.
    pub fn users(self, login: &str) -> Vec<String> {
        match (self, login.split_once('@')) {
            (Self::Apple, Some((name, _))) if is_icloud(login) => vec![name.into(), login.into()],
            // Some want the whole address, and some only what's before the @.
            (Self::Other, Some((name, _))) => vec![login.into(), name.into()],
            _ => vec![login.into()],
        }
    }
}

pub fn domain(email: &str) -> &str {
    email.rsplit_once('@').map_or("", |(_, d)| d)
}

/// Whether Apple gave out this address, rather than hosting it at a person's own domain.
pub fn is_icloud(email: &str) -> bool {
    APPLE.contains(&domain(email))
}

/// Whether text is close enough to an address to try.
pub fn is_address(s: &str) -> bool {
    s.split_once('@').is_some_and(|(name, d)| {
        !name.is_empty() && d.contains('.') && !d.starts_with(['.', '-']) && !d.ends_with('.')
            && d.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    }) && !s.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// The id Letters gives a message or conversation. The same one in two accounts gets two ids, and
/// the id never changes, so nothing has to be looked up to know it.
pub fn id(account: &str, key: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in account.bytes().chain([0]).chain(key.bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((h ^ (h >> 31)) >> 1) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_at_your_own_domain_signs_in_as_itself() {
        assert_eq!(Kind::Apple.users("tj@example.test"), ["tj@example.test"]);
        assert_eq!(Kind::Apple.users("tom.s@icloud.com"), ["tom.s", "tom.s@icloud.com"]);
        assert_eq!(Kind::Google.users("tom@gmail.com"), ["tom@gmail.com"]);
    }

    #[test]
    fn addresses_and_mail_servers_say_who_runs_the_mail() {
        assert_eq!(Kind::of_address("a@gmail.com"), Some(Kind::Google));
        assert_eq!(Kind::of_address("a@me.com"), Some(Kind::Apple));
        assert_eq!(Kind::of_address("a@example.test"), None);
        assert_eq!(Kind::of_servers("10 mx01.mail.icloud.com.\n10 mx02.mail.icloud.com.\n"), Some(Kind::Apple));
        assert_eq!(Kind::of_servers("1 ASPMX.L.GOOGLE.COM."), Some(Kind::Google));
        assert_eq!(Kind::of_servers("10 mail.protonmail.ch.\n20 mailsec.protonmail.ch."), Some(Kind::Proton));
        assert_eq!(Kind::of_address("a@pm.me"), Some(Kind::Proton));
        assert_eq!(Kind::of_servers("0 x.mail.protection.outlook.com."), None);
        assert_eq!(Kind::of_servers("0 mx.notgoogle.com."), None);
        assert!(is_address("tj@example.test"));
        for bad in ["tj", "@a.b", "tj@-x.test", "tj@a", "a b@c.test", "tj@a.test;ls"] {
            assert!(!is_address(bad), "{bad}");
        }
    }
}
