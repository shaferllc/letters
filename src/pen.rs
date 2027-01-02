//! Help while writing: answering what they asked one by one, templates, a signature for one person,
//! and one message to several people with each getting their own.

use std::path::PathBuf;

use rune::{El, PopupItem, PopupMenu, TextEdit, Tx, col, el, row, text, text_input};
use serde::{Deserialize, Serialize};

use crate::app::{App, folder, now, plural};
use crate::compose::{Draft, people};
use crate::pages::{button, soft};
use crate::theme::{Theme, font, leaded};

/// Past this it's a mailing, and mail services take it for one.
pub const MOST_APART: usize = 30;

/// A message to start from, with everything but who's asking.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub name: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub body: String,
    pub files: Vec<PathBuf>,
}

/// Several copies of one message that are on their way, and the message they were made from.
#[derive(Clone, Debug)]
pub struct Batch {
    pub ids: Vec<i64>,
    pub whole: Draft,
}

/// The first of a name, for a message that says {name}.
pub fn first_name(name: &str) -> String {
    name.split_whitespace().next().filter(|n| !n.contains('@')).unwrap_or("there").trim_matches(',').to_string()
}

/// A person the way a To line has them.
pub fn spelled(name: &str, address: &str) -> String {
    if name.is_empty() { address.into() } else { format!("\"{}\" <{address}>", name.replace('"', "")) }
}

/// A file that isn't there yet, with this name in this folder.
fn free(dir: &std::path::Path, name: &str) -> PathBuf {
    let mut to = dir.join(name);
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{n} {name}"));
        n += 1;
    }
    to
}

fn copies(files: &[PathBuf], dir: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
    if !files.is_empty() {
        std::fs::create_dir_all(dir)?;
    }
    files.iter().map(|f| {
        let to = free(dir, &crate::files::shown(f));
        std::fs::copy(f, &to).map(|_| to)
    }).collect()
}

impl App {
    // Their questions, one by one

    /// What the message a draft answers asks, when it asks more than one thing.
    pub fn asked_in(&self, d: &Draft) -> Vec<String> {
        if d.answers.is_empty() || d.forwards || !d.calendar.is_empty() {
            return Vec::new();
        }
        let theirs = self.store.by_message(&d.answers).and_then(|id| self.store.get(id).ok().flatten()).filter(|m| !m.bulk && !self.is_mine(&m.account, &m.address));
        let body = theirs.and_then(|m| self.store.body(m.id).ok().flatten()).map(|(b, _)| b).unwrap_or_default();
        let all = crate::check::questions(&body);
        if (2..=12).contains(&all.len()) { all } else { Vec::new() }
    }

    pub fn open_blanks(&mut self, tx: &mut Tx) {
        let Some(w) = self.writing.as_mut().filter(|w| !w.asked.is_empty()) else { return self.say("Open a reply to someone who asked you more than one thing first") };
        w.blanks = w.asked.iter().map(|_| TextEdit::new("")).collect();
        tx.focus("blank-0", false);
    }

    /// Puts each question that was answered in the message, with its answer under it.
    pub fn fill_in(&mut self, tx: &mut Tx) {
        let Some(w) = &mut self.writing else { return };
        let done: Vec<String> = w.asked.iter().zip(&w.blanks).filter(|(_, a)| !a.text.trim().is_empty()).map(|(q, a)| format!("> {q}\n\n{}", a.text.trim())).collect();
        w.blanks.clear();
        if done.is_empty() {
            return tx.focus("body", false);
        }
        let own = w.body.text.trim_end().to_string();
        w.body = TextEdit::new(if own.is_empty() { done.join("\n\n") } else { format!("{own}\n\n{}", done.join("\n\n")) });
        w.asked.clear();
        self.save_writing();
        tx.focus("body", false);
    }

    // Templates

    pub fn templates(&self) -> Vec<(String, Template)> {
        self.store.settings_like("template ").into_iter().filter_map(|(k, v)| Some((k, serde_json::from_str(&v).ok()?))).collect()
    }

