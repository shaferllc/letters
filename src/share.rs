//! Settings and rules shared between someone's own Macs, through a folder in iCloud Drive. Each Mac writes one
//! file there, and only its own, so two can't write over each other. Everything in it has the time it was last
//! changed, and the newest wins. Off until it's turned on. Mail, passwords and accounts are never in it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rune::Tx;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{App, folder, now, plural};
use crate::prefs::Prefs;
use crate::store::Store;

/// How often the others' files are looked at, in seconds.
const EVERY: i64 = 120;
/// How long something taken away is remembered, so a Mac that was off that long still hears of it.
const GONE: i64 = 400 * 86_400;

/// Settings that are about one Mac: its menu bar, its lock, its disk, or what would be done twice.
const HERE: [&str; 16] = ["thinker", "own_at", "own_model", "own_key", "menu_bar", "badge", "receipts", "receipts_dir", "anywhere", "lock", "updates", "offline", "offline_most", "spotlight", "inside", "follows"];
/// Other things kept by name that belong on every Mac.
const NAMED: [&str; 22] = [
    "tabs", "profiles", "mutes", "own sorts", "sorts", "searches", "circles", "hidden accounts", "digest", "colors", "not subscriptions", "lists refused", "days dropped",
    "company addresses", "sites ok", "projects", "facts", "gate keep", "boards by sender", "money done", "repos", "breaches done",
];
/// And those kept once for each account or person.
const EACH: [&str; 5] = ["signature ", "name ", "aliases ", "voice ", "person "];

/// Something shared: what it is now, or nothing if it was taken away, and when that was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    #[serde(skip_serializing_if = "Option::is_none", default)]
    v: Option<String>,
    at: i64,
}

/// One Mac's file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Doc {
    pub id: String,
    /// What the Mac is called.
    pub mac: String,
    pub letters: String,
    pub at: i64,
    pub all: BTreeMap<String, Said>,
}

#[derive(Default)]
pub struct Share {
    /// This Mac's own, once sharing is on.
    pub mine: Option<Doc>,
    /// The others, with when each last changed something.
    pub others: Vec<(String, i64)>,
    pub looked: i64,
    pub busy: bool,
    pub trouble: Option<String>,
}

/// Everything that's shared, as it is on this Mac now.
fn have(s: &Store) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Ok(Value::Object(p)) = serde_json::to_value(Prefs::read(s)) {
        out.extend(p.into_iter().filter(|(k, _)| !HERE.contains(&k.as_str())).map(|(k, v)| (format!("pref {k}"), v.to_string())));
    }
    let mut set = |k: String| if let Some(v) = s.setting(&k) { out.insert(format!("set {k}"), v); };
    NAMED.iter().for_each(|k| set((*k).into()));
    for each in EACH {
        s.settings_like(each).into_iter().for_each(|(k, _)| set(k));
    }
    // A rule is what it says. Its number is this Mac's own.
    out.extend(s.rules().unwrap_or_default().iter().filter_map(|r| Some((format!("rule {}", serde_json::to_string(r).ok()?), String::new()))));
    out.extend(s.lists().unwrap_or_default().iter().filter_map(|l| Some((format!("list {}", l.name), serde_json::to_string(l).ok()?))));
    out.extend(s.gate().unwrap_or_default().into_iter().map(|g| (format!("gate {}", g.who), format!("{} {}", i32::from(g.allowed), g.why))));
    out.extend(s.watched().unwrap_or_default().into_iter().map(|a| (format!("watch {a}"), String::new())));
    out.extend(s.all_trusted().unwrap_or_default().into_iter().map(|a| (format!("trust {a}"), String::new())));
    out.extend(s.feeds().unwrap_or_default().into_iter().map(|f| (format!("feed {}", f.url), serde_json::json!([f.name, f.folder]).to_string())));
    out
}

/// Whether a key is one this version knows how to take. A newer version may share more.
fn knows(k: &str) -> bool {
    let Some((kind, name)) = k.split_once(' ') else { return false };
    match kind {
        "pref" => !HERE.contains(&name) && serde_json::to_value(Prefs::default()).is_ok_and(|p| p.get(name).is_some()),
        "set" => NAMED.contains(&name) || EACH.iter().any(|e| name.starts_with(e)),
        "rule" | "list" | "gate" | "watch" | "trust" | "feed" => !name.is_empty(),
        _ => false,
    }
}

