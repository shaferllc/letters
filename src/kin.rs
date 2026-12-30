//! Search by meaning. "Money back" is written "refund" in the mail itself, so the words that go with the
//! ones typed are looked for too: first those macOS knows to be near them, then those this Mac's own model
//! thinks of. What fits best comes first. Nothing leaves this Mac.

use std::collections::HashMap;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use crate::app::{App, now};

/// How many messages to show, and how good one has to be next to the best.
const MOST: usize = 40;
const FAIR: f64 = 0.4;

#[derive(Clone, Debug, Default)]
pub struct Kin {
    pub query: String,
    /// Each typed word with the ones near it.
    pub near: Vec<Vec<String>>,
    /// What the model thought of.
    pub more: Vec<String>,
    pub thinking: bool,
}

impl Kin {
    /// The words it went by, but for the ones typed.
    pub fn told(&self) -> String {
        let mut out: Vec<&str> = Vec::new();
        let near = self.near.iter().flat_map(|n| n.iter().skip(1)).filter(|_| self.more.len() < 3);
        for w in self.more.iter().chain(near) {
            if !out.contains(&w.as_str()) {
                out.push(w);
            }
        }
        out.truncate(8);
        out.join(", ")
    }
}

fn near(words: &[String]) -> Option<Vec<Vec<String>>> {
    use std::io::Write;
    let mut c = Command::new(crate::web::helper()?).arg("near").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    c.stdin.take()?.write_all(json!(words).to_string().as_bytes()).ok()?;
    serde_json::from_slice(&c.wait_with_output().ok()?.stdout).ok()
}

/// The words a model gave, without what's no use to look for.
pub fn useful(said: &Value, typed: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in said["words"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let w = w.trim().to_lowercase();
        if (3..=24).contains(&w.chars().count()) && !w.contains(char::is_whitespace) && !typed.contains(&w) && !out.contains(&w) && !["email", "message", "mail", "the", "and"].contains(&w.as_str()) {
            out.push(w);
        }
    }
    out.truncate(10);
    out
}

impl App {
    /// Looks for mail that means what's typed.
    pub fn look_related(&mut self) {
        let query = self.search.text.trim().to_string();
        let l = crate::look::read(&query, now());
        let typed: Vec<String> = l.words.iter().flat_map(|w| w.split_whitespace()).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| w.chars().count() > 2).take(6).collect();
        if typed.is_empty() {
            return self.say("Type a few words about what you’re looking for");
        }
        self.kin = Some(Kin { query: query.clone(), near: typed.iter().map(|w| vec![w.clone()]).collect(), more: Vec::new(), thinking: true });
        self.list();
        let Some(handle) = self.handle.clone() else { return };
        let (q, words) = (query.clone(), typed.clone());
        std::thread::spawn(move || {
            if let Some(all) = near(&words) {
                handle.update(move |app, _| app.got_near(&q, all));
            }
        });
        let ask = format!(
            "Give 10 other short everyday words for finding an email about \"{}\". One word each, lowercase, no phrases. For example, for \"doctor visit\": appointment, clinic, physician, checkup, patient, exam, referral, nurse, hospital, reschedule. Now for \"{}\":",
            typed.join(" "), typed.join(" ")
        );
        let shape = json!({"type": "object", "additionalProperties": false, "required": ["words"], "properties": {"words": {"type": "array", "maxItems": 10, "items": {"type": "string"}}}});
        self.have_mac("Search by meaning", &query.clone(), ask, shape, move |app, said| {
            let more = said.map(|v| useful(&v, &typed)).unwrap_or_default();
            if let Some(k) = app.kin.as_mut().filter(|k| k.query == query) {
                k.thinking = false;
                k.more = more;
                app.list();
            }
        });
    }

    pub fn got_near(&mut self, query: &str, all: Vec<Vec<String>>) {
        if let Some(k) = self.kin.as_mut().filter(|k| k.query == query && k.near.len() == all.len()) {
            for (mine, more) in k.near.iter_mut().zip(all) {
                mine.extend(more);
            }
            self.list();
        }
    }

    pub fn stop_related(&mut self) {
        self.kin = None;
        self.list();
    }

    /// The best messages, best first. A word few messages have says more than one that's in many, and
    /// one in the subject says more than one somewhere in the text.
    pub fn related(&self, k: &Kin) -> Vec<i64> {
        let l = crate::look::read(&k.query, now());
        let all = self.store.how_many().unwrap_or(1).max(1) as f64;
        let mut score: HashMap<i64, f64> = HashMap::new();
        let mut group = |words: &[(String, f64)]| {
            // Several ways to say one thing count once, by the best of them.
            let mut best: HashMap<i64, f64> = HashMap::new();
            for (w, weight) in words {
                let Ok((whole, top)) = self.store.having(w, &l) else { continue };
                let rare = (all / (1.0 + whole.len() as f64)).ln().max(0.0) * weight;
                for id in &whole {
                    let s = rare * if top.contains(id) { 1.0 } else { 0.5 };
                    let b = best.entry(*id).or_default();
                    *b = b.max(s);
                }
            }
            for (id, s) in best {
                *score.entry(id).or_default() += s;
            }
        };
        // Near words are guesses made without the rest of the request, so they give way to the model's.
        let guess = k.more.len() < 3;
        for g in &k.near {
            group(&g.iter().enumerate().filter(|(i, _)| *i == 0 || guess).map(|(i, w)| (w.clone(), match i { 0 if w.chars().count() < 5 => 0.6, 0 => 1.2, _ => 0.6 })).collect::<Vec<_>>());
        }
        for w in &k.more {
            group(&[(w.clone(), 0.7)]);
        }
        let mut found: Vec<(i64, f64)> = score.into_iter().collect();
        // Long mail has a word for everything, and adverts more so.
        let sizes = self.store.lengths(&found.iter().map(|f| f.0).collect::<Vec<_>>()).unwrap_or_default();
        for f in &mut found {
            let (long, bulk) = sizes.get(&f.0).copied().unwrap_or((0, false));
            f.1 *= (1.0 / (1.0 + (long as f64 / 1500.0))).max(0.12).sqrt() * if bulk { 0.85 } else { 1.0 };
        }
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
        let least = found.first().map_or(0.0, |f| f.1 * FAIR);
        found.retain(|f| f.1 > 0.0 && f.1 >= least);
        found.truncate(MOST);
        found.into_iter().map(|f| f.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_worth_looking_for_are_kept() {
        let said = json!({"words": ["Refund", "refund", "money", "credit note", "ok", "return", "email"]});
        assert_eq!(useful(&said, &["money".into(), "back".into()]), ["refund", "return"]);
        let k = Kin { near: vec![vec!["money".into(), "cash".into()]], more: vec!["refund".into(), "cash".into()], ..Kin::default() };
        assert_eq!(k.told(), "refund, cash");
    }
}