    /// Keeps the message being written to start from again. Its files are copied.
    pub fn keep_template(&mut self) {
        self.save_writing();
        let Some(w) = &self.writing else { return self.say("Write the message first, then save it as a template") };
        let d = w.draft.clone();
        if d.subject.trim().is_empty() && d.body.trim().is_empty() {
            return self.say("There’s nothing to save yet");
        }
        let last = self.templates().iter().filter_map(|(k, _)| k.trim_start_matches("template ").parse::<i64>().ok()).max().unwrap_or(0);
        let key = format!("template {:04}", last + 1);
        let name = if d.subject.trim().is_empty() { d.body.split_whitespace().take(6).collect::<Vec<_>>().join(" ") } else { d.subject.trim().to_string() };
        let files = if d.files.is_empty() { Ok(Vec::new()) } else {
            folder().ok_or(std::io::ErrorKind::NotFound.into()).and_then(|f| copies(&d.files, &f.join("templates").join(format!("{:04}", last + 1))))
        };
        let Ok(files) = files else { return self.say("Its files couldn’t be copied, so the template wasn’t saved") };
        let t = Template { name: name.clone(), to: d.to, cc: d.cc, subject: d.subject, body: d.body, files };
        self.store.set_setting(&key, &serde_json::to_string(&t).unwrap_or_default()).ok();
        self.say(&format!("Saved “{name}” as a template"));
    }

    /// Fills in what's empty from a template, and puts its words after what's written.
    pub fn use_template(&mut self, key: &str, tx: &mut Tx) {
        let Some((_, t)) = self.templates().into_iter().find(|(k, _)| k == key) else { return };
        if self.writing.is_none() {
            self.write_new(tx);
        }
        let Some(w) = &mut self.writing else { return };
        for (field, value) in [(&mut w.to, &t.to), (&mut w.cc, &t.cc), (&mut w.subject, &t.subject)] {
            if field.text.trim().is_empty() {
                *field = TextEdit::new(value.clone());
            }
        }
        let own = w.body.text.trim_end().to_string();
        w.body = TextEdit::new(if own.is_empty() { t.body.clone() } else { format!("{own}\n\n{}", t.body) });
        let empty = w.to.text.trim().is_empty();
        self.attach_files(&t.files);
        self.save_writing();
        tx.focus(if empty { "to" } else { "body" }, false);
    }

    fn drop_template(&mut self, key: &str) {
        if let Some((_, t)) = self.templates().into_iter().find(|(k, _)| k == key) {
            t.files.iter().for_each(|f| drop(std::fs::remove_file(f)));
            self.store.set_setting(key, "").ok();
            self.say(&format!("Removed the template “{}”", t.name));
        }
    }

    pub fn template_menu(&mut self, tx: &mut Tx) {
        let all = self.templates();
        let mut m = all.iter().fold(PopupMenu::new(), |m, (k, t)| m.item(PopupItem::new(format!("use {k}"), t.name.clone())));
        if !all.is_empty() {
            m = m.separator();
        }
        m = m.item(PopupItem::new("keep", "Save This as a Template"));
        if !all.is_empty() {
            m = m.submenu("Remove", all.iter().fold(PopupMenu::new(), |m, (k, t)| m.item(PopupItem::new(format!("drop {k}"), t.name.clone()))));
        }
        tx.popup_menu(m, "templates", |s: &mut App, picked, tx| match picked {
            Some("keep") => s.keep_template(),
            Some(p) => match p.split_once(' ') {
                Some(("use", k)) => s.use_template(k, tx),
                Some(("drop", k)) => s.drop_template(k),
                _ => {}
            },
            None => {}
        });
    }

    // A signature for one person

    /// Who a message is to, when it's to one person.
    pub fn only_to(line: &str) -> Option<(String, String)> {
        people(line).ok().filter(|p| p.len() == 1).and_then(|p| p.into_iter().next())
    }

    /// The signature kept for one person, which can be none at all.
    pub fn signature_for(&self, address: &str) -> Option<String> {
        self.store.setting(&format!("signature for {address}")).filter(|s| !s.is_empty()).map(|s| if s == "-" { String::new() } else { s })
    }

    pub fn keep_signing(&mut self, tx: &mut Tx) {
        let Some(w) = &mut self.writing else { return };
        let (Some(e), Some((_, who))) = (w.signing.take(), Self::only_to(&w.to.text)) else { return };
        let typed = e.text.trim();
        let usual = self.store.setting(&format!("signature {}", w.draft.from)).unwrap_or_default();
        // The same as everyone's is no signature of its own, and none is kept as a dash.
        let keep = if typed == usual.trim() { "" } else if typed.is_empty() { "-" } else { typed };
        self.store.set_setting(&format!("signature for {who}"), keep).ok();
        tx.focus("body", false);
    }

    // One message, several people, each on their own

