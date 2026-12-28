//! Mail kept on this Mac, so Letters opens with everything in place and works offline.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, params};

use crate::message::{Parsed, snippet};

/// A message in the list. Its body stays on disk until it's read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mail {
    /// Gmail's id for it.
    pub id: i64,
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
}

/// A change made here that Gmail hasn't been told of yet.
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

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS mail (
        id INTEGER PRIMARY KEY, thread INTEGER NOT NULL, name TEXT NOT NULL, address TEXT NOT NULL,
        sent_to TEXT NOT NULL, subject TEXT NOT NULL, snippet TEXT NOT NULL, received INTEGER NOT NULL,
        seen INTEGER NOT NULL, bulk INTEGER NOT NULL, inbox INTEGER NOT NULL, body TEXT NOT NULL,
        attachments TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS mail_inbox ON mail (inbox, received);
    CREATE TABLE IF NOT EXISTS waiting (n INTEGER PRIMARY KEY, id INTEGER NOT NULL, change INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS rules (address TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
";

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
    })
}

const COLUMNS: &str = "id, thread, name, address, sent_to, subject, snippet, received, seen, bulk";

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
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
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

    /// Every message kept here, and whether it's in the inbox and read.
    pub fn known(&self) -> Result<HashMap<i64, (bool, bool)>> {
        self.db
            .prepare("SELECT id, inbox, seen FROM mail")?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect()
    }

    /// Runs several writes as one.
    pub fn together<T>(&mut self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.db.execute_batch("BEGIN")?;
        let out = f(self);
        self.db.execute_batch(if out.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        out
    }

    pub fn add(&self, id: i64, thread: i64, received: i64, seen: bool, m: &Parsed) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR REPLACE INTO mail VALUES (?,?,?,?,?,?,?,?,?,?,1,?,?)")?
            .execute(params![
                id, thread, m.name, m.address, m.to, m.subject, snippet(&m.body), received, seen,
                m.bulk, m.body, m.attachments.join("\n")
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

    /// The inbox messages whose sender, subject or text has every word in `query`.
    pub fn search(&self, query: &str) -> Result<Vec<i64>> {
        let mut sql = String::from("SELECT id FROM mail WHERE inbox");
        let words: Vec<String> = (query.split_whitespace())
            .map(|w| {
                sql += " AND (name || ' ' || address || ' ' || subject || ' ' || body) LIKE ? ESCAPE '\\'";
                let w = w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
                format!("%{w}%")
            })
            .collect();
        sql += " ORDER BY received DESC, id DESC";
        self.db
            .prepare(&sql)?
            .query_map(rusqlite::params_from_iter(words), |r| r.get(0))?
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

    /// Changes not yet sent, oldest first.
    pub fn waiting(&self) -> Result<Vec<(i64, Change)>> {
        let all: Vec<(i64, i64)> = self
            .db
            .prepare("SELECT id, change FROM waiting ORDER BY n")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(id, c)| Some((id, Change::from_code(c)?))).collect())
    }

    pub fn sent(&self, id: i64, change: Change) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM waiting WHERE id = ? AND change = ?")?
            .execute(params![id, change.code()])?;
        Ok(())
    }

    /// Senders whose mail is archived as it comes in.
    pub fn rules(&self) -> Result<Vec<String>> {
        self.db
            .prepare("SELECT address FROM rules ORDER BY address")?
            .query_map([], |r| r.get(0))?
            .collect()
    }

    pub fn set_rule(&self, address: &str, on: bool) -> Result<()> {
        let sql = if on {
            "INSERT OR IGNORE INTO rules VALUES (?)"
        } else {
            "DELETE FROM rules WHERE address = ?"
        };
        self.db.execute(sql, [address])?;
        Ok(())
    }

    pub fn setting(&self, name: &str) -> Option<String> {
        self.db
            .query_row("SELECT value FROM settings WHERE name = ?", [name], |r| r.get(0))
            .optional()
            .ok()?
    }

    pub fn set_setting(&self, name: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO settings VALUES (?, ?)", [name, value])?;
        Ok(())
    }

    /// Forgets the account and everything kept from it.
    pub fn clear(&self) -> Result<()> {
        self.db.execute_batch(
            "DELETE FROM mail; DELETE FROM waiting; DELETE FROM rules; DELETE FROM settings; VACUUM;",
        )
    }
}
