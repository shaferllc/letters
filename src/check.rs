//! A look over a message before it goes: what it says is attached and isn't, the wrong account, a
//! name spelled wrong, a question left open. It's all worked out here, and pressing Send again sends it.

use crate::app::App;
use crate::compose::{Draft, people};

/// What can be done about a note with one press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    Attach,
    SendFrom(String),
    /// Puts one word in another's place.
    Say(String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub fix: Option<Fix>,
}

impl Fix {
    pub fn name(&self) -> String {
        match self {
            Self::Attach => "Attach".into(),
            Self::SendFrom(a) => format!("Send From {a}"),
            Self::Say(_, to) => format!("Change to {to}"),
        }
    }
}

/// Whether the words promise a file.
fn promises_file(body: &str) -> bool {
    const SAYS: [&str; 14] = [
        "i attached", "i've attached", "i have attached", "is attached", "are attached", "attached is", "attached are", "attached you", "attaching",
        "see attached", "see the attached", "the attached", "attached the", "enclosed",
    ];
    let low = body.to_lowercase().replace('’', "'");
    // "The file you attached" is about theirs.
    SAYS.iter().any(|s| low.contains(s)) && !["you attached", "you've attached", "not attached", "wasn't attached", "weren't attached"].iter().any(|s| low.contains(s))
}

/// How many letters have to change to make one word another.
pub fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let put = (corner + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = row[j + 1];
            row[j + 1] = put;
        }
    }
    row[b.len()]
}

/// The name in a greeting that's nearly theirs, but not quite.
fn misspelled(body: &str, name: &str) -> Option<String> {
    let first = name.split_whitespace().next().filter(|n| n.chars().count() >= 4 && n.chars().all(char::is_alphabetic))?;
    let line = body.lines().find(|l| !l.trim().is_empty())?;
    let mut said = line.split(|c: char| !c.is_alphabetic() && c != '\'').filter(|w| !w.is_empty());
    if !["hi", "hey", "hello", "dear", "morning", "afternoon", "evening", "thanks"].contains(&said.next()?.to_lowercase().as_str()) {
        return None;
    }
    let word = said.next()?;
    let (a, b) = (word.to_lowercase(), first.to_lowercase());
    // A short form of a name isn't a mistake.
    let short = a.starts_with(&b) || b.starts_with(&a);
    let most = if b.chars().count() >= 6 { 2 } else { 1 };
    (a != b && !short && a.chars().next() == b.chars().next() && word.chars().next().is_some_and(char::is_uppercase) && a.chars().count() >= 4 && apart(&a, &b) <= most).then(|| word.to_string())
}

/// The words of a sentence that say what it's about, cut short so "launching" and "launch" agree.
fn gist(s: &str) -> Vec<String> {
    const SMALL: [&str; 48] = [
        "what", "when", "where", "which", "would", "could", "should", "have", "does", "with", "that", "this", "there", "their", "your", "yours", "about", "from", "will", "been", "also",
        "than", "then", "them", "they", "were", "some", "want", "like", "just", "know", "think", "need", "make", "going", "able", "please", "still", "into", "over", "much", "many", "good", "work", "time", "here", "sure", "okay",
    ];
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4 && !SMALL.contains(w)).map(|w| w.chars().take(4).collect()).collect()
}

/// What they asked in their own words, leaving out what they were answering.
pub fn questions(body: &str) -> Vec<String> {
    let own = crate::claude::own_words(body);
    let mut out: Vec<String> = Vec::new();
    for line in own.lines().map(str::trim).filter(|l| !l.starts_with('>') && !l.contains("://")) {
        let mut from = 0;
        for (i, c) in line.char_indices() {
            if matches!(c, '.' | '!' | '?') && line[i + 1..].chars().next().is_none_or(char::is_whitespace) {
                let s = line[from..i + 1].trim_start_matches(|c: char| !c.is_alphanumeric()).trim();
                if c == '?' && s.split_whitespace().count() >= 3 && s.len() < 200 {
                    out.push(s.into());
                }
                from = i + 1;
            }
        }
    }
    out
}

/// Questions the answer has no word in common with. One question alone is taken as what's being answered.
fn left_open(theirs: &str, answer: &str) -> Vec<String> {
    let all = questions(theirs);
    if all.len() < 2 || all.len() > 6 {
        return Vec::new();
    }
    let said = gist(answer);
    let numbered = answer.lines().filter(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '•' | '*'))).count();
    let open: Vec<String> = all.iter().filter(|q| {
        let about = gist(q);
        !about.is_empty() && !about.iter().any(|w| said.contains(w))
    }).cloned().collect();
    // Answers in a list needn't repeat what was asked, and "yes to both" answers everything.
    let low = answer.to_lowercase();
    if numbered >= all.len() || ["both", "all of", "each of", "yes to"].iter().any(|w| low.contains(w)) { Vec::new() } else { open }
}