    /// Sends a copy to each person, a few seconds apart so the mail service doesn't mind.
    pub fn send_apart(&mut self, whole: Draft, due: i64) -> Result<usize, String> {
        let to = people(&whole.to)?;
        let at = |i: usize| due + i as i64 * 3;
        let mut made: Vec<Draft> = Vec::new();
        for (i, (name, address)) in to.iter().enumerate() {
            let known = if name.is_empty() { self.contacts.iter().find(|(_, a)| a == address).map(|(n, _)| n.clone()).unwrap_or_default() } else { name.clone() };
            // Each has files of its own, since they're cleared away as each one goes.
            let files = if i == 0 || whole.files.is_empty() { whole.files.clone() } else {
                let dir = folder().ok_or("Letters can’t find its folder.")?.join("outgoing").join(format!("{}-{i}", now()));
                copies(&whole.files, &dir).map_err(|e| format!("A file couldn’t be copied: {e}"))?
            };
            made.push(Draft {
                id: if i == 0 { whole.id } else { 0 }, to: spelled(name, address), body: whole.body.replace("{name}", &first_name(&known)), subject: whole.subject.replace("{name}", &first_name(&known)),
                files, apart: false, ..whole.clone()
            });
        }
        let mut ids = Vec::new();
        for (i, d) in made.iter_mut().enumerate() {
            if d.id == 0 {
                d.id = self.store.add_draft(d).unwrap_or_default();
            }
            if d.id == 0 || self.store.set_draft(d, Some(at(i))).is_err() {
                // All or none: what was set to go is taken back.
                self.outbox.retain(|(o, _)| !ids.contains(o));
                self.store.set_draft(&whole, None).ok();
                ids.iter().filter(|i| **i != whole.id).for_each(|i| drop(self.store.drop_draft(*i)));
                return Err("Letters couldn’t save them all, so none was sent.".into());
            }
            ids.push(d.id);
            self.outbox.push((d.id, at(i)));
        }
        let n = ids.len();
        self.batch = Some(Batch { ids, whole });
        self.read_drafts();
        Ok(n)
    }

    /// Calls back every copy that hasn't gone, and leaves one message to whoever is left.
    pub fn call_back_batch(&mut self, id: i64) -> Option<i64> {
        let b = self.batch.take_if(|b| b.ids.contains(&id))?;
        let waiting: Vec<i64> = b.ids.iter().copied().filter(|i| *i == id || self.outbox.iter().any(|(o, _)| o == i)).collect();
        self.outbox.retain(|(o, _)| !waiting.contains(o));
        let left: Vec<Draft> = waiting.iter().filter_map(|i| self.store.draft(*i)).collect();
        let keep = left.first()?.id;
        let to = left.iter().map(|d| d.to.clone()).collect::<Vec<_>>().join(", ");
        let files = left[0].files.clone();
        for d in &left[1..] {
            crate::files::forget(&d.files);
            self.store.drop_draft(d.id).ok();
        }
        self.store.set_draft(&Draft { id: keep, to, files, later: 0, ..b.whole }, None).ok();
        Some(keep)
    }
}

/// Above the message: what they asked, with a line to answer each.
pub fn blanks(app: &App, t: &Theme) -> Option<El> {
    let w = app.writing.as_ref().filter(|w| !w.asked.is_empty())?;
    let whole = col().w_full().mt(14.0).px(16.0).py(12.0).gap(10.0).radius(12.0).fill(t.accent.alpha(if t.dark { 0.14 } else { 0.08 }));
    if w.blanks.is_empty() {
        return w.body.text.trim().is_empty().then(|| whole.child(row().w_full().gap(12.0).items_center()
            .child(text(format!("They asked {}.", plural(w.asked.len(), "question"))).font(font(13.5, 600.0)).color(t.text).grow(1.0))
            .child(button(t, "blanks", "Answer One by One", true).on_press(|s: &mut App, tx: &mut Tx| s.open_blanks(tx)))));
    }
    let last = w.blanks.len();
    Some(whole.children(w.asked.iter().zip(&w.blanks).enumerate().map(|(i, (q, a))| {
        col().w_full().gap(6.0)
            .child(text(q.clone()).font(leaded(13.5, 600.0, 19.0)).color(t.text).wrap().w_full())
            .child(row().w_full().h(34.0).px(10.0).items_center().radius(8.0).fill(t.bg).child(
                text_input(a, font(14.0, 400.0)).key(format!("blank-{i}")).label(q.clone()).placeholder("Your answer, or leave it empty", t.faint).single_line().w_full().color(t.text)
                    .caret(t.accent, t.accent.alpha(0.25)).no_focus_ring().h_full().align_y(rune::Align::Center)
                    .on_edit_opt(move |s: &mut App| s.writing.as_mut().and_then(|w| w.blanks.get_mut(i)))
                    .on_submit(move |s: &mut App, tx: &mut Tx| if i + 1 < last { tx.focus(format!("blank-{}", i + 1), false) } else { s.fill_in(tx) })))
    })).child(row().gap(8.0).items_center()
        .child(button(t, "fill-in", "Put in the Message", true).on_press(|s: &mut App, tx: &mut Tx| s.fill_in(tx)))
        .child(button(t, "no-blanks", "Never Mind", false).on_press(|s: &mut App, tx: &mut Tx| {
            if let Some(w) = &mut s.writing {
                w.blanks.clear();
            }
            tx.focus("body", false);
        }))
        .child(soft(t, "Return goes to the next one."))))
}

