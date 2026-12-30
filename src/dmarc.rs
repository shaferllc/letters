//! DMARC reports: what mail services say about mail that claimed to come from one's own domains.
//! They come as compressed XML from strangers, so only a few fields are read and sizes are limited.

use serde::{Deserialize, Serialize};

use rune::{El, col, el, row, text};

use crate::app::{App, now, plural};
use crate::files::Want;
use crate::pages::{button, group, soft, title};
use crate::store::Mail;
use crate::sync::Job;
use crate::theme::{Theme, font, icons};

const LARGEST: usize = 8 << 20;
const DAY: i64 = 86_400;
const BACK: i64 = 60 * DAY;
const MOST: usize = 80;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub id: String,
    pub org: String,
    pub domain: String,
    pub at: i64,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub ip: String,
    pub n: u64,
    /// Whether it passed, by either way of telling.
    pub ok: bool,
    /// What was done with it: none, quarantine or reject.
    pub done: String,
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

fn inflate(b: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(b, LARGEST).ok()
}

/// The one file in a .gz or a .zip, or the file itself.
pub fn unpack(b: &[u8]) -> Option<Vec<u8>> {
    if b.starts_with(&[0x1f, 0x8b, 8]) {
        let flags = *b.get(3)?;
        let mut i = 10;
        if flags & 4 != 0 {
            i += 2 + u16_at(b, i)?;
        }
        for bit in [8, 16] {
            if flags & bit != 0 {
                i += b.get(i..)?.iter().position(|c| *c == 0)? + 1;
            }
        }
        if flags & 2 != 0 {
            i += 2;
        }
        return inflate(b.get(i..)?);
    }
    if b.starts_with(b"PK\x03\x04") {
        // The list at its end has the sizes, which the part before each file may leave out.
        let end = b.windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let list = u32_at(b, end + 16)?;
        if b.get(list..list + 4)? != b"PK\x01\x02" {
            return None;
        }
        let (how, size, at) = (u16_at(b, list + 10)?, u32_at(b, list + 20)?, u32_at(b, list + 42)?);
        let from = at + 30 + u16_at(b, at + 26)? + u16_at(b, at + 28)?;
        let part = b.get(from..from.checked_add(size)?)?;
        return if how == 8 { inflate(part) } else if how == 0 { Some(part.to_vec()) } else { None };
    }
    (b.len() <= LARGEST).then(|| b.to_vec())
}

fn inside<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let from = s.find(&format!("<{tag}>"))? + tag.len() + 2;
    Some(&s[from..from + s[from..].find(&format!("</{tag}>"))?])
}

pub fn read(xml: &str) -> Option<Report> {
    let of = |s: &str, tag: &str, most: usize| inside(s, tag).map(|v| v.trim().chars().filter(|c| !c.is_control()).take(most).collect::<String>()).unwrap_or_default();
    let all = inside(xml, "feedback").or_else(|| xml.find("<feedback").map(|i| &xml[i..]))?;
    let about = inside(all, "report_metadata")?;
    let policy = inside(all, "policy_published")?;
    let rows = all.split("<record>").skip(1).take(2000).filter_map(|r| {
        let row = inside(r, "row")?;
        let said = inside(row, "policy_evaluated").unwrap_or_default();
        Some(Row { ip: of(row, "source_ip", 45), n: of(row, "count", 12).parse().ok()?, ok: of(said, "dkim", 9) == "pass" || of(said, "spf", 9) == "pass", done: of(said, "disposition", 12) })
    }).collect();
    let r = Report { id: of(about, "report_id", 200), org: of(about, "org_name", 80), domain: of(policy, "domain", 200).to_lowercase(), at: of(about, "end", 12).parse().ok()?, rows };
    (!r.domain.is_empty()).then_some(r)
}

/// Every report in a message.
pub fn found(raw: &[u8]) -> Vec<Report> {
    crate::files::files(raw).into_iter().filter(|(n, _)| {
        let n = n.to_lowercase();
        [".xml", ".xml.gz", ".gz", ".zip"].iter().any(|e| n.ends_with(e))
    }).filter_map(|(_, b)| read(&String::from_utf8_lossy(&unpack(&b)?))).collect()
}