impl App {
    /// What to look at before a message goes.
    pub fn look_over(&self, d: &Draft) -> Vec<Note> {
        if !self.prefs.checks || !d.calendar.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if d.files.is_empty() && !d.forwards && promises_file(&d.body) {
            out.push(Note { text: "It says something is attached, and nothing is.".into(), fix: Some(Fix::Attach) });
        }
        if !d.forwards && self.prefs.tone {
            out.extend(crate::pen::tone(&d.body).into_iter().map(|text| Note { text, fix: None }));
        }
        if d.body.contains("{name}") && !d.apart {
            out.push(Note { text: "It still says {name}.".into(), fix: None });
        }
        let to = people(&d.to).unwrap_or_default();
        if let [(typed, address)] = to.as_slice() {
            let name = if typed.is_empty() { self.contacts.iter().find(|(_, a)| a == address).map(|(n, _)| n.clone()).unwrap_or_default() } else { typed.clone() };
            if let Some(said) = misspelled(&d.body, &name) {
                let right = name.split_whitespace().next().unwrap_or_default().to_string();
                out.push(Note { text: format!("It says {said}, and their name is {right}."), fix: Some(Fix::Say(said, right)) });
            }
        }
        // An answer goes from where it came to. A new message can be from the wrong place.
        if d.answers.is_empty() && !d.forwards {
            for (_, address) in &to {
                let from = self.store.writes_to(address);
                if let Some((usual, n)) = from.first().filter(|(a, _)| *a != d.from && self.accounts.iter().any(|x| x.email == *a))
                    && from.iter().all(|(a, _)| *a != d.from)
                {
                    out.push(Note { text: format!("{address} knows you at {usual}, where they’ve written {}. This goes from {}.", if *n == 1 { "once".into() } else { format!("{n} times") }, d.sender()), fix: Some(Fix::SendFrom(usual.clone())) });
                    break;
                }
            }
        }
        if !d.answers.is_empty()
            && let Some(m) = self.store.by_message(&d.answers).and_then(|id| self.store.get(id).ok().flatten()).filter(|m| !m.bulk)
            && let Some((theirs, _)) = self.store.body(m.id).ok().flatten()
        {
            for q in left_open(&theirs, &d.body).into_iter().take(3) {
                out.push(Note { text: format!("They also asked: “{q}”"), fix: None });
            }
        }
        out
    }

    pub fn fix(&mut self, f: &Fix, tx: &mut rune::Tx) {
        let Some(w) = &mut self.writing else { return };
        w.notes.retain(|n| n.fix.as_ref() != Some(f));
        match f {
            Fix::Attach => self.command("attach", tx),
            Fix::SendFrom(a) => self.write_from(a),
            Fix::Say(wrong, right) => w.body = rune::TextEdit::new(w.body.text.replacen(wrong.as_str(), right, 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_are_promised_are_missed() {
        assert!(promises_file("I’ve attached the draft") && promises_file("Please see attached.") && promises_file("Attached is the invoice"));
        assert!(!promises_file("Thanks for the file you attached") && !promises_file("I'm not that attached to it") && !promises_file("Sounds good"));
    }

    #[test]
    fn names_nearly_right_are_caught_and_short_ones_let_be() {
        assert_eq!(misspelled("Hi Prya,\nYes", "Priya Raman").as_deref(), Some("Prya"));
        assert_eq!(misspelled("Hey Dana", "Dana Lee"), None);
        assert_eq!(misspelled("Hi Mike,", "Michael Ortiz"), None);
        assert_eq!(misspelled("Hi Chris,", "Christopher Poe"), None);
        assert_eq!(misspelled("Hi there,", "Theresa Poe"), None);
        assert_eq!(misspelled("Hi Sara, and", "Sarah Poe"), None, "a short form");
        assert_eq!(misspelled("The Prya one", "Priya Raman"), None);
    }

    #[test]
    fn questions_left_open_are_brought_up() {
        let theirs = "Hi Tom,\nCan you send the logo files? Also, when does the launch start?\n\n> Did you see the invoice?";
        assert_eq!(questions(theirs), ["Can you send the logo files?", "Also, when does the launch start?"]);
        assert_eq!(left_open(theirs, "The launch is Thursday."), ["Can you send the logo files?"]);
        assert!(left_open(theirs, "Logos are on their way. We launch Thursday.").is_empty());
        assert!(left_open(theirs, "Yes to both").is_empty());
        assert!(left_open("Are you free on Friday?", "Yep").is_empty(), "one question is what's being answered");
    }
}
