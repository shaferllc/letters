//! Receipts saved as PDFs, by year and month, with a list of them that opens as a spreadsheet.

use std::path::{Path, PathBuf};

use rune::{FileDialogOptions, LocalTime, Tx};

use crate::app::{App, now, plural};
use crate::files::Want;
use crate::store::Mail;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub id: i64,
    /// Seconds since 1970.
    pub at: i64,
    pub vendor: String,
    pub amount: String,
    pub subject: String,
    pub account: String,
    pub files: Vec<String>,
    pub state: i64,
}

pub const WAITING: i64 = 0;
pub const SAVED: i64 = 1;
pub const FAILED: i64 = 2;

/// Whether a message is a receipt or an invoice, going by its subject.
pub fn is_receipt(subject: &str) -> bool {
    const YES: [&str; 17] = [
        "receipt", "invoice", "order confirm", "payment confirm", "payment received", "for your payment", "for your order", "thank you for your purchase",
        "your purchase", "you paid", "payment to ", "refund", "order #", "your order of", "we received your order", "billing statement", "payment successful",
    ];
    const NO: [&str; 20] = [
        "shipped", "deliver", "ready for payment", "is due", "past due", "due soon", "overdue", "reminder", "fail", "declin", "on its way", "track", "cancel", "% off",
        "ready for pickup", "sale", "won't", "action required", "read receipt", "abandoned",
    ];
    let s = subject.to_lowercase();
    YES.iter().any(|w| s.contains(w)) && !NO.iter().any(|w| s.contains(w))
}

/// What was paid: the amount after words that say it's the whole of it, or the largest there is.
pub fn total(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let sums: Vec<(usize, String, f64)> = text.match_indices('$').filter_map(|(i, _)| {
        let sum: String = text[i + 1..].trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).collect();
        let sum = sum.trim_end_matches(['.', ',']).to_string();
        let n: f64 = sum.replace(',', "").parse().ok()?;
        Some((i, format!("${sum}"), n))
    }).collect();
    for w in ["grand total", "order total", "total paid", "amount paid", "you paid", "total charged", "amount charged", "payment amount", "invoice total", "total amount", "paid", "total"] {
        for (i, _) in low.match_indices(w) {
            // Not the subtotal, and not something bigger with the word in it.
            if low[..i].ends_with(|c: char| c.is_alphanumeric() || c == '-') {
                continue;
            }
            // Lowercasing can move things, so what's near is found by distance, not by cutting there.
            if let Some((_, sum, _)) = sums.iter().find(|(at, _, n)| *at >= i && *at < i + 90 && *n > 0.0) {
                return Some(sum.clone());
            }
        }
    }
    sums.into_iter().max_by(|a, b| a.2.total_cmp(&b.2)).map(|(_, s, _)| s)
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The folder in the receipts folder that a day's go in, and how a file from then begins.
fn place(at: i64) -> (String, String) {
    let t = LocalTime::at(at * 1000);
    let m = t.month.clamp(1, 12);
    (format!("{:04}/{m:02} {}", t.year, MONTHS[m as usize - 1]), format!("{:04}-{m:02}-{:02}", t.year, t.day))
}

/// A line of the list. A cell that a spreadsheet would take for a formula is made plain text.
fn cells(all: &[&str]) -> String {
    let each = all.iter().map(|c| {
        let c = c.replace(['\r', '\n'], " ");
        let c = if c.starts_with(['=', '+', '-', '@', '\t']) { format!("'{c}") } else { c };
        format!("\"{}\"", c.replace('"', "\"\""))
    });
    each.collect::<Vec<_>>().join(",") + "\r\n"
}

pub fn list(all: &[Receipt]) -> String {
    let mut out = String::from("\u{feff}") + &cells(&["Date", "Vendor", "Amount", "Subject", "Account", "File"]);
    for r in all {
        let amount = r.amount.trim_start_matches('$').replace(',', "");
        out += &cells(&[&place(r.at).1, &r.vendor, &amount, &r.subject, &r.account, &r.files.join("; ")]);
    }
    out
}

