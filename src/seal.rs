//! Mail encrypted on this Mac. The whole database is, page by page, with a key only this app can take out
//! of the Keychain. Mail kept before that is copied into an encrypted database, checked against the first,
//! and only then takes its place.

use std::io::Read;
use std::path::{Path, PathBuf};

use rune::credentials::Credentials;
use rusqlite::Connection;

use rune::{El, Tx, col, row, text};

use crate::app::App;
use crate::store::Store;
use crate::theme::{Theme, font};

const SERVICE: &str = "app.letters.mail";
const WHO: &str = "key";
/// Set when someone asks for it. It's done as Letters next opens, before anything uses the mail.
pub const ASKED: &str = "encrypt mail";
/// Why it couldn't be, the last time.
pub const TROUBLE: &str = "encrypt trouble";

/// Whether there's a database here that's encrypted.
pub fn is_sealed(path: &Path) -> bool {
    let mut head = [0; 16];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head != b"SQLite format 3\0"
}

/// The key, as SQLCipher takes one that needs no working out.
fn kept(creds: &Credentials) -> Result<Option<String>, String> {
    match creds.read_account(SERVICE, WHO) {
        Ok(k) => Ok(k.map(|k| String::from_utf8_lossy(k.secret()).into_owned()).filter(|k| is_key(k))),
        Err(e) => Err(format!("{e}")),
    }
}

fn is_key(k: &str) -> bool {
    k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The key there is, or a new one once the Keychain has it and gives it back.
fn key(creds: &Credentials) -> Result<String, String> {
    use ring::rand::SecureRandom;
    if let Some(k) = kept(creds)? {
        return Ok(k);
    }
    let mut b = [0_u8; 32];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| "This Mac gave no random key.".to_string())?;
    let k: String = b.iter().map(|b| format!("{b:02x}")).collect();
    creds.write_account(SERVICE, WHO, k.as_bytes()).map_err(|e| format!("The Keychain didn’t save the key: {e}"))?;
    if kept(creds)?.as_deref() != Some(&k) {
        return Err("The Keychain didn’t give the key back.".into());
    }
    Ok(k)
}

fn beside(path: &Path, end: &str) -> PathBuf {
    path.with_extension(format!("db{end}"))
}

fn drop_with_logs(path: &Path) {
    for p in [path.to_path_buf(), PathBuf::from(format!("{}-wal", path.display())), PathBuf::from(format!("{}-shm", path.display()))] {
        std::fs::remove_file(p).ok();
    }
}

/// How many rows each table has.
fn rows(db: &Connection) -> rusqlite::Result<Vec<(String, i64)>> {
    let names: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    names.into_iter().map(|n| Ok((n.clone(), db.query_row(&format!("SELECT count(*) FROM \"{n}\""), [], |r| r.get(0))?))).collect()
}

/// Makes an encrypted copy of a database beside it. The first is only read, and nothing else can write to it
/// until what's given back is dropped.
fn copy(path: &Path, to: &Path, key: &str) -> Result<Connection, String> {
    let why = |e: rusqlite::Error| format!("Your mail couldn’t be copied: {e}");
    let db = Connection::open(path).map_err(why)?;
    db.busy_timeout(std::time::Duration::from_secs(5)).map_err(why)?;
    // With no log beside it, the file is all there is, and this only works when nothing else has it open.
    let alone = db.execute_batch("PRAGMA locking_mode = EXCLUSIVE;").and_then(|()| db.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get::<_, String>(0))).and_then(|m| db.execute_batch("BEGIN EXCLUSIVE; COMMIT;").map(|()| m));
    if !alone.is_ok_and(|m| m == "delete") {
        return Err("Something else is using your mail. Try again in a minute.".into());
    }
    let name = to.to_string_lossy().replace('\'', "''");
    db.execute_batch(&format!("ATTACH DATABASE '{name}' AS sealed KEY \"x'{key}'\";")).map_err(why)?;
    db.query_row("SELECT sqlcipher_export('sealed')", [], |_| Ok(())).map_err(why)?;
    let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(why)?;
    db.execute_batch(&format!("PRAGMA sealed.user_version = {v}; DETACH DATABASE sealed;")).map_err(why)?;
    let new = open(to, key).map_err(why)?;
    let whole: String = new.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(why)?;
    let torn = new.prepare("PRAGMA cipher_integrity_check").and_then(|mut s| s.exists([])).map_err(why)?;
    if whole != "ok" || torn || rows(&db).map_err(why)? != rows(&new).map_err(why)? {
        return Err("The encrypted copy didn’t match, so nothing was changed.".into());
    }
    drop(new);
    Ok(db)
}

