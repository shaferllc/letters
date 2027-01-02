//! A message's full headers: who it says it's from, whether that was checked, and the way it came.

use crate::app::App;
use crate::sync::Job;

/// The headers on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heads {
    pub id: i64,
    /// Nothing while they're on their way.
    pub raw: Option<String>,
    pub gone: bool,
}

/// One server a message passed through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hop {
    pub from: String,
    pub by: String,
    pub at: Option<i64>,
    /// Seconds since the one before.
    pub after: Option<i64>,
}

/// Each header and its value, with folded lines joined.
pub fn fields(raw: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in raw.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            out.push((name.trim().into(), value.trim().into()));
        }
    }
    out
}

pub fn first<'a>(all: &'a [(String, String)], name: &str) -> Option<&'a str> {
    all.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// The word after `name`, up to a space or a bracket.
fn after<'a>(value: &'a str, name: &str) -> &'a str {
    let at = if value.starts_with(name) { Some(name.len()) } else { value.find(&format!(" {name}")).map(|i| i + name.len() + 1) };
    at.and_then(|i| value[i..].split_whitespace().next()).unwrap_or_default().trim_end_matches(';')
}

/// The servers it came through, first to last.
pub fn hops(all: &[(String, String)]) -> Vec<Hop> {
    let mut out: Vec<Hop> = Vec::new();
    for (_, v) in all.iter().rev().filter(|(n, _)| n.eq_ignore_ascii_case("received")) {
        let at = v.rsplit_once(';').and_then(|(_, d)| mail_parser::DateTime::parse_rfc822(d.trim())).map(|d| d.to_timestamp());
        let last = out.last().and_then(|h| h.at);
        out.push(Hop { from: after(v, "from ").into(), by: after(v, "by ").into(), at, after: at.zip(last).map(|(a, b)| (a - b).max(0)) });
    }
    out
}

/// What the receiving service found when it checked the sender: SPF, DKIM and DMARC.
pub fn checks(all: &[(String, String)]) -> Vec<(&'static str, String)> {
    // The first is the receiving service's own. Ones below it could have been written by anyone.
    let Some(said) = first(all, "Authentication-Results").map(str::to_lowercase) else { return Vec::new() };
    [("SPF", "spf="), ("DKIM", "dkim="), ("DMARC", "dmarc=")]
        .into_iter()
        .filter_map(|(name, key)| {
            let i = said.find(key)? + key.len();
            Some((name, said[i..].chars().take_while(|c| c.is_ascii_alphabetic()).collect()))
        })
        .collect()
}

impl App {
    /// Shows a message's headers, or puts them away.
    pub fn show_heads(&mut self, id: i64) {
        if self.heads.as_ref().is_some_and(|h| h.id == id) {
            self.heads = None;
            return;
        }
        let raw = self.store.heads(id);
        let missing = raw.is_none();
        self.heads = Some(Heads { id, raw, gone: false });
        if missing && let Ok(Some((account, key))) = self.store.place(id) {
            match self.accounts.iter().find(|a| a.email == account).filter(|a| a.can_tell()) {
                Some(a) => a.tell(Job::Head(id, key)),
                None if cfg!(test) => {}
                None => {
                    self.heads = None;
                    self.say("Letters needs to be connected to get the headers");
                }
            }
        }
    }

    pub fn got_heads(&mut self, id: i64, raw: Option<Vec<u8>>) {
        let raw = raw.map(|r| String::from_utf8_lossy(&r).trim_end().to_string());
        if let Some(r) = &raw {
            self.store.set_heads(id, r).ok();
        }
        if self.facts.as_ref().is_some_and(|f| f.id == id) {
            self.work_out_facts();
            if let Some(f) = &mut self.facts { f.waiting = false }
        }
        if let Some(h) = self.heads.as_mut().filter(|h| h.id == id) {
            h.gone = raw.is_none();
            h.raw = raw;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_say_how_mail_came() {
        let raw = "Received: by 10.0.0.1 with SMTP id x;\r\n        Mon, 28 Dec 2026 18:00:09 -0700 (MST)\r\nReceived: from mail.shop.test (mail.shop.test [1.2.3.4])\r\n by mx.google.com with ESMTPS id y; Mon, 28 Dec 2026 18:00:05 -0700\r\nAuthentication-Results: mx.google.com;\r\n dkim=pass header.i=@shop.test; spf=softfail; dmarc=fail\r\nSubject: Hi\r\n";
        let all = fields(raw);
        assert_eq!(first(&all, "subject"), Some("Hi"));
        let h = hops(&all);
        assert_eq!((h[0].from.as_str(), h[0].by.as_str(), h[1].by.as_str(), h[1].after), ("mail.shop.test", "mx.google.com", "10.0.0.1", Some(4)));
        assert_eq!(checks(&all), [("SPF", "softfail".into()), ("DKIM", "pass".into()), ("DMARC", "fail".into())]);
        assert!(hops(&fields("nonsense\r\nReceived:")).len() == 1);
    }
}
