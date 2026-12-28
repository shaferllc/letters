//! Mail kept on this Mac, so Letters opens with everything in place and works offline.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, params};

use crate::compose::Draft;
use crate::imap::Entry;
use crate::lists::List;
use crate::message::{Extra, Parsed, snippet};
use crate::rules::Rule;
use crate::provider::{self, Kind};

/// A message in the list. Its body stays on disk until it's read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mail {
    pub id: i64,
    /// The address of the account it's in.
    pub account: String,
    pub thread: i64,
    pub name: String,
    pub address: String,
    pub to: String,
    pub subject: String,
    pub snippet: String,
    /// Seconds since 1970.
    pub received: i64,
    pub seen: bool,
    pub bulk: bool,
    /// Its conversation in Gmail's web addresses.
    pub link: String,
}

/// A change made here that the mail service hasn't been told of yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    Archive,
    Unarchive,
    Read,
    Unread,
}

impl Change {
    fn code(self) -> i64 {
        match self {
            Self::Archive => 0,
            Self::Unarchive => 1,
            Self::Read => 2,
            Self::Unread => 3,
        }
    }

    fn from_code(n: i64) -> Option<Self> {
        [Self::Archive, Self::Unarchive, Self::Read, Self::Unread].into_iter().find(|c| c.code() == n)
    }

    /// The change that this one replaces when both wait.
    fn opposite(self) -> Self {
        match self {
            Self::Archive => Self::Unarchive,
            Self::Unarchive => Self::Archive,
            Self::Read => Self::Unread,
            Self::Unread => Self::Read,
        }
    }
}

/// A change to one message, with what the server needs to find it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub id: i64,
    pub key: String,
    pub change: Change,
}

