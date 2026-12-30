//! Every file that came by mail, in one list to look through.

use rune::Tx;

use crate::app::{App, Page};
use crate::sync::Job;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    All,
    Pdfs,
    Pictures,
    Documents,
    Other,
}

impl Sort {
    pub const EACH: [(Self, &'static str); 5] = [(Self::All, "All"), (Self::Pdfs, "PDFs"), (Self::Pictures, "Pictures"), (Self::Documents, "Documents"), (Self::Other, "Other")];

    pub fn of(name: &str) -> Self {
        match name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).as_deref() {
            Some("pdf") => Self::Pdfs,
            Some("png" | "jpg" | "jpeg" | "gif" | "heic" | "webp" | "tiff" | "svg") => Self::Pictures,
            Some("doc" | "docx" | "pages" | "txt" | "rtf" | "md" | "xls" | "xlsx" | "csv" | "numbers" | "ppt" | "pptx" | "key" | "odt") => Self::Documents,
            _ => Self::Other,
        }
    }
}

/// One file, and the message it came with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filed {
    pub id: i64,
    pub name: String,
    pub who: String,
    pub address: String,
    pub subject: String,
    pub received: i64,
}

/// Whether a file is worth listing. Invitations and the pictures a newsletter is made of aren't.
pub fn is_worth(name: &str, bulk: bool) -> bool {
    let low = name.to_lowercase();
    !(low.is_empty() || low.ends_with(".ics") || low.ends_with(".p7s") || low.ends_with(".asc") || (bulk && Sort::of(name) == Sort::Pictures))
}

impl App {
    pub fn open_files_page(&mut self, tx: &mut Tx) {
        self.turn_to(Page::Files, tx);
        self.trove.on = false;
        self.stop_pointing();
        self.read_shelf();
        tx.focus("files-find", false);
    }

    pub fn read_shelf(&mut self) {
        let all = self.store.with_files().unwrap_or_default();
        self.filed = all.into_iter().flat_map(|(m, names)| {
            names.into_iter().filter(|n| is_worth(n, m.bulk))
                .map(|name| Filed { id: m.id, name, who: m.name.clone(), address: m.address.clone(), subject: m.subject.clone(), received: m.received })
                .collect::<Vec<_>>()
        }).collect();
    }

    /// The files that fit what's typed and the kind picked, newest first.
    pub fn found_files(&self) -> Vec<&Filed> {
        let words: Vec<String> = self.files_find.text.to_lowercase().split_whitespace().map(Into::into).collect();
        self.filed.iter().filter(|f| {
            let all = format!("{} {} {} {}", f.name, f.who, f.address, f.subject).to_lowercase();
            (self.files_sort == Sort::All || Sort::of(&f.name) == self.files_sort) && words.iter().all(|w| all.contains(w))
        }).collect()
    }

    /// Looks on the servers too, where most old mail is.
    pub fn find_files_everywhere(&mut self) {
        let words = self.files_find.text.trim().to_string();
        let mut n = 0;
        for a in self.accounts.iter().filter(|a| a.can_tell()) {
            if a.kind == crate::provider::Kind::Google {
                a.tell(Job::Find(format!("has:attachment {words}").trim().into()));
                n += 1;
            } else if !words.is_empty() {
                a.tell(Job::Find(words.clone()));
                n += 1;
            }
        }
        self.files_waiting = n;
        if n == 0 {
            self.say("Type a word to look for first");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_someone_would_look_for_are_listed() {
        assert!(is_worth("SuperBill.pdf", true) && is_worth("photo.png", false));
        assert!(!is_worth("invite.ics", false) && !is_worth("logo.png", true));
        assert_eq!((Sort::of("a.PDF"), Sort::of("a.xlsx"), Sort::of("x")), (Sort::Pdfs, Sort::Documents, Sort::Other));
    }
}