impl App {
    pub fn receipts_dir(&self) -> Option<PathBuf> {
        if self.prefs.receipts_dir.is_empty() { Some(PathBuf::from(std::env::var_os("HOME")?).join("Receipts")) } else { Some(PathBuf::from(&self.prefs.receipts_dir)) }
    }

    fn receipt_of(&self, m: &Mail) -> Option<Receipt> {
        if !is_receipt(&m.subject) || self.suspects.contains_key(&m.id) || self.is_mine(&m.account, &m.address) {
            return None;
        }
        let (body, files) = self.store.body(m.id).ok().flatten()?;
        let amount = total(&format!("{}\n{body}", m.subject));
        let pdf = files.iter().any(|f| f.to_lowercase().ends_with(".pdf"));
        // With neither a sum nor a file, there's nothing to keep.
        (amount.is_some() || pdf).then(|| Receipt {
            id: m.id, at: m.received, vendor: m.name.clone(), amount: amount.unwrap_or_default(), subject: m.subject.clone(), account: m.account.clone(), ..Receipt::default()
        })
    }

    /// Notes receipts among new mail, and gets one that's waiting.
    pub fn look_for_receipts(&mut self) {
        if !self.prefs.receipts {
            return;
        }
        let since = self.store.setting("receipts since").and_then(|s| s.parse::<i64>().ok()).unwrap_or_else(|| {
            self.store.set_setting("receipts since", &now().to_string()).ok();
            now()
        });
        self.note_receipts(since);
        self.next_receipt();
    }

    fn note_receipts(&mut self, since: i64) -> usize {
        let known: Vec<i64> = self.store.receipts().unwrap_or_default().iter().map(|r| r.id).collect();
        let new: Vec<Receipt> = (self.store.lately(20_000).unwrap_or_default().iter())
            .filter(|m| m.received >= since && !known.contains(&m.id)).filter_map(|m| self.receipt_of(m)).collect();
        for r in &new {
            self.store.set_receipt(r).ok();
        }
        new.len()
    }

    /// Goes through all the mail kept here for receipts that came before this was on.
    pub fn add_older_receipts(&mut self) {
        let n = self.note_receipts(0);
        self.store.retry_receipts().ok();
        self.next_receipt();
        self.say(&if n == 0 { "No more receipts in the mail kept here".into() } else { format!("Saving {}. This takes a moment", plural(n, "receipt")) });
    }

    /// Asks for the next one that isn't saved. They go one at a time, so mail isn't held up.
    pub fn next_receipt(&mut self) {
        if self.wanted.iter().any(|(_, w)| *w == Want::Receipt) {
            return;
        }
        let waiting = self.store.receipts().unwrap_or_default().into_iter().find(|r| {
            r.state == WAITING && self.accounts.iter().any(|a| a.email == r.account && a.can_tell())
        });
        if let Some(r) = waiting
            && let Ok(Some((account, key))) = self.store.place(r.id)
            && let Some(a) = self.accounts.iter().find(|a| a.email == account)
        {
            self.wanted.push((r.id, Want::Receipt));
            a.tell(crate::sync::Job::Whole(r.id, key));
        }
    }