impl App {
    pub fn reports(&self) -> Vec<Report> {
        self.store.setting("dmarc").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Messages with reports in them.
    pub fn report_mail(&self) -> Vec<Mail> {
        self.store.about(&["Report domain:", "DMARC Aggregate Report"], now() - BACK).unwrap_or_default().into_iter().filter(|m| self.store.has_files(m.id)).take(MOST).collect()
    }

    pub fn read_reports(&mut self) {
        let mail = self.report_mail();
        for m in &mail {
            if let Ok(Some((account, key))) = self.store.place(m.id) && let Some(a) = self.accounts.iter().find(|a| a.email == account && a.can_tell()) {
                a.tell(Job::Whole(m.id, key));
                self.wanted.push((m.id, Want::Report));
            }
        }
        self.say(&format!("Reading {}…", plural(mail.len(), "report")));
    }

    pub fn got_report(&mut self, raw: &[u8]) {
        let mut all = self.reports();
        for r in found(raw) {
            if !all.iter().any(|x| x.id == r.id && x.org == r.org) {
                all.push(r);
            }
        }
        all.retain(|r| r.at > now() - BACK);
        all.sort_by_key(|r| r.at);
        self.store.set_setting("dmarc", &serde_json::to_string(&all).unwrap_or_default()).ok();
    }
}

/// Passed and failed, for each of the last 30 days, oldest first.
pub fn daily(all: &[&Report], now: i64) -> Vec<(u64, u64)> {
    let mut out = vec![(0, 0); 30];
    for r in all {
        // A report covers the day that has just ended.
        let ago = (now - r.at).max(0) / DAY;
        if let Some(d) = usize::try_from(29 - ago).ok().and_then(|i| out.get_mut(i)) {
            for x in &r.rows {
                if x.ok { d.0 += x.n } else { d.1 += x.n }
            }
        }
    }
    out
}

pub fn part(app: &App, t: &Theme, hair: f32) -> El {
    let (all, waiting) = (app.reports(), app.dev.reports);
    let mut out = col().w_full().gap(8.0).child(title(t, &icons::SENT, "Reports"));
    if waiting > 0 {
        out = out.child(row().child(button(t, "read-reports", &format!("Read {}", plural(waiting, "Report")), false).on_press(|s: &mut App| s.read_reports())));
    }
    let mut domains: Vec<&str> = all.iter().map(|r| r.domain.as_str()).collect();
    domains.sort_unstable();
    domains.dedup();
    if domains.is_empty() {
        return out.child(soft(t, "Mail services send DMARC reports to the address in your DMARC record, after rua=. When they come here, they’re charted: who sent as you, and what was stopped."));
    }
    for d in domains {
        let mine: Vec<&Report> = all.iter().filter(|r| r.domain == d).collect();
        let (days, now_) = (daily(&mine, now()), now());
        let most = days.iter().map(|(a, b)| a + b).max().unwrap_or(0).max(1) as f32;
        let (ok, bad) = days.iter().fold((0, 0), |(a, b), (x, y)| (a + x, b + y));
        let mut froms: std::collections::HashMap<&str, (u64, &str)> = std::collections::HashMap::new();
        for x in mine.iter().flat_map(|r| &r.rows).filter(|x| !x.ok) {
            let e = froms.entry(&x.ip).or_insert((0, &x.done));
            e.0 += x.n;
        }
        let mut froms: Vec<_> = froms.into_iter().collect();
        froms.sort_by_key(|(ip, (n, _))| (std::cmp::Reverse(*n), *ip));
        let mut rows = vec![col().w_full().px(14.0).py(12.0).gap(10.0)
            .child(row().w_full().items_center().child(text(d.to_string()).font(font(13.5, 600.0)).color(t.text).grow(1.0))
                .child(text(format!("{ok} passed, {bad} failed")).font(font(12.5, 400.0)).color(if bad > 0 { t.danger } else { t.soft })))
            .child(row().w_full().h(56.0).gap(3.0).items_end().children(days.iter().enumerate().map(|(i, (a, b))| {
                let l = rune::LocalTime::at((now_ - (29 - i as i64) * DAY) * 1000);
                let said = format!("{} {}: {a} passed, {b} failed", crate::ui::month(l.month), l.day);
                let bar = |n: u64, hue| el().w_full().h(if n == 0 { 0.0 } else { (n as f32 / most * 50.0).max(2.0) }).fill(hue);
                col().key(format!("dmarc-{d}-{i}")).label(said.clone()).help(said).grow(1.0).flex_basis(0.0).h(56.0).justify_end().child(bar(*b, t.danger)).child(bar(*a, t.good.alpha(0.6))).child(el().w_full().h(1.0).fill(t.edge))
            })))];
        rows.extend(froms.into_iter().take(6).map(|(ip, (n, done))| {
            row().w_full().px(14.0).py(8.0).gap(12.0).items_center()
                .child(text(ip.to_string()).font(font(12.5, 500.0).mono()).color(t.text).selectable(true).grow(1.0))
                .child(text(format!("{} failed, {}", n, match done { "reject" => "refused", "quarantine" => "sent to junk", _ => "let through" })).font(font(12.5, 400.0)).color(t.soft))
        }));
        out = out.child(group(t, hair, rows));
    }
    out.child(soft(t, "An address you don’t know that fails is someone faking you, or a service of yours that isn’t set up yet."))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<?xml version=\"1.0\"?><feedback><report_metadata><org_name>google.com</org_name><report_id>77</report_id><date_range><begin>1798329600</begin><end>1798415999</end></date_range></report_metadata><policy_published><domain>Dply.test</domain><p>quarantine</p></policy_published><record><row><source_ip>10.0.0.1</source_ip><count>12</count><policy_evaluated><disposition>none</disposition><dkim>pass</dkim><spf>fail</spf></policy_evaluated></row></record><record><row><source_ip>203.0.113.9</source_ip><count>3</count><policy_evaluated><disposition>quarantine</disposition><dkim>fail</dkim><spf>fail</spf></policy_evaluated></row></record></feedback>";

    fn gz(s: &str) -> Vec<u8> {
        let mut out = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3];
        out.extend(b"r.xml\0");
        out.extend(miniz_oxide::deflate::compress_to_vec(s.as_bytes(), 6));
        out.extend([0; 8]);
        out
    }