/// Under the To line, once there's more than one person: whether each gets their own.
pub fn apart(app: &App, t: &Theme) -> Option<El> {
    let w = app.writing.as_ref().filter(|w| w.draft.answers.is_empty() && !w.draft.forwards && w.bcc.text.trim().is_empty())?;
    let n = people(&w.to.text).ok().map_or(0, |p| p.len());
    let on = w.draft.apart;
    (n > 1).then(|| row().key("apart").role("checkbox").label("Send to each alone").checked(on).focusable(true).w_full().pl(66.0).py(8.0).gap(9.0).items_center()
        .child(el().size(18.0, 18.0).radius(5.0).center().fill(if on { t.accent } else { t.field }).children(on.then(|| rune::icon(&crate::theme::icons::TICK, 13.0).color(t.on_accent))))
        .child(text("Send to each alone").font(font(13.0, 600.0)).color(t.text))
        .child(text(if on { format!("{n} messages, and {{name}} becomes theirs.") } else { "Everyone sees who else got it.".into() }).font(font(12.5, 400.0)).color(t.soft).truncate().grow(1.0).min_w(0.0))
        .on_press(|s: &mut App| {
            if let Some(w) = &mut s.writing {
                w.draft.apart = !w.draft.apart;
                if w.draft.id != 0 {
                    let d = w.draft.clone();
                    s.store.set_draft(&d, None).ok();
                }
            }
        }))
}

/// Words that sound harder in writing than they were meant.
const SHARP: [&str; 22] = [
    "as i already said", "as i said before", "as i've said", "as previously stated", "per my last email", "as per my last", "like i said", "i already told you", "once again,", "how hard is it", "obviously",
    "ridiculous", "unacceptable", "you clearly", "you failed", "you people", "are you kidding", "what is wrong with", "wasting my time", "do your job", "i don't have time", "are you even",
];

/// How a message comes across, when that's worth a second look: too sharp, too long, or missing what it asks.
pub fn tone(body: &str) -> Vec<String> {
    let own = crate::claude::own_words(body);
    let own: String = own.lines().filter(|l| !l.trim_start().starts_with('>')).collect::<Vec<_>>().join("\n");
    let low = own.to_lowercase().replace('’', "'");
    let mut out = Vec::new();
    if let Some(s) = SHARP.iter().find(|s| low.contains(*s)) {
        out.push(format!("“{}” can sound sharp.", s.trim_end_matches(',')));
    } else if own.split_whitespace().filter(|w| w.len() >= 4 && w.chars().all(|c| c.is_ascii_uppercase() || "!?.,".contains(c)) && w.chars().filter(char::is_ascii_uppercase).count() >= 4).count() >= 3 {
        out.push("Several words are all capitals, which reads as shouting.".into());
    } else if own.contains("!!") || own.contains("??") {
        out.push("More than one ! or ? in a row can sound sharp.".into());
    }
    let words = own.split_whitespace().count();
    if words > 350 {
        out.push(format!("It’s {words} words, about {} minutes to read. What you need from them may be easier to find near the top.", (words as f32 / 220.0).ceil()));
    }
    let asks = ["quick question", "a question for you", "wanted to ask", "need to ask", "a favor", "a favour", "need your help", "can use your help"].iter().any(|s| low.contains(s));
    if asks && !low.contains('?') && !["please", "can you", "could you", "would you", "let me know"].iter().any(|s| low.contains(s)) {
        out.push("It says there’s something to ask, and doesn’t ask it.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_is_brought_up_only_when_it_matters() {
        assert!(tone("Hi Priya,\n\nThanks for the update! Lunch on Friday works. Let me know where.").is_empty());
        assert_eq!(tone("Per my last email, the file is on the drive.").len(), 1);
        assert_eq!(tone("THIS IS THE THIRD TIME WE TALKED about it").len(), 1);
        assert!(tone("The API and the HTML and the NASA thing").is_empty());
        assert!(tone("I have a quick question about the invoice for March.")[0].contains("ask"));
        assert!(tone("I have a quick question: is the invoice right?").is_empty());
        assert!(tone(&"word ".repeat(400))[0].contains("400 words"));
        assert!(tone("Sure.\n\n> per my last email").is_empty(), "their words aren't yours");
        assert_eq!((first_name("Priya Raman"), first_name("")), ("Priya".into(), "there".into()));
    }
}