    /// Saves a receipt whose message has come: the PDFs in it, or else a PDF of the message.
    pub fn got_receipt(&mut self, id: i64, raw: Option<&[u8]>) {
        let found = self.store.receipts().unwrap_or_default().into_iter().find(|r| r.id == id);
        let (Some(mut r), Some(dir)) = (found, self.receipts_dir()) else { return };
        let Some(raw) = raw else {
            r.state = FAILED;
            self.store.set_receipt(&r).ok();
            return self.next_receipt();
        };
        let (mut under, date) = place(r.at);
        // Tax papers go together, under the year they're for.
        if let Some(y) = self.tax_of(id) {
            under = format!("{y:04}/Tax");
        }
        let start = [date, crate::files::plain(&r.vendor), r.amount.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        let pdfs: Vec<(String, Vec<u8>)> = crate::files::files(raw).into_iter().filter(|(n, b)| n.to_lowercase().ends_with(".pdf") && b.starts_with(b"%PDF")).collect();
        let to = dir.join(&under);
        if !pdfs.is_empty() {
            for (i, (name, bytes)) in pdfs.iter().enumerate() {
                let name = if pdfs.len() == 1 { format!("{start}.pdf") } else { format!("{start} {}", if name.is_empty() { format!("{}.pdf", i + 1) } else { name.clone() }) };
                if let Ok(p) = crate::files::put(&to, &name, bytes) {
                    r.files.push(format!("{under}/{}", crate::files::shown(&p)));
                }
            }
            return self.saved_receipt(r);
        }
        let parsed = crate::message::read(raw).unwrap_or_default();
        let page = if parsed.html.is_empty() { crate::web::plain_page(&r.subject, &parsed.body) } else { crate::web::safe(&parsed.html, false) };
        let Some(handle) = self.handle.clone() else { return };
        std::thread::spawn(move || {
            let made = crate::web::pdf(&page).and_then(|bytes| crate::files::put(&to, &format!("{start}.pdf"), &bytes).ok());
            if let Some(p) = made {
                r.files.push(format!("{under}/{}", crate::files::shown(&p)));
            }
            handle.update(move |app, _| app.saved_receipt(r));
        });
    }

    pub fn saved_receipt(&mut self, mut r: Receipt) {
        r.state = if r.files.is_empty() { FAILED } else { SAVED };
        let year = LocalTime::at(r.at * 1000).year;
        self.store.set_receipt(&r).ok();
        if let Some(dir) = self.receipts_dir() {
            self.write_receipts(&dir, year).ok();
        }
        self.next_receipt();
    }

    /// Writes a year's list again, oldest first.
    pub fn write_receipts(&self, dir: &Path, year: i32) -> std::io::Result<()> {
        let mut all: Vec<Receipt> = self.store.receipts().unwrap_or_default().into_iter()
            .filter(|r| r.state == SAVED && i64::from(LocalTime::at(r.at * 1000).year) == i64::from(year)).collect();
        all.sort_by_key(|r| r.at);
        let dir = dir.join(format!("{year:04}"));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("Receipts {year}.csv")), list(&all))
    }

    pub fn choose_receipts_dir(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Where receipts go".into(), directory: self.receipts_dir(), ..FileDialogOptions::default() };
        tx.open_folder(options, |s: &mut Self, picked, tx| {
            if let Ok(Some(p)) = picked {
                let dir = p.to_string_lossy().into_owned();
                s.prefer(|p| p.receipts_dir = dir, tx);
                s.say("New receipts will go there. The ones saved already stay where they are");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipts_are_told_from_the_rest_and_their_totals_found() {
        for s in ["Your receipt from Northwind, Inc. #1001", "City of Mesa Verde Invoice# 10000001 Payment Confirmation", "Order Confirmation (10000000000001)", "Thank you for your order"] {
            assert!(is_receipt(s), "{s}");
        }
        for s in ["Your NOCO Order Has Shipped", "Moose's online order is ready for payment!", "My Company Fired Two Highly Paid Engineers", "Your invoice is due", "Payment failed for invoice 8", "Dinner?"] {
            assert!(!is_receipt(s), "{s}");
        }
        assert_eq!(total("Subtotal $74.00\nTax $6.31\nTotal $80.31"), Some("$80.31".into()));
        assert_eq!(total("Amount paid $1,200.00 on a balance of $5,000.00"), Some("$1,200.00".into()));
        assert_eq!(total("Item $4.00, item $9.50"), Some("$9.50".into()));
        assert_eq!(total("Free"), None);
        let r = Receipt { vendor: "=HYPERLINK(\"x\")".into(), amount: "$1,200.00".into(), files: vec!["a.pdf".into()], ..Receipt::default() };
        let l = list(&[r]);
        assert!(l.contains("\"'=HYPERLINK(\"\"x\"\")\",\"1200.00\""), "{l}");
    }
}