    fn zip(s: &str) -> Vec<u8> {
        let packed = miniz_oxide::deflate::compress_to_vec(s.as_bytes(), 6);
        let mut out = b"PK\x03\x04".to_vec();
        out.extend([0; 22]);
        out.extend(5u16.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(b"r.xml");
        out.extend(&packed);
        let list = out.len() as u32;
        out.extend(b"PK\x01\x02");
        let mut entry = [0u8; 42];
        entry[6..8].copy_from_slice(&8u16.to_le_bytes());
        entry[16..20].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        out.extend(entry);
        out.extend(b"r.xml");
        out.extend(b"PK\x05\x06");
        let mut end = [0u8; 18];
        end[12..16].copy_from_slice(&list.to_le_bytes());
        out.extend(end);
        out
    }

    #[test]
    fn reports_are_read_however_they_are_packed() {
        for packed in [gz(XML), zip(XML), XML.as_bytes().to_vec()] {
            let r = read(&String::from_utf8_lossy(&unpack(&packed).unwrap())).unwrap();
            assert_eq!((r.org.as_str(), r.domain.as_str(), r.at, r.rows.len()), ("google.com", "dply.test", 1_798_415_999, 2));
            assert_eq!((r.rows[0].ok, r.rows[1].ok, r.rows[1].n, r.rows[1].done.as_str()), (true, false, 3, "quarantine"));
        }
        let r = read(XML).unwrap();
        assert_eq!(daily(&[&r], 1_798_416_000 + DAY)[28], (12, 3));
    }

    #[test]
    fn broken_and_huge_files_are_left() {
        let whole = zip(XML);
        for n in 0..whole.len() {
            let _ = unpack(&whole[..n]);
        }
        let g = gz(XML);
        for n in 0..g.len() {
            let _ = unpack(&g[..n]);
        }
        assert_eq!(unpack(&gz(&"a".repeat(LARGEST + 9))), None, "a small file that unpacks to a huge one");
        assert_eq!(read("<feedback></feedback>"), None);
        assert_eq!(read("no"), None);
    }
}