/// The account something belongs to, if it belongs to one.
fn about(k: &str) -> Option<String> {
    if let Some(r) = k.strip_prefix("rule ") {
        return serde_json::from_str::<crate::rules::Rule>(r).ok().map(|r| r.account).filter(|a| !a.is_empty());
    }
    let name = k.strip_prefix("set ")?;
    EACH[..4].iter().find_map(|e| name.strip_prefix(e)).map(Into::into)
}

/// Makes this Mac as another says.
fn take(s: &Store, all: &[(String, Said)]) -> rusqlite::Result<()> {
    let mut prefs = serde_json::to_value(Prefs::read(s)).unwrap_or_default();
    let mut turned = false;
    for (k, said) in all {
        let (Some((kind, name)), v) = (k.split_once(' '), said.v.as_deref()) else { continue };
        match (kind, v) {
            ("pref", Some(v)) => if let Ok(v) = serde_json::from_str::<Value>(v) {
                let mut next = prefs.clone();
                next[name] = v;
                // One that this version can't read is left as it was.
                if serde_json::from_value::<Prefs>(next.clone()).is_ok() {
                    prefs = next;
                    turned = true;
                }
            },
            ("set", v) => s.set_setting(name, v.unwrap_or_default())?,
            ("rule", Some(_)) => if let Ok(r) = serde_json::from_str::<crate::rules::Rule>(name) && !s.rules()?.iter().any(|x| crate::rules::Rule { n: 0, ..x.clone() } == r) {
                s.set_rule(&r)?;
            },
            ("rule", None) => if let Ok(r) = serde_json::from_str::<crate::rules::Rule>(name) {
                for x in s.rules()?.iter().filter(|x| crate::rules::Rule { n: 0, ..(*x).clone() } == r) {
                    s.drop_rule(x.n)?;
                }
            },
            ("list", v) => {
                let n = s.lists()?.iter().find(|l| l.name == name).map(|l| l.n);
                match (v.and_then(|v| serde_json::from_str::<crate::lists::List>(v).ok()), n) {
                    (Some(l), n) => { s.set_list(&crate::lists::List { n: n.unwrap_or(0), ..l })?; }
                    (None, Some(n)) if v.is_none() => s.drop_list(n)?,
                    _ => {}
                }
            }
            ("gate", Some(v)) => {
                let (allowed, why) = v.split_once(' ').unwrap_or((v, ""));
                s.set_gate(name, allowed == "1", why, said.at)?;
            }
            ("gate", None) => s.drop_gate(name)?,
            ("watch", v) => s.set_watched(name, v.is_some())?,
            ("trust", v) => s.trust(name, v.is_some())?,
            ("feed", Some(v)) => {
                let [name_, folder]: [String; 2] = serde_json::from_str(v).unwrap_or_default();
                s.follow_feed(&crate::rss::Listed { url: name.into(), title: name_, folder })?;
            }
            ("feed", None) => for f in s.feeds()?.iter().filter(|f| f.url == name) {
                s.drop_feed(f.id)?;
            },
            _ => {}
        }
    }
    if turned {
        s.set_setting("prefs", &prefs.to_string())?;
    }
    Ok(())
}

/// Brings a Mac and the others' files together. Returns how many things changed here.
pub fn together(s: &mut Store, mine: &mut Doc, others: &[Doc], now: i64) -> rusqlite::Result<usize> {
    // Sharing for the first time, a Mac takes what the others have over what it came with.
    let joining = mine.all.is_empty();
    let at = if joining && !others.is_empty() { 1 } else { now };
    let here = have(s);
    // Taking an account off this Mac takes its rules and signature with it. They're still wanted on the others.
    let accounts = s.accounts().unwrap_or_default();
    for (k, v) in &here {
        if mine.all.get(k).and_then(|x| x.v.as_ref()) != Some(v) {
            mine.all.insert(k.clone(), Said { v: Some(v.clone()), at });
        }
    }
    for (k, x) in &mut mine.all {
        if x.v.is_some() && !here.contains_key(k) && accounts.iter().any(|(a, ..)| about(k).is_none_or(|b| b == *a)) {
            *x = Said { v: None, at: now };
        }
    }
    let mut new: BTreeMap<String, Said> = BTreeMap::new();
    for (k, x) in others.iter().flat_map(|d| &d.all).filter(|(k, _)| knows(k)) {
        // A clock that's far ahead would win for good.
        let x = Said { at: x.at.min(now), ..x.clone() };
        let best = new.get(k).or_else(|| mine.all.get(k));
        // Two at the same moment are settled the same way on every Mac.
        if best.is_none_or(|b| (x.at, &x.v) > (b.at, &b.v)) {
            new.insert(k.clone(), x);
        }
    }
    let differ: Vec<(String, Said)> = new.iter().filter(|(k, x)| here.get(*k) != x.v.as_ref()).map(|(k, x)| (k.clone(), x.clone())).collect();
    s.together(|s| take(s, &differ))?;
    mine.all.extend(new);
    // What was taken in may be kept a little differently here, as a list with its marks in another order. That isn't a change.
    let after = have(s);
    for (k, x) in &mut mine.all {
        if let (Some(v), Some(_)) = (after.get(k), &x.v) {
            x.v = Some(v.clone());
        }
    }
    mine.all.retain(|_, x| x.v.is_some() || now - x.at < GONE);
    Ok(differ.len())
}

