//! Long conversations: what's folded, and where a message's own words end.

use crate::app::{App, Letter};

/// Conversations this long fold what's been read.
const LONG: usize = 3;

/// A message's own words, and what it repeats underneath, when that's all at the end. Answers
/// written between the lines they answer are left whole.
pub fn parted(body: &str) -> (&str, &str) {
    let mut start = None;
    let mut at = 0;
    let lines: Vec<(usize, &str)> = body.split_inclusive('\n').map(|l| {
        let from = at;
        at += l.len();
        (from, l.trim())
    }).collect();
    let quoted = |l: &str| l.starts_with('>');
    // From the end, up to the last line that isn't repeated.
    for (from, l) in lines.iter().rev() {
        if quoted(l) {
            start = Some(*from);
        } else if !l.is_empty() {
            break;
        }
    }
    let Some(mut start) = start else { return (body, "") };
    // The line saying whose it was, which may have been folded in two or three.
    let above: Vec<&(usize, &str)> = lines.iter().filter(|(f, l)| *f < start && !l.is_empty()).collect();
    for n in 1..=3.min(above.len()) {
        let some = &above[above.len() - n..];
        let said = some.iter().map(|(_, l)| *l).collect::<Vec<_>>().join(" ");
        if said.ends_with(':') && (said.starts_with("On ") || said.contains(" wrote")) && said.len() < 300 {
            if said.starts_with("On ") || n == 3 {
                start = some[0].0;
                break;
            }
        } else if !said.ends_with(':') {
            break;
        }
    }
    let own = body[..start].trim_end();
    if own.trim().is_empty() { (body, "") } else { (own, &body[start..]) }
}

impl App {
    /// Whether a message in the open conversation is shown as a line: read before it was opened,
    /// and not the last word.
    pub fn is_put_away(&self, shown: &[Letter], i: usize) -> bool {
        let id = shown[i].mail.id;
        // One that's found by what's being looked for, or warned about, is shown whole.
        let wanted = self.within.contains_key(&id) || self.suspects.contains_key(&id) || self.strange.contains_key(&id) || self.held.contains(&id);
        self.prefs.folds && shown.len() >= LONG && i + 1 < shown.len() && !wanted && !self.fresh.contains(&id) && !self.unrolled.contains(&id)
    }

    pub fn unroll(&mut self, id: i64) {
        self.unrolled.insert(id);
        self.draw_pages();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_repeated_at_the_end_is_put_away() {
        assert_eq!(parted("Yes.\n\nOn Mon, Priya wrote:\n> Can we?\n> \n> P\n"), ("Yes.", "On Mon, Priya wrote:\n> Can we?\n> \n> P\n"));
        assert_eq!(parted("Yes.\n\nOn Monday, December 28, 2026 at 9:00 AM Priya Raman\n<priya@a.test> wrote:\n\n> Can we?").0, "Yes.");
        assert_eq!(parted("> Can we?\n\nYes.\n\n> And two?\n\nNo."), ("> Can we?\n\nYes.\n\n> And two?\n\nNo.", ""), "answers between the lines");
        assert_eq!(parted("> only this").1, "", "with nothing of its own, it's all shown");
        assert_eq!(parted("Here are three things:\n> a\n> b").0, "Here are three things:");
        assert_eq!(parted("No quotes"), ("No quotes", ""));
    }
}