fn open(path: &Path, key: &str) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    // It would write to the log of whatever started Letters.
    db.execute_batch("PRAGMA cipher_log_level = NONE;")?;
    db.execute_batch(&format!("PRAGMA key = \"x'{key}'\";"))?;
    // A wrong key is only noticed on the first read.
    db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))?;
    Ok(db)
}

/// Puts an encrypted copy in a database's place. If anything goes wrong the first is there as it was.
fn seal<T>(path: &Path, key: &str, then: impl FnOnce(Connection) -> rusqlite::Result<T>) -> Result<T, String> {
    let (part, before) = (beside(path, ".part"), beside(path, ".before"));
    drop_with_logs(&part);
    let held = match copy(path, &part, key) {
        Ok(db) => db,
        Err(e) => {
            drop_with_logs(&part);
            return Err(e);
        }
    };
    let moved = std::fs::File::open(&part).and_then(|f| f.sync_all()).and_then(|()| std::fs::rename(path, &before)).and_then(|()| std::fs::rename(&part, path));
    drop(held);
    let opened = moved.map_err(|e| e.to_string()).and_then(|()| open(path, key).and_then(then).map_err(|e| e.to_string()));
    match opened {
        Ok(s) => {
            drop_with_logs(&before);
            Ok(s)
        }
        Err(e) => {
            if before.exists() {
                drop_with_logs(path);
                std::fs::rename(&before, path).ok();
            }
            Err(format!("The encrypted copy didn’t open, so your mail is as it was: {e}"))
        }
    }
}

/// Copies of the database kept beside it, from before an update.
fn copies(path: &Path) -> Vec<PathBuf> {
    let all = path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|f| f.path());
    all.filter(|p| p.extension().is_some_and(|e| e == "db") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("mail-")) && !is_sealed(p)).collect()
}

/// Opens the mail, encrypted or not, and encrypts it first if that was asked for.
pub fn open_mail(path: &Path, creds: &Credentials) -> Result<Store, String> {
    let before = beside(path, ".before");
    if before.exists() && !path.exists() {
        // It was stopped between one name and the other.
        std::fs::rename(&before, path).ok();
    }
    if is_sealed(path) {
        let k = kept(creds).map_err(|e| format!("The Keychain didn’t give Letters the key to your mail: {e}"))?.ok_or("Your mail here is encrypted, and its key isn’t in the Keychain.")?;
        let s = open(path, &k).and_then(Store::over).map_err(|_| "Your mail here is encrypted, and the key in the Keychain doesn’t open it.".to_string())?;
        drop_with_logs(&before);
        return Ok(s);
    }
    if !path.exists() {
        // The first time Letters opens, there's nothing to copy.
        return match key(creds) {
            Ok(k) => open(path, &k).and_then(Store::over).map_err(|e| e.to_string()),
            Err(_) => Store::open(path).map_err(|e| e.to_string()),
        };
    }
    let plain = Store::open(path).map_err(|e| format!("Letters couldn’t open your mail: {e}"))?;
    if plain.setting(ASKED).as_deref() != Some("yes") {
        return Ok(plain);
    }
    drop(plain);
    match key(creds).and_then(|k| seal(path, &k, Store::over).map(|s| (s, k))) {
        Ok((s, k)) => {
            for c in copies(path) {
                seal(&c, &k, |_| Ok(())).ok();
            }
            s.set_setting(ASKED, "done").ok();
            s.set_setting(TROUBLE, "").ok();
            Ok(s)
        }
        Err(why) => {
            let s = Store::open(path).map_err(|e| format!("Letters couldn’t open your mail: {e}"))?;
            s.set_setting(ASKED, "").ok();
            s.set_setting(TROUBLE, &why).ok();
            Ok(s)
        }
    }
}

/// Opens it for the look while Letters is closed, which never makes or changes a database.
pub fn open_quietly(path: &Path, creds: &Credentials) -> Option<Store> {
    if beside(path, ".part").exists() || !path.exists() {
        return None;
    }
    if is_sealed(path) { open(path, &kept(creds).ok()??).and_then(Store::over).ok() } else { Store::open(path).ok() }
}

/// Sets aside mail that can't be opened, to begin again.
pub fn set_aside(path: &Path) -> std::io::Result<()> {
    let to = beside(path, &format!(".unopened-{}", crate::app::now()));
    std::fs::rename(path, to)?;
    drop_with_logs(path);
    Ok(())
}

