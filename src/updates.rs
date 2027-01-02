//! New versions: finding them, putting them in, and saying what changed.
//!
//! Releases are on GitHub, where anyone can read them. If they can't be reached that way, the GitHub tool
//! (`gh`) is tried, when it's signed in on this Mac. Letters keeps no key of its own. An update has to be
//! the size and have the checksum GitHub gives, and be signed by whoever signed the Letters that's running.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rune::Tx;
use serde_json::Value;

use crate::app::{App, Page, now};

const REPO: &str = "shaferllc/letters";
/// Who Letters comes from, as Apple knows them, whichever of their certificates signed it.
const MAKER: &str = "identifier \"app.letters\" and anchor apple generic and certificate leaf[subject.OU] = \"4BM8GL6K74\"";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
fn log() -> &'static str {
    crate::page!("CHANGELOG.md")
}
/// How often to look, in seconds.
const EVERY: i64 = 6 * 3600;
const MOST: u64 = 300 << 20;

/// A version that can be put in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    file: String,
    size: u64,
    sum: String,
}

/// What changed in a version, each with a name and what it means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    pub version: String,
    pub day: String,
    pub items: Vec<(String, String, Option<String>)>,
}

#[derive(Default)]
pub struct Updates {
    pub ready: Option<Release>,
    /// What's being done about it, while it is.
    pub doing: Option<&'static str>,
    pub trouble: Option<String>,
    looked: i64,
    /// The version that was here before this one, when What's New is about the difference.
    pub since: Option<String>,
}

fn parts(v: &str) -> Vec<u32> {
    v.trim_start_matches('v').split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

pub fn newer(a: &str, than: &str) -> bool {
    parts(a) > parts(than)
}

/// The versions in a changelog, newest first.
pub fn changes(log: &str) -> Vec<Changes> {
    let mut out: Vec<Changes> = Vec::new();
    for l in log.lines() {
        if let Some(h) = l.strip_prefix("## ") {
            let (version, day) = h.split_once(" - ").unwrap_or((h, ""));
            out.push(Changes { version: version.trim().into(), day: day.trim().into(), items: Vec::new() });
        } else if let (Some(l), Some(c)) = (l.strip_prefix("- "), out.last_mut()) {
            // What to open to try it, at the end: [Try It](what)
            let (l, tries) = match l.split_once(" [Try It](") {
                Some((l, id)) => (l, Some(id.trim_end_matches(')').to_string())),
                None => (l, None),
            };
            c.items.push(match l.strip_prefix("**").and_then(|l| l.split_once("**")) {
                Some((name, rest)) => {
                    let name = name.trim_end_matches([':', ',']).to_string();
                    let mut rest = rest.trim().replace("**", "");
                    if let Some(c) = rest.get(..1) {
                        rest.replace_range(..1, &c.to_uppercase());
                    }
                    (name, rest, tries)
                }
                None => (String::new(), l.trim().into(), tries),
            });
        }
    }
    out
}

/// The release GitHub describes, if it has a Letters to download.
pub fn release(said: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(said).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let file = format!("Letters-{version}.zip");
    let a = v["assets"].as_array()?.iter().find(|a| a["name"] == file.as_str())?;
    let sum = a["digest"].as_str()?.strip_prefix("sha256:")?.to_string();
    Some(Release { notes: v["body"].as_str().unwrap_or_default().into(), size: a["size"].as_u64().filter(|s| *s <= MOST)?, sum, version, file })
}

fn gh() -> Result<&'static str, String> {
    ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"].into_iter().find(|p| Path::new(p).exists()).ok_or_else(|| "Updates need the GitHub tool, gh, signed in on this Mac.".into())
}

/// Runs something and gives what it printed.
fn run(c: &mut Command) -> Result<String, String> {
    let out = c.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if out.status.success() { Ok(said(&out.stdout)) } else { Err(said(&out.stderr).lines().last().unwrap_or("It stopped without saying why.").into()) }
}