/// The folder in iCloud Drive, if this Mac has that.
fn cloud() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("HOME")?).join("Library/Mobile Documents/com~apple~CloudDocs");
    d.is_dir().then(|| d.join("Letters"))
}

/// Kept beside the mail and not in it, so a backup of settings can't make two Macs think they're one.
fn own() -> Option<PathBuf> {
    folder().map(|d| d.join("shared.json"))
}

fn called() -> String {
    let out = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output();
    out.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "A Mac".into())
}

fn file_name(d: &Doc) -> String {
    format!("{} {}.json", d.mac.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "), d.id)
}

fn write(path: &Path, d: &Doc) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(path))?;
    let part = path.with_extension("part");
    std::fs::write(&part, serde_json::to_vec(d)?)?;
    std::fs::rename(&part, path)
}

/// The other Macs' files in a folder.
fn read(dir: &Path, id: &str) -> std::io::Result<Vec<Doc>> {
    let mut out = Vec::new();
    for p in std::fs::read_dir(dir)?.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
        // One that's half there, or not ours, is only passed over.
        if let Some(d) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Doc>(&b).ok()).filter(|d| !d.id.is_empty() && d.id != id) {
            out.push(d);
        }
    }
    Ok(out)
}

impl App {
    pub fn read_share(&mut self) {
        let kept = own().filter(|_| !cfg!(test)).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Doc>(&b).ok());
        // Moved to another Mac with everything else, it would be that Mac's as well.
        self.share.mine = kept.map(|d| if d.mac == called() { d } else { Doc { id: fresh(), mac: called(), ..d } });
    }

    pub fn can_share() -> bool {
        cfg!(test) || cloud().is_some()
    }

    pub fn start_sharing(&mut self) {
        self.share = Share { mine: Some(Doc { id: fresh(), mac: called(), ..Doc::default() }), ..Share::default() };
        self.look_at_shared();
    }

    /// Stops, and takes this Mac's file away. What the others have stays.
    pub fn stop_sharing(&mut self) {
        let Some(d) = self.share.mine.take() else { return };
        for p in [cloud().map(|c| c.join(file_name(&d))), own()].into_iter().flatten().filter(|_| !cfg!(test)) {
            std::fs::remove_file(p).ok();
        }
        self.share = Share::default();
        self.say("This Mac keeps its settings to itself now");
    }

    pub fn share_if_due(&mut self, now: i64) {
        if now - self.share.looked >= EVERY {
            self.look_at_shared();
        }
    }

    /// Reads the others' files, away from the window since iCloud may have to fetch them.
    pub fn look_at_shared(&mut self) {
        let (Some(d), Some(handle), Some(dir)) = (&self.share.mine, self.handle.clone(), cloud()) else { return };
        if self.share.busy || self.kept.stuck.is_some() || cfg!(test) {
            return;
        }
        let id = d.id.clone();
        self.share.busy = true;
        self.share.looked = now();
        std::thread::spawn(move || {
            let got = std::fs::create_dir_all(&dir).and_then(|()| read(&dir, &id)).map_err(|e| e.to_string());
            handle.update(move |app, tx| app.took_shared(got, tx));
        });
    }

    pub fn took_shared(&mut self, got: Result<Vec<Doc>, String>, tx: &mut Tx) {
        self.share.busy = false;
        let Some(mut mine) = self.share.mine.take() else { return };
        let others = match got {
            Ok(o) => o,
            Err(e) => {
                self.share.trouble = Some(format!("iCloud Drive couldn’t be read: {e}"));
                self.share.mine = Some(mine);
                return;
            }
        };
        self.share.trouble = None;
        self.share.others = others.iter().map(|d| (d.mac.clone(), d.at)).collect();
        let (before, now) = (mine.all.clone(), now());
        let changed = together(&mut self.store, &mut mine, &others, now).unwrap_or(0);
        if mine.all != before {
            mine.at = now;
            mine.letters = crate::updates::VERSION.into();
            let to: Vec<PathBuf> = [own(), cloud().map(|c| c.join(file_name(&mine)))].into_iter().flatten().filter(|_| !cfg!(test)).collect();
            let d = mine.clone();
            std::thread::spawn(move || to.iter().for_each(|p| { write(p, &d).ok(); }));
        }
        self.share.mine = Some(mine);
        if changed > 0 {
            self.read_choices();
            self.read_feeds();
            self.apply_look(tx);
            self.refresh();
            self.say(&format!("Took in {} from your other Mac", plural(changed, "change")));
        }
    }

    pub fn share_told(&self) -> String {
        const WHAT: &str = "Settings, rules, checklists, who gets in, signatures and feeds, through your own iCloud Drive. Not mail, passwords or accounts";
        let s = &self.share;
        if let Some(t) = &s.trouble {
            return t.clone();
        }
        match (&s.mine, s.others.as_slice()) {
            (None, _) if !Self::can_share() => "This needs iCloud Drive, which you turn on in System Settings, under your name".into(),
            (None, _) => WHAT.into(),
            (Some(_), []) => "On. Turn it on in Letters on your other Mac too, signed in to the same Apple Account".into(),
            (Some(_), all) => format!("On, with {}", all.iter().map(|(n, at)| format!("{n} (last changed {})", crate::ui::when(*at))).collect::<Vec<_>>().join(" and ")),
        }
    }
}