/// Goes up when messages are read differently.
const READER: &str = "2";

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS accounts (email TEXT PRIMARY KEY, kind TEXT NOT NULL, login TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS mail (
        id INTEGER PRIMARY KEY, account TEXT NOT NULL, key TEXT NOT NULL, thread INTEGER NOT NULL,
        link TEXT NOT NULL, name TEXT NOT NULL, address TEXT NOT NULL, sent_to TEXT NOT NULL,
        subject TEXT NOT NULL, snippet TEXT NOT NULL, received INTEGER NOT NULL, seen INTEGER NOT NULL,
        bulk INTEGER NOT NULL, inbox INTEGER NOT NULL, body TEXT NOT NULL, attachments TEXT NOT NULL,
        extra TEXT NOT NULL DEFAULT ''
    );
    CREATE INDEX IF NOT EXISTS mail_inbox ON mail (inbox, received);
    CREATE TABLE IF NOT EXISTS waiting (n INTEGER PRIMARY KEY, id INTEGER NOT NULL, change INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS rule (n INTEGER PRIMARY KEY, what TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS asleep (thread INTEGER PRIMARY KEY, until INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS watched (address TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS draft (id INTEGER PRIMARY KEY, what TEXT NOT NULL, due INTEGER, changed INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS list (n INTEGER PRIMARY KEY, what TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS item (list INTEGER NOT NULL, id INTEGER NOT NULL, done INTEGER NOT NULL, PRIMARY KEY (list, id));
    CREATE TABLE IF NOT EXISTS spared (id INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS setting (name TEXT PRIMARY KEY, value TEXT NOT NULL);
";

/// What 0.1 kept is for one Gmail account, under Gmail's own ids.
fn from_first_version(db: &Connection) -> Result<()> {
    db.execute_batch(
        "ALTER TABLE mail RENAME TO old_mail; ALTER TABLE rules RENAME TO old_rules; DROP INDEX IF EXISTS mail_inbox;",
    )?;
    db.execute_batch(SCHEMA)?;
    let account: Option<String> =
        db.query_row("SELECT value FROM settings WHERE name = 'account'", [], |r| r.get(0)).optional()?;
    if let Some(account) = account {
        db.execute(
            "INSERT INTO accounts VALUES (?1, ?2, ?1)",
            params![account, Kind::Google.code()],
        )?;
        for address in column(db, "SELECT address FROM old_rules")? {
            add_rule(db, &Rule::from(&account, &address))?;
        }
        let ids: Vec<(i64, i64)> = (db.prepare("SELECT id, thread FROM old_mail")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for (old, thread) in ids {
            let key = (old as u64).to_string();
            let id = provider::id(&account, &key);
            db.execute(
                "INSERT INTO mail SELECT ?, ?, ?, ?, ?, name, address, sent_to, subject, snippet, received,
                 seen, bulk, inbox, body, attachments, '' FROM old_mail WHERE id = ?",
                params![
                    id, account, key, provider::id(&account, &(thread as u64).to_string()),
                    format!("{thread:x}"), old
                ],
            )?;
            db.execute("UPDATE waiting SET id = ? WHERE id = ?", [id, old])?;
        }
    }
    db.execute_batch("DROP TABLE old_mail; DROP TABLE old_rules; DELETE FROM settings WHERE name = 'account';")
}

/// 0.2 had rules by address alone, and kept nothing that a message says about answering it.
fn from_second_version(db: &Connection) -> Result<()> {
    db.execute_batch("ALTER TABLE mail ADD COLUMN extra TEXT NOT NULL DEFAULT ''; ALTER TABLE rules RENAME TO old_rules;")?;
    db.execute_batch(SCHEMA)?;
    let all: Vec<(String, String)> = (db.prepare("SELECT account, address FROM old_rules")?)
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    for (account, address) in all {
        add_rule(db, &Rule::from(&account, &address))?;
    }
    db.execute_batch("DROP TABLE old_rules;")
}

fn add_rule(db: &Connection, rule: &Rule) -> Result<()> {
    db.execute("INSERT INTO rule (what) VALUES (?)", [json(rule)])?;
    Ok(())
}

fn json(v: &impl serde::Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn column(db: &Connection, sql: &str) -> Result<Vec<String>> {
    db.prepare(sql)?.query_map([], |r| r.get(0))?.collect()
}

fn mail(r: &rusqlite::Row<'_>) -> Result<Mail> {
    Ok(Mail {
        id: r.get(0)?,
        thread: r.get(1)?,
        name: r.get(2)?,
        address: r.get(3)?,
        to: r.get(4)?,
        subject: r.get(5)?,
        snippet: r.get(6)?,
        received: r.get(7)?,
        seen: r.get(8)?,
        bulk: r.get(9)?,
        account: r.get(10)?,
        link: r.get(11)?,
    })
}

const COLUMNS: &str = "id, thread, name, address, sent_to, subject, snippet, received, seen, bulk, account, link";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::with(Connection::open(path)?)
    }

    pub fn memory() -> Self {
        Connection::open_in_memory().and_then(Self::with).expect("SQLite opens in memory")
    }

    fn with(db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL").ok();
        db.pragma_update(None, "synchronous", "NORMAL").ok();
        // The background run and the app can both have it open.
        db.busy_timeout(std::time::Duration::from_secs(5)).ok();
        let columns: i64 = db.query_row(
            "SELECT (SELECT count(*) FROM pragma_table_info('mail')) * 100
                 + (SELECT count(*) FROM pragma_table_info('mail') WHERE name = 'account')",
            [],
            |r| r.get(0),
        )?;
        let extra: i64 =
            db.query_row("SELECT count(*) FROM pragma_table_info('mail') WHERE name = 'extra'", [], |r| r.get(0))?;
        if columns >= 100 && extra == 0 {
            let tx = db.unchecked_transaction()?;
            if columns % 100 == 0 { from_first_version(&tx)? } else { from_second_version(&tx)? }
            tx.commit()?;
        }
        db.execute_batch(SCHEMA)?;
        let s = Self { db };
        // Mail read by an older Letters is fetched and read again, once.
        if s.setting("reader").as_deref() != Some(READER) {
            s.db.execute("UPDATE mail SET extra = ''", [])?;
            s.set_setting("reader", READER)?;
        }
        s.db.execute("DELETE FROM draft WHERE due IS NULL AND json_extract(what, '$.body') = '' AND json_extract(what, '$.to') = '' AND json_extract(what, '$.subject') = ''", [])?;
        Ok(s)
    }

    /// The inbox, newest first.
    pub fn inbox(&self) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE inbox ORDER BY received DESC, id DESC");
        self.db.prepare(&sql)?.query_map([], mail)?.collect()
    }

    pub fn get(&self, id: i64) -> Result<Option<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE id = ?");
        self.db.query_row(&sql, [id], mail).optional()
    }

    /// Every message kept for an account, and whether it's in the inbox and read.
    pub fn known(&self, account: &str) -> Result<HashMap<i64, (bool, bool)>> {
        self.db
            .prepare("SELECT id, inbox, seen FROM mail WHERE account = ?")?
            .query_map([account], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect()
    }

    /// Runs several writes as one.
    pub fn together<T>(&mut self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.db.execute_batch("BEGIN")?;
        let out = f(self);
        self.db.execute_batch(if out.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        out
    }

    pub fn add(&self, account: &str, e: &Entry, received: i64, m: &Parsed, inbox: bool) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR REPLACE INTO mail VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                e.id, account, e.key, e.thread, e.link, m.name, m.address, m.to, m.subject,
                snippet(&m.body), received, e.seen, m.bulk, inbox, m.body,
                m.attachments.join("\n"), json(&m.extra)
            ])?;
        Ok(())
    }

    /// A message's text, and the names of what is attached to it.
    pub fn body(&self, id: i64) -> Result<Option<(String, Vec<String>)>> {
        self.db
            .query_row("SELECT body, attachments FROM mail WHERE id = ?", [id], |r| {
                let names: String = r.get(1)?;
                Ok((r.get(0)?, names.lines().map(Into::into).collect()))
            })
            .optional()
    }

    /// The messages whose sender, subject or text has every word in `query`.
    pub fn search(&self, query: &str, everywhere: bool) -> Result<Vec<i64>> {
        let mut sql = format!("SELECT id FROM mail WHERE {}", if everywhere { "1" } else { "inbox" });
        let words: Vec<String> = (query.split_whitespace())
            .map(|w| {
                sql += " AND (name || ' ' || address || ' ' || subject || ' ' || body) LIKE ? ESCAPE '\\'";
                let w = w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
                format!("%{w}%")
            })
            .collect();
        sql += " ORDER BY received DESC, id DESC LIMIT 5000";
        self.db
            .prepare(&sql)?
            .query_map(rusqlite::params_from_iter(words), |r| r.get(0))?
            .collect()
    }

    pub fn extra(&self, id: i64) -> Extra {
        let kept: Result<String> = self.db.query_row("SELECT extra FROM mail WHERE id = ?", [id], |r| r.get(0));
        kept.ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// The messages kept whole. Ones from before 0.3 are fetched once more while in the inbox.
    pub fn whole(&self, account: &str) -> Result<std::collections::HashSet<i64>> {
        (self.db.prepare("SELECT id FROM mail WHERE account = ? AND extra != ''")?)
            .query_map([account], |r| r.get(0))?
            .collect()
    }

    pub fn set_inbox(&self, id: i64, inbox: bool) -> Result<()> {
        self.db.prepare_cached("UPDATE mail SET inbox = ? WHERE id = ?")?.execute(params![inbox, id])?;
        Ok(())
    }

    pub fn set_seen(&self, id: i64, seen: bool) -> Result<()> {
        self.db.prepare_cached("UPDATE mail SET seen = ? WHERE id = ?")?.execute(params![seen, id])?;
        Ok(())
    }

    /// Notes a change to send. One that undoes a change still waiting takes its place.
    pub fn wait(&self, id: i64, change: Change) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM waiting WHERE id = ? AND change IN (?, ?)")?
            .execute(params![id, change.code(), change.opposite().code()])?;
        self.db
            .prepare_cached("INSERT INTO waiting (id, change) VALUES (?, ?)")?
            .execute(params![id, change.code()])?;
        Ok(())
    }

    /// An account's changes not yet sent, oldest first.
    pub fn waiting(&self, account: &str) -> Result<Vec<Edit>> {
        let all: Vec<(i64, String, i64)> = self
            .db
            .prepare("SELECT w.id, m.key, w.change FROM waiting w JOIN mail m ON m.id = w.id WHERE m.account = ? ORDER BY w.n")?
            .query_map([account], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_>>()?;
        Ok((all.into_iter())
            .filter_map(|(id, key, c)| Some(Edit { id, key, change: Change::from_code(c)? }))
            .collect())
    }

    /// The account a message is in, and its key there.
    pub fn place(&self, id: i64) -> Result<Option<(String, String)>> {
        self.db
            .prepare_cached("SELECT account, key FROM mail WHERE id = ?")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
    }

    pub fn sent(&self, id: i64, change: Change) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM waiting WHERE id = ? AND change = ?")?
            .execute(params![id, change.code()])?;
        Ok(())
    }

    /// What to archive without being asked, oldest rule first.
    pub fn rules(&self) -> Result<Vec<Rule>> {
        let all: Vec<(i64, String)> = (self.db.prepare("SELECT n, what FROM rule ORDER BY n")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok((all.into_iter())
            .filter_map(|(n, what)| Some(Rule { n, ..serde_json::from_str(&what).ok()? }))
            .collect())
    }

    /// Adds a rule, or changes the one with its number.
    pub fn set_rule(&self, rule: &Rule) -> Result<()> {
        if rule.n == 0 {
            return add_rule(&self.db, rule);
        }
        self.db.execute("UPDATE rule SET what = ? WHERE n = ?", params![json(rule), rule.n])?;
        Ok(())
    }

    pub fn drop_rule(&self, n: i64) -> Result<()> {
        self.db.execute("DELETE FROM rule WHERE n = ?", [n])?;
        Ok(())
    }

    /// Conversations put off, and until when.
    pub fn asleep(&self) -> Result<HashMap<i64, i64>> {
        (self.db.prepare("SELECT thread, until FROM asleep")?).query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn set_asleep(&self, thread: i64, until: Option<i64>) -> Result<()> {
        match until {
            Some(t) => self.db.execute("INSERT OR REPLACE INTO asleep VALUES (?, ?)", [thread, t])?,
            None => self.db.execute("DELETE FROM asleep WHERE thread = ?", [thread])?,
        };
        Ok(())
    }

    /// Senders whose mail makes a notification.
    pub fn watched(&self) -> Result<Vec<String>> {
        column(&self.db, "SELECT address FROM watched ORDER BY address")
    }

    pub fn set_watched(&self, address: &str, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO watched VALUES (?)" } else { "DELETE FROM watched WHERE address = ?" };
        self.db.execute(sql, [address])?;
        Ok(())
    }

    /// The id, sender and subject of each message kept here that's out of the inbox.
    pub fn archived(&self) -> Result<Vec<(i64, String, String)>> {
        (self.db.prepare("SELECT id, address, subject FROM mail WHERE NOT inbox")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect()
    }

    pub fn lists(&self) -> Result<Vec<List>> {
        let all: Vec<(i64, String)> = (self.db.prepare("SELECT n, what FROM list ORDER BY n")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(n, w)| Some(List { n, ..serde_json::from_str(&w).ok()? })).collect())
    }

    /// Adds a list, or changes the one with its number, and returns that.
    pub fn set_list(&self, l: &List) -> Result<i64> {
        if l.n == 0 {
            self.db.execute("INSERT INTO list (what) VALUES (?)", [json(l)])?;
            return Ok(self.db.last_insert_rowid());
        }
        self.db.execute("UPDATE list SET what = ? WHERE n = ?", params![json(l), l.n])?;
        Ok(l.n)
    }

    pub fn drop_list(&self, n: i64) -> Result<()> {
        self.db.execute("DELETE FROM item WHERE list = ?", [n])?;
        self.db.execute("DELETE FROM list WHERE n = ?", [n])?;
        Ok(())
    }

    /// Every list and message that go together, whether done, taken off or neither.
    pub fn listed(&self) -> Result<std::collections::HashSet<(i64, i64)>> {
        (self.db.prepare("SELECT list, id FROM item")?).query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn put_on_list(&self, n: i64, id: i64) -> Result<()> {
        self.db.prepare_cached("INSERT OR IGNORE INTO item VALUES (?, ?, 0)")?.execute([n, id])?;
        Ok(())
    }

    /// A list's messages, and when each was done, or 0.
    pub fn on_list(&self, n: i64) -> Result<Vec<(i64, i64)>> {
        (self.db.prepare("SELECT id, done FROM item WHERE list = ? AND done >= 0")?)
            .query_map([n], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }

    /// Notes when something was done, 0 for not yet, or -1 for taken off.
    pub fn tick(&self, n: i64, ids: &[i64], done: i64) -> Result<()> {
        for id in ids {
            self.db.prepare_cached("UPDATE item SET done = ? WHERE list = ? AND id = ?")?.execute([done, n, *id])?;
        }
        Ok(())
    }

    /// Messages someone put back, which rules leave alone from then on.
    pub fn spared(&self) -> Result<std::collections::HashSet<i64>> {
        (self.db.prepare("SELECT id FROM spared")?).query_map([], |r| r.get(0))?.collect()
    }

    pub fn spare(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.db.prepare_cached("INSERT OR IGNORE INTO spared VALUES (?)")?.execute([id])?;
        }
        Ok(())
    }

    /// Drafts not on their way out, the last changed first.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        let all: Vec<(i64, String)> =
            (self.db.prepare("SELECT id, what FROM draft WHERE due IS NULL ORDER BY changed DESC, id DESC")?)
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(id, w)| Some(Draft { id, ..serde_json::from_str(&w).ok()? })).collect())
    }

    pub fn draft(&self, id: i64) -> Option<Draft> {
        let what: String = self.db.query_row("SELECT what FROM draft WHERE id = ?", [id], |r| r.get(0)).ok()?;
        Some(Draft { id, ..serde_json::from_str(&what).ok()? })
    }

    pub fn add_draft(&self, d: &Draft) -> Result<i64> {
        self.db.execute("INSERT INTO draft (what, changed) VALUES (?, ?)", params![json(d), crate::app::now()])?;
        Ok(self.db.last_insert_rowid())
    }

    /// Changes a draft. `due` is when it goes, or 0 while it's going.
    pub fn set_draft(&self, d: &Draft, due: Option<i64>) -> Result<()> {
        let sql = "UPDATE draft SET what = ?, due = ?, changed = ? WHERE id = ?";
        self.db.execute(sql, params![json(d), due, crate::app::now(), d.id])?;
        Ok(())
    }

    pub fn drop_draft(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM draft WHERE id = ?", [id])?;
        Ok(())
    }

    /// Turns messages that never finished going back into drafts that say so.
    pub fn recover_drafts(&self) -> Result<usize> {
        let stuck: Vec<(i64, i64)> = (self.db.prepare("SELECT id, due FROM draft WHERE due IS NOT NULL")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for (id, due) in &stuck {
            if let Some(mut d) = self.draft(*id) {
                d.trouble = if *due == 0 {
                    "Letters closed while this was going, so it may have been sent. Check your Sent folder first."
                } else {
                    "Letters closed before this was sent."
                }
                .into();
                self.set_draft(&d, None)?;
            }
        }
        Ok(stuck.len())
    }

    /// People who have written, the most frequent first.
    pub fn contacts(&self) -> Result<Vec<(String, String)>> {
        (self.db)
            .prepare("SELECT max(name), address FROM mail WHERE NOT bulk AND address != '' GROUP BY address ORDER BY count(*) DESC, max(received) DESC LIMIT 2000")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }

    /// Messages kept here with these ids, newest first.
    pub fn some(&self, ids: &[i64]) -> Result<Vec<Mail>> {
        let mut out: Vec<Mail> = Vec::new();
        for id in ids {
            out.extend(self.get(*id)?);
        }
        out.sort_by_key(|m| (std::cmp::Reverse(m.received), std::cmp::Reverse(m.id)));
        out.dedup_by_key(|m| m.id);
        Ok(out)
    }

    pub fn setting(&self, name: &str) -> Option<String> {
        self.db.query_row("SELECT value FROM setting WHERE name = ?", [name], |r| r.get(0)).optional().ok()?
    }

    pub fn set_setting(&self, name: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO setting VALUES (?, ?)", [name, value])?;
        Ok(())
    }

    /// Each account's address, service and sign-in address, in the order they were added.
    pub fn accounts(&self) -> Result<Vec<(String, Kind, String)>> {
        let all: Vec<(String, String, String)> = (self.db)
            .prepare("SELECT email, kind, login FROM accounts ORDER BY rowid")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(e, k, l)| Some((e, Kind::from_code(&k)?, l))).collect())
    }

    pub fn set_account(&self, email: &str, kind: Kind, login: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO accounts VALUES (?, ?, ?)
             ON CONFLICT (email) DO UPDATE SET kind = excluded.kind, login = excluded.login",
            [email, kind.code(), login],
        )?;
        Ok(())
    }

    /// Forgets an account and everything kept from it.
    pub fn forget(&mut self, email: &str) -> Result<()> {
        self.together(|s| {
            for sql in [
                "DELETE FROM waiting WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM item WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM mail WHERE account = ?",
                "DELETE FROM rule WHERE json_extract(what, '$.account') = ?",
                "DELETE FROM draft WHERE json_extract(what, '$.from') = ?",
                "DELETE FROM accounts WHERE email = ?",
            ] {
                s.db.execute(sql, [email])?;
            }
            Ok(())
        })?;
        // So that the mail is gone from the file too.
        self.db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_from_the_first_version_is_kept() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE mail (
                id INTEGER PRIMARY KEY, thread INTEGER NOT NULL, name TEXT NOT NULL, address TEXT NOT NULL,
                sent_to TEXT NOT NULL, subject TEXT NOT NULL, snippet TEXT NOT NULL, received INTEGER NOT NULL,
                seen INTEGER NOT NULL, bulk INTEGER NOT NULL, inbox INTEGER NOT NULL, body TEXT NOT NULL,
                attachments TEXT NOT NULL);
            CREATE INDEX mail_inbox ON mail (inbox, received);
            CREATE TABLE waiting (n INTEGER PRIMARY KEY, id INTEGER NOT NULL, change INTEGER NOT NULL);
            CREATE TABLE rules (address TEXT PRIMARY KEY);
            CREATE TABLE settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO mail VALUES (17, 16, 'P', 'p@a.test', 't', 'Plans', 's', 5, 1, 0, 1, 'Hello', '');
            INSERT INTO waiting VALUES (1, 17, 2);
            INSERT INTO rules VALUES ('deals@b.test');
            INSERT INTO settings VALUES ('account', 'tom@example.test');",
        )
        .unwrap();
        let s = Store::with(db).unwrap();
        let me = "tom@example.test";
        assert_eq!(s.accounts().unwrap(), [(me.to_string(), Kind::Google, me.to_string())]);
        let m = &s.inbox().unwrap()[0];
        assert_eq!((m.id, m.link.as_str(), m.account.as_str()), (provider::id(me, "17"), "10", me));
        assert_eq!(s.body(m.id).unwrap().unwrap().0, "Hello");
        assert_eq!(s.waiting(me).unwrap(), [Edit { id: m.id, key: "17".into(), change: Change::Read }]);
        assert_eq!(s.rules().unwrap(), [Rule { n: 1, ..Rule::from(me, "deals@b.test") }]);
        assert!(s.whole(me).unwrap().is_empty() && s.known(me).unwrap().len() == 1);
    }

    #[test]
    fn rules_from_the_second_version_are_kept() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(&SCHEMA.replace("extra TEXT NOT NULL DEFAULT ''", "x TEXT").replace("CREATE TABLE IF NOT EXISTS rule (n INTEGER PRIMARY KEY, what TEXT NOT NULL);", "")).unwrap();
        db.execute_batch("CREATE TABLE rules (account TEXT NOT NULL, address TEXT NOT NULL, PRIMARY KEY (account, address)); INSERT INTO rules VALUES ('a@b.c', 'deals@b.test');").unwrap();
        let s = Store::with(db).unwrap();
        assert_eq!(s.rules().unwrap(), [Rule { n: 1, ..Rule::from("a@b.c", "deals@b.test") }]);
    }

    /// Run by hand on a copy of someone's mail before an update: `LETTERS_DB=copy.db cargo test -- --ignored`.
    #[test]
    #[ignore = "needs a database"]
    fn a_real_database_opens() {
        let path = std::env::var("LETTERS_DB").unwrap();
        let count = |sql: &str| -> i64 { Connection::open(&path).unwrap().query_row(sql, [], |r| r.get(0)).unwrap() };
        let sql = "SELECT count(*) * 100000 + sum(inbox) FROM mail";
        let before = count(sql);
        let s = Store::open(Path::new(&path)).unwrap();
        assert!(!s.accounts().unwrap().is_empty());
        assert_eq!(count(sql), before);
        assert!(s.inbox().unwrap().iter().all(|m| s.body(m.id).unwrap().is_some()));
    }
}