fn look() -> Result<Option<Release>, String> {
    let open = crate::tls::get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), 4 << 20);
    let why = match open {
        Ok((_, _, said)) => return Ok(release(&String::from_utf8_lossy(&said))),
        Err(e) => e,
    };
    if gh().is_err() {
        return Err(why.to_string());
    }
    match run(Command::new(gh()?).args(["api", &format!("repos/{REPO}/releases/latest")])) {
        Ok(said) => Ok(release(&said)),
        // No releases yet is no update.
        Err(e) if e.contains("404") => Ok(None),
        Err(e) => Err(e),
    }
}

/// The app this is running from. There's none when it runs on its own, as in development.
fn here() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// Downloads a release and makes sure it's what it should be. Gives the app, ready to be put in.
fn fetch(r: &Release, app: &Path) -> Result<PathBuf, String> {
    let dir = crate::app::folder().ok_or("There’s nowhere to put the update.")?.join("update");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let zip = dir.join(&r.file);
    match crate::tls::get(&format!("https://github.com/{REPO}/releases/download/v{}/{}", r.version, r.file), MOST as usize) {
        Ok((_, _, bytes)) => std::fs::write(&zip, bytes).map_err(|e| e.to_string())?,
        Err(why) => {
            let tool = gh().map_err(|_| format!("The update didn’t download: {why}"))?;
            run(Command::new(tool).args(["release", "download", &format!("v{}", r.version), "-R", REPO, "-p", &r.file, "-D"]).arg(&dir))?;
        }
    }
    if std::fs::metadata(&zip).map_err(|e| e.to_string())?.len() != r.size {
        return Err("The update didn’t arrive whole.".into());
    }
    let sum = run(Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(&zip))?;
    if sum.split_whitespace().next() != Some(r.sum.as_str()) {
        return Err("The update isn’t the one that was released, so it was left out.".into());
    }
    run(Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(&zip).arg(&dir))?;
    let new = dir.join("Letters.app");
    // The same app from the same person: what this one is known by has to fit the new one.
    let mut known = Command::new("/usr/bin/codesign");
    let out = known.args(["-d", "-r-"]).arg(app).output().map_err(|e| e.to_string())?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let rule = said.lines().find_map(|l| l.trim_start_matches("# ").strip_prefix("designated => ")).filter(|r| r.contains("certificate")).ok_or("This Letters isn’t signed, so it can’t check who an update is from.")?;
    let fits = |rule: &str| run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict", &format!("-R={rule}")]).arg(&new));
    // Its maker may have signed it with another certificate of theirs, if this one is theirs too.
    let theirs = run(Command::new("/usr/bin/codesign").args(["--verify", &format!("-R={MAKER}")]).arg(app)).is_ok();
    fits(rule).or_else(|e| if theirs { fits(MAKER) } else { Err(e) }).map_err(|e| format!("The update isn’t signed the way this Letters is, so it was left out. {e}"))?;
    let has = run(Command::new("/usr/bin/plutil").args(["-extract", "CFBundleShortVersionString", "raw"]).arg(new.join("Contents/Info.plist")))?;
    if has != r.version {
        return Err(format!("The update says it’s {has}, not {}.", r.version));
    }
    std::fs::remove_file(&zip).ok();
    Ok(new)
}

/// Waits for Letters to quit, swaps it and opens the new one. If that fails, the old one goes back.
const SWAP: &str = r#"
i=0; while kill -0 "$1" 2>/dev/null; do i=$((i+1)); [ $i -gt 150 ] && exit 1; sleep 0.2; done
rm -rf "$4"; mv "$3" "$4" || { "$5" "$3"; exit 1; }
if mv "$2" "$3"; then rm -rf "$4"; else rm -rf "$3"; mv "$4" "$3"; fi
"$5" "$3"
"#;

