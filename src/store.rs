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
#[derive(Clone, Debug, PartialEq, Eq, Default)]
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
    /// Back to the inbox, from wherever it is.
    Unarchive,
    Read,
    Unread,
    Trash,
    Untrash,
    Junk,
    Unjunk,
}

impl Change {
    const ALL: [Self; 8] = [
        Self::Archive, Self::Unarchive, Self::Read, Self::Unread, Self::Trash, Self::Untrash, Self::Junk, Self::Unjunk,
    ];

    fn code(self) -> i64 {
        Self::ALL.iter().position(|c| *c == self).unwrap_or_default() as i64
    }

    fn from_code(n: i64) -> Option<Self> {
        Self::ALL.get(usize::try_from(n).ok()?).copied()
    }

    /// Whether it's about where a message is, and not whether it's read.
    pub fn moves(self) -> bool {
        !matches!(self, Self::Read | Self::Unread)
    }

    /// Whether it leaves the message in the inbox.
    pub fn to_inbox(self) -> bool {
        matches!(self, Self::Unarchive | Self::Untrash | Self::Unjunk)
    }

    /// The change that takes a move back.
    pub fn back(self) -> Self {
        match self {
            Self::Trash => Self::Untrash,
            Self::Junk => Self::Unjunk,
            _ => Self::Unarchive,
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
const READER: &str = "4";

/// A move someone or something made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logged {
    pub n: i64,
    pub at: i64,
    pub who: String,
    pub change: Change,
    pub ids: Vec<i64>,
    pub undone: bool,
}

pub struct Store {
    pub db: Connection,
    /// The words the table of hits was last filled for, how many changes there had been by then, and how many it holds.
    last: std::cell::RefCell<(String, i64, usize)>,
    /// Settings as they were last read, until something's written, and for a second at most in case another Letters wrote it.
    told: std::cell::RefCell<(u64, Option<std::time::Instant>, std::collections::HashMap<String, Option<String>>)>,
    /// Everyone who writes, and what they go by, until mail comes or goes.
    who: std::cell::RefCell<(i64, Option<Vec<(String, String)>>, Option<HashMap<String, String>>)>,
}

/// The tables that go in a backup.
const KEPT: [&str; 14] = ["feed", "gate", "met", "accounts", "setting", "rule", "list", "item", "trusted", "watched", "token", "miss", "promise", "receipt"];

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS accounts (email TEXT PRIMARY KEY, kind TEXT NOT NULL, login TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS mail (
        id INTEGER PRIMARY KEY, account TEXT NOT NULL, key TEXT NOT NULL, thread INTEGER NOT NULL,
        link TEXT NOT NULL, name TEXT NOT NULL, address TEXT NOT NULL, sent_to TEXT NOT NULL,
        subject TEXT NOT NULL, snippet TEXT NOT NULL, received INTEGER NOT NULL, seen INTEGER NOT NULL,
        bulk INTEGER NOT NULL, inbox INTEGER NOT NULL, body TEXT NOT NULL, attachments TEXT NOT NULL,
        extra TEXT NOT NULL DEFAULT ''
    );
    CREATE TABLE IF NOT EXISTS waiting (n INTEGER PRIMARY KEY, id INTEGER NOT NULL, change INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS rule (n INTEGER PRIMARY KEY, what TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS asleep (thread INTEGER PRIMARY KEY, until INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS face (who TEXT PRIMARY KEY, at INTEGER NOT NULL, rgba BLOB);
    CREATE TABLE IF NOT EXISTS watched (address TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS draft (id INTEGER PRIMARY KEY, what TEXT NOT NULL, due INTEGER, changed INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS list (n INTEGER PRIMARY KEY, what TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS item (list INTEGER NOT NULL, id INTEGER NOT NULL, done INTEGER NOT NULL, PRIMARY KEY (list, id));
    CREATE TABLE IF NOT EXISTS junk (id INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS gone (id INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS html (id INTEGER PRIMARY KEY, html TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS log (n INTEGER PRIMARY KEY, at INTEGER NOT NULL, who TEXT NOT NULL, change INTEGER NOT NULL, ids TEXT NOT NULL, undone INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE IF NOT EXISTS verdict (id INTEGER PRIMARY KEY, why TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS trusted (address TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS token (word TEXT PRIMARY KEY, spam INTEGER NOT NULL, ham INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS follow (message TEXT PRIMARY KEY, what TEXT NOT NULL, due INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS head (id INTEGER PRIMARY KEY, raw TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS answered (message TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS promise (n INTEGER PRIMARY KEY, what TEXT NOT NULL, due INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS receipt (id INTEGER PRIMARY KEY, at INTEGER NOT NULL, vendor TEXT NOT NULL, amount TEXT NOT NULL, subject TEXT NOT NULL, account TEXT NOT NULL, files TEXT NOT NULL, state INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS miss (n INTEGER PRIMARY KEY, what TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS ai (n INTEGER PRIMARY KEY, at INTEGER NOT NULL, what TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS inside (id INTEGER PRIMARY KEY, words TEXT NOT NULL, read INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE IF NOT EXISTS gate (who TEXT PRIMARY KEY, allowed INTEGER NOT NULL, why TEXT NOT NULL, at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS was (n INTEGER PRIMARY KEY, draft INTEGER NOT NULL, at INTEGER NOT NULL, body TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS note (thread INTEGER PRIMARY KEY, body TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS called (thread INTEGER PRIMARY KEY, name TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS pile (thread INTEGER PRIMARY KEY, later INTEGER NOT NULL, at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS leaving (address TEXT PRIMARY KEY, at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS joined (thread INTEGER PRIMARY KEY, whole INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS parted (id INTEGER PRIMARY KEY, thread INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS clip (n INTEGER PRIMARY KEY, mail INTEGER NOT NULL, thread INTEGER NOT NULL, words TEXT NOT NULL, who TEXT NOT NULL, subject TEXT NOT NULL, at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS met (address TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS lean (id INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS beacon (id INTEGER PRIMARY KEY, n INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS spared (id INTEGER PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS feed (id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, name TEXT NOT NULL, site TEXT NOT NULL, folder TEXT NOT NULL,
        etag TEXT NOT NULL, changed TEXT NOT NULL, checked INTEGER NOT NULL, trouble TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS story (id INTEGER PRIMARY KEY, feed INTEGER NOT NULL, key TEXT NOT NULL, title TEXT NOT NULL, author TEXT NOT NULL, url TEXT NOT NULL,
        about TEXT NOT NULL, at INTEGER NOT NULL, read INTEGER NOT NULL, saved INTEGER NOT NULL, whole INTEGER NOT NULL, html TEXT NOT NULL, UNIQUE (feed, key));
    CREATE INDEX IF NOT EXISTS story_new ON story (at DESC, id DESC) WHERE NOT read;
    CREATE INDEX IF NOT EXISTS story_at ON story (at DESC, id DESC);
    CREATE INDEX IF NOT EXISTS story_feed ON story (feed, read);
    CREATE TABLE IF NOT EXISTS purse (id INTEGER PRIMARY KEY, said TEXT NOT NULL);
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

/// What a message is called, the way the index that finds one has it. The two have to match.
const CALLED: &str = "CASE WHEN json_valid(extra) THEN json_extract(extra, '$.message_id') END";

/// Mail that isn't in the trash or junk, and mail from other people.
const LEFT: &str = "id NOT IN (SELECT id FROM gone) AND id NOT IN (SELECT id FROM junk) AND account NOT IN (SELECT email FROM shut)";
/// Accounts that are hidden for now are left out of whatever is shown.
const SEEN: &str = "account NOT IN (SELECT email FROM shut)";
const OTHERS: &str = "address NOT IN (SELECT email FROM accounts)";

/// What's kept about a message that came from a list, or with an invitation. Also as the indexes have it.
const LEAVES: &str = "instr(extra, '\"leave\":{') > 0";
const INVITES: &str = "instr(extra, '\"event\":{') > 0";

fn packed(page: &str) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(page.as_bytes(), 6)
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::with(Connection::open(path)?)
    }

    /// The words of every message, to search years of mail as someone types. It has where the words are and
    /// not the words again, and the database keeps it in step by itself.
    fn index(&self) -> Result<()> {
        const ROW: &str = "SELECT id, name || ' ' || address, subject, body, attachments || ' ' || coalesce((SELECT words FROM inside WHERE inside.id = mail.id), '') FROM mail";
        let new: bool = self.db.query_row("SELECT NOT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'find')", [], |r| r.get(0))?;
        // One made before it had the beginnings of words is made again.
        let old = !new && self.db.query_row("SELECT sql NOT LIKE '%prefix=%' FROM sqlite_master WHERE name = 'find'", [], |r| r.get(0))?;
        if !new && !old {
            return Ok(());
        }
        let tx = self.db.unchecked_transaction()?;
        if old {
            tx.execute_batch("DROP TRIGGER IF EXISTS find_add; DROP TRIGGER IF EXISTS find_change; DROP TRIGGER IF EXISTS find_drop; DROP TRIGGER IF EXISTS find_inside; DROP TABLE find; DELETE FROM setting WHERE name = 'index packed';")?;
        }
        tx.execute_batch(&format!(
            "CREATE VIRTUAL TABLE find USING fts5(who, subject, body, files, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 2', prefix='2 3');
             CREATE TRIGGER find_add AFTER INSERT ON mail BEGIN DELETE FROM find WHERE rowid = new.id; INSERT INTO find(rowid, who, subject, body, files) {ROW} WHERE id = new.id; END;
             CREATE TRIGGER find_change AFTER UPDATE OF name, address, subject, body, attachments ON mail BEGIN DELETE FROM find WHERE rowid = new.id; INSERT INTO find(rowid, who, subject, body, files) {ROW} WHERE id = new.id; END;
             CREATE TRIGGER find_drop AFTER DELETE ON mail BEGIN DELETE FROM find WHERE rowid = old.id; END;
             CREATE TRIGGER find_inside AFTER INSERT ON inside WHEN new.words != '' BEGIN DELETE FROM find WHERE rowid = new.id; INSERT INTO find(rowid, who, subject, body, files) {ROW} WHERE id = new.id; END;
             INSERT INTO find(rowid, who, subject, body, files) {ROW};"
        ))?;
        tx.commit()
    }

    pub fn memory() -> Self {
        Connection::open_in_memory().and_then(Self::with).expect("SQLite opens in memory")
    }

    /// A store over a database that's open already.
    pub fn over(db: Connection) -> Result<Self> {
        Self::with(db)
    }

    fn with(db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL").ok();
        db.pragma_update(None, "synchronous", "NORMAL").ok();
        // The background run and the app can both have it open.
        db.busy_timeout(std::time::Duration::from_secs(5)).ok();
        db.set_prepared_statement_cache_capacity(96);
        // Pages read once are kept, up to 32 MB, so they aren't taken out of their encryption again.
        db.pragma_update(None, "cache_size", -32_000).ok();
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
        db.execute_batch("PRAGMA temp_store = MEMORY; CREATE TEMP TABLE shut (email TEXT PRIMARY KEY); CREATE TEMP TABLE hit (id INTEGER PRIMARY KEY)")?;
        db.execute_batch(&format!(
            "CREATE INDEX IF NOT EXISTS mail_who ON mail (address, received, account, bulk, seen, name);
             DROP INDEX IF EXISTS mail_address; DROP INDEX IF EXISTS mail_from;
             CREATE INDEX IF NOT EXISTS mail_received ON mail (received DESC, id DESC, account);
             DROP INDEX IF EXISTS mail_inbox;
             CREATE INDEX IF NOT EXISTS mail_now ON mail (received DESC, id DESC) WHERE inbox;
             CREATE INDEX IF NOT EXISTS mail_known ON mail (account, id, inbox, seen);
             CREATE INDEX IF NOT EXISTS mail_files ON mail (received DESC, id DESC) WHERE attachments != '';
             CREATE INDEX IF NOT EXISTS mail_plus ON mail (received DESC, id DESC) WHERE instr(extra, '+') > 0;
             CREATE INDEX IF NOT EXISTS mail_thread ON mail (thread);
             CREATE INDEX IF NOT EXISTS mail_message ON mail ({CALLED});
             CREATE INDEX IF NOT EXISTS mail_leave ON mail (id) WHERE inbox AND {LEAVES};
             CREATE INDEX IF NOT EXISTS mail_event ON mail (id) WHERE inbox AND {INVITES};"
        ))?;
        // Who each message is to, so everything with someone is found without reading every message.
        if !db.prepare("SELECT 1 FROM sqlite_master WHERE name = 'sent_with'")?.exists([])? {
            let tx = db.unchecked_transaction()?;
            let who = |row: &str| format!("INSERT OR IGNORE INTO sent_with SELECT lower(j.value), {row}.id FROM json_each(json_array(json_extract({row}.extra, '$.to'), json_extract({row}.extra, '$.cc'), json_array(json_extract({row}.extra, '$.reply_to')))) l, json_each(l.value) j WHERE j.value != ''");
            tx.execute_batch(&format!(
                "CREATE TABLE sent_with (who TEXT NOT NULL, id INTEGER NOT NULL, PRIMARY KEY (who, id)) WITHOUT ROWID;
                 CREATE INDEX sent_with_id ON sent_with (id);
                 CREATE TRIGGER with_add AFTER INSERT ON mail WHEN NOT new.bulk AND json_valid(new.extra) BEGIN DELETE FROM sent_with WHERE id = new.id; {}; END;
                 CREATE TRIGGER with_change AFTER UPDATE OF extra ON mail WHEN NOT new.bulk AND json_valid(new.extra) BEGIN DELETE FROM sent_with WHERE id = new.id; {}; END;
                 CREATE TRIGGER with_drop AFTER DELETE ON mail BEGIN DELETE FROM sent_with WHERE id = old.id; END;
                 INSERT OR IGNORE INTO sent_with SELECT lower(j.value), mail.id FROM mail, json_each(json_array(json_extract(extra, '$.to'), json_extract(extra, '$.cc'), json_array(json_extract(extra, '$.reply_to')))) l, json_each(l.value) j WHERE NOT mail.bulk AND json_valid(extra) AND j.value != '';", who("new"), who("new")
            ))?;
            tx.commit()?;
        }
        // Before 0.37.1 files were read without their pages, and pictures without what's in them.
        if !db.prepare("SELECT 1 FROM pragma_table_info('inside') WHERE name = 'read'")?.exists([])? {
            db.execute_batch("ALTER TABLE inside ADD COLUMN read INTEGER NOT NULL DEFAULT 0")?;
        }
        let s = Self { db, last: Default::default(), told: Default::default(), who: Default::default() };
        s.index()?;
        if s.setting("faces packed").is_none() {
            let all: Vec<(String, Vec<u8>)> = s.db.prepare("SELECT who, rgba FROM face WHERE rgba IS NOT NULL")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
            let tx = s.db.unchecked_transaction()?;
            for (who, b) in &all {
                tx.execute("UPDATE face SET rgba = ? WHERE who = ?", params![miniz_oxide::deflate::compress_to_vec(b, 6), who])?;
            }
            tx.commit()?;
            s.set_setting("faces packed", "yes")?;
        }
        if s.setting("index packed").is_none() {
            s.db.execute_batch("INSERT INTO find(find) VALUES('optimize')")?;
            s.set_setting("index packed", "yes")?;
        }
        // Mail read by an older Letters is fetched and read again, once.
        if s.setting("reader").as_deref() != Some(READER) {
            s.db.execute("UPDATE mail SET extra = ''", [])?;
            s.set_setting("reader", READER)?;
        }
        // Text that came with a page's codes left in it.
        if s.setting("codes undone").is_none() {
            let all: Vec<(i64, String)> = s.db.prepare("SELECT id, body FROM mail WHERE body LIKE '%&%;%'")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?;
            let tx = s.db.unchecked_transaction()?;
            for (id, was) in all {
                let body = crate::message::uncoded(&was);
                if body != was {
                    tx.execute("UPDATE mail SET body = ?, snippet = ? WHERE id = ?", params![body, snippet(&body), id])?;
                }
            }
            tx.commit()?;
            s.set_setting("codes undone", "1")?;
        }
        // Pages kept as they came, from before 0.29.4. Packed, they take about a fifth of the room.
        if s.setting("pages packed").is_none() {
            s.pack_pages()?;
            s.set_setting("pages packed", "1")?;
            s.db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE)").ok();
        }
        s.db.execute("DELETE FROM draft WHERE due IS NULL AND json_extract(what, '$.body') = '' AND json_extract(what, '$.to') = '' AND json_extract(what, '$.subject') = ''", [])?;
        Ok(s)
    }

    fn pack_pages(&self) -> Result<()> {
        let ids: Vec<i64> = self.db.prepare("SELECT id FROM html WHERE typeof(html) = 'text'")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
        let tx = self.db.unchecked_transaction()?;
        for id in ids {
            let page: String = tx.query_row("SELECT html FROM html WHERE id = ?", [id], |r| r.get(0))?;
            tx.prepare_cached("UPDATE html SET html = ? WHERE id = ?")?.execute(params![packed(&page), id])?;
        }
        tx.commit()
    }

    /// The inbox, newest first.
    pub fn inbox(&self) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail INDEXED BY mail_now WHERE inbox AND {SEEN} ORDER BY received DESC, id DESC");
        self.db.prepare_cached(&sql)?.query_map([], mail)?.collect()
    }

    /// What's in the junk folders, newest first.
    pub fn junk(&self) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE id IN (SELECT id FROM junk) AND NOT inbox AND {SEEN} ORDER BY received DESC, id DESC");
        self.db.prepare(&sql)?.query_map([], mail)?.collect()
    }

    pub fn set_junk(&self, id: i64, junk: bool) -> Result<()> {
        let sql = if junk { "INSERT OR IGNORE INTO junk VALUES (?)" } else { "DELETE FROM junk WHERE id = ?" };
        self.db.prepare_cached(sql)?.execute([id])?;
        Ok(())
    }

    /// The messages an account's junk folder was last known to hold.
    pub fn junk_of(&self, account: &str) -> Result<Vec<i64>> {
        self.db.prepare("SELECT id FROM junk WHERE id IN (SELECT id FROM mail WHERE account = ?)")?.query_map([account], |r| r.get(0))?.collect()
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
        // New mail in a conversation someone merged goes where the rest of it went.
        if let Some(whole) = self.db.prepare_cached("SELECT whole FROM joined WHERE thread = ?")?.query_row([e.thread], |r| r.get::<_, i64>(0)).optional()? {
            self.db.execute("INSERT OR REPLACE INTO parted VALUES (?, ?)", [e.id, e.thread])?;
            self.db.execute("UPDATE mail SET thread = ? WHERE id = ?", [whole, e.id])?;
        }
        self.db.execute("DELETE FROM gone WHERE id = ?", [e.id])?;
        if !m.html.is_empty() {
            self.db.prepare_cached("INSERT OR REPLACE INTO html VALUES (?, ?)")?.execute(params![e.id, packed(&m.html)])?;
        }
        Ok(())
    }

    /// A message's text, and the names of what is attached to it.
    pub fn body(&self, id: i64) -> Result<Option<(String, Vec<String>)>> {
        self.db
            .prepare_cached("SELECT body, attachments FROM mail WHERE id = ?")?
            .query_row([id], |r| {
                let names: String = r.get(1)?;
                Ok((r.get(0)?, names.lines().map(Into::into).collect()))
            })
            .optional()
    }

    /// The names of what's attached to a message, and its invitation, without reading the rest.
    pub fn held_in(&self, id: i64) -> (Vec<String>, Option<crate::event::Event>) {
        let got: Result<(String, String)> = self.db.prepare_cached(&format!("SELECT attachments, CASE WHEN {INVITES} THEN extra ELSE '' END FROM mail WHERE id = ?")).and_then(|mut q| q.query_row([id], |r| Ok((r.get(0)?, r.get(1)?))));
        let (names, extra) = got.unwrap_or_default();
        (names.lines().map(Into::into).collect(), if extra.is_empty() { None } else { serde_json::from_str::<Extra>(&extra).ok().and_then(|e| e.event) })
    }

    /// What's been read in mail about money and home, by message. Another version's reading is let go.
    pub fn purse_read(&self, version: &str) -> Result<Vec<(i64, String)>> {
        if self.setting("purse read").as_deref() != Some(version) {
            self.db.execute_batch("DELETE FROM purse")?;
            self.set_setting("purse read", version)?;
        }
        self.db.prepare("SELECT id, said FROM purse")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Lets go of what was read in a sender's mail, which was sorted another way then.
    pub fn read_again(&self, address: &str) {
        self.db.execute("DELETE FROM purse WHERE id IN (SELECT id FROM mail WHERE address = ?)", [address]).ok();
    }

    pub fn keep_purse(&self, all: &[(i64, String)]) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for (id, said) in all {
            tx.prepare_cached("INSERT OR REPLACE INTO purse VALUES (?, ?)")?.execute(params![id, said])?;
        }
        tx.commit()
    }

    /// How many bytes of the file are in use.
    pub fn size(&self) -> i64 {
        self.db.query_row("SELECT (SELECT page_count FROM pragma_page_count) - (SELECT freelist_count FROM pragma_freelist_count)", [], |r| r.get::<_, i64>(0)).unwrap_or(0)
            * self.db.query_row("SELECT page_size FROM pragma_page_size", [], |r| r.get::<_, i64>(0)).unwrap_or(4096)
    }

    pub fn how_many(&self) -> Result<usize> {
        self.db.query_row("SELECT count(*) FROM mail", [], |r| r.get::<_, i64>(0)).map(|n| n as usize)
    }

    /// Lets go of how the oldest archived messages were laid out. What they say stays, and they're marked
    /// so the rest is fetched again when one is opened.
    pub fn drop_pages(&mut self, most: usize) -> Result<usize> {
        let ids: Vec<i64> = self.db.prepare("SELECT mail.id FROM html JOIN mail ON mail.id = html.id WHERE NOT inbox ORDER BY received LIMIT ?")?.query_map([most as i64], |r| r.get(0))?.collect::<Result<_>>()?;
        self.together(|s| {
            for id in &ids {
                s.db.prepare_cached("DELETE FROM html WHERE id = ?")?.execute([id])?;
                s.db.prepare_cached("INSERT OR IGNORE INTO lean VALUES (?)")?.execute([id])?;
            }
            Ok(())
        })?;
        Ok(ids.len())
    }

    pub fn is_lean(&self, id: i64) -> bool {
        self.db.prepare_cached("SELECT 1 FROM lean WHERE id = ?").and_then(|mut q| q.exists([id])).unwrap_or(false)
    }

    /// Every message kept here from an address, wherever it is but the trash.
    pub fn ids_from(&self, address: &str) -> Result<Vec<i64>> {
        self.db.prepare("SELECT id FROM mail WHERE address = ? AND id NOT IN (SELECT id FROM gone)")?.query_map([address], |r| r.get(0))?.collect()
    }

    /// Whether a message has files with it.
    pub fn has_files(&self, id: i64) -> bool {
        self.db.query_row("SELECT attachments != '' FROM mail WHERE id = ?", [id], |r| r.get(0)).unwrap_or(false)
    }

    /// The messages with files whose words haven't been read, newest first. Junk isn't opened.
    pub fn unread_inside(&self, since: i64) -> Result<Vec<(i64, String)>> {
        self.db.prepare("SELECT id, attachments FROM mail WHERE attachments != '' AND received > ? AND id NOT IN (SELECT id FROM inside WHERE read >= 1) \
            AND id NOT IN (SELECT id FROM gone) AND id NOT IN (SELECT id FROM junk) AND id NOT IN (SELECT id FROM verdict) ORDER BY received DESC")?
            .query_map([since], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn set_inside(&self, id: i64, words: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO inside (id, words, read) VALUES (?, ?, 1)", params![id, words])?;
        Ok(())
    }

    pub fn inside(&self, id: i64) -> Option<String> {
        self.db.query_row("SELECT words FROM inside WHERE id = ?", [id], |r| r.get(0)).ok()
    }

    #[cfg(test)]
    pub fn set_files(&self, id: i64, names: &str) {
        self.db.execute("UPDATE mail SET attachments = ? WHERE id = ?", params![names, id]).expect("it is there");
    }

    #[cfg(test)]
    pub fn plan_of_leavable(&self) -> String {
        self.db.query_row(&format!("EXPLAIN QUERY PLAN SELECT id FROM mail WHERE inbox AND {LEAVES}"), [], |r| r.get(3)).unwrap()
    }

    #[cfg(test)]
    pub fn plan_of_by_message(&self) -> String {
        self.db.query_row(&format!("EXPLAIN QUERY PLAN SELECT id FROM mail WHERE {CALLED} = 'x' LIMIT 1"), [], |r| r.get(3)).unwrap()
    }

    #[cfg(test)]
    pub fn put_all_back(&self) {
        self.db.execute_batch("DELETE FROM gone; DELETE FROM junk; UPDATE mail SET inbox = 1").expect("it's a copy");
    }

    #[cfg(any(test, debug_assertions))]
    pub fn set_thread(&self, id: i64, thread: i64) {
        self.db.execute("UPDATE mail SET thread = ? WHERE id = ?", [thread, id]).expect("it is there");
    }

    /// Forgets which files gave no words, so they're read again.
    pub fn drop_blank_inside(&self) -> Result<()> {
        self.db.execute("DELETE FROM inside WHERE words = ''", [])?;
        Ok(())
    }

    pub fn drop_inside(&self) -> Result<()> {
        self.db.execute("DELETE FROM inside", [])?;
        Ok(())
    }

    /// The newest messages that are what `query` asks for: its words in the sender, subject, text or
    /// files, and whatever else it says about who, when and what. In the inbox, or all that's kept here.
    pub fn search(&self, query: &str, everywhere: bool) -> Result<Vec<i64>> {
        self.search_at(query, everywhere, 5000, crate::app::now())
    }

    pub fn search_at(&self, query: &str, everywhere: bool, most: usize, now: i64) -> Result<Vec<i64>> {
        let look = crate::look::read(query, now);
        let mut found = self.look(&look, everywhere, most, true)?;
        if found.is_empty() && look.words.iter().any(|w| w.chars().count() < 3) {
            found = self.look(&look, everywhere, most, false)?;
        }
        if found.is_empty() && let Some(l) = look.loosened() {
            found = self.look(&l, everywhere, most, false)?;
        }
        if found.is_empty() && look.is_guess() {
            found = self.look(&crate::look::plainly(query), everywhere, most, false)?;
        }
        Ok(found)
    }

    fn look(&self, l: &crate::look::Look, everywhere: bool, most: usize, short: bool) -> Result<Vec<i64>> {
        let like = |w: &str| format!("%{}%", w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut sql = format!("WHERE {SEEN} AND {}", if everywhere { "id NOT IN (SELECT id FROM gone)" } else { "inbox" });
        let mut newest_first = "";
        let mut with: Vec<rusqlite::types::Value> = Vec::new();
        // The index has words by how they begin. Writing that has no spaces is looked through as it is.
        let whole = |w: &&String| w.chars().any(|c| ('\u{2E80}'..'\u{D7FF}').contains(&c) || ('\u{F900}'..'\u{FAFF}').contains(&c));
        // One letter alone would find nearly everything, so it's the newest mail with a name or subject that begins so.
        let one = match l.words.as_slice() {
            [w] if short && everywhere && w.len() == 1 && w.chars().all(|c| c.is_ascii_alphanumeric()) => {
                newest_first = "INDEXED BY mail_received ";
                sql += " AND (' ' || name || ' ' || subject) LIKE ?";
                with.push(format!("% {w}%").into());
                true
            }
            _ => false,
        };
        let terms: Vec<String> = l.words.iter().filter(|w| !one && !whole(w) && w.chars().any(char::is_alphanumeric)).map(|w| {
            // A letter or two begins a word in nearly every message, so those are looked for where they'd be told apart.
            let few = if short && w.chars().count() < 3 { "{who subject} : " } else { "" };
            format!("{few}\"{}\"*", w.replace('"', " "))
        }).collect();
        if !terms.is_empty() {
            sql += " AND id IN (SELECT id FROM hit)";
            let asked = terms.join(" AND ");
            // What the index finds is put where it can be counted, so it's only asked once.
            let changes = || self.db.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0));
            let mut last = self.last.borrow_mut();
            // The same words again, with nothing changed since, are still there.
            if last.0 != asked || last.1 != changes()? {
                self.db.execute("DELETE FROM hit", [])?;
                let n = self.db.prepare_cached("INSERT INTO hit SELECT rowid FROM find WHERE find MATCH ?")?.execute([&asked])?;
                *last = (asked, changes()?, n);
            }
            let n = last.2;
            // Words in very many messages are looked for from the newest message back, and not all put in order first.
            if everywhere && n > 20_000 {
                newest_first = "INDEXED BY mail_received ";
            }
        }
        for w in l.words.iter().filter(whole) {
            sql += " AND (name || ' ' || subject || ' ' || body || ' ' || attachments) LIKE ? ESCAPE '\\'";
            with.push(like(w).into());
        }
        for (column, who) in [("name || ' ' || address", &l.from), ("sent_to", &l.to)] {
            for w in who.iter().flat_map(|w| w.is.split_whitespace()) {
                sql += &format!(" AND ({column}) LIKE ? ESCAPE '\\'");
                with.push(like(w).into());
            }
        }
        if let Some(w) = &l.when {
            sql += " AND received >= ? AND received < ?";
            with.extend([w.is.0.into(), w.is.1.into()]);
        }
        if let Some(f) = &l.file {
            sql += " AND attachments != ''";
            if !f.is.endings().is_empty() {
                sql += &format!(" AND ({})", vec!["attachments || char(10) LIKE ?"; f.is.endings().len()].join(" OR "));
                with.extend(f.is.endings().iter().map(|e| format!("%.{e}\n%").into()));
            }
        }
        if l.unread.is_some() {
            sql += " AND NOT seen";
        }
        if l.money.is_some() {
            sql += " AND (body LIKE '%$%' OR subject LIKE '%$%')";
        }
        sql += " ORDER BY received DESC, id DESC LIMIT ?";
        with.push((if l.money.is_some() { 5000 } else { most } as i64).into());
        let sql = format!("SELECT id FROM mail {newest_first}{sql}");
        let mut found: Vec<i64> = self.db.prepare_cached(&sql)?.query_map(rusqlite::params_from_iter(with), |r| r.get(0))?.collect::<Result<_>>()?;
        if let Some(m) = &l.money {
            let mut read = self.db.prepare_cached("SELECT subject || ' ' || body FROM mail WHERE id = ?")?;
            found.retain(|id| read.query_row([id], |r| r.get::<_, String>(0)).is_ok_and(|s| crate::look::amounts(&s).any(|c| c >= m.is.0 && c <= m.is.1)));
            found.truncate(most);
        }
        Ok(found)
    }

    /// The messages with a word that begins like this, narrowed the way the request is, and which of them
    /// have it in the subject or the sender.
    pub fn having(&self, word: &str, l: &crate::look::Look) -> Result<(Vec<i64>, std::collections::HashSet<i64>)> {
        let l = crate::look::Look { words: vec![word.into()], ..l.clone() };
        let term = format!("{{who subject}} : \"{}\"*", word.replace('"', " "));
        let top = self.db.prepare_cached("SELECT rowid FROM find WHERE find MATCH ?")?.query_map([term], |r| r.get(0))?.collect::<Result<_>>()?;
        Ok((self.look(&l, true, 3000, false)?, top))
    }

    /// Leaves these accounts out of whatever's shown, until it's told again.
    pub fn shut(&self, accounts: &[&String]) -> Result<()> {
        self.db.execute("DELETE FROM shut", [])?;
        for a in accounts {
            self.db.execute("INSERT OR IGNORE INTO shut VALUES (?)", [a])?;
        }
        Ok(())
    }

    /// The inbox of every account, hidden ones too, for rules.
    pub fn whole_inbox(&self) -> Result<Vec<Mail>> {
        self.db.prepare_cached(&format!("SELECT {COLUMNS} FROM mail WHERE inbox ORDER BY received DESC, id DESC"))?.query_map([], mail)?.collect()
    }

    /// Counts the trackers in some messages that haven't been looked through. False once there are no more.
    pub fn count_trackers(&self, most: usize) -> Result<bool> {
        let ids: Vec<i64> = self.db.prepare_cached("SELECT id FROM html WHERE id NOT IN (SELECT id FROM beacon) LIMIT ?")?.query_map([most as i64], |r| r.get(0))?.collect::<Result<_>>()?;
        let tx = self.db.unchecked_transaction()?;
        for id in &ids {
            let n = self.html(*id).map_or(0, |h| crate::web::beacons(&h));
            tx.execute("INSERT OR REPLACE INTO beacon VALUES (?, ?)", params![id, n as i64])?;
        }
        tx.commit()?;
        Ok(ids.len() == most)
    }

    /// Every address that has written, with how many messages.
    pub fn senders(&self) -> Result<Vec<(String, usize)>> {
        self.db.prepare_cached(&format!("SELECT address, count(*) FROM mail WHERE {LEFT} GROUP BY address"))?.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?.collect()
    }

    /// Who sends trackers, the most first: their address and name, how many, and in how many messages.
    pub fn trackers(&self) -> Result<Vec<(String, String, usize, usize)>> {
        let sql = format!("SELECT address, name, n FROM beacon JOIN mail ON mail.id = beacon.id WHERE n > 0 AND {SEEN} ORDER BY received DESC");
        Ok(crate::guard::per_sender(self.db.prepare_cached(&sql)?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as usize)))?.collect::<Result<_>>()?))
    }

    /// Mail that came to an address with something added after its name.
    pub fn sent_to_named(&self, name: &str) -> Result<Vec<(Mail, crate::message::Extra)>> {
        let sql = format!("SELECT {COLUMNS}, extra FROM mail WHERE {SEEN} AND instr(extra, '+') > 0 AND instr(lower(extra), ?) > 0 ORDER BY received DESC LIMIT 2000");
        let all: Vec<(Mail, String)> = self.db.prepare_cached(&sql)?.query_map([format!("{}+", name.to_lowercase())], |r| Ok((mail(r)?, r.get(12)?)))?.collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(m, e)| Some((m, serde_json::from_str(&e).ok()?))).collect())
    }

    /// Earlier mail from someone, or from where they work, that may say where to pay. Newest first.
    /// Messages from an address between two moments, oldest first.
    pub fn ids_since(&self, address: &str, from: i64, to: i64) -> Vec<(i64, i64)> {
        self.db.prepare_cached("SELECT id, received FROM mail WHERE address = ? AND received >= ? AND received < ? ORDER BY received LIMIT 200").and_then(|mut q| q.query_map(params![address, from, to], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default()
    }

    pub fn paid_into(&self, address: &str, place: &str, before: i64) -> Result<Vec<(i64, String)>> {
        let at = if place.is_empty() { address.to_string() } else { format!("%@{place}") };
        self.db.prepare_cached("SELECT received, body FROM mail WHERE (address = ?1 OR address LIKE ?2) AND received < ?3 AND id NOT IN (SELECT id FROM junk) \
            AND (body LIKE '%account%' OR body LIKE '%iban%' OR body LIKE '%routing%' OR body LIKE '%sort code%') ORDER BY received DESC LIMIT 40")?
            .query_map(params![address, at, before], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// How long some messages are, and whether each came from a list or a machine.
    pub fn lengths(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, (i64, bool)>> {
        self.db.prepare_cached("SELECT id, length(body), bulk FROM mail WHERE id IN (SELECT value FROM json_each(?))")?.query_map([json(&ids)], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect()
    }

    /// Mail that isn't from a list and has a link in it, newest first.
    pub fn with_links(&self) -> Result<Vec<(Mail, String)>> {
        let sql = format!("SELECT {COLUMNS}, body FROM mail WHERE NOT bulk AND {LEFT} AND {OTHERS} AND id IN (SELECT rowid FROM find WHERE find MATCH 'body : (http OR https)') AND NOT ({INVITES}) ORDER BY received DESC LIMIT 4000");
        self.db.prepare_cached(&sql)?.query_map([], |r| Ok((mail(r)?, r.get(12)?)))?.collect()
    }

    /// The way it was before 0.37, to measure against.
    #[cfg(test)]
    pub fn search_by_reading(&self, query: &str) -> Result<usize> {
        let mut sql = String::from("SELECT id FROM mail WHERE id NOT IN (SELECT id FROM gone)");
        let words: Vec<String> = query.split_whitespace().map(|w| format!("%{w}%")).collect();
        for n in 1..=words.len() {
            sql += &format!(" AND ((name || ' ' || address || ' ' || subject || ' ' || body) LIKE ?{n} OR (attachments != '' AND attachments LIKE ?{n}))");
        }
        sql += " ORDER BY received DESC, id DESC LIMIT 5000";
        self.db.prepare(&sql)?.query_map(rusqlite::params_from_iter(words), |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>>>().map(|v| v.len())
    }

    /// The conversations of some messages.
    pub fn threads_of(&self, ids: &[i64]) -> Result<Vec<i64>> {
        self.db.prepare_cached("SELECT DISTINCT thread FROM mail WHERE id IN (SELECT value FROM json_each(?))")?.query_map([json(&ids)], |r| r.get(0))?.collect()
    }

    pub fn heads(&self, id: i64) -> Option<String> {
        self.db.query_row("SELECT raw FROM head WHERE id = ?", [id], |r| r.get(0)).optional().ok()?
    }

    pub fn set_heads(&self, id: i64, raw: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO head VALUES (?, ?)", params![id, raw])?;
        Ok(())
    }

    /// Whether a message was answered from here, by its Message-ID.
    pub fn is_answered(&self, message: &str) -> bool {
        !message.is_empty() && self.db.query_row("SELECT 1 FROM answered WHERE message = ?", [message], |_| Ok(())).optional().ok().flatten().is_some()
    }

    pub fn set_answered(&self, message: &str) -> Result<()> {
        if !message.is_empty() {
            self.db.execute("INSERT OR IGNORE INTO answered VALUES (?)", [message])?;
        }
        Ok(())
    }

    /// Things someone said they'd do and wants to be reminded of, soonest first.
    pub fn promises(&self) -> Result<Vec<crate::promise::Promise>> {
        let mut q = self.db.prepare("SELECT n, what, due FROM promise ORDER BY due")?;
        let all: Vec<(i64, String, i64)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(n, what, due)| Some(crate::promise::Promise { n, due, ..serde_json::from_str(&what).ok()? })).collect())
    }

    pub fn set_promise(&self, p: &crate::promise::Promise) -> Result<()> {
        self.db.execute("INSERT INTO promise (what, due) VALUES (?, ?)", params![json(p), p.due])?;
        Ok(())
    }

    pub fn drop_promise(&self, n: i64) -> Result<()> {
        self.db.execute("DELETE FROM promise WHERE n = ?", [n])?;
        Ok(())
    }

    /// The message with a Message-ID.
    pub fn by_message(&self, message: &str) -> Option<i64> {
        if message.is_empty() {
            return None;
        }
        self.db.prepare_cached(&format!("SELECT id FROM mail WHERE {CALLED} = ? LIMIT 1")).ok()?.query_row([message], |r| r.get(0)).optional().ok()?
    }

    pub fn settings_like(&self, start: &str) -> Vec<(String, String)> {
        let all = self.db.prepare("SELECT name, value FROM setting WHERE substr(name, 1, length(?1)) = ?1 ORDER BY name").and_then(|mut q| {
            q.query_map([start], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>>>()
        });
        all.unwrap_or_default()
    }

    pub fn receipts(&self) -> Result<Vec<crate::receipts::Receipt>> {
        let mut q = self.db.prepare("SELECT id, at, vendor, amount, subject, account, files, state FROM receipt WHERE account NOT IN (SELECT email FROM shut) ORDER BY at DESC")?;
        q.query_map([], |r| {
            let files: String = r.get(6)?;
            Ok(crate::receipts::Receipt { id: r.get(0)?, at: r.get(1)?, vendor: r.get(2)?, amount: r.get(3)?, subject: r.get(4)?, account: r.get(5)?, files: files.lines().map(Into::into).collect(), state: r.get(7)? })
        })?.collect()
    }

    pub fn set_receipt(&self, r: &crate::receipts::Receipt) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO receipt VALUES (?, ?, ?, ?, ?, ?, ?, ?)", params![r.id, r.at, r.vendor, r.amount, r.subject, r.account, r.files.join("\n"), r.state])?;
        Ok(())
    }

    /// Has another go at the ones that didn't work.
    pub fn retry_receipts(&self) -> Result<()> {
        self.db.execute("UPDATE receipt SET state = 0 WHERE state = 2", [])?;
        Ok(())
    }

    /// The names of the files some messages came with. One without any isn't there.
    pub fn files_of(&self, ids: &[i64]) -> Result<Vec<(i64, Vec<String>)>> {
        self.db.prepare_cached("SELECT id, attachments FROM mail WHERE id IN (SELECT value FROM json_each(?)) AND attachments != ''")?
            .query_map([json(&ids)], |r| Ok((r.get(0)?, r.get::<_, String>(1)?.lines().map(Into::into).collect())))?.collect()
    }

    /// Mail with files, newest first, with their names.
    pub fn with_files(&self) -> Result<Vec<(Mail, Vec<String>)>> {
        let sql = format!("SELECT {COLUMNS}, attachments FROM mail WHERE attachments != '' AND {SEEN} AND id NOT IN (SELECT id FROM gone) ORDER BY received DESC");
        self.db.prepare(&sql)?.query_map([], |r| {
            let names: String = r.get(12)?;
            Ok((mail(r)?, names.lines().map(Into::into).collect()))
        })?.collect()
    }

    pub fn miss(&self, m: &crate::misses::Miss) -> Result<()> {
        self.db.execute("INSERT INTO miss (what) VALUES (?)", [json(m)])?;
        self.db.execute("DELETE FROM miss WHERE n <= (SELECT max(n) FROM miss) - 500", [])?;
        Ok(())
    }

    /// Where it guessed wrong, newest first.
    pub fn misses(&self) -> Result<Vec<serde_json::Value>> {
        Ok(column(&self.db, "SELECT what FROM miss ORDER BY n DESC")?.iter().filter_map(|m| serde_json::from_str(m).ok()).collect())
    }

    pub fn add_use(&self, u: &crate::ai::Use) -> Result<i64> {
        self.db.execute("INSERT INTO ai (at, what) VALUES (?, ?)", params![u.at, json(u)])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn set_use(&self, u: &crate::ai::Use) -> Result<()> {
        self.db.execute("UPDATE ai SET what = ? WHERE n = ?", params![json(u), u.n])?;
        Ok(())
    }

    pub fn one_use(&self, n: i64) -> Option<crate::ai::Use> {
        let what: String = self.db.query_row("SELECT what FROM ai WHERE n = ?", [n], |r| r.get(0)).ok()?;
        Some(crate::ai::Use { n, ..serde_json::from_str(&what).ok()? })
    }

    /// What AI did, newest first, without the texts, which can be long.
    pub fn uses(&self) -> Result<Vec<crate::ai::Use>> {
        let all: Vec<(i64, String)> = (self.db.prepare("SELECT n, json_remove(what, '$.sent', '$.got') FROM ai ORDER BY n DESC")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(n, w)| Some(crate::ai::Use { n, ..serde_json::from_str(&w).ok()? })).collect())
    }

    /// Drops the oldest, and the texts of what's a month old.
    pub fn trim_uses(&self, now: i64) -> Result<()> {
        self.db.execute("DELETE FROM ai WHERE n <= (SELECT max(n) FROM ai) - ?", [crate::ai::MOST])?;
        self.db.execute("UPDATE ai SET what = json_set(what, '$.sent', '', '$.got', '') WHERE at < ? AND json_extract(what, '$.sent') != ''", [now - crate::ai::TEXTS * 86_400])?;
        Ok(())
    }

    pub fn drop_uses(&self, but: &[i64]) -> Result<()> {
        self.db.execute("DELETE FROM ai WHERE n NOT IN (SELECT value FROM json_each(?))", [json(&but)])?;
        Ok(())
    }

    /// What can't be fetched again, as text. Accounts are in it, without their passwords.
    pub fn export(&self) -> Result<String> {
        let mut out = serde_json::Map::new();
        for t in KEPT {
            let mut q = self.db.prepare(&format!("SELECT * FROM {t}"))?;
            let names: Vec<String> = q.column_names().into_iter().map(Into::into).collect();
            let rows = q.query_map([], |r| {
                names.iter().enumerate().map(|(i, _)| Ok(match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Integer(n) => n.into(),
                    rusqlite::types::ValueRef::Text(s) => String::from_utf8_lossy(s).into_owned().into(),
                    _ => serde_json::Value::Null,
                })).collect::<Result<Vec<serde_json::Value>>>()
            })?.collect::<Result<Vec<_>>>()?;
            out.insert(t.into(), serde_json::json!({"columns": names, "rows": rows}));
        }
        Ok(serde_json::Value::Object(out).to_string())
    }

    /// Puts back what `export` wrote. An account that's here already stays as it is.
    pub fn import(&mut self, text: &str) -> std::result::Result<(), String> {
        let all: serde_json::Value = serde_json::from_str(text).map_err(|_| "That isn’t a backup Letters can read.")?;
        if !all["setting"]["rows"].is_array() {
            return Err("That isn’t a backup Letters can read.".into());
        }
        self.together(|s| {
            for t in KEPT {
                let (Some(names), Some(rows)) = (all[t]["columns"].as_array(), all[t]["rows"].as_array()) else { continue };
                // Names come from the file, so only ones the table has are used.
                let real: Vec<String> = s.db.prepare(&format!("SELECT * FROM {t}"))?.column_names().into_iter().map(Into::into).collect();
                let names: Vec<&str> = names.iter().filter_map(|n| n.as_str()).collect();
                if names.is_empty() || names.iter().any(|n| real.iter().all(|r| r != n)) {
                    continue;
                }
                if t != "accounts" {
                    s.db.execute(&format!("DELETE FROM {t}"), [])?;
                }
                let sql = format!("INSERT OR IGNORE INTO {t} ({}) VALUES ({})", names.join(", "), vec!["?"; names.len()].join(", "));
                let mut q = s.db.prepare(&sql)?;
                for row in rows.iter().filter_map(|r| r.as_array()).filter(|r| r.len() == names.len()) {
                    let values = row.iter().map(|v| match v {
                        serde_json::Value::Number(n) => rusqlite::types::Value::Integer(n.as_i64().unwrap_or_default()),
                        serde_json::Value::String(s) => rusqlite::types::Value::Text(s.clone()),
                        _ => rusqlite::types::Value::Null,
                    });
                    q.execute(rusqlite::params_from_iter(values))?;
                }
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
    }

    pub fn invited(&self) -> Result<Vec<i64>> {
        let mut q = self.db.prepare_cached(&format!("SELECT id FROM mail WHERE inbox AND {INVITES}"))?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    /// The pictures kept, by address or domain, and when each was looked for. None was found for some.
    pub fn faces(&self) -> Result<Vec<(String, i64, Option<Vec<u8>>)>> {
        self.db.prepare("SELECT who, at, rgba FROM face")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<Vec<u8>>>(2)?.map(|b| miniz_oxide::inflate::decompress_to_vec_with_limit(&b, 4 << 20).unwrap_or(b)))))?.collect()
    }

    pub fn set_face(&self, who: &str, rgba: Option<&[u8]>) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO face VALUES (?, ?, ?)", params![who, crate::app::now(), rgba.map(|b| miniz_oxide::deflate::compress_to_vec(b, 6))])?;
        Ok(())
    }

    /// Drops the photos that came from Contacts.
    pub fn drop_photos(&self) -> Result<()> {
        self.db.execute("DELETE FROM face WHERE who LIKE '%@%'", [])?;
        Ok(())
    }

    /// Messages set to go at a time, soonest first.
    pub fn scheduled(&self) -> Result<Vec<(Draft, i64)>> {
        let all: Vec<(i64, i64)> = (self.db.prepare("SELECT id, due FROM draft WHERE due > 0 AND json_extract(what, '$.later') > 0 ORDER BY due")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(id, due)| Some((self.draft(id)?, due))).collect())
    }

    pub fn leavable(&self) -> Result<std::collections::HashSet<i64>> {
        let mut q = self.db.prepare_cached(&format!("SELECT id FROM mail WHERE inbox AND {LEAVES}"))?;
        q.query_map([], |r| r.get(0))?.collect()
    }

    pub fn extra(&self, id: i64) -> Extra {
        let kept: Result<String> = self.db.prepare_cached("SELECT extra FROM mail WHERE id = ?").and_then(|mut q| q.query_row([id], |r| r.get(0)));
        kept.ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// The messages kept whole. Ones from before 0.3 are fetched once more while in the inbox.
    pub fn whole(&self, account: &str) -> Result<std::collections::HashSet<i64>> {
        (self.db.prepare("SELECT id FROM mail WHERE account = ? AND extra != ''")?)
            .query_map([account], |r| r.get(0))?
            .collect()
    }

    /// Notes that a message is in the trash or junk, or no longer is.
    pub fn set_gone(&self, id: i64, gone: bool) -> Result<()> {
        let sql = if gone { "INSERT OR IGNORE INTO gone VALUES (?)" } else { "DELETE FROM gone WHERE id = ?" };
        self.db.prepare_cached(sql)?.execute([id])?;
        Ok(())
    }

    pub fn html(&self, id: i64) -> Option<String> {
        let read = |r: &rusqlite::Row| {
            Ok(match r.get_ref(0)? {
                rusqlite::types::ValueRef::Blob(b) => miniz_oxide::inflate::decompress_to_vec(b).ok().and_then(|b| String::from_utf8(b).ok()),
                text => text.as_str().ok().map(Into::into),
            })
        };
        self.db.prepare_cached("SELECT html FROM html WHERE id = ?").ok()?.query_row([id], read).optional().ok()??
    }

    /// When someone's own messages came, the newest first.
    pub fn wrote_at(&self, address: &str) -> Result<Vec<i64>> {
        self.db.prepare_cached("SELECT received FROM mail WHERE address = ? AND NOT bulk ORDER BY received DESC LIMIT 200")?.query_map([address], |r| r.get(0))?.collect()
    }

    /// People's mail that mentions a birthday or an anniversary, the newest first.
    pub fn about_days(&self) -> Result<Vec<(Mail, String)>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE NOT bulk AND {LEFT} AND id IN (SELECT rowid FROM find WHERE find MATCH 'body : (birthday* OR anniversary*)') ORDER BY received DESC LIMIT 300");
        let all: Vec<Mail> = self.db.prepare(&sql)?.query_map([], mail)?.collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|m| Some((self.body(m.id).ok()??.0, m))).map(|(b, m)| (m, b)).collect())
    }

    /// People written to, or let in, who've written themselves: address, name, how often, and when first and last.
    pub fn writers(&self) -> Result<Vec<(String, String, i64, i64, i64)>> {
        let sql = format!("SELECT address, max(name), count(*), min(received), max(received) FROM mail WHERE NOT bulk AND {LEFT} AND (address IN (SELECT address FROM trusted) OR address IN (SELECT who FROM gate WHERE allowed)) GROUP BY address");
        self.db.prepare(&sql)?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect()
    }

    /// When something was last sent to someone.
    pub fn last_to(&self, address: &str) -> Option<i64> {
        self.db.prepare_cached("SELECT max(received) FROM mail WHERE id IN (SELECT id FROM sent_with WHERE who = ?) AND address IN (SELECT email FROM accounts)").ok()?.query_row([address], |r| r.get(0)).ok()?
    }

    /// The conversations with the newest mail from some people, or from anyone at a domain.
    pub fn from_any(&self, who: &[String], most: usize) -> Result<Vec<i64>> {
        let sql = format!("SELECT thread FROM mail WHERE {LEFT} AND EXISTS (SELECT 1 FROM json_each(?1) w WHERE lower(mail.address) = w.value OR (substr(w.value, 1, 1) = '@' AND lower(mail.address) LIKE '%' || w.value)) GROUP BY thread ORDER BY max(received) DESC LIMIT ?2");
        self.db.prepare_cached(&sql)?.query_map(params![json(&who), most as i64], |r| r.get(0))?.collect()
    }

    /// Whole conversations, without what's in the trash or junk.
    pub fn threads(&self, threads: &[i64]) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE thread IN (SELECT value FROM json_each(?)) AND {LEFT} ORDER BY received DESC, id DESC");
        self.db.prepare_cached(&sql)?.query_map([json(&threads)], mail)?.collect()
    }

    /// The conversations with the newest mail from some addresses.
    pub fn sent_by(&self, mine: &[String], most: usize) -> Result<Vec<i64>> {
        let sql = format!("SELECT DISTINCT thread FROM mail WHERE address IN (SELECT value FROM json_each(?)) AND {LEFT} ORDER BY received DESC LIMIT ?");
        self.db.prepare_cached(&sql)?.query_map(params![json(&mine), most as i64], |r| r.get(0))?.collect()
    }

    /// The conversations with the newest mail out of the inbox.
    pub fn put_away(&self, most: usize) -> Result<Vec<i64>> {
        let sql = format!("SELECT DISTINCT thread FROM mail WHERE NOT inbox AND {LEFT} ORDER BY received DESC LIMIT ?");
        self.db.prepare_cached(&sql)?.query_map([most as i64], |r| r.get(0))?.collect()
    }

    /// Messages kept here more than once: with one name, or word for word within ten minutes. The one
    /// to keep comes first in each: in the inbox if any is, and the earliest.
    pub fn copies(&self) -> Result<Vec<Vec<Mail>>> {
        let mut sets: Vec<Vec<i64>> = Vec::new();
        let mut words: Vec<Vec<i64>> = Vec::new();
        for (by_words, sql) in [
            format!("SELECT group_concat(id) FROM mail WHERE {LEFT} AND {OTHERS} AND {CALLED} != '' GROUP BY {CALLED} HAVING count(*) > 1"),
            format!("SELECT group_concat(id) FROM mail WHERE {LEFT} AND {OTHERS} AND length(body) >= 40 GROUP BY address, subject, body HAVING count(*) > 1"),
        ].iter().enumerate() {
            for ids in self.db.prepare(sql)?.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>>>()? {
                let ids: Vec<i64> = ids.split(',').filter_map(|i| i.parse().ok()).collect();
                if by_words == 1 {
                    // An alert that says the same every day isn't a copy. Two at once are.
                    let all = self.some(&ids)?;
                    let near = all.chunk_by(|a, b| a.received - b.received <= 600).filter(|c| c.len() > 1);
                    words.extend(near.map(|c| c.iter().map(|m| m.id).collect::<Vec<_>>()));
                    continue;
                }
                sets.push(ids);
            }
        }
        for ids in words {
            match sets.iter_mut().find(|s| ids.iter().any(|i| s.contains(i))) {
                Some(s) => {
                    let more: Vec<i64> = ids.into_iter().filter(|i| !s.contains(i)).collect();
                    s.extend(more);
                }
                None => sets.push(ids),
            }
        }
        let inbox: std::collections::HashSet<i64> = self.db.prepare("SELECT id FROM mail WHERE inbox")?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
        let mut out = Vec::new();
        for ids in sets {
            let mut all = self.some(&ids)?;
            all.sort_by_key(|m| (!inbox.contains(&m.id), m.received, m.id));
            out.push(all);
        }
        out.sort_by_key(|all| std::cmp::Reverse(all[0].received));
        Ok(out)
    }

    /// Whether a message came as a page.
    pub fn has_html(&self, id: i64) -> bool {
        self.db.prepare_cached("SELECT 1 FROM html WHERE id = ?").and_then(|mut q| q.exists([id])).unwrap_or(false)
    }

    /// Notes who moved what. Returns its number.
    pub fn log(&self, at: i64, who: &str, change: Change, ids: &[i64]) -> Result<i64> {
        self.db.execute("INSERT INTO log (at, who, change, ids) VALUES (?, ?, ?, ?)", params![at, who, change.code(), json(&ids)])?;
        // Half a year is plenty to look back on.
        self.db.execute("DELETE FROM log WHERE at < ?", [at - 183 * 86_400])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn logged(&self) -> Result<Vec<Logged>> {
        let all: Vec<(i64, i64, String, i64, String, bool)> =
            (self.db.prepare("SELECT n, at, who, change, ids, undone FROM log ORDER BY n DESC LIMIT 200")?)
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
                .collect::<Result<_>>()?;
        Ok((all.into_iter())
            .filter_map(|(n, at, who, c, ids, undone)| {
                Some(Logged { n, at, who, change: Change::from_code(c)?, ids: serde_json::from_str(&ids).ok()?, undone })
            })
            .collect())
    }

    pub fn set_undone(&self, n: i64) -> Result<()> {
        self.db.execute("UPDATE log SET undone = 1 WHERE n = ?", [n])?;
        Ok(())
    }

    /// Why each message is thought to be spam.
    pub fn verdicts(&self) -> Result<HashMap<i64, String>> {
        (self.db.prepare("SELECT id, why FROM verdict")?).query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn set_verdict(&self, id: i64, why: Option<&str>) -> Result<()> {
        match why {
            Some(why) => self.db.execute("INSERT OR REPLACE INTO verdict VALUES (?, ?)", params![id, why])?,
            None => self.db.execute("DELETE FROM verdict WHERE id = ?", [id])?,
        };
        Ok(())
    }

    /// Whether a sender's mail is never spam: they were said not to be, or have been written to.
    pub fn is_trusted(&self, address: &str) -> bool {
        self.db.prepare_cached("SELECT 1 FROM trusted WHERE address = ?").and_then(|mut q| q.exists([address])).unwrap_or(false)
    }

    pub fn trust(&self, address: &str, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO trusted VALUES (?)" } else { "DELETE FROM trusted WHERE address = ?" };
        self.db.execute(sql, [address])?;
        Ok(())
    }

    /// The allowed and the blocked, newest first.
    pub fn gate(&self) -> Result<Vec<crate::gate::Entry>> {
        (self.db.prepare("SELECT who, allowed, why, at FROM gate ORDER BY at DESC, who")?)
            .query_map([], |r| Ok(crate::gate::Entry { who: r.get(0)?, allowed: r.get(1)?, why: r.get(2)?, at: r.get(3)? }))?.collect()
    }

    pub fn set_gate(&self, who: &str, allowed: bool, why: &str, at: i64) -> Result<()> {
        self.db.prepare_cached("INSERT OR REPLACE INTO gate VALUES (?, ?, ?, ?)")?.execute(params![who, allowed, why, at])?;
        Ok(())
    }

    /// What the lists say about an address or where it is.
    pub fn gate_says(&self, address: &str) -> Option<bool> {
        let all: std::collections::HashMap<String, bool> = self.gate().ok()?.into_iter().map(|e| (e.who, e.allowed)).collect();
        crate::gate::says(&all, address)
    }

    pub fn drop_gate(&self, who: &str) -> Result<()> {
        self.db.execute("DELETE FROM gate WHERE who = ?", [who])?;
        self.db.execute("DELETE FROM met WHERE address = ?", [who])?;
        Ok(())
    }

    /// What each sender is called in their newest mail.
    pub fn names(&self) -> Result<HashMap<String, String>> {
        self.forget_who();
        if let Some(n) = &self.who.borrow().2 {
            return Ok(n.clone());
        }
        let all = self.names_now()?;
        self.who.borrow_mut().2 = Some(all.clone());
        Ok(all)
    }

    fn names_now(&self) -> Result<HashMap<String, String>> {
        self.db.prepare("SELECT address, name, max(received) FROM mail WHERE name != '' GROUP BY address")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn all_trusted(&self) -> Result<Vec<String>> {
        column(&self.db, "SELECT address FROM trusted")
    }

    /// Senders with three or more messages thrown away unread since a time, and none read.
    pub fn tiring(&self, since: i64) -> Result<Vec<(String, String, usize)>> {
        (self.db.prepare("SELECT m.address, max(m.name), count(*) n FROM mail m WHERE m.received > ?1 AND m.address != '' GROUP BY m.address
            HAVING sum(NOT m.seen AND m.id IN (SELECT id FROM gone) AND m.id NOT IN (SELECT id FROM junk)) >= 3 AND sum(m.seen) = 0 ORDER BY n DESC LIMIT 40")?)
            .query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as usize)))?.collect()
    }

    /// Everyone who's been let in.
    pub fn met(&self) -> Result<std::collections::HashSet<String>> {
        (self.db.prepare("SELECT address FROM met")?).query_map([], |r| r.get(0))?.collect()
    }

    pub fn meet(&self, address: &str) -> Result<()> {
        self.db.prepare_cached("INSERT OR IGNORE INTO met VALUES (?)")?.execute([address])?;
        Ok(())
    }

    pub fn has_met(&self, address: &str) -> bool {
        self.db.prepare_cached("SELECT 1 FROM met WHERE address = ?").and_then(|mut q| q.exists([address])).unwrap_or(false)
    }

    /// Whether there's mail from a sender from before a time.
    pub fn wrote_before(&self, address: &str, at: i64) -> bool {
        self.db.prepare_cached("SELECT 1 FROM mail WHERE address = ? AND received < ? AND id NOT IN (SELECT id FROM gone) LIMIT 1").and_then(|mut q| q.exists(params![address, at])).unwrap_or(false)
    }

    /// People and places that are familiar: written to, or heard from often. With the names they go by.
    pub fn regulars(&self) -> Result<Vec<(String, String)>> {
        (self.db.prepare("SELECT max(name), address FROM mail WHERE id NOT IN (SELECT id FROM junk) AND address != ''
            GROUP BY address HAVING sum(id NOT IN (SELECT id FROM gone)) >= 3 OR address IN (SELECT address FROM trusted) ORDER BY count(*) DESC LIMIT 3000")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// The accounts a person writes to, with how often, the usual one first.
    pub fn writes_to(&self, address: &str) -> Vec<(String, i64)> {
        let read = || -> Result<Vec<(String, i64)>> {
            (self.db.prepare("SELECT account, count(*) FROM mail WHERE address = ? COLLATE NOCASE AND NOT bulk AND id NOT IN (SELECT id FROM gone) GROUP BY account ORDER BY count(*) DESC")?)
                .query_map([address], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
        };
        read().unwrap_or_default()
    }

    /// Mail from an address, and mail that has it among who it's to, newest first.
    pub fn mail_with(&self, address: &str, most: usize) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE id IN (SELECT id FROM mail WHERE address = ?1 UNION SELECT id FROM sent_with WHERE who = ?1) AND {SEEN} AND id NOT IN (SELECT id FROM gone) ORDER BY received DESC, id DESC LIMIT ?2");
        self.db.prepare_cached(&sql)?.query_map(params![address.to_lowercase(), most as i64], mail)?.collect()
    }

    /// Mail since a time with a subject like one of these, thrown away or not. Junk isn't among it.
    pub fn about(&self, words: &[&str], since: i64) -> Result<Vec<Mail>> {
        let any = words.iter().map(|_| "subject LIKE ?").collect::<Vec<_>>().join(" OR ");
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE {SEEN} AND received >= {since} AND id NOT IN (SELECT id FROM junk) AND ({any}) AND id IN (SELECT rowid FROM find WHERE find MATCH ?) ORDER BY received DESC, id DESC");
        // The index says which few to look at.
        let begins = format!("subject : ({})", words.iter().map(|w| format!("\"{}\"*", w.replace('"', " "))).collect::<Vec<_>>().join(" OR "));
        self.db.prepare(&sql)?.query_map(rusqlite::params_from_iter(words.iter().map(|w| format!("%{w}%")).chain([begins])), mail)?.collect()
    }

    /// Whether everything a message says about itself was kept, which 0.1 didn't do.
    pub fn is_read_whole(&self, id: i64) -> bool {
        self.db.query_row("SELECT extra != '' FROM mail WHERE id = ?", [id], |r| r.get(0)).unwrap_or(true)
    }

    /// Keeps what a message says after reading it once more. Where it is and whether it's read stay as they are.
    pub fn reread(&self, id: i64, m: &Parsed) -> Result<()> {
        self.db.execute("UPDATE mail SET body = ?, snippet = ?, bulk = ?, attachments = ?, extra = ? WHERE id = ?", params![m.body, snippet(&m.body), m.bulk, m.attachments.join("\n"), json(&m.extra), id])?;
        self.db.execute("DELETE FROM purse WHERE id = ?", [id])?;
        self.db.execute("DELETE FROM lean WHERE id = ?", [id])?;
        if !m.html.is_empty() {
            self.db.execute("INSERT OR REPLACE INTO html VALUES (?, ?)", params![id, packed(&m.html)])?;
        }
        Ok(())
    }

    /// How many messages kept here a sender has sent before one.
    pub fn sent_before(&self, address: &str, id: i64) -> i64 {
        let sql = "SELECT count(*) FROM mail WHERE address = ? AND id != ? AND id NOT IN (SELECT id FROM gone)";
        self.db.query_row(sql, params![address, id], |r| r.get(0)).unwrap_or(0)
    }

    /// Counts words as seen in spam or in wanted mail. `by` is -1 to take that back.
    pub fn learn(&self, words: &[String], spam: bool, by: i64) -> Result<()> {
        let (s, h) = if spam { (by, 0) } else { (0, by) };
        for w in words {
            self.db
                .prepare_cached("INSERT INTO token VALUES (?1, max(?2, 0), max(?3, 0)) ON CONFLICT (word) DO UPDATE SET spam = max(spam + ?2, 0), ham = max(ham + ?3, 0)")?
                .execute(params![w, s, h])?;
        }
        Ok(())
    }

    /// How often a word was in spam and in wanted mail.
    pub fn seen(&self, word: &str) -> (i64, i64) {
        let row = self.db.prepare_cached("SELECT spam, ham FROM token WHERE word = ?");
        row.and_then(|mut q| q.query_row([word], |r| Ok((r.get(0)?, r.get(1)?)))).unwrap_or((0, 0))
    }

    pub fn set_inbox(&self, id: i64, inbox: bool) -> Result<()> {
        self.db.prepare_cached("UPDATE mail SET inbox = ? WHERE id = ?")?.execute(params![inbox, id])?;
        Ok(())
    }

    pub fn set_seen(&self, id: i64, seen: bool) -> Result<()> {
        self.db.prepare_cached("UPDATE mail SET seen = ? WHERE id = ?")?.execute(params![seen, id])?;
        Ok(())
    }

    /// Notes a change to send. It takes the place of one of the same kind still waiting.
    pub fn wait(&self, id: i64, change: Change) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM waiting WHERE id = ?1 AND (change IN (2, 3)) = ?2")?
            .execute(params![id, !change.moves()])?;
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

    /// Conversations on a pile: which one, and since when.
    pub fn piles(&self) -> Result<HashMap<i64, (crate::piles::Pile, i64)>> {
        use crate::piles::Pile;
        self.db.prepare("SELECT thread, later, at FROM pile")?.query_map([], |r| Ok((r.get(0)?, (if r.get(1)? { Pile::Later } else { Pile::Aside }, r.get(2)?))))?.collect()
    }

    pub fn set_pile(&self, thread: i64, to: Option<(bool, i64)>) -> Result<()> {
        match to {
            Some((later, at)) => self.db.execute("INSERT OR REPLACE INTO pile VALUES (?, ?, ?)", params![thread, later, at])?,
            None => self.db.execute("DELETE FROM pile WHERE thread = ?", [thread])?,
        };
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
        (self.db.prepare("SELECT id, address, subject FROM mail WHERE NOT inbox AND id NOT IN (SELECT id FROM gone)")?)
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

    /// The newest messages kept here, wherever they are but the trash.
    /// Everything that came after a time, wherever it went since, newest first.
    pub fn since(&self, at: i64) -> Result<Vec<Mail>> {
        self.db.prepare(&format!("SELECT {COLUMNS} FROM mail WHERE {SEEN} AND received > ? ORDER BY received DESC"))?.query_map([at], mail)?.collect()
    }

    /// Who has sent mail in bulk since a time: the newest of each, how many, and how many were opened.
    pub fn bulk_since(&self, at: i64) -> Result<Vec<(i64, usize, usize)>> {
        // The one that's newest is the one whose id comes back, which SQLite promises for a lone max().
        let sql = format!("SELECT id, count(*), sum(seen), max(received) FROM mail INDEXED BY mail_who WHERE {SEEN} AND received > ? AND (bulk OR id IN (SELECT id FROM junk)) GROUP BY address");
        self.db.prepare_cached(&sql)?.query_map([at], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get::<_, i64>(2)? as usize)))?.collect()
    }

    /// How many have come from someone since a time.
    pub fn count_since(&self, address: &str, at: i64) -> usize {
        self.db.prepare_cached("SELECT count(*) FROM mail WHERE address = ? AND received > ?").and_then(|mut q| q.query_row(params![address, at], |r| r.get::<_, i64>(0))).unwrap_or(0) as usize
    }

    /// Lists someone has left, and when.
    pub fn left(&self) -> Result<Vec<(String, i64)>> {
        self.db.prepare("SELECT address, at FROM leaving ORDER BY at DESC")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Forgets that a list was left, when it turned out it wasn't.
    pub fn drop_left(&self, address: &str) -> Result<()> {
        self.db.execute("DELETE FROM leaving WHERE address = ?", [address])?;
        Ok(())
    }

    pub fn set_left(&self, address: &str, at: i64) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO leaving VALUES (?, ?)", params![address, at])?;
        Ok(())
    }

    pub fn lately(&self, most: usize) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE {SEEN} AND id NOT IN (SELECT id FROM gone) ORDER BY received DESC LIMIT ?");
        self.db.prepare(&sql)?.query_map([most as i64], mail)?.collect()
    }

    /// What may say something about money, of the newest since a time: whatever hasn't been found to say nothing. With
    /// `known`, only those and what came after a number.
    pub fn telling(&self, since: i64, known: Option<(i64, &[i64])>) -> Result<Vec<Mail>> {
        let (upto, ids) = known.map_or((0, "[]".to_string()), |(n, ids)| (n, serde_json::to_string(ids).unwrap_or_default()));
        let which = if known.is_some() { "(id > ?2 OR id IN (SELECT value FROM json_each(?3)))" } else { "id > ?2 AND ?3 != '' AND id NOT IN (SELECT id FROM purse WHERE said = '0')" };
        // No further back than the newest 20,000, or more would turn up each time some were done with.
        let oldest = if known.is_some() { 0 } else { self.db.prepare_cached("SELECT received FROM mail ORDER BY received DESC, id DESC LIMIT 1 OFFSET 19999")?.query_row([], |r| r.get(0)).optional()?.unwrap_or(0) };
        let since = since.max(oldest);
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE {which} AND received >= ?1 AND {SEEN} AND id NOT IN (SELECT id FROM gone) ORDER BY received DESC LIMIT 20000");
        self.db.prepare_cached(&sql)?.query_map(params![since, upto, ids], mail)?.collect()
    }

    /// How many messages an address has sent, when the first came, and how many were opened.
    pub fn history(&self, address: &str) -> Option<(usize, i64, usize)> {
        let all = self.db.prepare_cached("SELECT count(*), min(received), sum(seen) FROM mail WHERE address = ?").and_then(|mut q| q.query_row([address], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?)))).ok()?;
        (all.0 > 0).then(|| (all.0 as usize, all.1.unwrap_or(0), all.2.unwrap_or(0) as usize))
    }

    pub fn away(&self) -> (i64, i64) {
        self.db.prepare_cached("SELECT (SELECT count(*) FROM gone), (SELECT count(*) FROM shut)").and_then(|mut q| q.query_row([], |r| Ok((r.get(0)?, r.get(1)?)))).unwrap_or_default()
    }

    pub fn newest_id(&self) -> i64 {
        self.db.prepare_cached("SELECT max(id) FROM mail").and_then(|mut q| q.query_row([], |r| r.get::<_, Option<i64>>(0))).ok().flatten().unwrap_or(0)
    }

    /// How many changes each account hasn't been told of yet.
    pub fn unsent(&self) -> usize {
        self.db.prepare_cached("SELECT count(*) FROM waiting").and_then(|mut q| q.query_row([], |r| r.get::<_, i64>(0))).unwrap_or(0) as usize
    }

    /// Mail from some addresses, or that's one of these, the newest first.
    pub fn sorted_into(&self, addresses: &[&String], ids: &[i64]) -> Result<Vec<Mail>> {
        let sql = format!("SELECT {COLUMNS} FROM mail WHERE (address IN (SELECT value FROM json_each(?1)) OR id IN (SELECT value FROM json_each(?2))) AND {SEEN} AND id NOT IN (SELECT id FROM gone) ORDER BY received DESC LIMIT 20000");
        self.db.prepare_cached(&sql)?.query_map(params![json(&addresses), json(&ids)], mail)?.collect()
    }

    /// The same messages by number alone, with when each came.
    pub fn lately_ids(&self, most: usize) -> Result<Vec<(i64, i64)>> {
        let sql = format!("SELECT id, received FROM mail WHERE {SEEN} AND id NOT IN (SELECT id FROM gone) ORDER BY received DESC LIMIT ?");
        self.db.prepare(&sql)?.query_map([most as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    /// Waits for an answer to something sent, until a time.
    pub fn follow(&self, message: &str, sent: &Draft, due: i64) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO follow VALUES (?, ?, ?)", params![message, json(sent), due])?;
        Ok(())
    }

    /// Stops waiting for answers to these messages. Returns whether any were waited for.
    pub fn followed(&self, messages: &[String]) -> Result<bool> {
        let mut any = false;
        for m in messages {
            any |= self.db.prepare_cached("DELETE FROM follow WHERE message = ?")?.execute([m])? > 0;
        }
        Ok(any)
    }

    /// Messages waited on, with when to stop waiting, the soonest first.
    pub fn following(&self) -> Result<Vec<(String, Draft, i64)>> {
        let all: Vec<(String, String, i64)> = (self.db.prepare("SELECT message, what, due FROM follow ORDER BY due")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(m, w, due)| Some((m, serde_json::from_str(&w).ok()?, due))).collect())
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
            (self.db.prepare("SELECT id, what FROM draft WHERE due IS NULL AND coalesce(json_extract(what, '$.from'), '') NOT IN (SELECT email FROM shut) ORDER BY changed DESC, id DESC")?)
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

    /// What someone wrote to themselves about a conversation.
    pub fn note(&self, thread: i64) -> Option<String> {
        self.db.query_row("SELECT body FROM note WHERE thread = ?", [thread], |r| r.get(0)).ok()
    }

    pub fn set_note(&self, thread: i64, body: &str) -> Result<()> {
        if body.is_empty() {
            self.db.execute("DELETE FROM note WHERE thread = ?", [thread])?;
        } else {
            self.db.execute("INSERT OR REPLACE INTO note (thread, body) VALUES (?, ?)", params![thread, body])?;
        }
        Ok(())
    }

    /// Makes conversations part of another, remembering which each message came from.
    pub fn merge(&self, whole: i64, rest: &[i64]) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for t in rest.iter().filter(|t| **t != whole) {
            tx.execute("INSERT OR IGNORE INTO parted SELECT id, thread FROM mail WHERE thread = ?", [t])?;
            tx.execute("UPDATE joined SET whole = ? WHERE whole = ?", [whole, *t])?;
            tx.execute("INSERT OR REPLACE INTO joined VALUES (?, ?)", [*t, whole])?;
            tx.execute("UPDATE mail SET thread = ? WHERE thread = ?", [whole, *t])?;
        }
        tx.commit()
    }

    /// Whether a conversation was made of several.
    pub fn is_whole(&self, thread: i64) -> bool {
        self.db.query_row("SELECT 1 FROM joined WHERE whole = ?", [thread], |_| Ok(())).is_ok()
    }

    /// Puts what was merged back as it was.
    pub fn part(&self, whole: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute("UPDATE mail SET thread = (SELECT thread FROM parted WHERE parted.id = mail.id) WHERE thread = ? AND id IN (SELECT id FROM parted)", [whole])?;
        tx.execute("DELETE FROM parted WHERE id IN (SELECT id FROM mail WHERE thread IN (SELECT thread FROM joined WHERE whole = ?))", [whole])?;
        tx.execute("DELETE FROM joined WHERE whole = ?", [whole])?;
        tx.commit()
    }

    /// What someone calls conversations, instead of their subjects.
    pub fn all_called(&self) -> Result<HashMap<i64, String>> {
        self.db.prepare("SELECT thread, name FROM called")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn set_called(&self, thread: i64, name: &str) -> Result<()> {
        if name.is_empty() {
            self.db.execute("DELETE FROM called WHERE thread = ?", [thread])?;
        } else {
            self.db.execute("INSERT OR REPLACE INTO called (thread, name) VALUES (?, ?)", params![thread, name])?;
        }
        Ok(())
    }

    /// The words kept from messages, newest first.
    pub fn clips(&self) -> Result<Vec<crate::reading::Clip>> {
        (self.db.prepare("SELECT n, mail, thread, words, who, subject, at FROM clip ORDER BY n DESC LIMIT 500")?)
            .query_map([], |r| Ok(crate::reading::Clip { n: r.get(0)?, mail: r.get(1)?, thread: r.get(2)?, words: r.get(3)?, who: r.get(4)?, subject: r.get(5)?, at: r.get(6)? }))?.collect()
    }

    pub fn add_clip(&self, c: &crate::reading::Clip) -> Result<()> {
        self.db.execute("INSERT INTO clip (mail, thread, words, who, subject, at) VALUES (?, ?, ?, ?, ?, ?)", params![c.mail, c.thread, c.words, c.who, c.subject, c.at])?;
        Ok(())
    }

    pub fn drop_clip(&self, n: i64) -> Result<()> {
        self.db.execute("DELETE FROM clip WHERE n = ?", [n])?;
        Ok(())
    }

    /// Earlier versions of a draft, newest first.
    pub fn earlier(&self, draft: i64) -> Result<Vec<(i64, i64, String)>> {
        (self.db.prepare("SELECT n, at, body FROM was WHERE draft = ? ORDER BY n DESC LIMIT 20")?).query_map([draft], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
    }

    pub fn keep_version(&self, draft: i64, at: i64, body: &str) -> Result<()> {
        self.db.execute("INSERT INTO was (draft, at, body) VALUES (?, ?, ?)", params![draft, at, body])?;
        self.db.execute("DELETE FROM was WHERE draft = ?1 AND n NOT IN (SELECT n FROM was WHERE draft = ?1 ORDER BY n DESC LIMIT 20)", [draft])?;
        Ok(())
    }

    /// Mail from people written to before that asks something and has had no answer, longest first.
    pub fn slow(&self, from: i64, to: i64) -> Result<Vec<Mail>> {
        (self.db.prepare(&format!("SELECT {COLUMNS} FROM mail m WHERE {SEEN} AND NOT inbox AND NOT bulk AND received BETWEEN ? AND ? AND (subject || ' ' || body) LIKE '%?%'
            AND (address IN (SELECT address FROM trusted) OR address IN (SELECT who FROM gate WHERE allowed))
            AND id NOT IN (SELECT id FROM gone) AND id NOT IN (SELECT id FROM junk)
            AND NOT EXISTS (SELECT 1 FROM mail x WHERE x.thread = m.thread AND x.received > m.received) ORDER BY received LIMIT 60"))?).query_map([from, to], mail)?.collect()
    }

    pub fn drop_draft(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM draft WHERE id = ?", [id])?;
        self.db.execute("DELETE FROM was WHERE draft = ?", [id])?;
        Ok(())
    }

    /// Turns messages that never finished going back into drafts that say so.
    pub fn recover_drafts(&self) -> Result<usize> {
        let stuck: Vec<(i64, i64)> = (self.db.prepare("SELECT id, due FROM draft WHERE due IS NOT NULL")?)
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let mut kept = 0;
        for (id, due) in &stuck {
            if let Some(mut d) = self.draft(*id) {
                if d.later > 0 && *due > 0 {
                    kept += 1;
                    continue;
                }
                d.later = 0;
                d.trouble = if *due == 0 {
                    "Letters closed while this was going, so it may have been sent. Check your Sent folder first."
                } else {
                    "Letters closed before this was sent."
                }
                .into();
                self.set_draft(&d, None)?;
            }
        }
        Ok(stuck.len() - kept)
    }

    /// When each address last wrote.
    pub fn heard(&self) -> Result<std::collections::HashMap<String, i64>> {
        self.db.prepare("SELECT address, max(received) FROM mail WHERE address != '' GROUP BY address")?.query_map([], |r| Ok((r.get::<_, String>(0)?.to_lowercase(), r.get(1)?)))?.collect()
    }

    /// People who have written, the most frequent first.
    pub fn contacts(&self) -> Result<Vec<(String, String)>> {
        self.forget_who();
        if let Some(c) = &self.who.borrow().1 {
            return Ok(c.clone());
        }
        let all = self.contacts_now()?;
        self.who.borrow_mut().1 = Some(all.clone());
        Ok(all)
    }

    /// Lets go of who writes once there's newer mail.
    fn forget_who(&self) {
        let at = self.db.prepare_cached("SELECT max(id) FROM mail").and_then(|mut q| q.query_row([], |r| r.get::<_, Option<i64>>(0))).ok().flatten().unwrap_or(-1);
        let mut who = self.who.borrow_mut();
        if who.0 != at {
            *who = (at, None, None);
        }
    }

    fn contacts_now(&self) -> Result<Vec<(String, String)>> {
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
        // Some are asked for at every frame.
        let writes = self.db.total_changes();
        {
            let mut told = self.told.borrow_mut();
            if told.0 != writes || told.1.is_none_or(|at| at.elapsed().as_millis() > 1000) {
                *told = (writes, Some(std::time::Instant::now()), std::collections::HashMap::new());
            }
            if let Some(v) = told.2.get(name) {
                return v.clone();
            }
        }
        let v = self.setting_now(name);
        self.told.borrow_mut().2.insert(name.into(), v.clone());
        v
    }

    fn setting_now(&self, name: &str) -> Option<String> {
        self.db.prepare_cached("SELECT value FROM setting WHERE name = ?").ok()?.query_row([name], |r| r.get(0)).optional().ok()?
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
        *self.who.borrow_mut() = Default::default();
        self.together(|s| {
            for sql in [
                "DELETE FROM waiting WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM head WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM inside WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM html WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM lean WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM beacon WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM verdict WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM item WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM junk WHERE id IN (SELECT id FROM mail WHERE account = ?)",
                "DELETE FROM mail WHERE account = ?",
                "DELETE FROM rule WHERE json_extract(what, '$.account') = ?",
                "DELETE FROM draft WHERE json_extract(what, '$.from') = ?",
                "DELETE FROM accounts WHERE email = ?",
            ] {
                s.db.execute(sql, [email])?;
            }
            // What AI was shown may have been this account's mail.
            s.db.execute("UPDATE ai SET what = json_set(what, '$.sent', '', '$.got', '', '$.about', '')", [])?;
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