/// What the app knows of it.
#[derive(Default)]
pub struct Kept {
    /// Whether the mail in use is encrypted.
    pub on: bool,
    /// Why the mail here couldn't be opened. Nothing else is shown until it can be.
    pub stuck: Option<String>,
    pub much: crate::well::Much,
}

fn mail() -> Option<PathBuf> {
    crate::app::folder().map(|d| d.join("mail.db"))
}

impl App {
    /// Opens the mail this Mac has. When it can't be, the app says why and touches nothing.
    pub fn over_mail(creds: Credentials) -> Self {
        let Some(path) = mail() else { return Self::with(Store::memory(), creds) };
        let (store, stuck) = match open_mail(&path, &creds) {
            Ok(s) => (s, None),
            Err(why) => (Store::memory(), Some(why)),
        };
        let mut app = Self::with(store, creds);
        app.kept = Kept { on: is_sealed(&path), stuck, ..Kept::default() };
        app
    }

    /// Asks for the mail to be encrypted, and opens Letters again to do it.
    pub fn encrypt_mail(&mut self, tx: &mut Tx) {
        self.store.set_setting(ASKED, "yes").ok();
        self.store.set_setting(TROUBLE, "").ok();
        if let Err(e) = self.open_again(tx) {
            self.store.set_setting(ASKED, "").ok();
            self.say(&e);
        }
    }

    pub fn encrypt_told(&self) -> String {
        if self.kept.on {
            return "Encrypted, with a key only Letters can take out of your Keychain".into();
        }
        match self.store.setting(TROUBLE).filter(|t| !t.is_empty()) {
            Some(t) => format!("It wasn’t encrypted. {t}"),
            None => "Letters opens again and makes an encrypted copy, checks it against your mail, and then lets the old one go. Versions before 0.38.8 can’t open it".into(),
        }
    }
}