fn swap(pid: u32, new: &Path, app: &Path, old: &Path, open: &str) -> Command {
    let mut c = Command::new("/bin/sh");
    c.args(["-c", SWAP, "letters-update", &pid.to_string()]).arg(new).arg(app).arg(old).arg(open);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// Waits for Letters to quit, and opens it.
const AGAIN: &str = r#"
i=0; while kill -0 "$1" 2>/dev/null; do i=$((i+1)); [ $i -gt 150 ] && exit 1; sleep 0.2; done
/usr/bin/open "$2"
"#;

impl App {
    /// Quits and opens again.
    pub fn open_again(&mut self, tx: &mut Tx) -> Result<(), String> {
        let app = here().ok_or("This copy isn’t running as an app, so it can’t open itself again.")?;
        let soon = now() + 60;
        if self.outbox.iter().any(|(_, at)| *at <= soon) {
            return Err("A message is about to go. Try again in a minute.".into());
        }
        if self.writing.is_some() {
            self.save_writing();
        }
        let mut c = Command::new("/bin/sh");
        c.args(["-c", AGAIN, "letters-again", &std::process::id().to_string()]).arg(app);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        tx.quit();
        Ok(())
    }

    pub fn update_if_due(&mut self, now: i64) {
        if self.prefs.updates && here().is_some() && now - self.updates.looked >= EVERY {
            self.look_for_update(false);
        }
    }

    /// Asks GitHub for the newest version. When someone asked, it says what it found.
    pub fn look_for_update(&mut self, asked: bool) {
        self.updates.looked = now();
        if self.updates.doing.is_some() {
            return;
        }
        if asked {
            self.updates.doing = Some("Looking…");
        }
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                let found = look();
                handle.update(move |app, tx| app.found_update(asked, found, tx));
            });
        }
    }

    pub fn found_update(&mut self, asked: bool, found: Result<Option<Release>, String>, tx: &mut Tx) {
        if asked {
            self.updates.doing = None;
        }
        match found {
            Ok(r) => {
                self.updates.ready = r.filter(|r| newer(&r.version, VERSION));
                self.updates.trouble = None;
                if asked {
                    if self.updates.ready.is_some() { self.open_news(tx) } else { self.say(&format!("Letters {VERSION} is the newest")) }
                } else {
                    self.tell_update();
                }
            }
            Err(e) if asked => self.say(&format!("Couldn’t look for updates: {e}")),
            // It'll look again later.
            Err(_) => {}
        }
    }

    /// Notifies about a version once.
    fn tell_update(&self) {
        let Some(r) = &self.updates.ready else { return };
        if self.store.setting("version told").as_deref() == Some(&r.version) {
            return;
        }
        self.store.set_setting("version told", &r.version).ok();
        if cfg!(test) {
            return;
        }
        let names: Vec<String> = changes(&format!("## {}\n{}", r.version, r.notes)).into_iter().flat_map(|c| c.items).map(|(n, ..)| n).filter(|n| !n.is_empty()).collect();
        rune_notify::post(&rune_notify::Notification::new("update".to_string(), &format!("Letters {} is ready", r.version)).body(&names.join(", ")).info("update", "yes"));
    }

    pub fn put_in_update(&mut self) {
        let Some(r) = self.updates.ready.clone().filter(|_| self.updates.doing.is_none()) else { return };
        let Some(app) = here() else {
            self.updates.trouble = Some("This copy isn’t running as an app, so it can’t update itself.".into());
            return;
        };
        self.updates.doing = Some("Downloading…");
        self.updates.trouble = None;
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                let got = fetch(&r, &app);
                handle.update(move |s, tx| s.got_update(got, &app, tx));
            });
        }
    }

    fn got_update(&mut self, got: Result<PathBuf, String>, app: &Path, tx: &mut Tx) {
        self.updates.doing = None;
        // Nothing waiting out its last seconds before it's sent may be cut short.
        let soon = now() + 60;
        let done = got.and_then(|new| {
            if self.outbox.iter().any(|(_, at)| *at <= soon) {
                return Err("A message is about to go. Try again in a minute.".into());
            }
            if self.writing.is_some() {
                self.save_writing();
            }
            let old = new.with_file_name("Letters before.app");
            swap(std::process::id(), &new, app, &old, "/usr/bin/open").spawn().map(|_| ()).map_err(|e| e.to_string())
        });
        match done {
            Ok(()) => tx.quit(),
            Err(e) => self.updates.trouble = Some(e),
        }
    }

    /// Notes which version this is. True when it's newer than the last one that ran.
    pub fn is_new_version(&mut self) -> bool {
        // Versions before this was kept count as the last of them.
        let last = self.store.setting("version").or_else(|| (!self.accounts.is_empty()).then(|| "0.18.1".into()));
        if last.as_deref() != Some(VERSION) {
            self.store.set_setting("version", VERSION).ok();
        }
        self.updates.since = last.filter(|l| newer(VERSION, l));
        self.updates.since.is_some()
    }

    pub fn open_news(&mut self, tx: &mut Tx) {
        self.turn_to(Page::News, tx);
        self.stop_pointing();
        tx.scroll_to_instant("page", 0.0, 0.0);
    }

    /// What this version brought, or every version's changes when it isn't new.
    pub fn news(&self) -> Vec<Changes> {
        let all = changes(log());
        match &self.updates.since {
            Some(s) => all.into_iter().filter(|c| newer(&c.version, s)).collect(),
            None => all,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("0.19.0", "0.18.1") && newer("v0.100.0", "0.99.9") && newer("1.0", "0.99"));
        assert!(!newer("0.19.0", "0.19.0") && !newer("0.9.0", "0.18.1"));
    }

    #[test]
    fn this_version_says_what_changed() {
        let all = changes(log());
        assert_eq!(all[0].version, VERSION, "add it to CHANGELOG.md");
        assert!(all.iter().all(|c| !c.items.is_empty() && !c.day.is_empty()));
        assert!(all.windows(2).all(|w| newer(&w[0].version, &w[1].version)));
        assert_eq!(changes("## 1.0\n- **Pins:** keep it\n- Plain")[0].items, [("Pins".into(), "Keep it".into(), None), (String::new(), "Plain".into(), None)]);
        assert_eq!(changes("## 1.0\n- **Pins:** keep it [Try It](pin)")[0].items, [("Pins".into(), "Keep it".into(), Some("pin".into()))]);
        // Each opens something there is, and none of them archives, sends or changes anything.
        for id in all.iter().flat_map(|c| &c.items).filter_map(|i| i.2.as_deref()) {
            assert!(crate::tryout::is_known(id), "{id}");
        }
    }

    #[test]
    fn a_release_needs_a_checksum_and_its_own_file() {
        let said = |name: &str, digest: &str| format!(r#"{{"tag_name":"v9.1.0","body":"- Hi","assets":[{{"name":"{name}","size":5,"digest":{digest}}}]}}"#);
        assert_eq!(release(&said("Letters-9.1.0.zip", "\"sha256:ab\"")).unwrap().version, "9.1.0");
        assert!(release(&said("Letters-9.1.0.zip", "null")).is_none());
        assert!(release(&said("Other.zip", "\"sha256:ab\"")).is_none());
        assert!(release("nonsense").is_none());
    }

    #[test]
    fn the_new_app_takes_the_old_ones_place_or_the_old_one_stays() {
        let d = std::env::temp_dir().join(format!("letters-swap-{}", std::process::id()));
        let (new, app, old) = (d.join("new it's.app"), d.join("Letters.app"), d.join("before.app"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&app, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        // One that's already gone.
        let mut gone = Command::new("true").spawn().unwrap();
        let pid = gone.id();
        gone.wait().unwrap();
        assert!(swap(pid, &new, &app, &old, "true").status().unwrap().success());
        assert_eq!(std::fs::read_to_string(&app).unwrap(), "new");
        assert!(!old.exists() && !new.exists());
        // With nothing to put in, what was there comes back.
        swap(pid, &new, &app, &old, "true").status().unwrap();
        assert_eq!(std::fs::read_to_string(&app).unwrap(), "new");
        std::fs::remove_dir_all(&d).ok();
    }
}
