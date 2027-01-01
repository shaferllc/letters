//! What someone's corrections add up to. Each is shown first, and nothing changes until they say so.

use std::collections::HashMap;

use rune::{El, Tx, col, row, text};

use crate::app::{App, plural};
use crate::pages::{button, group, soft};
use crate::sorts::{Sort, guess};
use crate::theme::{Theme, font, leaded};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    Block(String),
    Allow(String),
    /// A category stays this many days in the inbox.
    Stay(Sort, i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Idea {
    pub what: String,
    pub why: String,
    pub does: &'static str,
    pub fix: Fix,
}

impl Idea {
    fn key(&self) -> String {
        match &self.fix {
            Fix::Block(w) => format!("block {w}"),
            Fix::Allow(w) => format!("allow {w}"),
            Fix::Stay(s, d) => format!("stay {} {d}", s.word()),
        }
    }
}

impl App {
    fn turned_down(&self) -> Vec<String> {
        self.store.setting("tune no").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Patterns in what's been corrected, the clearest first.
    pub fn ideas(&self) -> Vec<Idea> {
        let all: Vec<(String, String, String, String)> = self.store.misses().unwrap_or_default().iter().map(|v| {
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            (s("kind"), s("address"), s("subject"), s("was"))
        }).collect();
        let per = |kind: &str| {
            let mut n: HashMap<&str, usize> = HashMap::new();
            for (_, a, ..) in all.iter().filter(|(k, ..)| k == kind) {
                *n.entry(a.as_str()).or_default() += 1;
            }
            let mut v: Vec<(&str, usize)> = n.into_iter().filter(|(a, n)| *n > 1 && !a.is_empty()).collect();
            v.sort_by_key(|(a, n)| (std::cmp::Reverse(*n), *a));
            v
        };
        let mut out = Vec::new();
        for (a, n) in per("junk not caught") {
            // Someone who was let back in since isn't junk after all.
            if !self.is_blocked(a) && !self.lists_say.contains_key(a) && !per("not junk").iter().any(|(x, _)| *x == a) {
                out.push(Idea { what: format!("Block {a}"), why: format!("You’ve marked their mail as junk {n} times"), does: "Block", fix: Fix::Block(a.into()) });
            }
        }
        for (a, n) in per("not junk") {
            if self.lists_say.get(a) != Some(&true) {
                out.push(Idea { what: format!("Always let in {a}"), why: format!("You’ve taken their mail out of Junk {n} times"), does: "Allow", fix: Fix::Allow(a.into()) });
            }
        }
        let sold: Vec<&str> = all.iter().filter(|(k, a, s, _)| k == "junk not caught" && matches!(guess(s, "", a, true), Sort::Offers | Sort::Letters)).map(|(_, a, ..)| a.as_str()).collect();
        let places = sold.iter().collect::<std::collections::HashSet<_>>().len();
        let stay = self.stays(Sort::Offers);
        if places >= 5 && (stay == 0 || stay > 2) {
            out.push(Idea {
                what: "Archive offers after 2 days".into(),
                why: format!("You’ve marked adverts from {places} different senders as junk. Offers {} now", if stay == 0 { "never leave by themselves".into() } else { format!("stay {}", plural(stay as usize, "day")) }),
                does: "Do That", fix: Fix::Stay(Sort::Offers, 2),
            });
        }
        let mut back: HashMap<Sort, usize> = HashMap::new();
        for (_, a, s, _) in all.iter().filter(|(k, _, _, was)| k == "moved" && was == "Tidying up") {
            *back.entry(guess(s, "", a, true)).or_default() += 1;
        }
        let mut back: Vec<(Sort, usize)> = back.into_iter().filter(|(s, n)| *n > 2 && self.stays(*s) > 0).collect();
        back.sort_by_key(|(s, n)| (std::cmp::Reverse(*n), s.word()));
        for (s, n) in back {
            // Offers can't be asked to go sooner and later at once.
            if !out.iter().any(|i| matches!(i.fix, Fix::Stay(x, _) if x == s)) {
                let days = self.stays(s) * 2;
                out.push(Idea { what: format!("Keep {} for {days} days", s.name().to_lowercase()), why: format!("You’ve brought back {n} that were tidied away"), does: "Do That", fix: Fix::Stay(s, days) });
            }
        }
        let no = self.turned_down();
        out.retain(|i| !no.contains(&i.key()));
        out
    }

    pub fn take_idea(&mut self, i: &Idea, tx: &mut Tx) {
        match &i.fix {
            Fix::Block(w) => return self.block_now(&[w.clone()], false, tx),
            Fix::Allow(w) => {
                self.set_gate(w, true, "You allowed them");
                self.read_gate();
            }
            Fix::Stay(s, days) => {
                let (word, days) = (s.word().to_string(), *days);
                self.prefer(move |p| { p.stays.insert(word, days); }, tx);
            }
        }
        self.say(&format!("Done: {}", i.what));
    }

    pub fn turn_down(&mut self, i: &Idea) {
        let mut no = self.turned_down();
        no.push(i.key());
        self.store.set_setting("tune no", &serde_json::to_string(&no).unwrap_or_default()).ok();
    }
}

pub fn page(app: &App, t: &Theme, hair: f32, body: El) -> El {
    let (all, n) = (app.ideas(), app.store.misses().map_or(0, |m| m.len()));
    let head = match (all.len(), n) {
        (0, 0) => "Nothing to learn from yet".into(),
        (0, _) => "Nothing to change".into(),
        (k, _) => format!("{} from your corrections", plural(k, "idea")),
    };
    let body = body.child(crate::hero::top(app, crate::hero::Scene::Mind, "AI Activity", head)).child(crate::mind::tabs(app, t));
    let body = if all.is_empty() { body } else {
        body.child(group(t, hair, all.into_iter().enumerate().map(|(k, i)| {
            let (yes, no) = (i.clone(), i.clone());
            row().key(format!("idea-{k}")).w_full().px(14.0).py(11.0).gap(10.0).items_center()
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(text(i.what.clone()).font(leaded(13.5, 600.0, 20.0)).color(t.text).wrap_anywhere().w_full())
                    .child(text(i.why.clone()).font(font(12.5, 400.0)).color(t.soft).wrap().w_full()))
                .child(button(t, &format!("idea-{k}-no"), "No Thanks", false).on_press(move |s: &mut App| s.turn_down(&no)))
                .child(button(t, &format!("idea-{k}-yes"), i.does, true).on_press(move |s: &mut App, tx: &mut Tx| s.take_idea(&yes, tx)))
        }).collect()))
    };
    body.child(soft(t, format!("Worked out on this Mac from the {} it has noted: junk it missed, mail you brought back and mail that wasn’t junk. Nothing changes until you press a button.", plural(n, "correction"))))
}