fn fresh() -> String {
    use ring::rand::SecureRandom;
    let mut b = [0_u8; 6];
    ring::rand::SystemRandom::new().fill(&mut b).ok();
    b.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rule;

    fn mac(id: &str) -> (Store, Doc) {
        let s = Store::memory();
        s.set_account("me@a.test", crate::provider::Kind::Google, "me@a.test").unwrap();
        (s, Doc { id: id.into(), mac: id.into(), ..Doc::default() })
    }

    fn rule(a: &str) -> Rule {
        Rule { address: a.into(), days: 3, ..serde_json::from_str(r#"{"n":0,"account":"me@a.test","address":"","says":"","unless":"","days":0}"#).unwrap() }
    }

    fn pref(s: &Store, change: impl FnOnce(&mut Prefs)) {
        let mut p = Prefs::read(s);
        change(&mut p);
        s.set_setting("prefs", &serde_json::to_string(&p).unwrap()).unwrap();
    }

    #[test]
    fn two_macs_come_to_the_same() {
        let ((mut a, mut da), (mut b, mut db)) = (mac("a"), mac("b"));
        pref(&a, |p| { p.look = "paper".into(); p.lock = "sleep".into(); });
        a.set_rule(&rule("x@a.test")).unwrap();
        a.set_setting("signature me@a.test", "Alex").unwrap();
        a.follow_feed(&crate::rss::Listed { url: "https://s.test/feed".into(), title: "S".into(), folder: "News".into() }).unwrap();
        // The second Mac has a rule of its own, and the look it came with.
        b.set_rule(&rule("y@a.test")).unwrap();
        b.set_setting("api", "on").unwrap();
        together(&mut a, &mut da, &[], 100).unwrap();
        assert!(together(&mut b, &mut db, &[da.clone()], 200).unwrap() >= 4);
        let p = Prefs::read(&b);
        assert_eq!((p.look.as_str(), p.lock.as_str()), ("paper", Prefs::default().lock.as_str()), "a lock is one Mac's own");
        assert_eq!((b.rules().unwrap().len(), b.setting("signature me@a.test").as_deref(), b.feeds().unwrap()[0].folder.as_str()), (2, Some("Alex"), "News"));
        together(&mut a, &mut da, &[db.clone()], 300).unwrap();
        assert_eq!(a.rules().unwrap().len(), 2);
        assert!(a.setting("api").is_none(), "what isn't shared stays where it is");
        // Nothing more to do on either, however often they look.
        for t in 1..4 {
            assert_eq!(together(&mut b, &mut db, &[da.clone()], 300 + t).unwrap(), 0);
            assert_eq!(together(&mut a, &mut da, &[db.clone()], 300 + t).unwrap(), 0);
        }
        // Taken away on one, it goes on the other, and doesn't come back.
        let n = a.rules().unwrap().iter().find(|r| r.address == "y@a.test").unwrap().n;
        a.drop_rule(n).unwrap();
        let f = a.feeds().unwrap()[0].id;
        a.drop_feed(f).unwrap();
        together(&mut a, &mut da, &[db.clone()], 400).unwrap();
        together(&mut b, &mut db, &[da.clone()], 410).unwrap();
        together(&mut a, &mut da, &[db.clone()], 420).unwrap();
        assert_eq!((a.rules().unwrap().len(), b.rules().unwrap().len(), b.feeds().unwrap().len()), (1, 1, 0));
        // An account taken off one Mac leaves its rules on the other.
        a.set_account("other@a.test", crate::provider::Kind::Apple, "other@a.test").unwrap();
        a.forget("me@a.test").unwrap();
        assert_eq!(a.rules().unwrap().len(), 0);
        together(&mut a, &mut da, &[db.clone()], 500).unwrap();
        together(&mut b, &mut db, &[da.clone()], 510).unwrap();
        assert_eq!(b.rules().unwrap().len(), 1);
    }

    #[test]
    fn the_newest_change_wins_and_an_absent_file_changes_nothing() {
        let ((mut a, mut da), (mut b, mut db)) = (mac("a"), mac("b"));
        together(&mut a, &mut da, &[], 100).unwrap();
        together(&mut b, &mut db, &[da.clone()], 110).unwrap();
        pref(&a, |p| p.look = "paper".into());
        together(&mut a, &mut da, &[db.clone()], 200).unwrap();
        pref(&b, |p| { p.look = "midnight".into(); p.sounds = true; });
        together(&mut b, &mut db, &[da.clone()], 210).unwrap();
        together(&mut a, &mut da, &[db.clone()], 220).unwrap();
        assert_eq!((Prefs::read(&a).look.as_str(), Prefs::read(&a).sounds, Prefs::read(&b).look.as_str()), ("midnight", true, "midnight"));
        a.set_rule(&rule("x@a.test")).unwrap();
        together(&mut a, &mut da, &[], 300).unwrap();
        assert!(Prefs::read(&a).sounds && a.rules().unwrap().len() == 1);
        // A clock that's years ahead doesn't win for good.
        let mut odd = db.clone();
        odd.all.insert("pref look".into(), Said { v: Some("\"desert\"".into()), at: i64::MAX });
        odd.all.insert("pref never heard of".into(), Said { v: Some("1".into()), at: 300 });
        odd.all.insert("pref size".into(), Said { v: Some("\"huge\"".into()), at: 300 });
        odd.all.insert("set api".into(), Said { v: Some("on".into()), at: 300 });
        together(&mut a, &mut da, &[odd], 310).unwrap();
        assert!(Prefs::read(&a).look == "desert" && a.setting("api").is_none() && Prefs::read(&a).size == Prefs::default().size);
        pref(&a, |p| p.look = "paper".into());
        together(&mut a, &mut da, &[db.clone()], 320).unwrap();
        assert_eq!(Prefs::read(&a).look, "paper");
    }

    #[test]
    fn files_are_read_from_a_folder() {
        let dir = std::env::temp_dir().join(format!("letters-share-{}", std::process::id()));
        let (_, a) = mac("a");
        let (_, b) = mac("b");
        write(&dir.join(file_name(&a)), &a).unwrap();
        write(&dir.join(file_name(&b)), &b).unwrap();
        std::fs::write(dir.join("half.json"), "{\"id\":\"c\"").unwrap();
        assert_eq!(read(&dir, "a").unwrap(), [b]);
        assert_eq!(file_name(&Doc { mac: "Alex’s Mac/mini".into(), id: "1f".into(), ..Doc::default() }), "Alex s Mac mini 1f.json");
        std::fs::remove_dir_all(dir).ok();
    }
}
