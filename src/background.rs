//! A short run every few minutes while Letters is closed, so rules and notifications go on
//! working. macOS starts it, and it's off until someone turns it on.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::channel;

use rune::credentials::Credentials;

use crate::app::{App, folder};
use crate::imap;
use crate::sync::{self, Job};

const LABEL: &str = "app.letters.background";
/// Seconds between runs.
const EVERY: u32 = 300;

fn plist() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

pub fn is_on() -> bool {
    !cfg!(test) && plist().is_some_and(|p| p.exists())
}

fn launchctl(args: &[&str]) -> bool {
    Command::new("/bin/launchctl")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn set(on: bool) -> Result<(), String> {
    let path = plist().ok_or("There’s no home folder.")?;
    let id = Command::new("/usr/bin/id").arg("-u").output().map_err(|e| e.to_string())?;
    let here = format!("gui/{}", String::from_utf8_lossy(&id.stdout).trim());
    launchctl(&["bootout", &format!("{here}/{LABEL}")]);
    if !on {
        return std::fs::remove_file(&path).map_err(|e| e.to_string());
    }
    let exe = std::env::current_exe().and_then(|e| e.canonicalize()).map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{exe}</string><string>tend</string></array>
  <key>AssociatedBundleIdentifiers</key><string>app.letters</string>
  <key>StartInterval</key><integer>{EVERY}</integer>
  <key>ProcessType</key><string>Background</string>
</dict>
</plist>
"#
    );
    std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    if launchctl(&["bootstrap", &here, &path.to_string_lossy()]) {
        Ok(())
    } else {
        std::fs::remove_file(&path).ok();
        Err("macOS didn’t accept it.".into())
    }
}

/// One run: looks at each account once, and does what the rules say.
pub fn tend() {
    // The app does all this itself while it's open.
    if crate::mcp::is_open() {
        return;
    }
    // There's no one to ask. What the Keychain won't give without a box waits until Letters is open.
    #[cfg(target_os = "macos")]
    let Ok(_quiet) = security_framework::os::macos::keychain::SecKeychain::disable_user_interaction() else { return };
    let creds = Credentials::system();
    let Some(store) = folder().and_then(|d| crate::seal::open_quietly(&d.join("mail.db"), &creds)) else { return };
    let mut app = App::with(store, creds);
    if app.rules.is_empty() && !app.tells() && app.store.scheduled().is_ok_and(|s| s.is_empty()) {
        return;
    }
    let sent = app.post_scheduled(crate::app::now());
    for i in 0..app.accounts.len() {
        // Changes the rules make on the first look are sent on the second.
        for round in 0..2 {
            let Some(who) = app.login_of(&app.accounts[i]) else { break };
            let known = app.store.whole(&who.email).unwrap_or_default();
            let (send, jobs) = channel();
            send.send(Job::Send(app.store.waiting(&who.email).unwrap_or_default())).ok();
            for (_, raw) in sent.iter().filter(|(from, _)| round == 0 && *from == who.email) {
                send.send(Job::Keep(raw.clone())).ok();
            }
            drop(send);
            let news = Mutex::new(Vec::new());
            let works = std::cell::Cell::new(0);
            let users = who.kind.users(&who.login);
            let tell = |n| {
                if let Ok(mut all) = news.lock() {
                    all.push(n);
                }
            };
            sync::run(&jobs, &tell, &who.email, &known, || {
                sync::sign_in(&users, &who.password, &works, || imap::connect(who.kind, &who.email))
            });
            for n in news.into_inner().unwrap_or_default() {
                app.take(i, n);
            }
            if app.unsent(&who.email) == 0 {
                break;
            }
        }
    }
    app.tell_bills();
    app.tell_days();
    app.tell_promises(crate::app::now());
    // Notifications go out from another thread of the system's.
    std::thread::sleep(std::time::Duration::from_secs(2));
}