/// What's shown when the mail here can't be opened.
pub fn stuck(t: &Theme, why: &str) -> El {
    col().w_full().center().gap(14.0)
        .child(text("Letters can’t open your mail").font(font(19.0, 700.0)).color(t.text))
        .child(text(why.to_string()).font(font(13.0, 400.0)).color(t.soft).wrap().max_w(420.0))
        .child(row().gap(10.0)
            .child(crate::pages::button(t, "try-again", "Try Again", true).on_press(|s: &mut App, tx: &mut Tx| { s.open_again(tx).ok(); }))
            .child(crate::pages::button(t, "start-again", "Start Again…", false).on_press(|_: &mut App, tx: &mut Tx| {
                let menu = rune::PopupMenu::new().item(rune::PopupItem::new("yes", "Set This Copy Aside and Fetch Mail Again"));
                tx.popup_menu(menu, "start-again", |s: &mut App, picked, tx| {
                    if picked.is_some() && mail().is_some_and(|p| set_aside(&p).is_ok()) {
                        s.open_again(tx).ok();
                    }
                });
            })))
        .child(text("Your mail is still with your mail service. Nothing here has been changed.").font(font(12.0, 400.0)).color(t.soft))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("letters-seal-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d.join("mail.db")
    }

    fn fill(s: &Store, n: i64) {
        for id in 1..=n {
            let m = crate::message::Parsed { name: "Ann".into(), address: "ann@a.test".into(), subject: format!("Fence {id}"), body: "The secret gate code".into(), ..Default::default() };
            s.add("me@a.test", &crate::imap::Entry { uid: 0, id, key: id.to_string(), thread: id, link: String::new(), seen: false }, 1000 + id, &m, true).unwrap();
        }
    }

    fn has(path: &Path, words: &str) -> bool {
        std::fs::read_dir(path.parent().unwrap()).unwrap().flatten().any(|f| std::fs::read(f.path()).unwrap().windows(words.len()).any(|w| w == words.as_bytes()))
    }

    #[test]
    fn mail_is_encrypted_only_when_asked_and_nothing_readable_is_left() {
        let (p, creds) = (place("asked"), Credentials::memory());
        let s = Store::open(&p).unwrap();
        fill(&s, 300);
        s.set_setting("rules", "kept").unwrap();
        drop(s);
        drop(open_mail(&p, &creds).unwrap());
        assert!(!is_sealed(&p) && has(&p, "secret gate code"), "not until it's asked for");
        let s = open_mail(&p, &creds).unwrap();
        s.set_setting(ASKED, "yes").unwrap();
        drop(s);
        let old = p.with_file_name("mail-0.38.db");
        std::fs::copy(&p, &old).unwrap();
        // Something else has it open, so it waits.
        let other = Store::open(&p).unwrap();
        other.setting("rules");
        let s = open_mail(&p, &creds).unwrap();
        assert!(!is_sealed(&p) && s.setting(TROUBLE).unwrap().contains("else is using"));
        s.set_setting(ASKED, "yes").unwrap();
        drop((s, other));
        let s = open_mail(&p, &creds).unwrap();
        assert!(is_sealed(&p) && is_sealed(&old), "copies from before an update are encrypted too");
        std::fs::remove_file(old).unwrap();
        assert_eq!((s.setting("rules").as_deref(), s.setting(TROUBLE).as_deref()), (Some("kept"), Some("")));
        assert_eq!((s.search("secret", true).unwrap().len(), s.search("fence 27", true).unwrap().contains(&27)), (300, true));
        // The index goes on being kept in step.
        fill(&s, 301);
        assert_eq!(s.search("gate", true).unwrap().len(), 301);
        drop(s);
        assert!(!has(&p, "secret gate code") && !has(&p, "ann@a.test"), "nothing on disk can be read");
        assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(open_mail(&p, &creds).unwrap().search("gate", true).unwrap().len(), 301);
        assert_eq!(open_quietly(&p, &creds).unwrap().search("gate", true).unwrap().len(), 301);
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    #[test]
    fn without_its_key_mail_is_left_alone() {
        let (p, creds) = (place("key"), Credentials::memory());
        let s = open_mail(&p, &creds).unwrap();
        fill(&s, 3);
        drop(s);
        assert!(is_sealed(&p), "mail is encrypted from the start on a new Mac");
        let was = std::fs::read(&p).unwrap();
        assert!(open_mail(&p, &Credentials::memory()).is_err() && open_quietly(&p, &Credentials::memory()).is_none());
        let other = Credentials::memory();
        key(&other).unwrap();
        assert!(open_mail(&p, &other).is_err());
        assert!(std::fs::read(&p).unwrap() == was);
        assert_eq!(open_mail(&p, &creds).unwrap().search("gate", true).unwrap().len(), 3);
        set_aside(&p).unwrap();
        assert_eq!(open_mail(&p, &creds).unwrap().search("gate", true).unwrap().len(), 0);
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    #[test]
    fn being_stopped_halfway_loses_nothing() {
        let (p, creds) = (place("half"), Credentials::memory());
        let s = Store::open(&p).unwrap();
        fill(&s, 5);
        s.set_setting(ASKED, "yes").unwrap();
        drop(s);
        // Stopped with half a copy made, and then between the two names.
        std::fs::write(beside(&p, ".part"), b"half").unwrap();
        std::fs::rename(&p, beside(&p, ".before")).unwrap();
        let s = open_mail(&p, &creds).unwrap();
        assert!(is_sealed(&p) && s.search("gate", true).unwrap().len() == 5);
        drop(s);
        assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    /// Encrypts a copy of real mail, and says how long it and some searches take. Only numbers.
    #[test]
    #[ignore = "needs a copy of real mail"]
    fn real_mail_is_encrypted() {
        let (p, creds) = (PathBuf::from(std::env::var("LETTERS_DB").unwrap()), Credentials::memory());
        let clock = std::time::Instant::now;
        let time = |s: &Store| {
            let t = clock();
            for q in ["invoice", "the", "meeting tomorrow", "from:github"] {
                s.search(q, true).unwrap();
            }
            let a = t.elapsed();
            let t = clock();
            let n = s.lately(20_000).unwrap().len();
            (a, t.elapsed(), n)
        };
        let t = clock();
        let s = Store::open(&p).unwrap();
        let opened = t.elapsed();
        println!("plain: opens {opened:?}, searches and lists {:?}", time(&s));
        s.set_setting(ASKED, "yes").unwrap();
        drop(s);
        let t = clock();
        let s = open_mail(&p, &creds).unwrap();
        println!("encrypting took {:?}, trouble {:?}, sealed {}", t.elapsed(), s.setting(TROUBLE), is_sealed(&p));
        drop(s);
        let t = clock();
        let s = open_mail(&p, &creds).unwrap();
        let opened = t.elapsed();
        println!("encrypted: opens {opened:?}, searches and lists {:?}, {} bytes", time(&s), p.metadata().unwrap().len());
        assert!(is_sealed(&p));
    }
}
